//! Run the actual GUI-subsystem executable with redirected output, a private
//! state directory and synthetic installations. No real player is launched.
use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

const ORIGINAL: &str = concat!(
    "# preserve comment\r\nbst.launch_store_on_boot=\"1\"\r\n",
    "bst.enable_programmatic_ads=\"1\"\r\nbst.enable_discord_integration=\"1\"\r\n",
    "bst.create_desktop_shortcuts=\"1\"\r\nbst.feature.show_guest_signin=\"1\"\r\n",
    "bst.enable_adb_access=\"0\"\r\nbst.enable_adb_remote_access=\"0\"\r\n",
    "bst.instance.Pie64.enable_notifications=\"1\"\r\n",
    "bst.instance.Tiramisu64.enable_notifications=\"1\"\r\n"
);

fn fixture() -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    for name in ["Pie64", "Tiramisu64"] {
        let dir = t.path().join("Engine").join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(format!("{name}.bstk")), b"<Machine/>").unwrap();
    }
    for marker in ["HD-Player.exe", "HD-Adb.exe"] {
        fs::write(t.path().join(marker), b"fixture").unwrap();
    }
    fs::write(t.path().join("bluestacks.conf"), ORIGINAL).unwrap();
    t
}

fn android_fixture() -> (tempfile::TempDir, u16) {
    let temp = fixture();
    let dir = temp.path();
    let player = dir.join("HD-Player.exe");
    let compiler = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    assert!(
        Command::new(compiler)
            .args([
                "--edition=2024",
                "tests/fixtures/android.rs",
                "--crate-name",
                "android_fixture",
                "-o"
            ])
            .arg(&player)
            .status()
            .unwrap()
            .success()
    );
    fs::copy(&player, dir.join("HD-Adb.exe")).unwrap();
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    fs::write(
        dir.join("bluestacks.conf"),
        format!("bst.enable_adb_access=1\nbst.instance.Pie64.adb_port={port}\n"),
    )
    .unwrap();
    for (key, value) in [
        ("test-only", ""),
        ("port", &port.to_string()),
        ("identity", "first"),
        ("package", "0"),
        ("animation", "null"),
    ] {
        fs::write(dir.join(key), value).unwrap();
    }
    (temp, port)
}

#[test]
fn android_queue_retains_state_and_refuses_restore_to_another_guest() {
    let (temp, port) = android_fixture();
    let dir = temp.path();
    let args = [
        "--instance",
        "Pie64",
        "guest",
        "--recommended",
        "--animations",
        "--start-offline",
    ];
    let review = query(dir, &args);
    assert_eq!(review["changes"], 2, "{review}");
    assert_eq!(fs::read_to_string(dir.join("package")).unwrap(), "0");
    let mut apply = args.to_vec();
    apply.push("--apply");
    let report = query(dir, &apply);
    let entry = &report["instances"][0]["report"];
    assert_eq!(entry["applied"], 2);
    let backup = entry["backup"].as_str().unwrap();
    assert_eq!(query(dir, &args)["changes"], 0);

    // An already-running player is preserved across package scans and restore.
    let mut running = running_player(dir, port);
    fs::write(dir.join("packages-only"), []).unwrap();
    let apps = query(dir, &["--instance", "Pie64", "packages"]);
    assert_eq!(apps.as_array().unwrap().len(), 1);
    assert_eq!(apps[0]["enabled"], 3);
    let multi = query(dir, &["--instances", "Pie64,Pie64", "packages"]);
    assert_eq!(multi.as_array().unwrap().len(), 1);
    assert_eq!(multi[0]["packages"], apps);
    fs::write(dir.join("identity"), "replacement").unwrap();
    let error = run(dir, &["restore", backup], false);
    assert!(String::from_utf8_lossy(&error.stderr).contains("identity changed"));
    assert_eq!(fs::read_to_string(dir.join("package")).unwrap(), "3");
    assert_eq!(fs::read_to_string(dir.join("animation")).unwrap(), "0.5");
    fs::write(dir.join("identity"), "first").unwrap();
    run(dir, &["restore", backup], true);
    assert_eq!(fs::read_to_string(dir.join("package")).unwrap(), "0");
    assert_eq!(fs::read_to_string(dir.join("animation")).unwrap(), "null");
    assert!(running.0.try_wait().unwrap().is_none());
    let plan = query(
        dir,
        &["--instance", "Pie64", "guest", "--recommended", "--apply"],
    );
    assert_eq!(plan["applied"], 1);
    let skipped = run(
        dir,
        &[
            "--instance",
            "Pie64",
            "guest",
            "--package",
            "com.android.vending",
            "--apply",
        ],
        false,
    );
    let report: Value = serde_json::from_slice(&skipped.stdout).unwrap();
    assert_eq!(report["skipped"], 1);
    assert!(report["backup"].is_null());
    run(dir, &["restore", plan["backup"].as_str().unwrap()], true);
    assert_eq!(fs::read_to_string(dir.join("package")).unwrap(), "0");
}

