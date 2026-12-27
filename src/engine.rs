use crate::{
    adb::{self, Client, Package},
    config::{Config, Edit},
    discovery::{self, Installation, Snapshot},
    network, patch, rules,
    transaction::{self, ApplyIssue, Operation, Plan, RegistryPath, Target, Value},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, clap::ValueEnum)]
pub enum Performance {
    #[default]
    Keep,
    Balanced,
    Gaming,
    LowMemory,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostOptions {
    pub ads: bool,
    pub telemetry: bool,
    pub smart_downloads: bool,
    #[serde(default)]
    pub skip_store: bool,
    #[serde(default)]
    pub disable_discord: bool,
    #[serde(default)]
    pub no_desktop_shortcuts: bool,
    #[serde(default)]
    pub pause_helper: bool,
    pub cloud: bool,
    pub quiet: bool,
    pub performance: Performance,
    pub gpu: bool,
    pub high_fps: bool,
    pub hosts: bool,
    pub patch: bool,
    #[serde(default)]
    pub keep_features: bool,
    #[serde(default)]
    pub hide_title_bar_offers: bool,
    pub enable_adb: bool,
    pub remove_x: bool,
    pub remove_services: bool,
}
impl Default for HostOptions {
    fn default() -> Self {
        Self {
            ads: true,
            telemetry: true,
            smart_downloads: true,
            skip_store: true,
            disable_discord: false,
            no_desktop_shortcuts: false,
            pause_helper: false,
            cloud: false,
            quiet: false,
            performance: Performance::Keep,
            gpu: false,
            high_fps: false,
            hosts: false,
            patch: false,
            keep_features: false,
            hide_title_bar_offers: false,
            enable_adb: false,
            remove_x: false,
            remove_services: false,
        }
    }
}
impl HostOptions {
    pub fn empty() -> Self {
        Self {
            ads: false,
            telemetry: false,
            smart_downloads: false,
            skip_store: false,
            ..Self::default()
        }
    }

