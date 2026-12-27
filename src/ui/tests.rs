use super::*;

fn finish_job(app: &mut App) {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while app.busy {
        app.receive();
        assert!(
            std::time::Instant::now() < deadline,
            "Timed out waiting for {}",
            app.status
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(app.error.is_none(), "{:?}", app.error);
}

#[test]
fn desktop_review_apply_rescan_and_restore_use_the_same_selection() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("Engine/Pie64");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("Pie64.bstk"), []).unwrap();
    for marker in ["HD-Player.exe", "HD-Adb.exe"] {
        std::fs::write(dir.path().join(marker), []).unwrap();
    }
    let file = dir.path().join("bluestacks.conf");
    let source = "bst.launch_store_on_boot=1\nbst.feature.smart_downloads=0\nbst.instance.Pie64.display_name=Example\n";
    std::fs::write(&file, source).unwrap();
    let mut app = App::blank(dir.path().join("state"));
    app.install_path = dir.path().to_string_lossy().into_owned();
    app.conf_path = data.to_string_lossy().into_owned();
    let ctx = egui::Context::default();
    app.scan(&ctx);
    finish_job(&mut app);
    assert_eq!(app.instances, BTreeSet::from(["Pie64".into()]));
    app.choose_tab(Tab::Host, &ctx);
    app.run_review_action(action_bar::ReviewAction::Review, &ctx);
    finish_job(&mut app);
    assert_eq!(App::change_count(app.plan.as_ref().unwrap()), 1);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), source);
    if !platform::is_admin() {
        return;
    }
    app.run_review_action(action_bar::ReviewAction::Apply, &ctx);
    finish_job(&mut app);
    assert_eq!(app.applied.as_ref().unwrap().report.applied, 1);
    assert!(app.plan.is_none());
    assert_eq!(
        app.snapshot.as_ref().unwrap().shared_settings[0].disabled,
        1
    );
    app.run_review_action(action_bar::ReviewAction::Review, &ctx);
    finish_job(&mut app);
    assert!(app.plan.as_ref().unwrap().operations.is_empty());
    app.choose_tab(Tab::Backups, &ctx);
    finish_job(&mut app);
    assert_eq!(app.backups.len(), 1);
    transaction::restore(&app.backups[0].path, &app.root, |_| {}).unwrap();
    assert_eq!(std::fs::read_to_string(file).unwrap(), source);
    app.scan(&ctx);
    finish_job(&mut app);
    assert_eq!(app.backups[0].status, "restored");
    assert_eq!(
        app.snapshot.as_ref().unwrap().shared_settings[0].enabled,
        ["bst.launch_store_on_boot"]
    );
}

#[test]
fn closing_the_window_flushes_all_activity_before_returning() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut app = App::blank(dir.path().into());
        for i in 0..512 {
            app.log(format!("message {i}"));
        }
        assert_eq!(app.logs.len(), 500);
    }
    let mut files = std::fs::read_dir(dir.path().join("logs"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect::<Vec<_>>();
    files.sort();
    let mut lines = String::new();
    for file in files {
        lines.push_str(&std::fs::read_to_string(file).unwrap());
    }
    assert_eq!(lines.lines().count(), 512);
    for (index, line) in lines.lines().enumerate() {
        assert!(line.ends_with(&format!("  message {index}")));
    }
}

#[test]
fn unavailable_guest_and_cancelled_queues_have_no_apply_path() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::blank(dir.path().into());
    app.snapshot = Some(runtime_snapshot(dir.path()));
    app.tab = Tab::Android;
    app.instances.insert("Pie64".into());
    let unavailable = batch::InstanceScan {
        instance: "Pie64".into(),
        guest: None,
        packages: vec![],
        snapshot: None,
        error: Some("offline".into()),
    };
    app.tx
        .send(Event::Finished(Box::new(Ok(Reply::Packages(vec![
            unavailable,
        ])))))
        .unwrap();
    app.receive();
    assert!(app.review_blocker().unwrap().contains("scan errors"));
    let ctx = egui::Context::default();
    app.run_review_action(action_bar::ReviewAction::Review, &ctx);
    assert!(!app.busy && app.batch_plan.is_none());
    app.queue_control = Some(batch::Control::default());
    app.busy = true;
    app.tx
        .send(Event::Finished(Box::new(Err("Cancelled".into()))))
        .unwrap();
    app.receive();
    assert!(!app.busy && app.queue_control.is_none());
    assert_eq!(app.error.as_deref(), Some("Cancelled"));
    assert!(!dir.path().join("backups").exists());
}

#[test]
fn saved_text_zoom_does_not_push_the_action_bar_below_the_screen() {
    for monitor in [egui::vec2(1366.0, 768.0), egui::vec2(1920.0, 1080.0)] {
        for zoom in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let size = responsive::initial_size(monitor / zoom, zoom);
            assert!(size.y * zoom <= monitor.y - 89.0);
            assert!(size.x * zoom <= 1121.0);
        }
    }
}