struct Player(std::process::Child);
impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn running_player(dir: &Path, port: u16) -> Player {
    let running = Player(
        Command::new(dir.join("HD-Player.exe"))
            .args(["--instance", "Pie64"])
            .spawn()
            .unwrap(),
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !bluestacks_debloat::network::connections()
        .unwrap()
        .iter()
        .any(|c| c.pid == running.0.id() && c.local_port == port)
    {
        assert!(
            std::time::Instant::now() < deadline,
            "Fixture did not start"
        );
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    running
}

#[test]
fn unrooted_guest_cannot_report_a_completed_root_verification() {
    let (temp, port) = android_fixture();
    let dir = temp.path();
    let guest = dir.join("Engine/Pie64");
    fs::write(guest.join("Root.vhd"), b"system").unwrap();
    fs::write(guest.join("Data.vhdx"), b"data").unwrap();
    fs::write(
        guest.join("Pie64.bstk"),
        r#"<Machine>
        <HardDisk uuid="11111111-1111-4111-8111-111111111111" location="Root.vhd"/>
        <HardDisk uuid="22222222-2222-4222-8222-222222222222" location="Data.vhdx"/>
        <Hardware><StorageControllers>
            <Image uuid="11111111-1111-4111-8111-111111111111"/>
            <Image uuid="22222222-2222-4222-8222-222222222222"/>
        </StorageControllers></Hardware>
    </Machine>"#,
    )
    .unwrap();
    let mut running = running_player(dir, port);
    let out = run(dir, &["--instance", "Pie64", "root", "verify"], false);
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["instance"], "Pie64");
    assert_eq!(report["root"], false);
    assert_eq!(report["complete"], false);
    assert!(running.0.try_wait().unwrap().is_none());
    assert!(!dir.join("profile/BluestacksDebloat/root-backups").exists());
}
fn run(dir: &Path, args: &[&str], success: bool) -> Output {
    let out = Command::new(env!("CARGO_BIN_EXE_BluestacksDebloat"))
        .env("LOCALAPPDATA", dir.join("profile"))
        .arg("--install")
        .arg(dir)
        .arg("--conf")
        .arg(dir.join("Engine"))
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        out.status.success(),
        success,
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out
}
fn query(dir: &Path, args: &[&str]) -> Value {
    let out = run(dir, args, true);
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "{args:?} invalid JSON: {e}\n{}",
            String::from_utf8_lossy(&out.stdout)
        )
    })
}
#[test]
fn cloud_preview_matches_owned_locations_and_ignores_nearby_shortcuts() {
    let tmp = fixture();
    let dir = tmp.path();
    let program = dir.join("profile/Programs/bluestacks-services");
    let cache = dir.join("profile/bluestacks-services-updater");
    let profile = dir.join("roaming/bluestacks-services");
    let desktop = dir.join("user/Desktop");
    for folder in [&program, &cache, &profile, &desktop] {
        fs::create_dir_all(folder).unwrap();
    }
    let marker = program.join("BlueStacksServices.exe");
    fs::write(&marker, b"test only").unwrap();
    let owned = desktop.join("Services.lnk");
    let other = desktop.join("Unrelated.lnk");
    fs::write(&owned, marker.to_string_lossy().as_bytes()).unwrap();
    fs::write(&other, format!("{}-other\\keep.exe", program.display())).unwrap();
    let install = dir.join("program");
    fs::create_dir(&install).unwrap();
    for name in ["HD-Adb.exe", "HD-Player.exe"] {
        fs::rename(dir.join(name), install.join(name)).unwrap();
    }
    let data = dir.join("data");
    fs::create_dir(&data).unwrap();
    fs::rename(dir.join("Engine"), data.join("Engine")).unwrap();
    fs::rename(dir.join("bluestacks.conf"), data.join("bluestacks.conf")).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_BluestacksDebloat"))
        .env("LOCALAPPDATA", dir.join("profile"))
        .env("APPDATA", dir.join("roaming"))
        .env("USERPROFILE", dir.join("user"))
        .env("PUBLIC", dir.join("public"))
        .env("ProgramData", dir.join("common"))
        .arg("--install")
        .arg(&install)
        .arg("--conf")
        .arg(&data)
        .args([
            "--instance",
            "Pie64",
            "host",
            "--no-defaults",
            "--remove-services",
        ])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let preview: Value = serde_json::from_slice(&result.stdout).unwrap();
    let changes = preview["changes"].as_array().unwrap();
    for folder in [program, cache, profile] {
        let folder = bluestacks_debloat::platform::absolute(&folder).unwrap();
        assert!(
            changes.iter().any(|op| op["target"]["Directory"]["path"]
                .as_str()
                .is_some_and(|p| Path::new(p) == folder)),
            "{preview}"
        );
    }
    let files = changes
        .iter()
        .filter_map(|op| op["target"]["File"]["path"].as_str())
        .map(Path::new)
        .collect::<Vec<_>>();
    assert!(files.contains(&owned.as_path()), "{files:?}");
    assert!(!files.contains(&other.as_path()), "{files:?}");
    assert!(marker.is_file() && owned.is_file() && other.is_file());
    assert_eq!(
        fs::read_to_string(data.join("bluestacks.conf")).unwrap(),
        ORIGINAL
    );
}

