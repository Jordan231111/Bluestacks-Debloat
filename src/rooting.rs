//! Native port of the companion Magisk Prep → Data → Clean → Finalize → Verify
//! workflow. Guest templates and checked tools are embedded; no .cmd/PS engine runs.
use crate::{
    adb::{Client, quote},
    config::{Config, Edit},
    discovery::{self, Installation},
    patch, platform,
    root_assets::{self, Assets},
    root_files::{self, Backup},
    virtual_disk::Disk,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use windows_sys::Win32::{Foundation::*, System::Threading::*};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RootInfo {
    pub installation: Installation,
    pub instance: String,
    pub system_disk: PathBuf,
    pub data_disk: PathBuf,
    pub machine_file: PathBuf,
    pub master_file: Option<PathBuf>,
    pub shared_instances: Vec<String>,
    pub backup_bytes: u64,
    pub supported: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Verification {
    pub instance: String,
    pub root: bool,
    pub magisk_version: String,
    pub selinux: String,
    pub su_target: String,
    pub competing_su: Vec<String>,
    pub bootstrap_traces: Vec<String>,
    pub complete: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RootBackupInfo {
    pub path: PathBuf,
    pub instance: String,
    pub created: String,
    pub action: String,
    pub stage: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Journal {
    schema: u32,
    id: String,
    created: String,
    action: String,
    stage: String,
    info: RootInfo,
    backups: Vec<Backup>,
    identity: Option<String>,
    error: Option<String>,
}
struct CompanionLock(HANDLE);
impl CompanionLock {
    fn take() -> Result<Self> {
        let h = unsafe {
            CreateMutexW(
                std::ptr::null(),
                0,
                platform::wide(r"Local\BlueStackRoot.Magisk").as_ptr(),
            )
        };
        ensure!(
            !h.is_null(),
            "Could not open the companion root-operation lock"
        );
        let result = unsafe { WaitForSingleObject(h, 0) };
        if result != WAIT_OBJECT_0 && result != WAIT_ABANDONED {
            unsafe {
                CloseHandle(h);
            }
            bail!("Another root operation or the companion tool is running");
        }
        Ok(Self(h))
    }
}
impl Drop for CompanionLock {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.0);
            CloseHandle(self.0);
        }
    }
}

// Get-BsrRootImage strips only a numeric clone suffix.
fn master_name(instance: &str) -> &str {
    match instance.rsplit_once('_') {
        Some((base, suffix))
            if !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()) =>
        {
            base
        }
        _ => instance,
    }
}

pub fn supports_instance(instance: &str) -> bool {
    matches!(master_name(instance), "Pie64" | "Rvc64" | "Tiramisu64")
}

fn disk_from_xml(bstk: &Path, filename: &str) -> Result<PathBuf> {
    let text = fs::read_to_string(bstk)?;
    let machine = roxmltree::Document::parse(&text).context("Parse BlueStacks machine XML")?;
    let current = machine
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == "Machine")
        .context("Machine XML has no Machine element")?;
    let hardware = current
        .children()
        .find(|node| node.is_element() && node.tag_name().name() == "Hardware")
        .context("Machine XML has no current Hardware section")?;
    // An upgrade can leave a 1.14 master alongside 1.19 clones. The older
    // format places StorageControllers next to Hardware, the newer inside it.
    // Only current direct children count. Snapshots have their own hardware.
    let mut controllers = hardware
        .children()
        .chain(current.children())
        .filter(|node| node.is_element() && node.tag_name().name() == "StorageControllers");
    let storage = controllers
        .next()
        .context("Machine XML has no current storage controllers")?;
    ensure!(
        controllers.next().is_none(),
        "Ambiguous current storage controllers in {}",
        bstk.display()
    );
    let attached = storage
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "Image")
        .filter(|node| {
            node.parent_element().is_some_and(|parent| {
                parent == storage
                    || parent.tag_name().name() == "AttachedDevice"
                        && parent
                            .attribute("type")
                            .is_none_or(|kind| kind.eq_ignore_ascii_case("HardDisk"))
            })
        })
        .filter_map(|node| node.attribute("uuid"))
        .map(uuid::Uuid::parse_str)
        .collect::<std::result::Result<BTreeSet<_>, _>>()?;
    ensure!(
        !attached.is_empty(),
        "Machine has no attached disk UUIDs: {}",
        bstk.display()
    );
    let mut sources = vec![bstk.to_owned()];
    // Clones may declare only their private Data.vhdx locally. Their attached
    // system UUID is registered in a master machine named by BstkGlobal.xml.
    let folder = bstk.parent().context("Machine has no instance folder")?;
    let instance = folder
        .file_name()
        .and_then(|n| n.to_str())
        .context("Invalid instance folder")?;
    let engine = platform::absolute(folder.parent().context("Machine has no Engine folder")?)?;
    let global = engine.join("Manager/BstkGlobal.xml");
    if global.is_file() {
        let registry_text = fs::read_to_string(&global)?;
        let registry = roxmltree::Document::parse(&registry_text)
            .context("Parse BlueStacks shared disk registry")?;
        sources.push(global.clone());
        for node in registry
            .descendants()
            .filter(|node| node.is_element() && node.tag_name().name() == "MachineEntry")
        {
            if let Some(source) = node.attribute("src") {
                let source = PathBuf::from(source.replace('/', "\\"));
                let source = if source.is_absolute() {
                    source
                } else {
                    global.parent().unwrap().join(source)
                };
                if source.is_file() && !sources.iter().any(|p| platform::same_path(p, &source)) {
                    sources.push(source);
                }
            }
        }
    }
    let mut found: Vec<PathBuf> = Vec::new();
    for source in sources {
        let text = fs::read_to_string(&source)?;
        let document = roxmltree::Document::parse(&text)
            .with_context(|| format!("Parse disk registration in {}", source.display()))?;
        for node in document
            .descendants()
            .filter(|node| node.is_element() && node.tag_name().name() == "HardDisk")
            .filter(|node| {
                !node
                    .ancestors()
                    .any(|p| p.is_element() && p.tag_name().name() == "Snapshot")
            })
        {
            let (Some(id), Some(location)) = (node.attribute("uuid"), node.attribute("location"))
            else {
                continue;
            };
            if !attached.contains(&uuid::Uuid::parse_str(id)?) {
                continue;
            }
            let p = PathBuf::from(location.replace('/', "\\"));
            if !p
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case(filename))
            {
                continue;
            }
            let path = if p.is_absolute() {
                p
            } else {
                source.parent().context("Machine registry parent")?.join(p)
            };
            // A declaration for an attached disk is binding. A missing image
            // must never silently select another registration of its UUID.
            ensure!(
                path.is_file(),
                "Registered disk is missing: {}",
                path.display()
            );
            let path = platform::absolute(&path)?;
            if platform::within_directory(&path, &engine) {
                let owner = path.parent().context("Disk has no parent folder")?;
                ensure!(
                    platform::same_path(owner, &engine.join(instance))
                        || filename == "Root.vhd"
                            && platform::same_path(owner, &engine.join(master_name(instance))),
                    "{filename} belongs to another instance: {}",
                    path.display()
                );
            }
            if !found.iter().any(|p| platform::same_path(p, &path)) {
                found.push(path);
            }
        }
    }
    ensure!(
        found.len() == 1,
        "Expected one attached, registered and existing {filename} for {}",
        bstk.display()
    );
    Ok(found.remove(0))
}
pub fn info(install: &Installation, instance: &str) -> Result<RootInfo> {
    install.validate()?;
    ensure!(discovery::valid_instance(instance), "Invalid instance name");
    let config = Config::read(&install.conf())?;
    let instances = discovery::instances(install, &config);
    ensure!(
        instances.iter().any(|i| i.name == instance),
        "Instance is missing or has not been initialized"
    );
    let supported = supports_instance(instance);
    let machine_file = install
        .data_dir
        .join("Engine")
        .join(instance)
        .join(format!("{instance}.bstk"));
    let system_disk = disk_from_xml(&machine_file, "Root.vhd")?;
    let data_disk = disk_from_xml(&machine_file, "Data.vhdx")?;
    let parent = system_disk.parent().context("System disk has no parent")?;
    let master_file = parent.join(format!(
        "{}.bstk",
        parent.file_name().unwrap_or_default().to_string_lossy()
    ));
    let master_file = master_file.is_file().then_some(master_file);
    let mut shared_instances = Vec::new();
    for i in instances {
        if i.name == instance {
            shared_instances.push(i.name);
            continue;
        }
        let b = install
            .data_dir
            .join("Engine")
            .join(&i.name)
            .join(format!("{}.bstk", i.name));
        if disk_from_xml(&b, "Root.vhd").is_ok_and(|p| platform::same_path(&p, &system_disk)) {
            shared_instances.push(i.name);
        }
    }
    let backup_bytes = system_disk.metadata()?.len()
        + data_disk.metadata()?.len()
        + install.player().metadata()?.len();
    Ok(RootInfo {
        installation: install.clone(),
        instance: instance.into(),
        system_disk,
        data_disk,
        machine_file,
        master_file,
        shared_instances,
        backup_bytes,
        supported,
    })
}
fn save(dir: &Path, j: &Journal) -> Result<()> {
    platform::write_journal(&dir.join("root-journal.json"), j)
}
fn stage(dir: &Path, j: &mut Journal, name: &str, log: &mut impl FnMut(String)) -> Result<()> {
    j.stage = name.into();
    save(dir, j)?;
    log(name.into());
    Ok(())
}
fn set_conf(info: &RootInfo, root: bool) -> Result<()> {
    let path = info.installation.conf();
    let c = Config::read(&path)?;
    let flag = if root { "1" } else { "0" };
    let mut values = vec![
        (
            format!("bst.instance.{}.enable_root_access", info.instance),
            flag,
        ),
        ("bst.feature.rooting".into(), flag),
    ];
    if root {
        values.extend([
            ("bst.enable_adb_access".into(), "1"),
            ("bst.enable_adb_remote_access".into(), "0"),
        ]);
    }
    let mut edits = Vec::new();
    for (key, after) in values {
        if let Some(before) = c.get(&key)
            && before != after
        {
            edits.push(Edit {
                key,
                before: before.into(),
                after: after.into(),
            });
        }
    }
    if !edits.is_empty() {
        platform::atomic_write(&path, &c.edit(&edits, false)?)?;
    }
    Ok(())
}