#[test]
fn android_setup_and_cloud_review_cannot_include_unrelated_preset_changes() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::blank(dir.path().into());
    let mut snapshot = runtime_snapshot(dir.path());
    snapshot.adb_enabled = false;
    app.snapshot = Some(snapshot);
    app.options = HostOptions::maximum();
    app.tab = Tab::Android;
    assert!(app.review_blocker().is_some());
    app.instances.insert("Pie64".into());
    assert!(app.needs_adb_setup());
    assert!(app.review_blocker().is_none());
    assert_eq!(
        app.host_options(),
        HostOptions {
            enable_adb: true,
            ..HostOptions::empty()
        }
    );
    app.snapshot.as_mut().unwrap().adb_enabled = true;
    assert!(!app.needs_adb_setup());
    assert!(
        app.review_blocker().is_some(),
        "An Android scan must precede Review"
    );
    app.tab = Tab::Cloud;
    app.instance = "Pie64".into();
    app.options.remove_x = false;
    assert_eq!(
        app.host_options(),
        HostOptions {
            remove_services: true,
            ..HostOptions::empty()
        }
    );
    app.options.remove_services = false;
    assert!(app.review_blocker().is_some());
    app.tab = Tab::Network;
    assert!(app.review_blocker().is_some());
    app.root_isolate = true;
    assert!(app.review_blocker().is_none());
}

#[test]
fn changes_of_page_forget_pending_review_and_restore_confirmations() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::blank(dir.path().into());
    let snapshot = runtime_snapshot(dir.path());
    app.plan = Some(Plan {
        installation: snapshot.installation.clone(),
        guest: None,
        title: "old".into(),
        operations: vec![],
        issues: vec![],
        notes: vec![],
        atomic_groups: vec![],
    });
    app.snapshot = Some(snapshot);
    app.restore_backup = Some(dir.path().join("previous"));
    app.delete_backup = Some(dir.path().join("previous"));
    app.saved_file = Some(dir.path().join("report"));
    app.choose_tab(Tab::Host, &egui::Context::default());
    assert!(app.plan.is_none() && app.delete_backup.is_none() && app.restore_backup.is_none());
    assert!(app.saved_file.is_none());
    app.busy = true;
    app.choose_tab(Tab::Network, &egui::Context::default());
    assert_eq!(app.tab, Tab::Host);
}

#[test]
fn package_counts_follow_scan_results_and_clear_on_invalidation() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::blank(dir.path().into());
    let scans = [0, 3].map(|enabled| batch::InstanceScan {
        instance: format!("Pie64_{enabled}"),
        guest: None,
        error: None,
        snapshot: None,
        packages: vec![Package {
            name: "gg.now.ads.service".into(),
            enabled,
            reason: "Ads".into(),
            recommended: true,
        }],
    });
    app.tx
        .send(Event::Finished(Box::new(Ok(Reply::Packages(scans.into())))))
        .unwrap();
    app.receive();
    assert_eq!(app.packages.len(), 1);
    assert_eq!(app.package_counts["gg.now.ads.service"], (2, 1));
    assert!(app.selected.contains("gg.now.ads.service"));
    app.invalidate_android();
    assert!(app.package_counts.is_empty() && app.selected.is_empty() && app.scans.is_empty());
}

fn runtime_snapshot(root: &std::path::Path) -> Snapshot {
    Snapshot {
        installation: Installation {
            install_dir: root.join("program"),
            data_dir: root.join("data"),
            version: "fixture".into(),
            source: "test".into(),
        },
        instances: ["Pie64", "Tiramisu64"]
            .map(|name| discovery::Instance {
                name: name.into(),
                display_name: name.into(),
                adb_port: None,
                cpus: 4,
                ram_mb: 4096,
                fps: 240,
            })
            .into(),
        processes: vec![discovery::Process {
            pid: 42,
            name: "HD-Player.exe".into(),
            path: None,
            instance: Some("Tiramisu64".into()),
            memory_mb: 100,
            start_time: 1,
        }],
        cpu_count: 16,
        ram_mb: 32768,
        admin: true,
        adb_enabled: true,
        shared_settings: vec![],
    }
}

#[test]
fn runtime_refresh_updates_status_without_losing_selections_or_results() {
    let root = tempfile::tempdir().unwrap();
    let mut app = App::blank(root.path().into());
    let snapshot = runtime_snapshot(root.path());
    app.snapshot = Some(snapshot.clone());
    app.instances.insert("Tiramisu64".into());
    app.selected.insert("com.android.traceur".into());
    app.batch_report = Some(batch::BatchReport { instances: vec![] });
    app.status = "Apply completed".into();
    let mut stopped = snapshot;
    stopped.processes.clear();
    app.tx.send(Event::Refreshed(stopped)).unwrap();
    app.receive();
    assert!(app.snapshot.as_ref().unwrap().processes.is_empty());
    assert!(app.instances.contains("Tiramisu64"));
    assert!(app.selected.contains("com.android.traceur"));
    assert!(app.batch_report.is_some());
    assert_eq!(app.status, "Apply completed");
}