    pub fn maximum() -> Self {
        Self {
            cloud: true,
            disable_discord: true,
            no_desktop_shortcuts: true,
            quiet: true,
            remove_x: true,
            remove_services: true,
            gpu: true,
            high_fps: true,
            hosts: true,
            keep_features: true,
            hide_title_bar_offers: true,
            enable_adb: true,
            ..Self::default()
        }
    }
}

pub fn host_plan(snapshot: &Snapshot, instance: &str, options: &HostOptions) -> Result<Plan> {
    host_plan_many(snapshot, &[instance.to_owned()], options)
}

/// One config transaction for every selected instance; shared host operations run once.
pub fn host_plan_many(
    snapshot: &Snapshot,
    instances: &[String],
    options: &HostOptions,
) -> Result<Plan> {
    let install = &snapshot.installation;
    install.validate()?;
    let instances = instances.iter().collect::<std::collections::BTreeSet<_>>();
    ensure!(
        !instances.is_empty(),
        "Select at least one Android instance"
    );
    for instance in &instances {
        ensure!(
            snapshot.instances.iter().any(|i| &i.name == *instance),
            "Unknown Android instance: {instance}"
        );
    }
    let config = Config::read(&install.conf())?;
    let mut changes = BTreeMap::<String, Edit>::new();
    let mut notes = Vec::new();
    let mut issues = Vec::new();
    let mut atomic_groups = Vec::new();
    // Preserve the representation of each setting. Unknown values must not
    // silently turn into booleans or resource limits on a newer player.
    let mut set = |key: &str, value: &str| {
        let Some(before) = config.get(key) else {
            return;
        };
        let numeric = matches!(key.rsplit('.').next(), Some("cpus" | "ram" | "max_fps"));
        let after = if !numeric {
            match before {
                // BlueStacks 5.22 uses -1 for the initial mobile notification
                // preference. Preserve that exact value in the recovery edit.
                "-1" if key.ends_with(".enable_mobile_notifications") => value,
                "true" | "false" => {
                    if value == "1" {
                        "true"
                    } else {
                        "false"
                    }
                }
                "0" | "1" => value,
                _ => {
                    issues.push(ApplyIssue::skipped(
                        key,
                        "Unrecognized on/off setting. Kept its current value.",
                        1,
                    ));
                    return;
                }
            }
        } else if before.parse::<u32>().is_ok() {
            value
        } else {
            issues.push(ApplyIssue::skipped(
                key,
                "Unrecognized number. Kept its current value.",
                1,
            ));
            return;
        };
        if before != after {
            changes.insert(
                key.into(),
                Edit {
                    key: key.into(),
                    before: before.into(),
                    after: after.into(),
                },
            );
        }
    };
    for (enabled, keys) in [
        (options.ads, rules::ADS),
        (options.telemetry, rules::STATS),
        (options.smart_downloads, rules::DOWNLOADS),
        (options.skip_store || options.remove_x, rules::STORE_STARTUP),
        (options.disable_discord, rules::DISCORD),
        (options.no_desktop_shortcuts, rules::DESKTOP_SHORTCUTS),
        (options.cloud || options.remove_x, rules::CLOUD),
    ] {
        if enabled {
            for key in keys {
                set(key, "0");
            }
        }
    }
    for instance in &instances {
        let instance_key = |name: &str| format!("bst.instance.{instance}.{name}");
        if options.ads {
            set(&instance_key("split_ad_enabled"), "0");
        }
        if options.cloud {
            set(&instance_key("show_nowbux_rewards_red_dot_onboarding"), "0");
        }
        if options.quiet {
            set(&instance_key("enable_notifications"), "0");
            set(&instance_key("enable_mobile_notifications"), "0");
        }
        if options.performance != Performance::Keep {
            let cpu_budget = (snapshot.cpu_count / 2).max(1) as u32;
            let mem_budget = (snapshot.ram_mb / 3).max(1024) as u32;
            let (cores, ram, fps) = match options.performance {
                Performance::Balanced => (4, 4096, 60),
                Performance::Gaming => (8, 8192, 60),
                Performance::LowMemory => (2, 2048, 30),
                Performance::Keep => unreachable!(),
            };
            set(&instance_key("cpus"), &cores.min(cpu_budget).to_string());
            set(&instance_key("ram"), &ram.min(mem_budget).to_string());
            if !options.high_fps {
                set(&instance_key("max_fps"), &fps.to_string());
                set(&instance_key("enable_high_fps"), "0");
            }
        }
        if options.high_fps {
            set(&instance_key("enable_high_fps"), "1");
            set(&instance_key("max_fps"), "240");
            set(&instance_key("enable_vsync"), "0");
        }
    }
    if options.gpu {
        set("bst.prefer_dedicated_gpu", "1");
    }
    if options.enable_adb {
        match (config.get("bst.enable_adb_access"), config.get("bst.enable_adb_remote_access")) {
            (Some("0" | "1"), Some("0" | "1")) => {
                set("bst.enable_adb_access", "1");
                set("bst.enable_adb_remote_access", "0");
            }
            _ => issues.push(ApplyIssue::skipped("Local Android tools (ADB)", "This version does not expose both local and remote ADB settings. Check BlueStacks Settings > Advanced.", 1)),
        }
    }
    if options.performance != Performance::Keep {
        notes.push("CPU/RAM limits apply to each selected instance. Running several together increases total memory use. Renderer and resolution stay as configured.".into());
    }
    if options.high_fps {
        notes.push("High-frame-rate mode raises the limit to 240 FPS and disables emulator VSync for each selected instance. Actual FPS depends on the game, display and GPU; power use can increase. CPU cores and RAM are not changed by this option.".into());
    }
    let mut operations = Vec::new();
    let feature_flags_changed = changes.keys().any(|key| key.starts_with("bst.feature."));
    let edits: Vec<_> = changes.into_values().collect();
    if !edits.is_empty() {
        let after = config.edit(&edits, false)?;
        operations.push(Operation {
            label: format!(
                "Update {} BlueStacks {}",
                edits.len(),
                if edits.len() == 1 {
                    "setting"
                } else {
                    "settings"
                }
            ),
            target: Target::Config {
                path: install.conf(),
                edits,
            },
            before: Value::Bytes(config.bytes().into()),
            after: Value::Bytes(after),
        });
    }
    if options.gpu {
        let p = RegistryPath {
            machine: false,
            view32: false,
            key: r"Software\Microsoft\DirectX\UserGpuPreferences".into(),
            name: install.player().to_string_lossy().into(),
        };
        match transaction::read_registry(&p) {
            Ok(before) => {
                let after = transaction::string_value("GpuPreference=2;");
                if before != after {
                    operations.push(Operation {
                        label: "Prefer the high-performance GPU for HD-Player (Windows preference)"
                            .into(),
                        target: Target::Registry(p),
                        before,
                        after,
                    });
                }
            }
            Err(error) => issues.push(ApplyIssue::skipped(
                "GPU preference",
                format!("{error:#}"),
                1,
            )),
        }
    }
    if options.pause_helper {
        match crate::scheduled_helper::plan(install) {
            Ok(Some(op)) => {
                operations.push(op);
                notes.push("This pauses BlueStacksHelper_nxt for this PC. Scheduled maintenance checks may also stop until you restore this change.".into());
            }
            Ok(None) => {}
            Err(error) => issues.push(ApplyIssue::skipped(
                "Scheduled BlueStacks helper",
                format!("{error:#}"),
                1,
            )),
        }
    }
    if options.hosts {
        match hosts_operation(network::hosts_path()) {
            Ok(Some(operation)) => operations.push(operation),
            Ok(None) => {}
            Err(error) => issues.push(ApplyIssue::skipped(
                "Windows hosts filtering",
                format!("{error:#}"),
                1,
            )),
        }
        notes.push("Hosts filtering is optional and system-wide. It does not guarantee filtering inside Android, or cover encrypted DNS, hard-coded IPs or every ad provider. Rewarded in-game ads can stop working.".into());
    }
    if options.patch || options.keep_features || options.hide_title_bar_offers {
        let path = install.player();
        let before = fs::read(&path);
        if let Ok(before) = before {
            let mut modified: Option<Vec<u8>> = None;
            let mut patches = Vec::new();
            if options.patch {
                match patch::patched(modified.as_deref().unwrap_or(&before)) {
                    Ok((updated, report)) => {
                        modified = Some(updated);
                        patches.push("system-disk integrity checks");
                        notes.push(format!("Integrity patch: {} candidate site(s), {} already patched. Changes affect all instances using this player and invalidate its Authenticode signature.",report.offsets.len(),report.already_patched));
                    }
                    Err(error) => issues.push(ApplyIssue::skipped(
                        "System-disk integrity patch",
                        format!("{error:#}"),
                        1,
                    )),
                }
            }
            for (enabled, endpoint, label, note) in [
                (
                    options.keep_features,
                    patch::PlayerEndpoint::Features,
                    "Keep feature choices after restart",
                    "Stops automatic feature updates from resetting local choices.",
                ),
                (
                    options.hide_title_bar_offers,
                    patch::PlayerEndpoint::TitleBar,
                    "Hide title bar offers",
                    "Stops the player from fetching promotional buttons such as Play & Win and Get Prime. Other downloaded title bar shortcuts may also disappear.",
                ),
            ] {
                if !enabled {
                    continue;
                }
                let after = modified.get_or_insert_with(|| before.clone());
                match endpoint.disable(after) {
                    Ok(Some(_)) => {
                        patches.push(label);
                        notes.push(note.into());
                    }
                    Ok(None) => {}
                    Err(error) => issues.push(ApplyIssue::skipped(label, format!("{error:#}"), 1)),
                }
            }
            if !patches.is_empty() && (options.keep_features || options.hide_title_bar_offers) {
                notes.push("Editing HD-Player.exe affects every instance and invalidates its digital signature. Backups & restore can undo the edit. A BlueStacks update can replace it.".into());
            }
            if let Some(after) = modified.filter(|after| *after != before) {
                operations.push(Operation {
                    label: format!("Patch player: {}", patches.join("; ")),
                    target: Target::File { path },
                    before: Value::Bytes(before),
                    after: Value::Bytes(after),
                });
            }
        } else if let Err(error) = before {
            issues.push(ApplyIssue::skipped(
                "Player patches",
                error,
                usize::from(options.patch)
                    + usize::from(options.keep_features)
                    + usize::from(options.hide_title_bar_offers),
            ));
        }
    }
    if !options.keep_features && feature_flags_changed {
        notes.push("BlueStacks can reset feature flags when it starts. Enable 'Keep these choices after restart' (included in Maximum) to preserve them using a reversible player patch.".into());
    }
    if options.remove_x || options.remove_services {
        let mut cloud_operations = Vec::new();
        let mut cloud_notes = Vec::new();
        match crate::cloud::add_removal(
            install,
            options.remove_x,
            options.remove_services,
            &mut cloud_operations,
            &mut cloud_notes,
        ) {
            Ok(()) => {
                let first = operations.len();
                operations.extend(cloud_operations);
                if operations.len() > first {
                    atomic_groups.push(first..operations.len());
                }
                notes.extend(cloud_notes);
            }
            Err(error) => issues.push(ApplyIssue::skipped(
                "Cloud companion removal",
                format!("{error:#}"),
                1,
            )),
        }
    }
    let names = instances
        .iter()
        .map(|n| n.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let mut plan = Plan {
        installation: install.clone(),
        guest: None,
        title: format!("Host debloat • {names}"),
        operations,
        notes,
        issues,
        atomic_groups,
    };
    if plan.requires_shutdown() {
        plan.notes.push(format!("Selected instances: {names}. Shared PC settings affect all instances. Applying closes BlueStacks and its companions."));
    }
    Ok(plan)
}

fn hosts_operation(path: std::path::PathBuf) -> Result<Option<Operation>> {
    let before = match fs::read(&path) {
        Ok(bytes) => Value::Bytes(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Value::Missing,
        Err(error) => return Err(error).context("Read Windows hosts"),
    };
    let input = match &before {
        Value::Bytes(bytes) => bytes.as_slice(),
        _ => b"",
    };
    let after = Value::Bytes(network::hosts_block(input, network::DOMAINS)?);
    Ok((before != after).then_some(Operation {
        label: "Block the listed advertising domains in Windows hosts (affects all Windows apps)"
            .into(),
        target: Target::File { path },
        before,
        after,
    }))
}
pub fn guest_scan(install: &Installation, instance: &str) -> Result<(adb::Guest, Vec<Package>)> {
    let adb = Client::connect(install, instance)?;
    let packages = adb.candidates()?;
    Ok((adb.guest.clone(), packages))
}
pub fn guest_plan(
    install: &Installation,
    instance: &str,
    selected: &[String],
    animations: bool,
) -> Result<Plan> {
    let adb = Client::connect(install, instance)?;
    guest_plan_with_recommendations(&adb, selected, animations, false)
}

pub fn guest_plan_with_recommendations(
    adb: &Client,
    selected: &[String],
    animations: bool,
    recommended: bool,
) -> Result<Plan> {
    let packages = if recommended || !selected.is_empty() {
        adb.candidates()?
    } else {
        Vec::new()
    };
    let mut selection = selected.to_vec();
    if recommended {
        selection.extend(
            packages
                .iter()
                .filter(|p| p.recommended)
                .map(|p| p.name.clone()),
        );
    }
    Ok(guest_plan_connected(adb, &packages, &selection, animations))
}

pub(crate) fn guest_plan_connected(
    adb: &Client,
    candidates: &[Package],
    selected: &[String],
    animations: bool,
) -> Plan {
    guest_changes(
        &adb.guest,
        candidates,
        selected,
        animations.then(|| adb.animation_snapshot()),
    )
}

fn guest_changes(
    guest: &adb::Guest,
    candidates: &[Package],
    selected: &[String],
    animations: Option<[Result<Option<String>>; 3]>,
) -> Plan {
    let mut operations = Vec::new();
    let mut issues = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for name in selected {
        if !seen.insert(name) {
            continue;
        }
        let Some(package) = candidates
            .iter()
            .find(|p| &p.name == name && adb::reviewed_package(name))
        else {
            issues.push(ApplyIssue::skipped(
                format!("Disable {name}"),
                "Package is unavailable or outside the reviewed candidate list; left unchanged",
                1,
            ));
            continue;
        };
        if package.enabled <= 1 {
            operations.push(Operation {
                label: format!("Disable {name} — {}", package.reason),
                target: Target::Package { name: name.clone() },
                before: Value::Number(package.enabled),
                after: Value::Number(3),
            });
        }
    }
    if let Some(animations) = animations {
        for (&name, value) in adb::ANIMATIONS.iter().zip(animations) {
            let before = match value {
                Ok(before) => before,
                Err(error) => {
                    issues.push(ApplyIssue::skipped(
                        format!("Android animation: {name}"),
                        format!("{error:#}"),
                        1,
                    ));
                    continue;
                }
            };
            // Respect disabled animations, accessibility preferences and scales
            // already faster than the requested cap. Unset uses Android's 1x.
            if before
                .as_deref()
                .is_none_or(|v| v.parse::<f64>().is_ok_and(|n| n > 0.5))
            {
                operations.push(Operation {
                    label: format!("Shorten Android UI animation: {name}"),
                    target: Target::Setting { name: name.into() },
                    before: Value::Text(before),
                    after: Value::Text(Some("0.5".into())),
                });
            }
        }
    }
    Plan {
        issues,
        atomic_groups: vec![],
        installation: guest.installation.clone(),
        guest: Some(guest.clone()),
        title: format!("Android debloat • {}", guest.instance),
        operations,
        notes: vec![
            "Disabled apps keep their data. Restore returns each app to its original state.".into(),
            "Google Play, accounts, the launcher, billing, keyboards and games are excluded. Faster or disabled animations stay as configured.".into(),
        ],
    }
}
pub fn refresh(install: &Installation) -> Result<Snapshot> {
    discovery::snapshot(install.clone())
}

pub fn root_plan(
    install: &Installation,
    instance: &str,
    hosts: bool,
    isolate: bool,
) -> Result<Plan> {
    ensure!(
        hosts || isolate,
        "Select Android hosts filtering and/or launcher isolation"
    );
    let adb = Client::connect(install, instance)?;
    let operations = crate::rooted::operation(&adb, hosts, isolate)?
        .into_iter()
        .collect();
    Ok(Plan{issues:vec![],atomic_groups:vec![],installation:install.clone(),guest:Some(adb.guest.clone()),title:format!("Root network controls • {instance}"),operations,notes:vec!["Requires KernelSU with Magic Mount-rs, or Magisk. With KernelSU, grant Shell root in its Manager. The module is stored in this instance's /data; shared Root.vhd is untouched. Restart the instance to activate or remove the hosts overlay.".into(),"Launcher isolation blocks only com.uncube.launcher3's Internet traffic, for both IPv4 and IPv6. Launcher search, promotions and online store functions stop working; Google Play and game packages keep their own connections. Local host-bridge traffic remains allowed.".into(),"Restart Android after applying to refresh the launcher. Restore removes the owned firewall chain immediately; restart Android after restoring a hosts overlay. Existing unrelated firewall rules are preserved.".into()]})
}

#[cfg(test)]
mod tests {
    use super::*;
    fn test_guest() -> adb::Guest {
        adb::Guest {
            installation: Installation {
                install_dir: "player".into(),
                data_dir: "data".into(),
                version: "test".into(),
                source: "fixture".into(),
            },
            instance: "Pie64_7".into(),
            identity: "fixture".into(),
        }
    }
    #[test]
    fn scan_preserves_off_and_fast_animations_and_reports_independent_read_errors() {
        let guest = test_guest();
        for current in ["0", "0.0", "0.25", "0.50"] {
            let plan = guest_changes(
                &guest,
                &[],
                &[],
                Some([
                    Ok(Some(current.into())),
                    Ok(None),
                    Err(anyhow::anyhow!("read failed")),
                ]),
            );
            assert_eq!(plan.operations.len(), 1);
            assert_eq!(plan.operations[0].before, Value::Text(None));
            assert_eq!(plan.operations[0].after, Value::Text(Some("0.5".into())));
            assert!(
                matches!(&plan.operations[0].target,Target::Setting{name} if name == "transition_animation_scale")
            );
            assert_eq!(plan.issues.len(), 1);
            assert!(
                plan.issues[0].skipped && plan.issues[0].label.contains("animator_duration_scale")
            );
        }
        let plan = guest_changes(
            &guest,
            &[],
            &[],
            Some([
                Ok(Some("2.0".into())),
                Ok(Some("1".into())),
                Ok(Some("0.5".into())),
            ]),
        );
        assert_eq!(plan.operations.len(), 2);
        assert_eq!(plan.operations[0].before, Value::Text(Some("2.0".into())));
        assert!(!plan.requires_shutdown());
    }
    #[test]
    fn package_review_ignores_duplicates_and_refuses_out_of_scope_candidates() {
        let guest = test_guest();
        let candidates = [
            ("gg.now.ads.service", 1),
            ("com.android.printspooler", 3),
            ("com.google.android.gms", 0),
        ]
        .map(|(name, enabled)| Package {
            name: name.into(),
            enabled,
            reason: "fixture".into(),
            recommended: true,
        });
        let selected = [
            "com.google.android.gms",
            "gg.now.ads.service",
            "gg.now.ads.service",
            "com.android.printspooler",
            "com.android.vending",
        ]
        .map(String::from);
        let plan = guest_changes(&guest, &candidates, &selected, None);
        assert_eq!(plan.operations.len(), 1);
        assert_eq!(plan.operations[0].before, Value::Number(1));
        assert_eq!(plan.operations[0].after, Value::Number(3));
        assert!(
            matches!(&plan.operations[0].target,Target::Package{name} if name=="gg.now.ads.service")
        );
        assert_eq!(plan.issues.len(), 2);
        assert!(plan.issues.iter().all(|issue| issue.skipped));
    }
    #[test]
    fn shared_switches_only_touch_reviewed_keys_and_preserve_account_dependencies() {
        let dir = tempfile::tempdir().unwrap();
        let install = Installation {
            install_dir: dir.path().into(),
            data_dir: dir.path().into(),
            version: "fixture".into(),
            source: "fixture".into(),
        };
        fs::create_dir_all(dir.path().join("Engine/Pie64")).unwrap();
        for path in [
            install.player(),
            install.adb(),
            dir.path().join("Engine/Pie64/Pie64.bstk"),
        ] {
            fs::write(path, []).unwrap();
        }
        let protected = [
            "bst.feature.show_guest_signin",
            "bst.feature.show_sdk_gp_popup",
            "bst.enable_sigin_gamelaunch",
            "bst.feature.skipNowggLogin",
            "bst.feature.enable_debug_info",
            "bst.instance.Pie64.google_account_logins",
            "bst.instance.Pie64.enable_root_access",
            "bst.dns_server",
            "bst.guest_login_completed",
        ];
        let reviewed = [
            rules::ADS,
            rules::STATS,
            rules::DOWNLOADS,
            rules::STORE_STARTUP,
            rules::DISCORD,
            rules::DESKTOP_SHORTCUTS,
            rules::CLOUD,
        ];
        let mut original = protected
            .iter()
            .map(|key| format!("{key}=1\n"))
            .collect::<String>();
        for key in reviewed.iter().flat_map(|k| k.iter()) {
            original.push_str(&format!("{key}=true\n"));
        }
        fs::write(install.conf(), &original).unwrap();
        let snapshot = discovery::snapshot(install).unwrap();
        for mask in 0..128u8 {
            let options = HostOptions {
                ads: mask & 1 != 0,
                telemetry: mask & 2 != 0,
                smart_downloads: mask & 4 != 0,
                skip_store: mask & 8 != 0,
                disable_discord: mask & 16 != 0,
                no_desktop_shortcuts: mask & 32 != 0,
                cloud: mask & 64 != 0,
                ..HostOptions::empty()
            };
            let plan = host_plan(&snapshot, "Pie64", &options).unwrap();
            assert!(plan.issues.is_empty());
            if mask == 0 {
                assert!(plan.operations.is_empty());
                continue;
            }
            let [
                Operation {
                    target: Target::Config { edits, .. },
                    after: Value::Bytes(bytes),
                    ..
                },
            ] = plan.operations.as_slice()
            else {
                panic!("Expected one config operation")
            };
            let after = Config::parse(String::from_utf8(bytes.clone()).unwrap()).unwrap();
            for key in protected {
                assert_eq!(after.get(key), Some("1"), "{key}");
            }
            for (bit, keys) in reviewed.iter().enumerate() {
                for &key in *keys {
                    assert_eq!(
                        after.get(key),
                        Some(if mask & (1 << bit) == 0 {
                            "true"
                        } else {
                            "false"
                        }),
                        "{key} at {mask}"
                    );
                }
            }
            assert_eq!(after.edit(edits, true).unwrap(), original.as_bytes());
        }
        assert_eq!(
            fs::read_to_string(snapshot.installation.conf()).unwrap(),
            original
        );
    }
    #[test]
    fn high_fps_wins_over_manual_preset_and_unknown_settings_are_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let install = Installation {
            install_dir: dir.path().into(),
            data_dir: dir.path().into(),
            version: "fixture".into(),
            source: "fixture".into(),
        };
        for path in [install.player(), install.adb()] {
            fs::write(path, []).unwrap();
        }
        fs::create_dir_all(dir.path().join("Engine/Pie64")).unwrap();
        fs::write(dir.path().join("Engine/Pie64/Pie64.bstk"), []).unwrap();
        let text = concat!(
            "bst.feature.show_quest_icon=true\n",
            "bst.instance.Pie64.split_ad_enabled=custom\n",
            "bst.instance.Pie64.enable_mobile_notifications=-1\n",
            "bst.instance.Pie64.max_fps=240\n",
            "bst.instance.Pie64.enable_high_fps=1\n",
            "bst.instance.Pie64.cpus=auto\n",
            "bst.instance.Pie64.ram=3072\n",
            "bst.instance.Pie64.show_nowbux_rewards_red_dot_onboarding=true\n",
            "bst.instance.Pie64_1.show_nowbux_rewards_red_dot_onboarding=true\n"
        );
        fs::write(install.conf(), text).unwrap();
        let snapshot = discovery::snapshot(install).unwrap();
        let options = HostOptions {
            high_fps: true,
            quiet: true,
            cloud: true,
            performance: Performance::LowMemory,
            ..HostOptions::default()
        };
        let plan = host_plan(&snapshot, "Pie64", &options).unwrap();
        assert_eq!(plan.issues.len(), 2);
        let Value::Bytes(ref result) = plan.operations[0].after else {
            panic!()
        };
        let after = Config::parse(String::from_utf8(result.clone()).unwrap()).unwrap();
        for (key, value) in [
            ("bst.feature.show_quest_icon", "false"),
            ("bst.instance.Pie64.split_ad_enabled", "custom"),
            ("bst.instance.Pie64.enable_mobile_notifications", "0"),
            ("bst.instance.Pie64.cpus", "auto"),
            ("bst.instance.Pie64.max_fps", "240"),
            ("bst.instance.Pie64.enable_high_fps", "1"),
            (
                "bst.instance.Pie64.show_nowbux_rewards_red_dot_onboarding",
                "false",
            ),
            (
                "bst.instance.Pie64_1.show_nowbux_rewards_red_dot_onboarding",
                "true",
            ),
        ] {
            assert_eq!(after.get(key), Some(value), "{key}");
        }
    }
    #[test]
    fn batch_host_applies_shared_settings_once_and_restores_every_selected_instance() {
        let t = tempfile::tempdir().unwrap();
        for file in ["HD-Player.exe", "HD-Adb.exe"] {
            fs::write(t.path().join(file), []).unwrap();
        }
        let mut original =
            "# preserve this comment\r\nbst.enable_programmatic_ads=\"1\"\r\n".to_owned();
        let instances = ["Pie64", "Rvc64", "Tiramisu64"].iter().map(|name| {
            original.push_str(&format!("bst.instance.{name}.split_ad_enabled=\"1\"\r\nbst.instance.{name}.cpus=\"3\"\r\nbst.instance.{name}.ram=\"3072\"\r\nbst.instance.{name}.max_fps=\"60\"\r\nbst.instance.{name}.enable_high_fps=\"0\"\r\n"));
            discovery::Instance { name: (*name).into(), display_name: (*name).into(), adb_port: None, cpus: 3, ram_mb: 3072, fps: 60 }
        }).collect();
        let path = t.path().join("bluestacks.conf");
        fs::write(&path, &original).unwrap();
        let snapshot = Snapshot {
            installation: Installation {
                install_dir: t.path().into(),
                data_dir: t.path().into(),
                version: "fixture".into(),
                source: "fixture".into(),
            },
            instances,
            processes: vec![],
            cpu_count: 16,
            ram_mb: 32768,
            admin: true,
            adb_enabled: true,
            shared_settings: vec![],
        };
        let options = HostOptions {
            high_fps: true,
            ..HostOptions::default()
        };
        assert!(host_plan_many(&snapshot, &[], &options).is_err());
        assert!(host_plan_many(&snapshot, &["missing".into()], &options).is_err());
        let plan = host_plan_many(
            &snapshot,
            &["Pie64".into(), "Rvc64".into(), "Pie64".into()],
            &options,
        )
        .unwrap();
        assert_eq!(
            plan.operations.len(),
            1,
            "Shared config must be one atomic write"
        );
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            original,
            "Review must not write"
        );
        let root = t.path().join("state");
        let report = transaction::apply(plan, &root, |_| {}).unwrap();
        assert!(!report.has_issues(), "{}", report.summary());
        let after = Config::read(&path).unwrap();
        assert_eq!(after.get("bst.enable_programmatic_ads"), Some("0"));
        for name in ["Pie64", "Rvc64"] {
            assert_eq!(
                after.get(&format!("bst.instance.{name}.split_ad_enabled")),
                Some("0")
            );
            assert_eq!(
                after.get(&format!("bst.instance.{name}.max_fps")),
                Some("240")
            );
            assert_eq!(after.get(&format!("bst.instance.{name}.cpus")), Some("3"));
            assert_eq!(after.get(&format!("bst.instance.{name}.ram")), Some("3072"));
        }
        assert_eq!(
            after.get("bst.instance.Tiramisu64.split_ad_enabled"),
            Some("1")
        );
        assert_eq!(after.get("bst.instance.Tiramisu64.max_fps"), Some("60"));
        transaction::restore(&report.backup.unwrap(), &root, |_| {}).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
    }
    #[test]
    fn missing_hosts_is_created_and_conflicting_hosts_fail_without_modification() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("hosts");
        let operation = hosts_operation(path.clone()).unwrap().unwrap();
        assert_eq!(operation.before, Value::Missing);
        let original = b"192.0.2.5 ads.bluestacks.com\n";
        fs::write(&path, original).unwrap();
        assert!(hosts_operation(path.clone()).is_err());
        assert_eq!(fs::read(path).unwrap(), original);
    }
    #[test]
    fn unknown_future_player_skips_binary_patches_but_keeps_basic_config_changes() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(
            temp.path().join("HD-Player.exe"),
            b"unknown future executable",
        )
        .unwrap();
        fs::write(temp.path().join("HD-Adb.exe"), b"fixture").unwrap();
        let original = b"bst.enable_programmatic_ads=\"1\"\nbst.instance.Pie64.cpus=\"2\"\nbst.instance.Pie64.ram=\"2048\"\n";
        fs::write(temp.path().join("bluestacks.conf"), original).unwrap();
        let snapshot = Snapshot {
            installation: Installation {
                install_dir: temp.path().into(),
                data_dir: temp.path().into(),
                version: "future fixture".into(),
                source: "fixture".into(),
            },
            instances: vec![discovery::Instance {
                name: "Pie64".into(),
                display_name: "Fixture".into(),
                adb_port: None,
                cpus: 2,
                ram_mb: 2048,
                fps: 60,
            }],
            processes: vec![],
            cpu_count: 8,
            ram_mb: 16384,
            admin: false,
            adb_enabled: true,
            shared_settings: vec![],
        };
        let options = HostOptions {
            patch: true,
            keep_features: true,
            hide_title_bar_offers: true,
            ..HostOptions::default()
        };
        let plan = host_plan(&snapshot, "Pie64", &options).unwrap();
        assert_eq!(plan.issues.len(), 3);
        assert!(plan.issues.iter().all(|issue| issue.skipped));
        assert_eq!(plan.operations.len(), 1);
        assert!(matches!(plan.operations[0].target, Target::Config { .. }));
        assert_eq!(
            fs::read(temp.path().join("HD-Player.exe")).unwrap(),
            b"unknown future executable"
        );
        assert_eq!(
            fs::read(temp.path().join("bluestacks.conf")).unwrap(),
            original
        );
    }
    #[test]
    fn host_rules_do_not_guess_unknown_keys() {
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join("HD-Player.exe"), []).unwrap();
        fs::write(t.path().join("HD-Adb.exe"), []).unwrap();
        fs::write(t.path().join("bluestacks.conf"),b"bst.enable_programmatic_ads=\"1\"\nbst.unknown_ad_loader=\"1\"\nbst.enable_adb_access=\"1\"\nbst.instance.Pie64.split_ad_enabled=\"1\"\nbst.instance.Rvc64.split_ad_enabled=\"1\"\n").unwrap();
        let install = Installation {
            install_dir: t.path().into(),
            data_dir: t.path().into(),
            version: "test".into(),
            source: "test".into(),
        };
        let snapshot = Snapshot {
            installation: install,
            instances: vec![discovery::Instance {
                name: "Pie64".into(),
                display_name: "test".into(),
                adb_port: Some(5555),
                cpus: 2,
                ram_mb: 2048,
                fps: 60,
            }],
            processes: vec![],
            cpu_count: 16,
            ram_mb: 32768,
            admin: false,
            adb_enabled: true,
            shared_settings: vec![],
        };
        let plan = host_plan(&snapshot, "Pie64", &HostOptions::default()).unwrap();
        let Value::Bytes(after) = &plan.operations[0].after else {
            panic!()
        };
        let c = Config::parse(String::from_utf8(after.clone()).unwrap()).unwrap();
        assert_eq!(c.get("bst.enable_programmatic_ads"), Some("0"));
        assert_eq!(c.get("bst.unknown_ad_loader"), Some("1"));
        assert_eq!(c.get("bst.enable_adb_access"), Some("1"));
        assert_eq!(c.get("bst.instance.Rvc64.split_ad_enabled"), Some("1"));
    }
    #[test]
    fn maximum_keeps_cpu_ram_and_other_instance_allocations() {
        let t = tempfile::tempdir().unwrap();
        for name in ["HD-Player.exe", "HD-Adb.exe"] {
            fs::write(t.path().join(name), []).unwrap();
        }
        fs::write(t.path().join("bluestacks.conf"),"bst.enable_programmatic_ads=\"1\"\nbst.instance.Pie64.cpus=\"3\"\nbst.instance.Pie64.ram=\"3072\"\nbst.instance.Pie64.enable_high_fps=\"0\"\nbst.instance.Pie64.max_fps=\"60\"\nbst.instance.Pie64.enable_vsync=\"1\"\nbst.instance.Rvc64.cpus=\"2\"\nbst.instance.Rvc64.ram=\"2048\"\n").unwrap();
        let snapshot = Snapshot {
            installation: Installation {
                install_dir: t.path().into(),
                data_dir: t.path().into(),
                version: "test".into(),
                source: "test".into(),
            },
            instances: vec![discovery::Instance {
                name: "Pie64".into(),
                display_name: "test".into(),
                adb_port: Some(5555),
                cpus: 3,
                ram_mb: 3072,
                fps: 60,
            }],
            processes: vec![],
            cpu_count: 16,
            ram_mb: 32768,
            admin: false,
            adb_enabled: true,
            shared_settings: vec![],
        };
        let mut options = HostOptions::maximum();
        options.gpu = false;
        options.hosts = false;
        options.remove_x = false;
        options.remove_services = false;
        options.keep_features = false;
        options.hide_title_bar_offers = false;
        let plan = host_plan(&snapshot, "Pie64", &options).unwrap();
        let Value::Bytes(after) = &plan.operations[0].after else {
            panic!()
        };
        let c = Config::parse(String::from_utf8(after.clone()).unwrap()).unwrap();
        assert_eq!(c.get("bst.instance.Pie64.cpus"), Some("3"));
        assert_eq!(c.get("bst.instance.Pie64.ram"), Some("3072"));
        assert_eq!(c.get("bst.instance.Rvc64.cpus"), Some("2"));
        assert_eq!(c.get("bst.instance.Rvc64.ram"), Some("2048"));
        assert_eq!(c.get("bst.instance.Pie64.max_fps"), Some("240"));
        assert_eq!(c.get("bst.instance.Pie64.enable_high_fps"), Some("1"));
        assert_eq!(c.get("bst.instance.Pie64.enable_vsync"), Some("0"));
    }
}