pub fn stop_players(install: &Installation, log: &mut impl FnMut(String)) -> Result<()> {
    crate::shutdown::stop(install, log)
}
fn stop_root(info: &RootInfo, log: &mut impl FnMut(String)) -> Result<()> {
    crate::shutdown::stop_for_root(&info.installation, &info.instance, log)
}

fn boot_phase(instance: &str) -> Result<regex::Regex> {
    Ok(regex::Regex::new(&format!(
        r"(?i)(?:^|\s){}\s+\[(StartingKernel|StartingAndroid|Ready|Stopping)\]",
        regex::escape(instance)
    ))?)
}

// Like Get-PlayerLogNew, ignore earlier boots and bound a noisy shared log.
// A phase affects only the wait budget. Never use it to authorize ADB access.
fn boot_signals(path: &Path, mark: u64, phase: &regex::Regex) -> std::io::Result<(bool, bool)> {
    let mut file = fs::File::open(path)?;
    let len = file.metadata()?.len();
    let start = if len < mark { 0 } else { mark }.max(len.saturating_sub(1024 * 1024));
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(len - start).read_to_end(&mut bytes)?;
    let mut alive = false;
    for hit in phase.captures_iter(&String::from_utf8_lossy(&bytes)) {
        alive = true;
        if hit[1].eq_ignore_ascii_case("Ready") {
            return Ok((true, true));
        }
    }
    Ok((alive, false))
}

fn boot_limit(timeout: u64, alive: bool, ready_at: Option<u64>) -> u64 {
    let limit = if alive {
        timeout + 300
    } else {
        timeout.min(90)
    };
    ready_at.map_or(limit, |ready| limit.min(ready + 120))
}

pub fn boot(info: &RootInfo, log: &mut impl FnMut(String)) -> Result<Client> {
    boot_and_wait(info, 300, log)
}

fn boot_and_wait(info: &RootInfo, timeout: u64, log: &mut impl FnMut(String)) -> Result<Client> {
    ensure!(
        Config::read(&info.installation.conf())?.get("bst.enable_adb_access") == Some("1"),
        "Local Android tools (ADB) are off. Enable them in Android apps before checking or removing root. Root this instance enables them during installation."
    );
    let player_log = info.installation.data_dir.join("Logs/Player.log");
    let mark = player_log.metadata().map_or(0, |m| m.len());
    let phase = boot_phase(&info.instance)?;
    let mut saw_player = discovery::processes(&info.installation)?
        .iter()
        .any(|p| p.instance.as_deref() == Some(&info.instance));
    if !saw_player {
        log(format!(
            "Starting {} and waiting for Android",
            info.instance
        ));
        discovery::launch(&info.installation, &info.instance)?;
    }
    let start = Instant::now();
    let mut last = String::new();
    let mut reported = 0;
    let mut ready_at = None;
    let mut last_launch = 0;
    while start.elapsed().as_secs() < boot_limit(timeout, saw_player, ready_at) {
        match Client::connect(&info.installation, &info.instance) {
            Ok(adb) => {
                let mut stable = true;
                for _ in 0..3 {
                    if !adb
                        .idempotent_shell("printf BSD_READY")
                        .is_ok_and(|s| s == "BSD_READY")
                    {
                        stable = false;
                        break;
                    }
                }
                if stable {
                    std::thread::sleep(Duration::from_secs(4));
                    adb.verify_endpoint_owner()?;
                    adb.verify_identity()?;
                    return Ok(adb);
                }
                last = "The Android connection did not stabilize".into();
            }
            Err(e) => last = format!("{e:#}"),
        }
        let elapsed = start.elapsed().as_secs();
        let processes = discovery::processes(&info.installation)?;
        let (active, ready) = boot_signals(&player_log, mark, &phase).unwrap_or_default();
        if ready {
            ready_at.get_or_insert(elapsed);
        }
        saw_player |= active
            || processes
                .iter()
                .any(|p| p.instance.as_deref() == Some(&info.instance));
        if elapsed >= boot_limit(timeout, saw_player, ready_at) {
            break;
        }
        if !active
            && elapsed >= last_launch + 45
            && !processes
                .iter()
                .any(|p| p.name.eq_ignore_ascii_case("HD-Player.exe"))
        {
            log(format!("Retrying launch of {}", info.instance));
            discovery::launch(&info.installation, &info.instance)?;
            last_launch = elapsed;
        }
        if elapsed >= reported + 15 {
            reported = elapsed;
            log(format!(
                "Waiting for {} to finish booting ({elapsed}s): {last}",
                info.instance
            ));
        }
        std::thread::sleep(Duration::from_secs(3));
    }
    bail!("{} did not become ready: {last}", info.instance)
}
fn bootstrap(adb: &Client) -> Result<String> {
    let mut results = Vec::new();
    for path in [
        "/system/etc/bsr_su",
        "/system/xbin/su",
        "/system/xbin/bstk/su",
    ] {
        let output = adb.idempotent_shell(&format!("{} -c id 2>&1 || true", quote(path)))?;
        if output.contains("uid=0") {
            return Ok(path.into());
        }
        results.push(format!("{path}: {output}"));
    }
    bail!("Bootstrap root was not available. {}", results.join("; "))
}
fn su(adb: &Client, path: &str, script: &str) -> Result<String> {
    adb.idempotent_shell(&format!("{} -c {}", quote(path), quote(script)))
}
fn script(
    adb: &Client,
    assets: &Assets,
    name: &str,
    text: &str,
    root_path: &str,
) -> Result<String> {
    let local = assets.directory.join(name);
    platform::atomic_write(&local, text.as_bytes())?;
    let target = format!("/data/local/tmp/{name}");
    adb.push_file(&local, &target)?;
    let result = su(adb, root_path, &format!("sh {}", quote(&target)));
    if result.is_ok() {
        let _ = adb.idempotent_shell(&format!("rm -f {}", quote(&target)));
    }
    result
}