#[test]
fn scan_and_review_report_only_the_requested_settings_without_writing() {
    let tmp = fixture();
    let dir = tmp.path();
    let scan = query(dir, &["scan"]);
    assert_eq!(scan["instances"].as_array().unwrap().len(), 2);
    assert_eq!(scan["adb_enabled"], false);
    assert!(
        scan["shared_settings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g["enabled"][0] == "bst.launch_store_on_boot")
    );
    let plan = query(
        dir,
        &[
            "--instances",
            "Pie64,Pie64",
            "host",
            "--no-defaults",
            "--quiet",
            "--disable-discord",
            "--no-desktop-shortcuts",
        ],
    );
    let edits = plan["changes"][0]["target"]["Config"]["edits"]
        .as_array()
        .unwrap();
    let names = edits
        .iter()
        .map(|e| e["key"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            "bst.create_desktop_shortcuts",
            "bst.enable_discord_integration",
            "bst.instance.Pie64.enable_notifications"
        ]
    );
    let recommended = query(dir, &["--all-instances", "host"]);
    assert_eq!(
        recommended["changes"][0]["target"]["Config"]["edits"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let clean = query(dir, &["--all-instances", "host", "--no-defaults"]);
    assert_eq!(clean["requires_shutdown"], false);
    assert_eq!(clean["changes"].as_array().unwrap().len(), 0);
    assert!(!dir.join("profile").exists());
    assert_eq!(
        fs::read_to_string(dir.join("bluestacks.conf")).unwrap(),
        ORIGINAL
    );
}

#[test]
fn rejects_conflicting_targets_and_offline_android_without_starting_a_player() {
    let tmp = fixture();
    let dir = tmp.path();
    for args in [
        &["host"][..],
        &["--instance", "missing", "host", "--apply"],
        &["--instance", "Pie64", "--all-instances", "host"],
        &["--all-instances", "launch"],
        &["--instances", "Pie64,Tiramisu64", "packages"],
        &["--instance", "Pie64", "guest", "--recommended"],
        &["--all-instances", "guest", "--start-offline", "--apply"],
        &["--instance", "Pie64", "root-network"],
        &["--instance", "Pie64", "screenshot", "never-written.png"],
        &["patch-info"],
    ] {
        let out = run(dir, args, false);
        assert!(!out.stderr.is_empty(), "{args:?}");
    }
    assert!(!dir.join("profile/BluestacksDebloat/backups").exists());
    assert_eq!(
        fs::read_to_string(dir.join("bluestacks.conf")).unwrap(),
        ORIGINAL
    );
}

#[test]
fn apply_is_repeatable_and_corruption_causes_a_nonzero_audit_without_losing_json() {
    if !bluestacks_debloat::platform::is_admin() {
        return;
    }
    let tmp = fixture();
    let dir = tmp.path();
    let args = [
        "--instance",
        "Pie64",
        "host",
        "--no-defaults",
        "--skip-store",
        "--apply",
    ];
    let report = query(dir, &args);
    assert_eq!(report["applied"], 1);
    let path = report["backup"].as_str().unwrap();
    let after = fs::read_to_string(dir.join("bluestacks.conf")).unwrap();
    assert_eq!(after, ORIGINAL.replacen("=\"1\"", "=\"0\"", 1));
    let again = query(dir, &args);
    assert_eq!(again["applied"], 0);
    assert!(again["backup"].is_null());
    assert_eq!(query(dir, &["backups"]).as_array().unwrap().len(), 1);
    assert_eq!(query(dir, &["verify-backups"])[0]["verified"], true);
    let blob = Path::new(path).join("000-before.bin");
    let before = fs::read(&blob).unwrap();
    fs::write(&blob, b"damaged").unwrap();
    let bad = run(dir, &["verify-backups"], false);
    let result: Value = serde_json::from_slice(&bad.stdout).unwrap();
    assert_eq!(result[0]["verified"], false);
    assert!(result[0]["problem"].is_string());
    run(dir, &["restore", path], false);
    assert_eq!(
        fs::read_to_string(dir.join("bluestacks.conf")).unwrap(),
        after
    );
    fs::write(&blob, before).unwrap();
    run(dir, &["restore", path], true);
    assert_eq!(
        fs::read_to_string(dir.join("bluestacks.conf")).unwrap(),
        ORIGINAL
    );
    run(dir, &["delete-backup", path], true);
    assert!(query(dir, &["backups"]).as_array().unwrap().is_empty());
}