#[test]
fn deleted_saved_instance_falls_back_to_selection_then_running_instance() {
    let root = tempfile::tempdir().unwrap();
    for (saved, selected, expected) in [
        ("Tiramisu64_deleted", Some("Pie64"), "Pie64"),
        ("Tiramisu64_deleted", None, "Tiramisu64"),
        ("Pie64", Some("Tiramisu64"), "Pie64"),
    ] {
        let mut app = App::blank(root.path().into());
        app.instance = saved.into();
        if let Some(selected) = selected {
            app.instances.insert(selected.into());
        }
        app.selection_initialized = true;
        app.tx
            .send(Event::Finished(Box::new(Ok(Reply::Scanned(
                runtime_snapshot(root.path()),
            )))))
            .unwrap();
        app.receive();
        assert_eq!(app.instance, expected);
    }
}

#[test]
fn all_tabs_survive_repeated_layouts_at_supported_sizes_and_text_scales() {
    let root = tempfile::tempdir().unwrap();
    let mut app = App::blank(root.path().to_owned());
    let install = Installation {
        install_dir: root.path().join("program"),
        data_dir: root.path().join("data"),
        version: "layout fixture".into(),
        source: "test".into(),
    };
    let instances = (0..40)
        .map(|i| discovery::Instance {
            name: format!("Rvc64_{i}"),
            display_name: format!(
                "Instance {i} with a long display name for wrapping and scrolling"
            ),
            adb_port: None,
            cpus: 2,
            ram_mb: 2048,
            fps: 60,
        })
        .collect::<Vec<_>>();
    app.instance = instances[0].name.clone();
    app.instances = instances.iter().map(|i| i.name.clone()).collect();
    app.selection_initialized = true;
    app.layout_initialized = true;
    app.snapshot = Some(Snapshot {
        installation: install.clone(),
        instances,
        processes: vec![],
        cpu_count: 16,
        ram_mb: 32768,
        admin: true,
        adb_enabled: true,
        shared_settings: bluestacks_debloat::rules::status(&bluestacks_debloat::config::Config::parse(
            "bst.launch_store_on_boot=1\nbst.enable_programmatic_ads=0\nbst.feature.smart_downloads=unknown\n".into()
        ).unwrap()),
    });
    app.root_info = Some(rooting::RootInfo {
        installation: install,
        instance: app.instance.clone(),
        system_disk: root.path().join("Root.vhd"),
        data_disk: root.path().join("Data.vhdx"),
        machine_file: root.path().join("fixture.bstk"),
        master_file: None,
        shared_instances: vec![app.instance.clone()],
        backup_bytes: 8 * 1024 * 1024 * 1024,
        supported: true,
    });
    app.packages = vec![Package {
        name: "com.android.egg".into(),
        enabled: 0,
        reason: "Optional Android Easter egg".into(),
        recommended: false,
    }];
    app.backups = ["applied", "restored", "Needs inspection"]
        .map(|status| backup_cleanup::Record {
            path: root.path().join(status),
            title: format!("Android recovery {status}"),
            created: "2026-12-26T13:14:15Z".into(),
            status: status.into(),
            kind: backup_cleanup::Kind::Debloat,
            batch_id: Some("batch".into()),
            android_instance: Some("Pie64".into()),
            can_delete: status != "Needs inspection",
            verified: status == "applied",
            problem: (status == "Needs inspection").then(|| "Failed integrity check".into()),
        })
        .into();
    app.report = Some(network::Report {
        sampled_at: "2026-12-26T13:14:15Z".into(),
        connections: (0..100)
            .map(|i| network::Connection {
                pid: 100 + i,
                local_ip: "127.0.0.1".into(),
                local_port: 6000,
                remote_ip: "2001:db8::1".into(),
                remote_port: 443,
                state: 5,
            })
            .collect(),
        log_domains: vec!["example.test".into()],
        explanation: "Local test snapshot".into(),
    });
    let context = egui::Context::default();
    context.set_theme(egui::Theme::Dark);
    let mut frames = 0;
    for physical in [
        egui::vec2(600.0, 700.0),
        egui::vec2(800.0, 620.0),
        egui::vec2(1120.0, 820.0),
        egui::vec2(1920.0, 1080.0),
    ] {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            context.set_zoom_factor(scale);
            for &(tab, _) in responsive::TABS {
                app.tab = tab;
                for state in 0..3 {
                    app.restore_backup = (state == 0).then(|| root.path().join("applied"));
                    app.delete_backup = (state == 1).then(|| root.path().join("restored"));
                    app.busy = state == 2;
                    app.error = (state == 1).then(|| "A deliberately long diagnostic error to check wrapping and recovery controls at every supported window size".into());
                    for _ in 0..2 {
                        let input = egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                physical / scale,
                            )),
                            ..Default::default()
                        };
                        let output = context.run_ui(input, |ui| app.render(ui));
                        assert!(
                            output.shapes.iter().all(|s| s.clip_rect.is_finite()),
                            "Invalid clipping on {tab:?}, {physical:?}, scale {scale}"
                        );
                        output.drop_without_applying_deltas();
                        frames += 1;
                    }
                    assert_eq!(
                        app.busy,
                        state == 2,
                        "Rendering must not start background work"
                    );
                }
            }
        }
    }
    assert_eq!(frames, 840);
    assert!(!root.path().join("ui-preferences.json").exists());
}