pub fn verify(info: &RootInfo, log: &mut impl FnMut(String)) -> Result<Verification> {
    let _companion = CompanionLock::take()?;
    verify_locked(info, None, log)
}

fn verify_locked(
    info: &RootInfo,
    expected_identity: Option<&str>,
    log: &mut impl FnMut(String),
) -> Result<Verification> {
    let adb = boot(info, log)?;
    ensure!(
        expected_identity.is_none_or(|id| id == adb.guest.identity),
        "Instance identity changed before root verification"
    );
    let su_target = adb.idempotent_shell("readlink /system/bin/su 2>/dev/null || true")?;
    let daemon = adb.idempotent_shell("pidof magiskd 2>/dev/null || true")?;
    // Factory BlueStacks su can wait indefinitely for a host daemon. Query
    // Magisk's own indicators before asking for root, so stock checks stay fast.
    let present = !daemon.trim().is_empty() || magisk_target(&su_target);
    let root = present && adb.idempotent_shell("su -c 'id -u' 2>&1 || true")?.trim() == "0";
    let selinux = adb.idempotent_shell("getenforce")?;
    if !root {
        if expected_identity.is_some() {
            ensure!(
                !present && !adb.magisk_manager_installed()?,
                "Magisk components are still present but root is unavailable"
            );
        }
        return Ok(Verification {
            instance: info.instance.clone(),
            root: false,
            magisk_version: String::new(),
            selinux,
            su_target,
            competing_su: Vec::new(),
            bootstrap_traces: Vec::new(),
            complete: false,
        });
    }
    let magisk_version = adb.idempotent_shell("su -c 'magisk -c'")?;
    let inventory=adb.idempotent_shell("su -c 'for f in /system/bin/su /system/xbin/su /sbin/su /vendor/bin/su /odm/bin/su /system_ext/bin/su /product/bin/su /debug_ramdisk/su; do if [ -L \"$f\" ]; then echo \"$f|link|$(readlink \"$f\")\"; elif [ -e \"$f\" ]; then echo \"$f|file|\"; fi; done; echo BSR_SCAN_DONE'")?;
    let competing_su = competing_su(&inventory)?;
    let sweep = format!(
        "BB=/data/adb/magisk/busybox; test -x \"$BB\" || exit 1; set -- /system /data/adb; [ ! -d /data/downloads ] || set -- \"$@\" /data/downloads; files=$(\"$BB\" find \"$@\" -type f -size 4968c) || exit 1; printf '%s\\n' \"$files\" | while IFS= read -r f; do [ -n \"$f\" ] || continue; h=$(\"$BB\" sha256sum \"$f\") || exit 1; case \"$h\" in {}*) echo \"TRACE:$f\";; esac; done || exit 1; echo SWEEPDONE",
        root_assets::BOOTSTRAP_HASH
    );
    let sweep = su(&adb, "su", &sweep)?;
    let bootstrap_traces = bootstrap_traces(&sweep)?;
    let complete =
        competing_su.is_empty() && bootstrap_traces.is_empty() && magisk_target(&su_target);
    Ok(Verification {
        instance: info.instance.clone(),
        root,
        magisk_version,
        selinux,
        su_target,
        competing_su,
        bootstrap_traces,
        complete,
    })
}
fn has_marker(output: &str, marker: &str) -> bool {
    output.lines().any(|line| line.trim() == marker)
}
fn magisk_target(target: &str) -> bool {
    matches!(
        target.trim().rsplit('/').next(),
        Some("magisk" | "magisk32" | "magisk64")
    )
}
fn competing_su(inventory: &str) -> Result<Vec<String>> {
    ensure!(
        has_marker(inventory, "BSR_SCAN_DONE"),
        "Root verification inventory did not finish"
    );
    Ok(inventory
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('|').map(str::trim);
            let path = fields.next()?;
            let kind = fields.next()?;
            if path.is_empty() {
                return None;
            }
            (kind.eq_ignore_ascii_case("file")
                || kind.eq_ignore_ascii_case("link") && !fields.next().is_some_and(magisk_target))
            .then(|| path.into())
        })
        .collect())
}
fn bootstrap_traces(sweep: &str) -> Result<Vec<String>> {
    ensure!(
        has_marker(sweep, "SWEEPDONE"),
        "Bootstrap verification sweep did not finish"
    );
    Ok(sweep
        .lines()
        .filter_map(|s| {
            s.split_once("TRACE:")
                .map(|(_, path)| path.trim().to_owned())
        })
        .collect())
}
fn readonly_machine(path: &Path) -> Result<()> {
    let raw = fs::read_to_string(path)?;
    let tag = regex::Regex::new(r"(?s)<HardDisk\b[^>]*>")?;
    let loc = regex::Regex::new(r#"\blocation="([^"]+)""#)?;
    let mode = regex::Regex::new(r#"(?i)\btype="Normal""#)?;
    let updated = tag.replace_all(&raw, |c: &regex::Captures| {
        let text = &c[0];
        if loc.captures(text).is_some_and(|v| {
            ["root.vhd", "fastboot.vdi"].contains(
                &v[1]
                    .replace('\\', "/")
                    .rsplit('/')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .as_str(),
            )
        }) {
            mode.replace_all(text, "type=\"Readonly\"").into_owned()
        } else {
            text.into()
        }
    });
    if updated != raw {
        let backup = PathBuf::from(format!("{}.bak", path.display()));
        if backup.try_exists()? {
            let saved = backup.metadata()?;
            ensure!(
                saved.is_file() && saved.len() > 0,
                "Invalid existing machine backup: {}",
                backup.display()
            );
        } else {
            root_files::copy_file(path, &backup, &mut |_| {})?;
        }
        platform::atomic_write(path, updated.as_bytes())?;
    }
    Ok(())
}

fn prepare_journal(
    info: &RootInfo,
    action: &str,
    state: &Path,
    log: &mut impl FnMut(String),
) -> Result<(PathBuf, Journal)> {
    // The desktop can keep a preview open while the manager changes a clone.
    // Recheck both attachments after shutdown, before copying or writing disks.
    ensure!(
        platform::same_path(
            &disk_from_xml(&info.machine_file, "Root.vhd")?,
            &info.system_disk
        ) && platform::same_path(
            &disk_from_xml(&info.machine_file, "Data.vhdx")?,
            &info.data_disk
        ),
        "The selected instance's disks changed. Refresh the installation and review it again."
    );
    let id = format!(
        "{}-{}",
        chrono::Utc::now().format("%Y%m%d-%H%M%S"),
        uuid::Uuid::new_v4()
    );
    let dir = state.join("root-backups").join(&id);
    fs::create_dir_all(&dir)?;
    let mut j = Journal {
        schema: 1,
        id,
        created: chrono::Utc::now().to_rfc3339(),
        action: action.into(),
        stage: "Preparing recovery copies".into(),
        info: info.clone(),
        backups: Vec::new(),
        identity: None,
        error: None,
    };
    save(&dir, &j)?;
    let mut paths = vec![
        info.system_disk.clone(),
        info.data_disk.clone(),
        info.installation.player(),
        info.installation.conf(),
        info.machine_file.clone(),
    ];
    if let Some(p) = &info.master_file {
        paths.push(p.clone());
    }
    let mut seen = BTreeSet::new();
    paths.retain(|p| seen.insert(p.to_string_lossy().to_ascii_lowercase()));
    for (i, path) in paths.iter().enumerate() {
        log(format!(
            "Creating a recovery copy of {}",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
        j.backups.push(root_files::backup(
            path,
            &dir.join(format!("{i:02}.backup")),
            log,
        )?);
        save(&dir, &j)?;
    }
    j.stage = "Recovery copies verified".into();
    save(&dir, &j)?;
    Ok((dir, j))
}
fn restore_config(backup: &Backup, instance: &str, all_instances: bool) -> Result<()> {
    let bytes = fs::read(&backup.saved)?;
    ensure!(
        bytes.len() as u64 == backup.length && platform::hash(&bytes) == backup.sha256,
        "Configuration recovery copy is incomplete or changed: {}",
        backup.saved.display()
    );
    let original = Config::parse(String::from_utf8(bytes)?)?;
    let current = Config::read(&backup.source)?;
    let mut keys = vec![
        format!("bst.instance.{instance}.enable_root_access"),
        "bst.feature.rooting".into(),
        "bst.enable_adb_access".into(),
        "bst.enable_adb_remote_access".into(),
    ];
    if all_instances {
        keys.extend(
            original
                .keys()
                .filter(|k| k.starts_with("bst.instance.") && k.ends_with(".enable_root_access"))
                .cloned(),
        );
    }
    keys.sort();
    keys.dedup();
    let mut edits = Vec::new();
    for key in keys {
        if let Some(after) = original.get(&key) {
            let before = current
                .get(&key)
                .with_context(|| format!("Configuration recovery target is missing: {key}"))?;
            edits.push(Edit {
                key,
                before: before.into(),
                after: after.into(),
            });
        }
    }
    platform::atomic_write(&backup.source, &current.edit(&edits, false)?)
}
fn rollback(dir: &Path, j: &mut Journal, log: &mut impl FnMut(String)) -> Result<()> {
    stop_root(&j.info, log)?;
    let mut failures = Vec::new();
    for b in j.backups.iter().rev() {
        let result = (|| {
            if b.source.is_file()
                && b.source.metadata()?.len() == b.length
                && root_files::hash_file(&b.source)? == b.sha256
            {
                return Ok(());
            }
            if platform::same_path(&b.source, &j.info.installation.conf()) {
                restore_config(
                    b,
                    &j.info.instance,
                    j.action == "Restore all shared root files",
                )
            } else {
                root_files::restore(b, log)
            }
        })();
        if let Err(e) = result {
            failures.push(format!("{}: {e:#}", b.source.display()));
        }
    }
    j.stage = if failures.is_empty() {
        "Restored"
    } else {
        "Recovery needs attention"
    }
    .into();
    j.error = (!failures.is_empty()).then(|| failures.join("\n"));
    save(dir, j)?;
    ensure!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}

// Reserve a new directory exclusively before taking ownership. Every exit,
// including a failed extraction or backup, releases this run's staging files.
struct RootWorkspace(PathBuf);
impl RootWorkspace {
    fn new(state: &Path) -> Result<Self> {
        let parent = state.join("root-work");
        fs::create_dir_all(&parent)?;
        let path = parent.join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}
impl Drop for RootWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn install(
    info: RootInfo,
    repair: bool,
    state: &Path,
    mut log: impl FnMut(String),
) -> Result<Verification> {
    platform::require_admin()?;
    ensure!(
        info.supported,
        "Rooting supports Android 9, 11 and 13 64-bit instances"
    );
    let _lock = platform::lock(state)?;
    let _companion = CompanionLock::take()?;
    // Refuse running peers before either booting or editing shared files.
    stop_root(&info, &mut log)?;
    if !repair && Config::read(&info.installation.conf())?.get("bst.enable_adb_access") == Some("1")
    {
        log("Checking whether this instance already has working Magisk root".into());
        if let Ok(report) = verify_locked(&info, None, &mut log)
            && report.root
            && report.complete
        {
            log("Magisk is already installed and verified".into());
            return Ok(report);
        }
    }
    let work = RootWorkspace::new(state)?;
    let assets = root_assets::extract(&work.0.join("payload"))?;
    stop_root(&info, &mut log)?;
    let mut disk = Disk::attach(&info.system_disk, true)?;
    let region = disk.ext4()?;
    disk.detach()?;
    let required = info.backup_bytes + region.length + 512 * 1024 * 1024;
    let mut free = 0u64;
    ensure!(
        unsafe {
            windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
                platform::wide(state).as_ptr(),
                &mut free,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        } != 0,
        "Cannot check available backup space"
    );
    ensure!(
        free >= required,
        "Rooting needs about {:.1} GiB free for backups and staging; {:.1} GiB is available",
        required as f64 / 1073741824.0,
        free as f64 / 1073741824.0
    );
    let (dir, mut journal) = prepare_journal(&info, "Root / repair", state, &mut log)?;
    let result = (|| {
        stage(
            &dir,
            &mut journal,
            "1 / 6 — Prepare the player and system disk",
            &mut log,
        )?;
        let factory = PathBuf::from(format!("{}.bsrbak", info.system_disk.display()));
        if !factory.exists() {
            root_files::copy_file(&info.system_disk, &factory, &mut log)?;
        }
        crate::virtual_disk::format(&factory).context("Invalid original system backup")?;
        let player = fs::read(info.installation.player())?;
        let (patched, _) = patch::companion_patched(&player)?;
        if patched != player {
            let player_backup =
                PathBuf::from(format!("{}.bak", info.installation.player().display()));
            if player_backup.exists() {
                root_files::validate_player_backup(&info.installation.player(), &player_backup)?;
            } else {
                platform::atomic_write(&player_backup, &player)?;
            }
            platform::atomic_write(&info.installation.player(), &patched)?;
        }
        set_conf(&info, true)?;
        root_files::edit_system(
            &info.system_disk,
            &assets,
            &root_files::prep_files(&assets),
            &["/android/system/xbin/daemonsu"],
            &mut log,
        )?;
        stage(
            &dir,
            &mut journal,
            "2 / 6 — Install Magisk in this Android instance",
            &mut log,
        )?;
        {
            let adb = boot(&info, &mut log)?;
            journal.identity = Some(adb.guest.identity.clone());
            save(&dir, &journal)?;
            let root = bootstrap(&adb)?;
            log("Installing the Kitsune Mask manager (allow up to three minutes)".into());
            adb.install_apk(&assets.apk)?;
            log("Populating this instance's Magisk files".into());
            adb.idempotent_shell(
                "rm -rf /data/local/tmp/bsrmbin; mkdir -p /data/local/tmp/bsrmbin",
            )?;
            for (_, name) in root_assets::MAGISK_FILES {
                adb.push_file(
                    &assets.databin.join(name),
                    &format!("/data/local/tmp/bsrmbin/{name}"),
                )?;
            }
            let output = script(&adb, &assets, "bsr_pop.sh", POPULATE, &root)?;
            ensure!(
                has_marker(&output, "BSR_DATA_OK"),
                "Magisk data population did not complete"
            );
            adb.idempotent_shell("rm -rf /data/local/tmp/bsrmbin; sync")?;
            std::thread::sleep(Duration::from_secs(2));
        }
        stop_root(&info, &mut log)?;
        stage(
            &dir,
            &mut journal,
            "3 / 6 — Initialize Magisk and grant local shell access",
            &mut log,
        )?;
        {
            let adb = boot(&info, &mut log)?;
            ensure!(
                Some(&adb.guest.identity) == journal.identity.as_ref(),
                "Instance identity changed during rooting"
            );
            let root = bootstrap(&adb)?;
            let output = script(&adb, &assets, "bsr_policy.sh", POLICY, &root)?;
            ensure!(
                has_marker(&output, "BSR_POLICY_OK"),
                "Magisk root policy could not be verified"
            );
            su(&adb, &root, "sync")?;
            std::thread::sleep(Duration::from_secs(2));
        }
        stop_root(&info, &mut log)?;
        stage(
            &dir,
            &mut journal,
            "4 / 6 — Remove temporary root helpers",
            &mut log,
        )?;
        root_files::edit_system(
            &info.system_disk,
            &assets,
            &root_files::clean_files(&assets),
            &[
                "/android/system/etc/bsr_su",
                "/android/system/xbin/su",
                "/android/system/xbin/daemonsu",
            ],
            &mut log,
        )?;
        stage(
            &dir,
            &mut journal,
            "5 / 6 — Disable emulator root and restore shared-disk mode",
            &mut log,
        )?;
        set_conf(&info, false)?;
        readonly_machine(&info.machine_file)?;
        if let Some(p) = &info.master_file {
            readonly_machine(p)?;
        }
        stage(
            &dir,
            &mut journal,
            "6 / 6 — Cold-boot and verify Magisk-only root",
            &mut log,
        )?;
        let report = verify_locked(&info, journal.identity.as_deref(), &mut log)?;
        ensure!(
            report.root && report.complete,
            "Magisk verification failed: {}",
            serde_json::to_string(&report)?
        );
        journal.stage = "Complete".into();
        save(&dir, &journal)?;
        log(format!("Root verified. Recovery backup: {}", dir.display()));
        Ok(report)
    })();
    if let Err(ref e) = result {
        journal.error = Some(format!("{e:#}"));
        journal.stage = "Failed — restoring recovery copies".into();
        let _ = save(&dir, &journal);
        log(format!(
            "Rooting stopped: {e:#}. Restoring the original files."
        ));
        if let Err(recovery) = rollback(&dir, &mut journal, &mut log) {
            log(format!(
                "Recovery needs attention: {recovery:#}. Keep {}",
                dir.display()
            ));
        }
    }
    drop(work);
    crate::backup_cleanup::finish_operation(state, &_lock, &dir, &mut log);
    result
}
const POPULATE: &str = r#"set -e
mkdir -p /data/adb/magisk /data/adb/modules /data/adb/post-fs-data.d /data/adb/service.d
touch /data/adb/.bsr_root
chmod 0600 /data/adb/.bsr_root
cp -f /data/local/tmp/bsrmbin/* /data/adb/magisk/
chown -R 0:0 /data/adb/magisk
chmod 0755 /data/adb/magisk/busybox /data/adb/magisk/magisk32 /data/adb/magisk/magisk64 /data/adb/magisk/magiskboot /data/adb/magisk/magiskinit /data/adb/magisk/magiskpolicy /data/adb/magisk/*.sh
chmod 0644 /data/adb/magisk/stub.apk
restorecon -R /data/adb 2>/dev/null || true
sync
echo BSR_DATA_OK
"#;
const POLICY: &str = r#"set -e
n=0
until pidof magiskd >/dev/null; do n=$((n+1)); [ "$n" -lt 20 ] || exit 1; sleep 1; done
magisk --sqlite "REPLACE INTO policies (uid,policy,until,logging,notification) VALUES(2000,2,0,0,0)"
magisk -c
sync
echo BSR_POLICY_OK
"#;

pub fn unroot(info: RootInfo, state: &Path, mut log: impl FnMut(String)) -> Result<()> {
    platform::require_admin()?;
    ensure!(info.supported, "Unsupported Android version");
    let _lock = platform::lock(state)?;
    let _companion = CompanionLock::take()?;
    stop_root(&info, &mut log)?;
    let (dir, mut journal) = prepare_journal(&info, "Unroot this instance", state, &mut log)?;
    let result = (|| {
        stage(
            &dir,
            &mut journal,
            "Remove Magisk from the selected instance",
            &mut log,
        )?;
        {
            let adb = boot_and_wait(&info, 240, &mut log)?;
            journal.identity = Some(adb.guest.identity.clone());
            remove_guest_root(&adb)?;
        }
        stop_root(&info, &mut log)?;
        set_conf(&info, false)?;
        stage(
            &dir,
            &mut journal,
            "Cold-boot and confirm root is removed",
            &mut log,
        )?;
        let report = verify_locked(&info, journal.identity.as_deref(), &mut log)?;
        ensure!(!report.root, "Root is still active after unrooting");
        journal.stage = "Complete".into();
        save(&dir, &journal)?;
        log(format!(
            "{} is unrooted. Other instances keep their root. Recovery: {}",
            info.instance,
            dir.display()
        ));
        Ok(())
    })();
    if let Err(ref error) = result {
        journal.error = Some(format!("{error:#}"));
        let _ = save(&dir, &journal);
        if let Err(e) = rollback(&dir, &mut journal, &mut log) {
            log(format!("Recovery needs attention: {e:#}"));
        }
    }
    crate::backup_cleanup::finish_operation(state, &_lock, &dir, &mut log);
    result
}

/// Match BluestacksRoot Undo -Full: only this guest's data and shared master,
/// plus the installation-wide player. Other Android masters are not restored.
pub fn full_unroot(info: RootInfo, state: &Path, mut log: impl FnMut(String)) -> Result<()> {
    platform::require_admin()?;
    ensure!(info.supported, "Unsupported Android version");
    let _lock = platform::lock(state)?;
    let _companion = CompanionLock::take()?;
    let player_backup = PathBuf::from(format!("{}.bak", info.installation.player().display()));
    root_files::validate_player_backup(&info.installation.player(), &player_backup)?;
    let master_backup = PathBuf::from(format!("{}.bsrbak", info.system_disk.display()));
    crate::virtual_disk::format(&master_backup)
        .context("A complete original system backup is required")?;
    stop_root(&info, &mut log)?;
    let (dir, mut journal) =
        prepare_journal(&info, "Restore selected shared root files", state, &mut log)?;
    let mut host_restored = false;
    let result = (|| {
        stage(
            &dir,
            &mut journal,
            "Remove root from the selected Android instance",
            &mut log,
        )?;
        let cleanup = boot_and_wait(&info, 240, &mut log).and_then(|adb| remove_guest_root(&adb));
        if let Err(error) = &cleanup {
            log(format!("Guest cleanup needs attention: {error:#}"));
        }
        stop_root(&info, &mut log)?;
        set_conf(&info, false)?;
        stage(
            &dir,
            &mut journal,
            "Restore the selected master and shared player",
            &mut log,
        )?;
        root_files::copy_file(&master_backup, &info.system_disk, &mut log)?;
        root_files::copy_file(&player_backup, &info.installation.player(), &mut log)?;
        host_restored = true;
        cleanup.context("Host files were restored, but guest cleanup failed")?;
        journal.stage = "Complete".into();
        save(&dir, &journal)?;
        log(format!(
            "Selected master and shared player restored. Other Android versions were not restored or verified. Recovery: {}",
            dir.display()
        ));
        Ok(())
    })();
    if let Err(ref error) = result {
        journal.error = Some(format!("{error:#}"));
        if host_restored {
            // Undo -Full is also the companion's escape from a partial install.
            // Keep successfully restored host files if guest cleanup failed.
            journal.stage = "Host restored; guest cleanup needs attention".into();
        }
        let _ = save(&dir, &journal);
        if !host_restored && let Err(recovery) = rollback(&dir, &mut journal, &mut log) {
            log(format!("Recovery needs attention: {recovery:#}"));
        }
    }
    crate::backup_cleanup::finish_operation(state, &_lock, &dir, &mut log);
    result
}

fn remove_guest_root(adb: &Client) -> Result<()> {
    adb.verify_identity()?;
    const REMOVE: &str = "set -e; rm -f /data/adb/.bsr_root; rm -rf /data/adb/magisk /data/adb/magisk.db /data/adb/modules /data/adb/post-fs-data.d /data/adb/service.d; sync; echo BSR_RM_OK";
    let normal = su(adb, "su", REMOVE);
    if !normal.as_ref().is_ok_and(|s| has_marker(s, "BSR_RM_OK")) {
        let root = bootstrap(adb).context("Magisk and the preparation bootstrap could not remove the selected instance's root data")?;
        let output = su(adb, &root, REMOVE)?;
        ensure!(
            has_marker(&output, "BSR_RM_OK"),
            "Per-instance root cleanup did not confirm completion"
        );
    }
    adb.uninstall_magisk()?;
    adb.idempotent_shell("sync")?;
    std::thread::sleep(Duration::from_secs(2));
    Ok(())
}

pub fn backups(state: &Path) -> Result<Vec<RootBackupInfo>> {
    Ok(crate::backup_cleanup::list(state)?
        .into_iter()
        .filter(|record| record.kind == crate::backup_cleanup::Kind::Root)
        .map(|record| {
            let instance = platform::read_journal(&record.path.join("root-journal.json"))
                .ok()
                .and_then(|j| j.get("info")?.get("instance")?.as_str().map(str::to_owned))
                .unwrap_or_else(|| "Unknown instance".into());
            RootBackupInfo {
                path: record.path,
                instance,
                created: record.created,
                action: record.title,
                stage: if record.problem.is_some() {
                    format!("{} — needs inspection", record.status)
                } else {
                    record.status
                },
            }
        })
        .collect())
}
pub fn restore_backup(path: &Path, state: &Path, mut log: impl FnMut(String)) -> Result<()> {
    platform::require_admin()?;
    let _lock = platform::lock(state)?;
    let _companion = CompanionLock::take()?;
    let root = platform::absolute(&state.join("root-backups"))?;
    let path = platform::absolute(path)?;
    ensure!(
        path.parent().is_some_and(|p| platform::same_path(p, &root)),
        "Choose a root backup from this app"
    );
    let mut j: Journal =
        serde_json::from_value(platform::read_journal(&path.join("root-journal.json"))?)?;
    ensure!(j.schema == 1, "Unsupported root backup schema");
    ensure!(
        j.stage != "Deleting",
        "This recovery point is being deleted and cannot be restored"
    );
    crate::backup_cleanup::verify_locked(state, &path)?;
    let newer = backups(state)?
        .iter()
        .any(|b| b.created > j.created && b.stage != "Restored");
    ensure!(
        !newer,
        "Restore newer root operations first, because they may share system disks and the player"
    );
    rollback(&path, &mut j, &mut log)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_supported_masters_and_numbered_clones_can_install() {
        for name in ["Pie64", "Rvc64_1", "Tiramisu64_14"] {
            assert!(supports_instance(name));
        }
        for name in ["Nougat32", "Rvc64_", "Pie64_other", "Tiramisu64_5_6"] {
            assert!(!supports_instance(name));
        }
    }

    #[test]
    fn boot_wait_uses_only_new_signals_for_the_exact_guest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Player.log");
        let phase = boot_phase("Rvc64_1").unwrap();
        let old = "previous Rvc64_1 [Ready]\r\n";
        let mark = old.len() as u64;
        let read = || boot_signals(&path, mark, &phase).unwrap();
        fs::write(&path, format!("{old}peer Rvc64_10 [Ready]\n")).unwrap();
        assert_eq!(read(), (false, false));
        fs::write(&path, format!("{old}now Rvc64_1 [StartingAndroid]\n")).unwrap();
        assert_eq!(read(), (true, false));
        // A shorter rotated log is read from the beginning.
        fs::write(&path, "now Rvc64_1 [Ready]\n").unwrap();
        assert_eq!(read(), (true, true));
        assert_eq!(boot_limit(300, false, None), 90);
        assert_eq!(boot_limit(300, true, None), 600);
        assert_eq!(boot_limit(240, true, None), 540);
        assert_eq!(boot_limit(300, true, Some(45)), 165);
        assert_eq!(boot_limit(240, true, Some(520)), 540);
    }

    #[test]
    fn failed_staging_cleans_only_its_own_workspace() {
        let state = tempfile::tempdir().unwrap();
        let retained = RootWorkspace::new(state.path()).unwrap();
        let failing = || -> Result<()> {
            let other = RootWorkspace::new(state.path())?;
            fs::write(other.0.join("partial"), b"partial")?;
            bail!("simulated extraction failure")
        };
        assert!(failing().is_err());
        let root = state.path().join("root-work");
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        assert!(retained.0.is_dir());
        drop(retained);
        assert_eq!(fs::read_dir(root).unwrap().count(), 0);
    }

    #[test]
    fn incomplete_inventory_or_sweep_never_confirms_clean_root() {
        assert!(competing_su("/system/bin/su|link|./magisk").is_err());
        assert!(competing_su("error BSR_SCAN_DONE").is_err());
        assert!(bootstrap_traces("find failed").is_err());
        assert!(bootstrap_traces("error SWEEPDONE").is_err());
        assert!(
            competing_su("/system/bin/su|link|./magisk\n/sbin/su|link|magisk64\nBSR_SCAN_DONE\n")
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            competing_su("/system/xbin/su|file|\n/vendor/bin/su|link|other\nBSR_SCAN_DONE\n")
                .unwrap(),
            vec!["/system/xbin/su", "/vendor/bin/su"]
        );
        assert_eq!(
            bootstrap_traces("TRACE:/data/adb/leftover\nSWEEPDONE\n").unwrap(),
            vec!["/data/adb/leftover"]
        );
        assert_eq!(
            bootstrap_traces("  TRACE:/system/leftover\r\nSWEEPDONE\r\n").unwrap(),
            vec!["/system/leftover"]
        );
        assert_eq!(
            competing_su("/bin/su|LINK|Magisk\n/vendor/su|FILE|\n|file|\nBSR_SCAN_DONE").unwrap(),
            vec!["/bin/su", "/vendor/su"]
        );
    }

    #[test]
    fn finalization_changes_root_flags_without_rewriting_adb_or_peer_flags() {
        let (_temp, install, _) = registered_clone();
        let info = info(&install, "Tiramisu64_14").unwrap();
        let original = concat!(
            "bst.instance.Tiramisu64_14.enable_root_access=1\n",
            "bst.instance.Tiramisu64.enable_root_access=1\nbst.feature.rooting=1\n",
            "bst.enable_adb_access=0\nbst.enable_adb_remote_access=1\n"
        );
        fs::write(install.conf(), original).unwrap();
        set_conf(&info, false).unwrap();
        let actual = Config::read(&install.conf()).unwrap();
        assert_eq!(
            actual.get("bst.instance.Tiramisu64_14.enable_root_access"),
            Some("0")
        );
        assert_eq!(
            actual.get("bst.instance.Tiramisu64.enable_root_access"),
            Some("1")
        );
        assert_eq!(actual.get("bst.feature.rooting"), Some("0"));
        assert_eq!(actual.get("bst.enable_adb_access"), Some("0"));
        assert_eq!(actual.get("bst.enable_adb_remote_access"), Some("1"));
        assert!(
            boot(&info, &mut |_| {})
                .err()
                .unwrap()
                .to_string()
                .contains("ADB) are off")
        );
        set_conf(&info, true).unwrap();
        let actual = Config::read(&install.conf()).unwrap();
        assert_eq!(actual.get("bst.enable_adb_access"), Some("1"));
        assert_eq!(actual.get("bst.enable_adb_remote_access"), Some("0"));
        // Set-ConfKeys in the companion modifies existing keys only.
        fs::write(install.conf(), "unrelated=keep\n").unwrap();
        set_conf(&info, true).unwrap();
        assert_eq!(
            fs::read_to_string(install.conf()).unwrap(),
            "unrelated=keep\n"
        );
    }

    #[test]
    fn finalization_refuses_invalid_one_time_machine_backups() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clone.bstk");
        let backup = dir.path().join("clone.bstk.bak");
        let original = r#"<Machine><HardDisk location="Root.vhd" type="Normal"/></Machine>"#;
        fs::write(&path, original).unwrap();
        fs::write(&backup, []).unwrap();
        assert!(readonly_machine(&path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        fs::remove_file(&backup).unwrap();
        fs::create_dir(&backup).unwrap();
        assert!(readonly_machine(&path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
    }

    #[test]
    fn finalize_preserves_data_disk_modes_and_saves_original_machine() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clone.bstk");
        let original = r#"<Machine><HardDisk location="Root.vhd" type="normal"/><HardDisk location="fastboot.vdi" type="Normal"/><HardDisk location="Data.vhdx" type="Normal"/></Machine>"#;
        fs::write(&path, original).unwrap();
        readonly_machine(&path).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            original
                .replace(r#"type="normal""#, r#"type="Readonly""#)
                .replacen(r#"type="Normal""#, r#"type="Readonly""#, 1)
        );
        let backup = PathBuf::from(format!("{}.bak", path.display()));
        assert_eq!(fs::read_to_string(&backup).unwrap(), original);
        readonly_machine(&path).unwrap();
        assert_eq!(fs::read_to_string(backup).unwrap(), original);
    }
    fn registered_clone() -> (tempfile::TempDir, Installation, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let install = Installation {
            install_dir: temp.path().join("program"),
            data_dir: temp.path().join("data & shared"),
            version: "fixture".into(),
            source: "fixture".into(),
        };
        fs::create_dir_all(&install.install_dir).unwrap();
        for file in ["HD-Player.exe", "HD-Adb.exe"] {
            fs::write(install.install_dir.join(file), b"fixture").unwrap();
        }
        let master = install.data_dir.join("Engine/Tiramisu64");
        let clone = install.data_dir.join("Engine/Tiramisu64_14");
        let manager = install.data_dir.join("Engine/Manager");
        for dir in [&master, &clone, &manager] {
            fs::create_dir_all(dir).unwrap();
        }
        fs::write(master.join("Root.vhd"), b"system").unwrap();
        fs::write(master.join("Data.vhdx"), b"master data").unwrap();
        fs::write(clone.join("Data.vhdx"), b"private clone data").unwrap();
        let header = r#"<VirtualBox xmlns="http://www.virtualbox.org/"><Machine>"#;
        let footer = "</Machine></VirtualBox>";
        fs::write(master.join("Tiramisu64.bstk"), format!("{header}<MediaRegistry><HardDisks><HardDisk uuid=\"11111111-1111-4111-8111-111111111111\" location=\"Root.vhd\"/><HardDisk uuid=\"22222222-2222-4222-8222-222222222222\" location=\"Data.vhdx\"/></HardDisks></MediaRegistry><Hardware><StorageControllers><Image uuid=\"11111111-1111-4111-8111-111111111111\"/><Image uuid=\"22222222-2222-4222-8222-222222222222\"/></StorageControllers></Hardware>{footer}")).unwrap();
        fs::write(clone.join("Tiramisu64_14.bstk"), format!("{header}<MediaRegistry><HardDisks><HardDisk uuid=\"33333333-3333-4333-8333-333333333333\" location=\"Data.vhdx\"/></HardDisks></MediaRegistry><Hardware><StorageControllers><Image uuid=\"11111111-1111-4111-8111-111111111111\"/><Image uuid=\"33333333-3333-4333-8333-333333333333\"/></StorageControllers></Hardware>{footer}")).unwrap();
        let master_xml = master
            .join("Tiramisu64.bstk")
            .to_string_lossy()
            .replace('&', "&amp;");
        let registry = manager.join("BstkGlobal.xml");
        fs::write(&registry, format!("<VirtualBox><Global><MachineRegistry><MachineEntry src=\"{master_xml}\"/></MachineRegistry></Global></VirtualBox>")).unwrap();
        fs::write(install.conf(), "bst.instance.Tiramisu64.display_name=\"Master\"\nbst.instance.Tiramisu64_14.display_name=\"Clone\"\n").unwrap();
        (temp, install, registry)
    }
    #[test]
    fn changed_clone_attachment_stops_before_any_recovery_files_are_created() {
        let (temp, install, _) = registered_clone();
        let preview = info(&install, "Tiramisu64_14").unwrap();
        let machine = &preview.machine_file;
        let replacement = machine.parent().unwrap().join("Root.vhd");
        fs::write(&replacement, b"new system").unwrap();
        let xml = fs::read_to_string(machine).unwrap()
            .replace("11111111-1111-4111-8111-111111111111", "44444444-4444-4444-8444-444444444444")
            .replace("<HardDisks>", r#"<HardDisks><HardDisk uuid="44444444-4444-4444-8444-444444444444" location="Root.vhd"/>"#);
        fs::write(machine, xml).unwrap();
        assert_ne!(
            info(&install, "Tiramisu64_14").unwrap().system_disk,
            preview.system_disk
        );
        let state = temp.path().join("state");
        let error = prepare_journal(&preview, "Root / repair", &state, &mut |_| {}).unwrap_err();
        assert!(error.to_string().contains("disks changed"));
        assert!(!state.exists());
    }

    #[test]
    fn attached_uuid_cannot_redirect_a_clone_to_another_instances_disk() {
        let (_temp, install, _) = registered_clone();
        let master = install.data_dir.join("Engine/Tiramisu64/Tiramisu64.bstk");
        let clone = install
            .data_dir
            .join("Engine/Tiramisu64_14/Tiramisu64_14.bstk");
        let peer = install.data_dir.join("Engine/Tiramisu64_15");
        fs::create_dir(&peer).unwrap();
        fs::write(peer.join("Root.vhd"), b"peer system").unwrap();
        let xml = fs::read_to_string(&master).unwrap();
        fs::write(
            &master,
            xml.replace("Root.vhd", "../Tiramisu64_15/Root.vhd"),
        )
        .unwrap();
        assert!(info(&install, "Tiramisu64_14").is_err());
        fs::write(master, xml).unwrap();
        let xml = fs::read_to_string(&clone).unwrap();
        fs::write(clone, xml.replace("Data.vhdx", "../Tiramisu64/Data.vhdx")).unwrap();
        assert!(info(&install, "Tiramisu64_14").is_err());
    }

    #[test]
    fn a_missing_declared_image_cannot_fall_back_to_a_registered_master() {
        let (_temp, install, _) = registered_clone();
        let clone = install
            .data_dir
            .join("Engine/Tiramisu64_14/Tiramisu64_14.bstk");
        let xml = fs::read_to_string(&clone).unwrap().replace(
            "<HardDisks>",
            r#"<HardDisks><HardDisk uuid="11111111-1111-4111-8111-111111111111" location="Root.vhd"/>"#,
        );
        fs::write(&clone, &xml).unwrap();
        assert!(info(&install, "Tiramisu64_14").is_err());
        fs::write(clone, xml.replace("Root.vhd", "../Tiramisu64/Root.vhd")).unwrap();
        assert!(info(&install, "Tiramisu64_14").is_ok());
    }

    #[test]
    fn root_clone_resolves_the_attached_master_uuid_and_keeps_private_data() {
        let (_temp, install, _) = registered_clone();
        let info = info(&install, "Tiramisu64_14").unwrap();
        assert!(platform::same_path(
            &info.system_disk,
            &platform::absolute(&install.data_dir.join("Engine/Tiramisu64/Root.vhd")).unwrap()
        ));
        assert!(platform::same_path(
            &info.data_disk,
            &platform::absolute(&install.data_dir.join("Engine/Tiramisu64_14/Data.vhdx")).unwrap()
        ));
        assert_eq!(info.shared_instances, vec!["Tiramisu64", "Tiramisu64_14"]);
        assert!(info.master_file.is_some());
    }
    #[test]
    fn upgraded_master_with_sibling_storage_and_newer_clone_resolve_the_same_disk() {
        let (_temp, install, _) = registered_clone();
        let file = install.data_dir.join("Engine/Tiramisu64/Tiramisu64.bstk");
        let xml = fs::read_to_string(&file)
            .unwrap()
            .replace(
                "<Hardware><StorageControllers>",
                "<Hardware version=\"2\"/><StorageControllers><StorageController>",
            )
            .replace(
                "</StorageControllers></Hardware>",
                "</StorageController></StorageControllers>",
            )
            .replace(
                "<Image uuid=",
                "<AttachedDevice type=\"HardDisk\"><Image uuid=",
            )
            .replace("111111111111\"/>", "111111111111\"/></AttachedDevice>")
            .replace("222222222222\"/>", "222222222222\"/></AttachedDevice>");
        fs::write(&file, &xml).unwrap();
        let master = info(&install, "Tiramisu64").unwrap();
        let other = info(&install, "Tiramisu64_14").unwrap();
        assert_eq!(master.system_disk, other.system_disk);
        assert_ne!(master.data_disk, other.data_disk);
        assert_eq!(master.shared_instances, ["Tiramisu64", "Tiramisu64_14"]);
        fs::write(
            &file,
            xml.replace(
                "<Hardware version=\"2\"/>",
                "<Hardware><StorageControllers/></Hardware>",
            ),
        )
        .unwrap();
        assert!(info(&install, "Tiramisu64").is_err());
    }
    #[test]
    fn root_clone_does_not_guess_an_unattached_root_disk() {
        let (_temp, install, _) = registered_clone();
        let machine = install
            .data_dir
            .join("Engine/Tiramisu64_14/Tiramisu64_14.bstk");
        let text = fs::read_to_string(&machine).unwrap().replace(
            "11111111-1111-4111-8111-111111111111",
            "44444444-4444-4444-8444-444444444444",
        );
        fs::write(machine, text).unwrap();
        assert!(info(&install, "Tiramisu64_14").is_err());
    }
    #[test]
    fn snapshot_disk_references_do_not_override_current_hardware() {
        let (_temp, install, registry) = registered_clone();
        let other = install.data_dir.join("other");
        fs::create_dir(&other).unwrap();
        fs::write(other.join("Root.vhd"), b"snapshot system").unwrap();
        let machine = install
            .data_dir
            .join("Engine/Tiramisu64_14/Tiramisu64_14.bstk");
        let text = fs::read_to_string(&machine).unwrap().replace("</Machine>","<Snapshot><Hardware><StorageControllers><Image uuid=\"44444444-4444-4444-8444-444444444444\"/></StorageControllers></Hardware></Snapshot></Machine>");
        fs::write(machine, text).unwrap();
        let text = fs::read_to_string(&registry).unwrap().replace("</Global>","<HardDisk uuid=\"44444444-4444-4444-8444-444444444444\" location=\"../../other/Root.vhd\"/></Global>");
        fs::write(registry, text).unwrap();
        assert!(info(&install, "Tiramisu64_14").is_ok());
    }
    #[test]
    fn conflicting_registrations_for_an_attached_uuid_are_rejected() {
        let (_temp, install, registry) = registered_clone();
        let other = install.data_dir.join("other");
        fs::create_dir(&other).unwrap();
        fs::write(other.join("Root.vhd"), b"different system").unwrap();
        let text = fs::read_to_string(&registry).unwrap().replace("</Global>","<HardDisk uuid=\"11111111-1111-4111-8111-111111111111\" location=\"../../other/Root.vhd\"/></Global>");
        fs::write(registry, text).unwrap();
        assert!(info(&install, "Tiramisu64_14").is_err());
    }

    #[test]
    fn config_recovery_rejects_corruption_and_preserves_live_ports() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("bluestacks.conf");
        let saved = temp.path().join("conf.backup");
        let original = b"bst.instance.Rvc64.enable_root_access=\"0\"\nbst.instance.Pie64.enable_root_access=\"0\"\nbst.instance.Rvc64.adb_port=\"5555\"\n";
        let live = b"bst.instance.Rvc64.enable_root_access=\"1\"\nbst.instance.Pie64.enable_root_access=\"1\"\nbst.instance.Rvc64.adb_port=\"5565\"\n";
        fs::write(&source, live).unwrap();
        fs::write(&saved, live).unwrap(); // Same length; only the checksum detects it.
        let backup = Backup {
            source: source.clone(),
            saved: saved.clone(),
            sha256: platform::hash(original),
            length: original.len() as u64,
        };
        assert!(restore_config(&backup, "Rvc64", false).is_err());
        assert_eq!(fs::read(&source).unwrap(), live);
        fs::write(&saved, original).unwrap();
        restore_config(&backup, "Rvc64", false).unwrap();
        let current = Config::read(&source).unwrap();
        assert_eq!(
            current.get("bst.instance.Rvc64.enable_root_access"),
            Some("0")
        );
        assert_eq!(
            current.get("bst.instance.Pie64.enable_root_access"),
            Some("1")
        );
        assert_eq!(current.get("bst.instance.Rvc64.adb_port"), Some("5565"));
        restore_config(&backup, "Rvc64", true).unwrap();
        assert_eq!(
            Config::read(&source)
                .unwrap()
                .get("bst.instance.Pie64.enable_root_access"),
            Some("0")
        );
        fs::write(&source, b"bst.instance.Rvc64.adb_port=\"5565\"\n").unwrap();
        assert!(restore_config(&backup, "Rvc64", false).is_err());
        assert_eq!(
            fs::read(&source).unwrap(),
            b"bst.instance.Rvc64.adb_port=\"5565\"\n"
        );
    }
}
