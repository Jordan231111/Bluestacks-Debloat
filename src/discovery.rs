use crate::{config::Config, platform};
use anyhow::{Context, Result, ensure};
use chrono::TimeZone;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use winreg::{RegKey, enums::*};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Installation {
    pub install_dir: PathBuf,
    pub data_dir: PathBuf,
    pub version: String,
    pub source: String,
}
impl Installation {
    pub fn conf(&self) -> PathBuf {
        self.data_dir.join("bluestacks.conf")
    }
    pub fn player(&self) -> PathBuf {
        self.install_dir.join("HD-Player.exe")
    }
    pub fn adb(&self) -> PathBuf {
        self.install_dir.join("HD-Adb.exe")
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.player().is_file() && self.adb().is_file() && self.conf().is_file(),
            "Installation is incomplete; select the folder containing HD-Player.exe and the data folder containing bluestacks.conf"
        );
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Instance {
    pub name: String,
    pub display_name: String,
    pub adb_port: Option<u16>,
    pub cpus: u32,
    pub ram_mb: u32,
    pub fps: u32,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Process {
    pub pid: u32,
    pub name: String,
    pub path: Option<PathBuf>,
    pub instance: Option<String>,
    pub memory_mb: u64,
    pub start_time: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Snapshot {
    pub installation: Installation,
    pub instances: Vec<Instance>,
    pub processes: Vec<Process>,
    pub cpu_count: usize,
    pub ram_mb: u64,
    pub admin: bool,
    #[serde(default)]
    pub adb_enabled: bool,
    #[serde(default)]
    pub shared_settings: Vec<crate::rules::RuleStatus>,
}

pub fn valid_instance(name: &str) -> bool {
    !name.is_empty()
        && name.len() < 100
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
pub fn data_root(path: &Path) -> Option<PathBuf> {
    let mut p = if path.is_file() {
        path.parent()?.to_owned()
    } else {
        path.to_owned()
    };
    for _ in 0..5 {
        if p.join("bluestacks.conf").is_file() {
            return platform::absolute(&p).ok();
        }
        if !p.pop() {
            break;
        }
    }
    None
}
// BlueStacks Desktop registers the same executable and config filenames, but
// its polar engine is a different product. Never select it as App Player 5.
fn app_player_registration(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with("bluestacks") && name != "bluestacks_polar"
}

pub fn installations() -> Result<Vec<Installation>> {
    let mut result = Vec::new();
    let mut seen = BTreeSet::new();
    for (hive, prefix) in [(HKEY_LOCAL_MACHINE, "HKLM"), (HKEY_CURRENT_USER, "HKCU")] {
        for view in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
            let Ok(software) =
                RegKey::predef(hive).open_subkey_with_flags("SOFTWARE", KEY_READ | view)
            else {
                continue;
            };
            for name in software
                .enum_keys()
                .flatten()
                .filter(|n| app_player_registration(n))
            {
                let Ok(key) = software.open_subkey(&name) else {
                    continue;
                };
                let Ok(install) = key.get_value::<String, _>("InstallDir") else {
                    continue;
                };
                let root = ["UserDefinedDir", "DataDir"]
                    .iter()
                    .filter_map(|n| key.get_value::<String, _>(*n).ok())
                    .find_map(|p| data_root(Path::new(p.trim_matches('"'))));
                let Some(data_dir) = root else { continue };
                let Ok(install_dir) = platform::absolute(Path::new(install.trim_matches('"')))
                else {
                    continue;
                };
                let item = Installation {
                    install_dir,
                    data_dir,
                    version: key
                        .get_value("Version")
                        .unwrap_or_else(|_| "unknown".into()),
                    source: format!("{prefix}\\SOFTWARE\\{name} ({view})"),
                };
                if item.validate().is_ok()
                    && seen.insert(
                        format!("{}|{}", item.install_dir.display(), item.data_dir.display())
                            .to_lowercase(),
                    )
                {
                    result.push(item);
                }
            }
        }
    }
    Ok(result)
}
pub fn select(install: Option<&Path>, conf: Option<&Path>) -> Result<Installation> {
    let mut found = installations()?;
    if let (Some(install), Some(conf)) = (install, conf) {
        let item = Installation {
            install_dir: platform::absolute(install)?,
            data_dir: data_root(conf).context("No bluestacks.conf in the selected data path")?,
            version: "custom".into(),
            source: "explicit paths".into(),
        };
        item.validate()?;
        if let Some(registered) = found.into_iter().find(|registered| {
            platform::same_path(&registered.install_dir, &item.install_dir)
                && platform::same_path(&registered.data_dir, &item.data_dir)
        }) {
            return Ok(registered);
        }
        return Ok(item);
    }
    if let Some(path) = install {
        found.retain(|i| platform::same_path(&i.install_dir, path));
    }
    if let Some(path) = conf {
        let root = data_root(path).context("No configuration at the specified path")?;
        found.retain(|i| platform::same_path(&i.data_dir, &root));
    }
    ensure!(
        found.len() == 1,
        "Found {} matching installations. Select both install and data folders to resolve missing or ambiguous registry records.",
        found.len()
    );
    Ok(found.remove(0))
}
pub fn instances(install: &Installation, conf: &Config) -> Vec<Instance> {
    let names: BTreeSet<_> = conf
        .keys()
        .filter_map(|k| {
            k.strip_prefix("bst.instance.")?
                .split_once('.')
                .map(|v| v.0)
        })
        .filter(|n| valid_instance(n))
        .collect();
    names
        .into_iter()
        .filter(|name| {
            install
                .data_dir
                .join("Engine")
                .join(name)
                .join(format!("{name}.bstk"))
                .is_file()
        })
        .map(|name| {
            let get = |suffix: &str| conf.get(&format!("bst.instance.{name}.{suffix}"));
            Instance {
                name: name.into(),
                display_name: get("display_name").unwrap_or(name).into(),
                adb_port: get("status.adb_port")
                    .and_then(|s| s.parse::<u16>().ok())
                    .filter(|p| *p > 0)
                    .or_else(|| {
                        get("adb_port")
                            .and_then(|s| s.parse().ok())
                            .filter(|p| *p > 0)
                    }),
                cpus: get("cpus").and_then(|s| s.parse().ok()).unwrap_or(0),
                ram_mb: get("ram").and_then(|s| s.parse().ok()).unwrap_or(0),
                fps: get("max_fps").and_then(|s| s.parse().ok()).unwrap_or(0),
            }
        })
        .collect()
}
pub fn log_tail(install: &Installation) -> Result<String> {
    let mut f = fs::File::open(install.data_dir.join("Logs").join("Player.log"))?;
    let len = f.metadata()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(2 * 1024 * 1024)))?;
    let mut buf = Vec::with_capacity(len.min(2 * 1024 * 1024) as usize);
    f.take(2 * 1024 * 1024).read_to_end(&mut buf)?;
    Ok(String::from_utf8(buf)
        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
}
pub fn processes(install: &Installation) -> Result<Vec<Process>> {
    let mut sys = System::new()?;
    Ok(processes_in(install, &mut sys, None))
}

pub(crate) fn processes_in(
    install: &Installation,
    sys: &mut System,
    known: Option<&[Instance]>,
) -> Vec<Process> {
    // The default refresh doesn't collect command lines. First obtain only
    // the executable and memory data we use, then request arguments solely
    // for live players in this installation. Protected players use logs.
    let fields = ProcessRefreshKind::nothing()
        .with_memory()
        .with_exe(UpdateKind::OnlyIfNotSet);
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, fields);
    let in_install = |p: &sysinfo::Process| {
        p.exe().and_then(Path::parent).is_some_and(|path| {
            platform::same_path(path, &install.install_dir)
                // A player started through a short (8.3) Windows path can
                // report that alias even when discovery has the long path.
                || (p.name().eq_ignore_ascii_case("HD-Player.exe")
                    && path.as_os_str().as_encoded_bytes().contains(&b'~')
                    && platform::absolute(path).is_ok_and(|full|
                        platform::same_path(&full, &install.install_dir)))
        })
    };
    let players = sys
        .processes()
        .iter()
        .filter(|(_, p)| p.name().eq_ignore_ascii_case("HD-Player.exe") && in_install(p))
        .map(|(pid, _)| *pid)
        .collect::<Vec<_>>();
    if !players.is_empty() {
        sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&players),
            true,
            fields.with_cmd(UpdateKind::OnlyIfNotSet),
        );
    }
    let mut out = Vec::new();
    let mut unresolved = BTreeMap::new();
    for (pid, p) in sys.processes() {
        if pid.as_u32() == std::process::id()
            || p.name().eq_ignore_ascii_case("BluestacksDebloat.exe")
        {
            continue;
        }
        let player = p.name().eq_ignore_ascii_case("HD-Player.exe");
        let exact = in_install(p);
        // A log must never override a readable path from a different install.
        if !(exact || player && p.exe().is_none()) {
            continue;
        }
        let instance = if player && exact {
            command_instance(p.cmd())
        } else {
            None
        };
        if player && instance.is_none() {
            unresolved.insert(pid.as_u32(), out.len());
        }
        out.push(Process {
            pid: pid.as_u32(),
            name: p.name().to_string_lossy().into_owned(),
            path: p.exe().map(Path::to_owned),
            instance,
            memory_mb: p.memory() / 1024 / 1024,
            start_time: p.start_time(),
        });
    }
    if unresolved.is_empty() {
        return out;
    }
    // Prefer each VM's UTC startup header. Only read the shared log if a
    // protected player still has no identity after checking those headers.
    let loaded;
    let known = match known {
        Some(known) => known,
        None => {
            loaded = Config::read(&install.conf())
                .map(|c| instances(install, &c))
                .unwrap_or_default();
            &loaded
        }
    };
    let now = chrono::Utc::now().timestamp();
    for instance in known {
        let path = install
            .data_dir
            .join("Engine")
            .join(&instance.name)
            .join("Logs/BstkCore.log");
        let mut bytes = Vec::new();
        if let Ok(file) = fs::File::open(path)
            && file.take(16 * 1024).read_to_end(&mut bytes).is_ok()
            && let Some((pid, time, executable)) =
                core_log_identity(&String::from_utf8_lossy(&bytes))
            && let Some(&index) = unresolved.get(&pid)
            && platform::same_path(&executable, &install.player())
            && time >= out[index].start_time as i64
            && log_matches_process(time, out[index].start_time, now)
        {
            out[index].instance = Some(instance.name.clone());
            unresolved.remove(&pid);
            if unresolved.is_empty() {
                return out;
            }
        }
    }
    if let Ok(tail) = log_tail(install) {
        match_player_logs(&tail, &mut out, unresolved, now);
    }
    out
}

