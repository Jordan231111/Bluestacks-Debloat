#![windows_subsystem = "windows"]
mod ui;
use anyhow::{Context, Result};
use bluestacks_debloat::{
    adb, backup_cleanup, batch, discovery,
    engine::{self, HostOptions, Performance},
    network, patch, platform, rooting, transaction,
};
use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    version,
    about = "Native BlueStacks debloating with previews and verified backups. Run without arguments for the desktop app."
)]
struct Args {
    #[arg(long, global = true)]
    install: Option<PathBuf>,
    #[arg(
        long,
        global = true,
        help = "bluestacks.conf path, data root or Engine folder"
    )]
    conf: Option<PathBuf>,
    #[arg(long, global = true)]
    instance: Option<String>,
    /// Select several instances, separated by commas (host, packages and guest).
    #[arg(long, global = true, value_delimiter = ',', conflicts_with_all = ["instance", "all_instances"])]
    instances: Vec<String>,
    /// Select every discovered instance (host, packages and guest).
    #[arg(long, global = true, conflicts_with_all = ["instance", "instances"])]
    all_instances: bool,
    #[command(subcommand)]
    command: Option<Action>,
}
#[derive(Subcommand)]
enum Action {
    /// Native Magisk root, verification, unroot and shared-system restoration.
    Root {
        #[arg(value_enum)]
        action: RootAction,
        #[arg(long)]
        apply: bool,
        #[arg(long)]
        repair: bool,
    },
    /// List full root-operation recovery copies.
    RootBackups,
    /// Restore a saved root operation, including Android data at backup time.
    RootRestore { backup: PathBuf },
    /// Read installation and instance information; does not start/stop BlueStacks.
    Scan,
    /// Preview host changes. Add --apply to commit exactly this set.
    Host {
        #[arg(long)]
        apply: bool,
        #[arg(long)]
        maximum: bool,
        /// Omit the recommended ads, statistics, download and Store startup changes.
        #[arg(long, conflicts_with = "maximum")]
        no_defaults: bool,
        /// Start on the home screen instead of opening BlueStacks Store.
        #[arg(long)]
        skip_store: bool,
        /// Stop BlueStacks from sharing game activity with Discord.
        #[arg(long)]
        disable_discord: bool,
        /// Stop creating Windows desktop shortcuts for newly installed apps.
        #[arg(long)]
        no_desktop_shortcuts: bool,
        /// Pause the verified BlueStacksHelper_nxt scheduled task (manual option).
        #[arg(long)]
        pause_helper: bool,
        #[arg(long)]
        cloud: bool,
        #[arg(long)]
        remove_x: bool,
        #[arg(long)]
        remove_services: bool,
        #[arg(long)]
        quiet: bool,
        #[arg(long)]
        gpu: bool,
        #[arg(long)]
        high_fps: bool,
        #[arg(long)]
        hosts: bool,
        #[arg(long)]
        patch: bool,
        #[arg(long)]
        keep_features: bool,
        /// Hide downloaded title bar promotions for all instances (reversible player edit).
        #[arg(long)]
        hide_title_bar_offers: bool,
        #[arg(long)]
        enable_adb: bool,
        #[arg(long, value_enum, default_value = "keep")]
        performance: Performance,
    },
    /// List reviewed Android package candidates from the selected running instance.
    Packages,
    /// Preview selected package/animation changes; add --apply to commit.
    Guest {
        #[arg(long)]
        apply: bool,
        #[arg(long)]
        recommended: bool,
        #[arg(long)]
        animations: bool,
        #[arg(long)]
        package: Vec<String>,
        /// Start stopped instances in sequence and close those players afterward.
        #[arg(long)]
        start_offline: bool,
    },
    /// Optional root module for Android hosts and launcher-only network filtering.
    RootNetwork {
        #[arg(long)]
        apply: bool,
        #[arg(long)]
        hosts: bool,
        #[arg(long)]
        isolate_launcher: bool,
    },
    /// Sample TCP endpoints and domains from recent BlueStacks logs.
    Network,
    /// Inspect the player's disk-integrity patch without writing it.
    PatchInfo,
    /// Save a screenshot of the selected running Android instance.
    Screenshot { output: PathBuf },
    /// Start a specific instance.
    Launch,
    /// Automatically stop BlueStacks players, ADB, managers and companion services.
    Close,
    /// List available operation backups.
    Backups,
    /// Fully verify recovery journals, files and checksums without restoring.
    VerifyBackups,
    /// Enforce the fixed newest-three retention rule, protecting recovery problems.
    CleanupBackups,
    /// Permanently delete one completed recovery point, including its cloud copies.
    DeleteBackup { backup: PathBuf },
    /// Restore one exact backup directory (Android backups require the instance running).
    Restore { backup: PathBuf },
}
#[derive(Clone, Copy, clap::ValueEnum)]
enum RootAction {
    Inspect,
    Install,
    Verify,
    Unroot,
    FullUnroot,
}
fn json(value: &impl serde::Serialize) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}
fn main() {
    let cli = std::env::args_os().len() > 1;
    if cli {
        // A long-lived player must not retain the caller's redirected pipes.
        // Otherwise e.g. "launch | Out-Null" waits until the player exits.
        use windows_sys::Win32::Foundation::{
            HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation,
        };
        use windows_sys::Win32::System::Console::*;
        unsafe {
            for stream in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
                let handle = GetStdHandle(stream);
                if !handle.is_null() && handle != INVALID_HANDLE_VALUE {
                    SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0);
                }
            }
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
    let result = if cli { run_cli() } else { ui::run() };
    if let Err(e) = result {
        if cli {
            eprintln!("Error: {e:#}");
        } else {
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
                    std::ptr::null_mut(),
                    platform::wide(format!("{e:#}")).as_ptr(),
                    platform::wide("BlueStacks Debloat").as_ptr(),
                    windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONERROR,
                );
            }
        }
        std::process::exit(1);
    }
}
fn run_cli() -> Result<()> {
    let args = Args::parse();
    let root = platform::state_dir();
    if let Some(Action::RootBackups) = args.command {
        return json(&rooting::backups(&root)?);
    }
    if let Some(Action::RootRestore { ref backup }) = args.command {
        return rooting::restore_backup(backup, &root, |s| eprintln!("{s}"));
    }
    if let Some(Action::Backups) = args.command {
        return json(&backup_cleanup::list(&root)?);
    }
    if let Some(Action::VerifyBackups) = args.command {
        let report = backup_cleanup::audit(&root)?;
        json(&report)?;
        anyhow::ensure!(
            report.iter().all(|r| r.verified && r.problem.is_none()),
            "One or more recovery copies failed verification"
        );
        return Ok(());
    }
    if let Some(Action::CleanupBackups) = args.command {
        return json(&backup_cleanup::prune(&root, |s| eprintln!("{s}"))?);
    }
    if let Some(Action::DeleteBackup { ref backup }) = args.command {
        return backup_cleanup::delete(&root, backup);
    }
    if let Some(Action::Restore { ref backup }) = args.command {
        return transaction::restore(backup, &root, |s| eprintln!("{s}"));
    }
    let install = discovery::select(args.install.as_deref(), args.conf.as_deref())?;
    // Installation-wide commands don't need to enumerate processes and instances.
    match args.command {
        Some(Action::Network) => return json(&network::report(&install)?),
        Some(Action::PatchInfo) => {
            return json(&patch::inspect(&std::fs::read(install.player())?)?);
        }
        Some(Action::Close) => {
            rooting::stop_players(&install, &mut |line| eprintln!("{line}"))?;
            println!("BlueStacks and its companions are stopped.");
            return Ok(());
        }
        _ => {}
    }
    let snapshot = discovery::snapshot(install.clone())?;
    let selected = || {
        anyhow::ensure!(
            args.instances.is_empty() && !args.all_instances,
            "This command requires a single --instance NAME"
        );
        args.instance
            .as_deref()
            .or_else(|| {
                if snapshot.instances.len() == 1 {
                    Some(snapshot.instances[0].name.as_str())
                } else {
                    None
                }
            })
            .context("Use --instance NAME; the installation contains multiple instances")
    };
    let selected_many = || -> Result<Vec<String>> {
        let names = if args.all_instances {
            snapshot.instances.iter().map(|i| i.name.clone()).collect()
        } else if !args.instances.is_empty() {
            args.instances.clone()
        } else {
            vec![selected()?.to_owned()]
        };
        anyhow::ensure!(!names.is_empty(), "No instances selected");
        for name in &names {
            anyhow::ensure!(
                snapshot.instances.iter().any(|i| &i.name == name),
                "Unknown instance: {name}"
            );
        }
        Ok(names)
    };
    match args.command {
        Some(Action::Root {
            action,
            apply,
            repair,
        }) => {
            let info = rooting::info(&install, selected()?)?;
            match action {
                RootAction::Inspect => json(&info)?,
                RootAction::Verify => {
                    let report = rooting::verify(&info, &mut |s| eprintln!("{s}"))?;
                    json(&report)?;
                    anyhow::ensure!(
                        report.root && report.complete,
                        "Magisk root verification failed or was incomplete"
                    );
                }
                RootAction::Install if apply => {
                    json(&rooting::install(info, repair, &root, |s| {
                        eprintln!("{s}")
                    })?)?
                }
                RootAction::Unroot if apply => rooting::unroot(info, &root, |s| eprintln!("{s}"))?,
                RootAction::FullUnroot if apply => {
                    rooting::full_unroot(info, &root, |s| eprintln!("{s}"))?
                }
                _ => {
                    json(&info)?;
                    println!(
                        "Preview only. Use --apply to run the selected root action. Rooting restarts BlueStacks and saves full disk recovery copies."
                    );
                }
            }
        }
        Some(Action::RootBackups | Action::RootRestore { .. }) => unreachable!(),
        Some(Action::Scan) => json(&snapshot)?,
        Some(Action::Host {
            apply,
            maximum,
            no_defaults,
            skip_store,
            disable_discord,
            no_desktop_shortcuts,
            pause_helper,
            cloud,
            remove_x,
            remove_services,
            quiet,
            gpu,
            high_fps,
            hosts,
            patch,
            keep_features,
            hide_title_bar_offers,
            enable_adb,
            performance,
        }) => {
            let mut o = if maximum {
                HostOptions::maximum()
            } else if no_defaults {
                HostOptions::empty()
            } else {
                HostOptions::default()
            };
            o.skip_store |= skip_store;
            o.disable_discord |= disable_discord;
            o.no_desktop_shortcuts |= no_desktop_shortcuts;
            o.pause_helper |= pause_helper;
            o.cloud |= cloud;
            o.remove_x |= remove_x;
            o.remove_services |= remove_services;
            o.quiet |= quiet;
            o.gpu |= gpu;
            o.high_fps |= high_fps;
            o.hosts |= hosts;
            o.patch = patch;
            o.keep_features |= keep_features;
            o.hide_title_bar_offers |= hide_title_bar_offers;
            o.enable_adb |= enable_adb;
            o.performance = performance;
            let plan = engine::host_plan_many(&snapshot, &selected_many()?, &o)?;
            if apply {
                let result = transaction::apply(plan, &root, |s| eprintln!("{s}"))?;
                json(&result)?;
                anyhow::ensure!(!result.has_issues(), "{}", result.summary());
            } else {
                json(&plan.summary())?;
            }
        }
        Some(Action::Packages) => {
            let names = selected_many()?;
            if names.len() == 1 {
                json(&engine::guest_scan(&install, &names[0])?.1)?;
            } else {
                let scans = batch::packages(&install, &names, |s| eprintln!("{s}"))?;
                json(&scans)?;
                anyhow::ensure!(
                    scans.iter().all(|s| s.error.is_none()),
                    "Some Android instances could not be scanned; see per-instance errors"
                );
            }
        }
        Some(Action::Guest {
            apply,
            recommended,
            animations,
            mut package,
            start_offline,
        }) => {
            let names = selected_many()?;
            if names.len() > 1 || start_offline {
                let control = batch::Control::default();
                let scans = batch::scan(&install, &names, start_offline, &control, |s| {
                    eprintln!("{s}")
                })?;
                if recommended {
                    package.extend(
                        scans
                            .iter()
                            .flat_map(|s| &s.packages)
                            .filter(|p| p.recommended)
                            .map(|p| p.name.clone()),
                    );
                }
                package.sort();
                package.dedup();
                let plan =
                    batch::review(&scans, &package, animations, start_offline, &control, |s| {
                        eprintln!("{s}")
                    })?;
                if apply {
                    let result = batch::apply(plan, &root, &control, |s| eprintln!("{s}"))?;
                    json(&result)?;
                    anyhow::ensure!(!result.has_issues(), "{}", result.summary());
                } else {
                    json(&plan.summary())?;
                }
                return Ok(());
            }
            let name = &names[0];
            let client = adb::Client::connect(&install, name)?;
            let plan = engine::guest_plan_with_recommendations(
                &client,
                &package,
                animations,
                recommended,
            )?;
            if apply {
                let result = transaction::apply_guest(plan, &root, client, |s| eprintln!("{s}"))?;
                json(&result)?;
                anyhow::ensure!(!result.has_issues(), "{}", result.summary());
            } else {
                json(&plan.summary())?;
            }
        }
        Some(Action::RootNetwork {
            apply,
            hosts,
            isolate_launcher,
        }) => {
            let plan = engine::root_plan(&install, selected()?, hosts, isolate_launcher)?;
            if apply {
                let result = transaction::apply(plan, &root, |s| eprintln!("{s}"))?;
                json(&result)?;
                anyhow::ensure!(!result.has_issues(), "{}", result.summary());
            } else {
                json(&plan.summary())?;
            }
        }
        Some(Action::Screenshot { output }) => {
            adb::Client::connect(&install, selected()?)?.screenshot(&output)?;
            println!("{}", output.display());
        }
        Some(Action::Launch) => discovery::launch(&install, selected()?)?,
        Some(
            Action::Network
            | Action::PatchInfo
            | Action::Close
            | Action::Backups
            | Action::Restore { .. }
            | Action::VerifyBackups
            | Action::CleanupBackups
            | Action::DeleteBackup { .. },
        ) => unreachable!(),
        None => ui::run()?,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_player_option_and_default_cleanup_are_explicit() {
        let args =
            Args::try_parse_from(["app", "host", "--no-defaults", "--hide-title-bar-offers"])
                .unwrap();
        assert!(matches!(
            args.command,
            Some(Action::Host {
                no_defaults: true,
                hide_title_bar_offers: true,
                maximum: false,
                apply: false,
                ..
            })
        ));
        assert!(Args::try_parse_from(["app", "host", "--no-defaults", "--maximum"]).is_err());
    }
}