fn match_player_logs(
    tail: &str,
    players: &mut [Process],
    mut unresolved: BTreeMap<u32, usize>,
    now: i64,
) {
    static LINE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^(\S+\s+\S+)\s+(\d+)\s+\d+\s+\S+\s+([A-Za-z0-9_]+)\s+\[").unwrap()
    });
    // Only the newest timestamped row for a live PID counts. Do not fall
    // through to a recycled PID's older row if that timestamp is out of bounds.
    for line in tail.lines().rev() {
        if let Some(c) = LINE.captures(line)
            && let Ok(pid) = c[2].parse::<u32>()
            && unresolved.contains_key(&pid)
            && let Some(time) = player_log_timestamp(&c[1], &chrono::Local)
            && let Some(index) = unresolved.remove(&pid)
        {
            if log_matches_process(time, players[index].start_time, now) && valid_instance(&c[3]) {
                players[index].instance = Some(c[3].to_owned());
            }
            if unresolved.is_empty() {
                break;
            }
        }
    }
}
pub fn snapshot(installation: Installation) -> Result<Snapshot> {
    installation.validate()?;
    let conf = Config::read(&installation.conf())?;
    let instances = instances(&installation, &conf);
    let mut sys = System::new()?;
    let processes = processes_in(&installation, &mut sys, Some(&instances));
    sys.refresh_memory();
    Ok(Snapshot {
        installation,
        instances,
        processes,
        cpu_count: std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1),
        ram_mb: sys.total_memory() / 1024 / 1024,
        admin: platform::is_admin(),
        adb_enabled: conf.get("bst.enable_adb_access") == Some("1"),
        shared_settings: crate::rules::status(&conf),
    })
}
pub fn require_stopped(install: &Installation) -> Result<()> {
    let running: Vec<_> = processes(install)?
        .into_iter()
        .filter(|p| !p.name.eq_ignore_ascii_case("HD-Adb.exe"))
        .collect();
    ensure!(
        running.is_empty(),
        "Close BlueStacks and its Multi-instance Manager before host changes. Still running: {}",
        running
            .iter()
            .map(|p| format!("{} (PID {})", p.name, p.pid))
            .collect::<Vec<_>>()
            .join(", ")
    );
    Ok(())
}
pub fn launch(install: &Installation, name: &str) -> Result<()> {
    launch_owned(install, name).map(|_| ())
}
pub(crate) fn launch_owned(install: &Installation, name: &str) -> Result<std::process::Child> {
    use std::os::windows::process::CommandExt;
    ensure!(
        instances(install, &Config::read(&install.conf())?)
            .iter()
            .any(|i| i.name == name),
        "Unknown instance"
    );
    Ok(std::process::Command::new(install.player())
        .args(["--instance", name])
        .creation_flags(0x00000208) // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?)
}

fn command_instance(args: &[std::ffi::OsString]) -> Option<String> {
    args.windows(2).find_map(|pair| {
        let name = pair[1].to_str()?;
        (pair[0] == "--instance" && valid_instance(name)).then(|| name.to_owned())
    })
}

fn log_matches_process(time: i64, birth: u64, now: i64) -> bool {
    birth > 0 && time >= (birth as i64).saturating_sub(2) && time <= now.saturating_add(2)
}

fn player_log_timestamp(text: &str, timezone: &impl TimeZone) -> Option<i64> {
    let time = chrono::DateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S%.f%z").ok()?;
    timezone
        .from_local_datetime(&time.naive_local())
        .single()
        .map(|t| t.timestamp())
}

fn core_log_identity(text: &str) -> Option<(u32, i64, PathBuf)> {
    let values = text
        .lines()
        .filter_map(|line| {
            let (elapsed, value) = line.split_once(char::is_whitespace)?;
            elapsed
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b':' | b'.'))
                .then_some(value.trim())
        })
        .collect::<Vec<_>>();
    let find = |prefix: &str| values.iter().find_map(|line| line.strip_prefix(prefix));
    Some((
        find("Process ID: ")?.parse().ok()?,
        chrono::DateTime::parse_from_rfc3339(find("Log opened ")?)
            .ok()?
            .timestamp(),
        PathBuf::from(find("Executable: ")?),
    ))
}

pub(crate) fn guest_powered_off(
    install: &Installation,
    instance: &str,
    pid: u32,
    birth: u64,
) -> bool {
    let check = || -> Result<bool> {
        let mut file = fs::File::open(
            install
                .data_dir
                .join("Engine")
                .join(instance)
                .join("Logs/BstkCore.log"),
        )?;
        let mut head = Vec::new();
        (&mut file).take(16 * 1024).read_to_end(&mut head)?;
        let Some((recorded_pid, time, executable)) =
            core_log_identity(&String::from_utf8_lossy(&head))
        else {
            return Ok(false);
        };
        if recorded_pid != pid
            || time < birth as i64
            || !log_matches_process(time, birth, chrono::Utc::now().timestamp())
            || !platform::same_path(&executable, &install.player())
        {
            return Ok(false);
        }
        let len = file.metadata()?.len();
        file.seek(SeekFrom::Start(len.saturating_sub(16 * 1024)))?;
        let mut tail = String::new();
        file.take(16 * 1024).read_to_string(&mut tail)?;
        Ok(tail
            .lines()
            .any(|l| l.ends_with("Console: Machine state changed to 'PoweredOff'")))
    };
    check().unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desktop_registration_does_not_compete_with_app_player_5() {
        assert!(app_player_registration("BlueStacks_nxt"));
        assert!(!app_player_registration("BlueStacks_polar"));
        assert!(!app_player_registration("BLUESTACKS_POLAR"));
        assert!(!app_player_registration("OtherVendor"));
    }
    #[test]
    fn newest_live_player_row_wins_and_future_or_recycled_pid_stays_unknown() {
        let now = chrono::Local::now();
        let timestamp = now.format("%Y-%m-%d %H:%M:%S%.3f%z");
        let line = |pid, name: &str| format!("{timestamp} {pid} 55 INFO {name} [test]\n");
        let tail = line(12, "Pie64") + &line(18, "Pie64") + &line(12, "Rvc64") + &line(80, "Rvc64");
        let make = |pid, birth| Process {
            pid,
            name: "HD-Player.exe".into(),
            path: None,
            instance: None,
            memory_mb: 1,
            start_time: birth,
        };
        let birth = now.timestamp() as u64;
        let mut players = [make(12, birth - 1), make(18, birth + 10)];
        match_player_logs(
            &tail,
            &mut players,
            BTreeMap::from([(12, 0), (18, 1)]),
            now.timestamp(),
        );
        assert_eq!(players[0].instance.as_deref(), Some("Rvc64"));
        assert_eq!(players[1].instance, None);
    }
    #[test]
    fn shutdown_evidence_requires_the_current_vm_process_and_a_powered_off_state() {
        let t = tempfile::tempdir().unwrap();
        let install = Installation {
            install_dir: t.path().into(),
            data_dir: t.path().into(),
            version: "fixture".into(),
            source: "fixture".into(),
        };
        fs::write(install.player(), []).unwrap();
        let logs = t.path().join("Engine/Pie64/Logs");
        fs::create_dir_all(&logs).unwrap();
        let time = chrono::Utc::now().timestamp() - 5;
        let header = format!(
            "00:00:00.000 Log opened {}\n00:00:00.001 Process ID: 1234\n00:00:00.002 Executable: {}\n",
            chrono::DateTime::from_timestamp(time, 0)
                .unwrap()
                .to_rfc3339(),
            install.player().display()
        );
        let path = logs.join("BstkCore.log");
        fs::write(&path, &header).unwrap();
        assert!(!guest_powered_off(&install, "Pie64", 1234, time as u64));
        fs::write(
            &path,
            format!("{header}00:00:20.000 Console: Machine state changed to 'PoweredOff'\n"),
        )
        .unwrap();
        assert!(guest_powered_off(&install, "Pie64", 1234, time as u64));
        assert!(!guest_powered_off(&install, "Pie64", 9999, time as u64));
        assert!(!guest_powered_off(
            &install,
            "Pie64",
            1234,
            (time + 4) as u64
        ));
    }
    #[test]
    fn per_instance_startup_header_retains_identity_after_shared_log_rotation() {
        let header = "00:00:00.366367 Log opened 2026-11-04T02:59:10.815407500Z\n00:00:00.373476 Executable: C:\\Program Files\\BlueStacks_nxt\\HD-Player.exe\n00:00:00.373476 Process ID: 7768\n";
        let (pid, time, executable) = core_log_identity(header).unwrap();
        assert_eq!(pid, 7768);
        assert_eq!(
            executable,
            PathBuf::from(r"C:\Program Files\BlueStacks_nxt\HD-Player.exe")
        );
        assert!(log_matches_process(time, 1793761149, 1793764000));
        assert!(!log_matches_process(time, 1793762000, 1793764000));
        assert!(core_log_identity("Process ID: 7768").is_none());
    }
    #[test]
    fn player_log_uses_windows_wall_time_when_bluestacks_caches_the_old_dst_offset() {
        let standard = chrono::FixedOffset::west_opt(5 * 3600).unwrap();
        let stale = player_log_timestamp("2026-11-03 21:59:09.527-0400", &standard).unwrap();
        let correct = player_log_timestamp("2026-11-03 21:59:09.527-0500", &standard).unwrap();
        assert_eq!(stale, correct);
        assert!(log_matches_process(stale, 1793761149, 1793761200));
        let old_pid = player_log_timestamp("2026-11-03 21:58:00.000-0400", &standard).unwrap();
        assert!(!log_matches_process(old_pid, 1793761149, 1793761200));
    }
    #[test]
    fn stale_pids_and_future_log_entries_do_not_identify_a_player() {
        assert!(log_matches_process(102, 100, 105));
        assert!(!log_matches_process(97, 100, 105));
        assert!(!log_matches_process(110, 100, 105));
        assert!(!log_matches_process(102, 0, 105));
    }
    #[test]
    fn command_line_requires_an_explicit_valid_instance() {
        let args = |v: &[&str]| v.iter().map(std::ffi::OsString::from).collect::<Vec<_>>();
        assert_eq!(
            command_instance(&args(&["HD-Player.exe", "--instance", "Pie64_1"])),
            Some("Pie64_1".into())
        );
        assert_eq!(
            command_instance(&args(&["HD-Player.exe", "--instance", "../Pie64"])),
            None
        );
        assert_eq!(command_instance(&args(&["HD-Player.exe", "Pie64"])), None);
    }
}
