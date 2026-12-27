use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
mod action_bar;
mod android_panel;
mod backups_panel;
mod host_panel;
mod responsive;
mod root_panel;
#[cfg(test)]
mod tests;
use bluestacks_debloat::{
    adb::{Client, Package},
    backup_cleanup, batch,
    discovery::{self, Installation, Snapshot},
    engine::{self, HostOptions, Performance},
    network, platform, rooting,
    transaction::{self, Plan, Target},
};
use eframe::egui::{self, Color32, RichText};
use std::{
    collections::{BTreeSet, VecDeque},
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    time::Duration,
};

const ACCENT: Color32 = Color32::from_rgb(116, 208, 194);
const MUTED: Color32 = Color32::from_rgb(175, 188, 209);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
enum Tab {
    Overview,
    Host,
    Android,
    Cloud,
    Network,
    Root,
    Backups,
}
#[derive(Serialize, Deserialize)]
struct Preferences {
    instance: String,
    install_path: String,
    conf_path: String,
    text_scale: f32,
    tab: Tab,
    #[serde(default)]
    instances: Option<BTreeSet<String>>,
}
enum Reply {
    Scanned(Snapshot),
    Preview(Plan),
    Applied(transaction::ApplyReport),
    Packages(Vec<batch::InstanceScan>),
    BatchPreview(batch::BatchPlan),
    BatchApplied(batch::BatchReport),
    Network(network::Report),
    Backups(Vec<backup_cleanup::Record>),
    Done(String),
    Saved(PathBuf),
    RootInfo(rooting::RootInfo),
    RootStatus(rooting::Verification),
    RootBackups(Vec<rooting::RootBackupInfo>),
}
enum Event {
    Log(String),
    Refreshed(Snapshot),
    BackupList(Vec<backup_cleanup::Record>),
    Finished(Box<std::result::Result<Reply, String>>),
}
struct App {
    tab: Tab,
    snapshot: Option<Snapshot>,
    instance: String,
    instances: BTreeSet<String>,
    selection_initialized: bool,
    instance_filter: String,
    install_path: String,
    conf_path: String,
    options: HostOptions,
    plan: Option<Plan>,
    applied: Option<action_bar::AppliedChanges>,
    scroll_to_preview: bool,
    packages: Vec<Package>,
    package_counts: std::collections::BTreeMap<String, (usize, usize)>,
    scans: Vec<batch::InstanceScan>,
    batch_plan: Option<batch::BatchPlan>,
    batch_report: Option<batch::BatchReport>,
    start_offline: bool,
    queue_control: Option<batch::Control>,
    selected: BTreeSet<String>,
    animations: bool,
    report: Option<network::Report>,
    backups: Vec<backup_cleanup::Record>,
    delete_backup: Option<PathBuf>,
    restore_backup: Option<PathBuf>,
    backup_warning: Option<String>,
    saved_file: Option<PathBuf>,
    logs: VecDeque<String>,
    log_writer: Option<(Sender<String>, std::thread::JoinHandle<()>)>,
    startup: bool,
    error: Option<String>,
    status: String,
    busy: bool,
    root_hosts: bool,
    root_isolate: bool,
    maximum_selected: bool,
    root_info: Option<rooting::RootInfo>,
    root_status: Option<rooting::Verification>,
    root_backups: Vec<rooting::RootBackupInfo>,
    root_repair: bool,
    layout_initialized: bool,
    text_scale: f32,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    root: PathBuf,
}

impl Drop for App {
    fn drop(&mut self) {
        // Disconnect the only sender first. The writer drains queued lines
        // and closes its file before the window's state directory can go away.
        if let Some((sender, worker)) = self.log_writer.take() {
            drop(sender);
            let _ = worker.join();
        }
    }
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        let mut style = (*cc.egui_ctx.style_of(egui::Theme::Dark)).clone();
        style.visuals = egui::Visuals::dark();
        style.visuals.panel_fill = Color32::from_rgb(20, 25, 34);
        style.visuals.window_fill = Color32::from_rgb(25, 31, 42);
        style.visuals.selection.bg_fill = Color32::from_rgb(40, 96, 94);
        style.visuals.hyperlink_color = ACCENT;
        style.visuals.widgets.noninteractive.fg_stroke.color = Color32::from_rgb(219, 227, 238);
        style.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(43, 53, 69);
        style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(55, 68, 85);
        style.visuals.widgets.inactive.fg_stroke.color = Color32::from_rgb(227, 233, 243);
        style.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(53, 72, 87);
        style.spacing.item_spacing = egui::vec2(10.0, 8.0);
        style.spacing.icon_width = 17.0;
        style.spacing.icon_width_inner = 11.0;
        style.spacing.button_padding = egui::vec2(14.0, 9.0);
        style.wrap_mode = Some(egui::TextWrapMode::Wrap);
        style
            .text_styles
            .insert(egui::TextStyle::Small, egui::FontId::proportional(13.0));
        style
            .text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(15.0));
        style
            .text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(15.0));
        style
            .text_styles
            .insert(egui::TextStyle::Heading, egui::FontId::proportional(27.0));
        cc.egui_ctx.set_style_of(egui::Theme::Dark, style);
        let mut app = Self::blank(platform::state_dir());
        // Keep changes disabled until the saved installation is revalidated.
        if let Ok(bytes) = std::fs::read(app.root.join("ui-preferences.json"))
            && let Ok(saved) = serde_json::from_slice::<Preferences>(&bytes)
        {
            app.instance = saved.instance;
            if let Some(instances) = saved.instances {
                app.instances = instances;
                app.selection_initialized = true;
            }
            app.install_path = saved.install_path;
            app.conf_path = saved.conf_path;
            app.text_scale = saved.text_scale.clamp(1.0, 2.0);
            app.tab = saved.tab;
            cc.egui_ctx.set_zoom_factor(app.text_scale);
        }
        app.scan(&cc.egui_ctx);
        app
    }
    fn blank(root: PathBuf) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tab: Tab::Overview,
            snapshot: None,
            instance: String::new(),
            instances: BTreeSet::new(),
            selection_initialized: false,
            instance_filter: String::new(),
            install_path: String::new(),
            conf_path: String::new(),
            options: HostOptions::default(),
            plan: None,
            applied: None,
            scroll_to_preview: false,
            packages: vec![],
            package_counts: Default::default(),
            scans: vec![],
            batch_plan: None,
            batch_report: None,
            start_offline: true,
            queue_control: None,
            selected: BTreeSet::new(),
            animations: true,
            report: None,
            backups: vec![],
            delete_backup: None,
            restore_backup: None,
            backup_warning: None,
            saved_file: None,
            logs: VecDeque::new(),
            log_writer: None,
            startup: true,
            error: None,
            status: "Finding BlueStacks…".into(),
            busy: false,
            root_hosts: false,
            root_isolate: false,
            maximum_selected: false,
            root_info: None,
            root_status: None,
            root_backups: Vec::new(),
            root_repair: false,
            layout_initialized: false,
            text_scale: 1.0,
            tx,
            rx,
            root,
        }
    }
    fn save_preferences(&self) {
        let prefs = Preferences {
            instance: self.instance.clone(),
            install_path: self.install_path.clone(),
            conf_path: self.conf_path.clone(),
            text_scale: self.text_scale,
            tab: self.tab,
            instances: Some(self.instances.clone()),
        };
        if std::fs::create_dir_all(&self.root).is_ok()
            && let Ok(bytes) = serde_json::to_vec_pretty(&prefs)
        {
            let _ = platform::atomic_write(&self.root.join("ui-preferences.json"), &bytes);
        }
    }
    fn job(
        &mut self,
        ctx: &egui::Context,
        label: &str,
        f: impl FnOnce(Sender<Event>) -> Result<Reply> + Send + 'static,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.saved_file = None;
        self.error = None;
        self.status = label.into();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let install = self.install();
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(tx.clone())));
            let result = match result {
                Ok(r) => r.map_err(|e| format!("{e:#}")),
                Err(_) => Err(
                    "The operation stopped unexpectedly. Check Backups for a recovery journal."
                        .into(),
                ),
            };
            // A queue, host apply or root operation can start/stop players and
            // change allocations. Refresh off the UI thread, keeping the result
            // and reviewed selections intact when the snapshot is received.
            if matches!(
                &result,
                Ok(Reply::Applied(_)
                    | Reply::BatchApplied(_)
                    | Reply::Packages(_)
                    | Reply::Done(_)
                    | Reply::RootStatus(_))
                    | Err(_)
            ) && let Some(install) = install
                && let Ok(snapshot) = discovery::snapshot(install)
            {
                let _ = tx.send(Event::Refreshed(snapshot));
            }
            let _ = tx.send(Event::Finished(Box::new(result)));
            ctx.request_repaint();
        });
    }
    fn activity_writer(dir: PathBuf) -> (Sender<String>, std::thread::JoinHandle<()>) {
        use std::io::Write;
        let (tx, rx) = mpsc::channel::<String>();
        let worker = std::thread::spawn(move || {
            let mut output: Option<(String, std::fs::File)> = None;
            for line in rx {
                let date = chrono::Local::now().format("%Y-%m-%d").to_string();
                if output.as_ref().is_none_or(|(day, _)| day != &date) {
                    let _ = std::fs::create_dir_all(&dir);
                    output = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(dir.join(format!("{date}.log")))
                        .ok()
                        .map(|file| (date, file));
                }
                if let Some((_, file)) = &mut output
                    && writeln!(file, "{line}").is_err()
                {
                    output = None;
                }
            }
        });
        (tx, worker)
    }
    fn log(&mut self, text: String) {
        let text = format!("{}  {text}", chrono::Local::now().format("%H:%M:%S"));
        let (sender, _) = self
            .log_writer
            .get_or_insert_with(|| Self::activity_writer(self.root.join("logs")));
        let _ = sender.send(text.clone());
        if self.logs.len() >= 500 {
            self.logs.pop_front();
        }
        self.logs.push_back(text);
    }
    fn receive(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::BackupList(records) => self.backups = records,
                Event::Refreshed(snapshot) => self.snapshot = Some(snapshot),
                Event::Log(s) => {
                    if s.starts_with(backup_cleanup::WARNING_PREFIX) {
                        self.backup_warning = Some(s.clone());
                    }
                    if self.busy {
                        self.status = s.clone();
                    }
                    self.log(s)
                }
                Event::Finished(r) => {
                    self.busy = false;
                    self.queue_control = None;
                    match *r {
                        Ok(reply) => {
                            self.status = "Ready".into();
                            match reply {
                                Reply::Scanned(s) => {
                                    if !s.instances.iter().any(|i| i.name == self.instance) {
                                        self.instance = s
                                            .instances
                                            .iter()
                                            .find(|i| self.instances.contains(&i.name))
                                            .or_else(|| {
                                                s.instances.iter().find(|i| {
                                                    s.processes.iter().any(|p| {
                                                        p.instance.as_ref() == Some(&i.name)
                                                    })
                                                })
                                            })
                                            .or_else(|| s.instances.first())
                                            .map(|i| i.name.clone())
                                            .unwrap_or_default();
                                    }
                                    self.instances
                                        .retain(|name| s.instances.iter().any(|i| &i.name == name));
                                    if !self.selection_initialized {
                                        if !self.instance.is_empty() {
                                            self.instances.insert(self.instance.clone());
                                        }
                                        self.selection_initialized = true;
                                    }
                                    self.invalidate_android();
                                    self.install_path =
                                        s.installation.install_dir.to_string_lossy().into();
                                    self.conf_path =
                                        s.installation.data_dir.to_string_lossy().into();
                                    self.snapshot = Some(s);
                                    self.root_info = None;
                                    self.root_status = None;
                                    self.report = None;
                                    self.clear_preview();
                                    if self.tab == Tab::Backups {
                                        self.status = "Recovery copies loaded".into();
                                    }
                                    self.log("Installation inspected. No settings changed.".into());
                                }
                                Reply::Preview(p) => {
                                    let count = Self::change_count(&p);
                                    self.status = if !p.issues.is_empty() {
                                        format!(
                                            "{} ready; {} option(s) unavailable. Review the details before applying.",
                                            Self::changes(count),
                                            p.issues
                                                .iter()
                                                .map(|issue| issue.changes)
                                                .sum::<usize>()
                                        )
                                    } else if count == 0 {
                                        "Review complete. No changes needed.".into()
                                    } else {
                                        format!(
                                            "{} ready. Click Apply to make them.",
                                            Self::changes(count)
                                        )
                                    };
                                    self.log(format!(
                                        "Preview ready: {} operation(s)",
                                        p.operations.len()
                                    ));
                                    self.plan = Some(p);
                                    self.applied = None;
                                    self.scroll_to_preview = true;
                                }
                                Reply::Applied(report) => {
                                    self.status = report.summary();
                                    self.log(self.status.clone());
                                    self.plan = None;
                                    self.applied = Some(action_bar::AppliedChanges {
                                        report,
                                        time: chrono::Local::now().format("%H:%M").to_string(),
                                    });
                                    self.invalidate_android();
                                }
                                Reply::Packages(p) => {
                                    self.packages = self.aggregate_packages(&p);
                                    self.selected = self
                                        .packages
                                        .iter()
                                        .filter(|p| {
                                            (p.recommended || self.maximum_selected)
                                                && p.enabled <= 1
                                        })
                                        .map(|p| p.name.clone())
                                        .collect();
                                    self.scans = p;
                                    self.clear_preview();
                                    let connected =
                                        self.scans.iter().filter(|s| s.error.is_none()).count();
                                    self.status = format!(
                                        "{connected}/{} instances scanned. Select apps, then Review.",
                                        self.scans.len()
                                    );
                                }
                                Reply::BatchPreview(plan) => {
                                    self.status = format!(
                                        "{} ready across {}. Review each result below.",
                                        Self::changes(plan.change_count()),
                                        Self::instance_count(plan.entries.len())
                                    );
                                    self.batch_plan = Some(plan);
                                    self.scroll_to_preview = true;
                                }
                                Reply::BatchApplied(report) => {
                                    self.status = report.summary();
                                    self.log(self.status.clone());
                                    self.clear_preview();
                                    self.invalidate_android();
                                    self.batch_report = Some(report);
                                    self.scroll_to_preview = true;
                                }
                                Reply::Network(r) => {
                                    self.status =
                                        format!("Captured {} connections", r.connections.len());
                                    self.report = Some(r);
                                }
                                Reply::Saved(path) => {
                                    self.status = format!("Saved {}", path.display());
                                    self.log(self.status.clone());
                                    self.saved_file = Some(path);
                                }
                                Reply::Backups(b) => {
                                    if b.iter().all(|record| {
                                        record.problem.is_none()
                                            && record.can_delete
                                            && record.status != "Deleting"
                                    }) {
                                        self.backup_warning = None;
                                    }
                                    self.backups = b;
                                }
                                Reply::RootInfo(info) => self.root_info = Some(info),
                                Reply::RootStatus(status) => self.root_status = Some(status),
                                Reply::RootBackups(backups) => self.root_backups = backups,
                                Reply::Done(s) => {
                                    self.status = s.clone();
                                    self.log(s);
                                    self.clear_preview();
                                    self.invalidate_android();
                                    self.root_info = None;
                                }
                            }
                        }
                        Err(e) => {
                            self.root_status = None;
                            if self.snapshot.is_none() && self.tab != Tab::Backups {
                                self.tab = Tab::Overview;
                            }
                            self.log(format!("ERROR: {e}"));
                            self.status = "Action needs attention".into();
                            self.error = Some(e);
                        }
                    }
                }
            }
        }
    }
    fn scan(&mut self, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        let startup = std::mem::take(&mut self.startup);
        let load_backups = self.tab == Tab::Backups;
        self.clear_preview();
        self.invalidate_android();
        self.root_info = None;
        self.root_status = None;
        self.report = None;
        self.snapshot = None;
        let install = self.install_path.clone();
        let conf = self.conf_path.clone();
        let root = self.root.clone();
        self.job(ctx, "Looking for BlueStacks 5…", move |tx| {
            if startup
                && let Err(error) = backup_cleanup::prune(&root, |s| {
                    let _ = tx.send(Event::Log(s));
                })
            {
                let _ = tx.send(Event::Log(format!(
                    "{} {error:#}",
                    backup_cleanup::WARNING_PREFIX
                )));
            }
            if load_backups {
                let _ = tx.send(Event::BackupList(backup_cleanup::list(&root)?));
            }
            let i = (!install.trim().is_empty()).then(|| PathBuf::from(install.trim()));
            let c = (!conf.trim().is_empty()).then(|| PathBuf::from(conf.trim()));
            Ok(Reply::Scanned(discovery::snapshot(discovery::select(
                i.as_deref(),
                c.as_deref(),
            )?)?))
        });
    }
    fn install(&self) -> Option<Installation> {
        self.snapshot.as_ref().map(|s| s.installation.clone())
    }
    fn preview_host(&mut self, ctx: &egui::Context) {
        if let Some(snapshot) = self.snapshot.clone() {
            let instances = if self.tab == Tab::Cloud {
                vec![self.instance.clone()]
            } else {
                self.instances.iter().cloned().collect()
            };
            let options = self.host_options();
            self.job(
                ctx,
                "Preparing exact changes and checking files…",
                move |_| {
                    Ok(Reply::Preview(engine::host_plan_many(
                        &snapshot, &instances, &options,
                    )?))
                },
            );
        }
    }
    fn heading(ui: &mut egui::Ui, title: &str, subtitle: &str) {
        let compact =
            ui.ctx().content_rect().width() < 930.0 && ui.ctx().content_rect().height() < 340.0;
        if compact {
            // The compact navigation already names the page. Preserve room for
            // instance selection and settings at 200% text in a short window.
            ui.label(RichText::new(subtitle).small().color(MUTED));
        } else {
            ui.heading(title);
            ui.label(RichText::new(subtitle).color(MUTED));
        }
        ui.add_space(if compact { 6.0 } else { 14.0 });
    }
    fn overview(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        Self::heading(
            ui,
            "Overview",
            "Clean up BlueStacks 5 and keep your games, saves and installed apps.",
        );
        let mut next = None;
        let mut start = false;
        let mut stop = false;
        let mut refresh = false;
        if let Some(s) = &self.snapshot {
            egui::Frame::group(ui.style())
                .fill(Color32::from_rgb(25, 43, 49))
                .inner_margin(16.0).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(format!("BlueStacks {}  ·  {} found", s.installation.version, Self::instance_count(s.instances.len()))).color(ACCENT).strong());
                    ui.heading("Start with recommended cleanup");
                    ui.label("Skip the Store on startup, reduce ads and usage reporting, and stop automatic game downloads. You can change the selection before applying.");
                    ui.horizontal_wrapped(|ui| {
                        if ui.add_enabled(!s.instances.is_empty(), egui::Button::new("Choose cleanup options").fill(Color32::from_rgb(35,100,91))).clicked() {
                            next = Some(Tab::Host);
                        }
                        if ui.button("View backups").clicked() { next = Some(Tab::Backups); }
                    });
                });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.strong("Shared settings at last scan");
                refresh = ui.small_button("Check again").clicked();
            });
            ui.label(RichText::new("BlueStacks can reset some switches at startup. Check again after a restart to see what changed.").small().color(MUTED));
            for group in &s.shared_settings {
                let on = group.enabled.len();
                let total = group.disabled + on;
                let (label, color) = if !group.unrecognized.is_empty() {
                    (
                        format!("{on} on, {} unknown", group.unrecognized.len()),
                        Color32::from_rgb(244, 204, 128),
                    )
                } else if total == 0 {
                    ("Unavailable".to_owned(), MUTED)
                } else if on == 0 {
                    ("Off".to_owned(), ACCENT)
                } else if total == 1 {
                    ("On".to_owned(), Color32::from_rgb(244, 204, 128))
                } else {
                    (
                        format!("{on} of {total} switches on"),
                        Color32::from_rgb(244, 204, 128),
                    )
                };
                let title = format!("{}  ·  {label}", group.group);
                if on == 0 && group.unrecognized.is_empty() {
                    ui.colored_label(color, title);
                } else {
                    egui::CollapsingHeader::new(RichText::new(title).color(color))
                        .id_salt(&group.group)
                        .show(ui, |ui| {
                            for key in &group.enabled {
                                ui.monospace(key);
                            }
                            for key in &group.unrecognized {
                                ui.label(format!("Unrecognized value in {key}"));
                            }
                        });
                }
            }
            ui.add_space(6.0);
            ui.label("Review shows what will change. Save your game before applying PC changes that close BlueStacks.");
            ui.label(
                RichText::new("Basic cleanup works without root or Android Debug Bridge (ADB).")
                    .color(MUTED),
            );
            ui.add_space(8.0);
            ui.separator();
            if let Some(i) = s.instances.iter().find(|i| i.name == self.instance) {
                let running = s
                    .processes
                    .iter()
                    .any(|p| p.instance.as_ref() == Some(&i.name));
                ui.strong(format!("{}  ·  {}", i.display_name, i.name));
                ui.horizontal_wrapped(|ui| {
                    start = ui
                        .add_enabled(
                            !running,
                            egui::Button::new(if running {
                                "Already running"
                            } else {
                                "Start this instance"
                            }),
                        )
                        .clicked();
                    stop = ui
                        .button("Stop all BlueStacks windows")
                        .on_hover_text(
                            "Closes the player, manager and companion apps. Save your work first.",
                        )
                        .clicked();
                });
            } else {
                ui.label("Create an instance in BlueStacks Multi-instance Manager, then refresh.");
            }
            ui.add_space(8.0);
            egui::CollapsingHeader::new("Installation details").show(ui, |ui| {
                ui.label(format!(
                    "Program folder  {}",
                    s.installation.install_dir.display()
                ));
                ui.label(format!(
                    "Data folder  {}",
                    s.installation.data_dir.display()
                ));
                ui.label(format!(
                    "PC  ·  {} threads  ·  {} GB RAM",
                    s.cpu_count,
                    s.ram_mb / 1024
                ));
                for p in &s.processes {
                    ui.label(format!(
                        "{}  ·  PID {}  ·  {} MB  ·  {}",
                        p.name,
                        p.pid,
                        p.memory_mb,
                        p.instance
                            .as_deref()
                            .unwrap_or("helper or unknown instance")
                    ));
                }
            });
        } else if self.busy {
            ui.spinner();
            ui.label("Looking for BlueStacks 5…");
        } else {
            ui.label("Check that BlueStacks 5 is installed, or enter your folders below.");
        }
        if refresh {
            self.scan(ctx);
        } else if let Some(tab) = next {
            self.choose_tab(tab, ctx);
        } else if start && let Some(install) = self.install() {
            let name = self.instance.clone();
            self.job(ctx, "Starting BlueStacks…", move |_| {
                discovery::launch(&install, &name)?;
                Ok(Reply::Done("BlueStacks is starting. Wait for the Android home screen before scanning apps.".into()))
            });
        } else if stop && let Some(install) = self.install() {
            self.job(ctx, "Stopping BlueStacks and its companions…", move |tx| {
                rooting::stop_players(&install, &mut |line| {
                    let _ = tx.send(Event::Log(line));
                })?;
                Ok(Reply::Done(
                    "BlueStacks and its companions are stopped.".into(),
                ))
            });
        }
        if ui.small_button("Find BlueStacks again").clicked() {
            self.install_path.clear();
            self.conf_path.clear();
            self.scan(ctx);
        }
        egui::CollapsingHeader::new("Custom installation folders").show(ui, |ui| {
            ui.label("Program folder containing HD-Player.exe");
            ui.add(egui::TextEdit::singleline(&mut self.install_path).desired_width(f32::INFINITY));
            ui.label("Data folder containing bluestacks.conf");
            ui.add(egui::TextEdit::singleline(&mut self.conf_path).desired_width(f32::INFINITY));
            if ui.button("Check these folders").clicked() {
                self.scan(ctx);
            }
        });
    }
    fn cloud(&mut self, ui: &mut egui::Ui) {
        Self::heading(
            ui,
            "BlueStacks X",
            "Remove optional cloud apps from this PC. The local App Player, games and saves stay installed.",
        );
        let mut changed = false;
        egui::Frame::group(ui.style()).inner_margin(16.0).show(ui, |ui| {
            changed |= ui.checkbox(&mut self.options.remove_x, "Remove BlueStacks X / Store").changed();
            ui.label(RichText::new("Removes its shortcuts and startup entries, and disables cloud, rewards and AI integrations.").color(MUTED));
            ui.add_space(6.0);
            changed |= ui.checkbox(&mut self.options.remove_services, "Remove the BlueStacks Services companion").changed();
            ui.label(RichText::new("The emulator keeps the system services and drivers it needs to run.").color(MUTED));
        });
        if changed {
            self.maximum_selected = false;
            self.clear_preview();
        }
        ui.add_space(12.0);
        ui.strong("Where the files go");
        ui.label("The original folders stay on the same drive as recovery copies. You can restore them from Backups & restore. Updates may reinstall these apps.");
        self.preview_details(ui);
    }
    fn network(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        Self::heading(
            ui,
            "BlueStacks network controls",
            "Target BlueStacks advertising and launcher traffic while keeping app services available.",
        );
        ui.horizontal_wrapped(|ui| {
            if ui.button("Capture network snapshot").clicked()
                && let Some(install) = self.install()
            {
                self.job(
                    ctx,
                    "Reading BlueStacks TCP connections and domains…",
                    move |_| Ok(Reply::Network(network::report(&install)?)),
                );
            }
            if ui
                .add_enabled(
                    self.report.is_some(),
                    egui::Button::new("Save this snapshot"),
                )
                .clicked()
                && let Some(report) = self.report.clone()
            {
                let root = self.root.clone();
                self.job(ctx, "Saving network report…", move |_| {
                    Ok(Reply::Saved(network::export_report(&report, &root)?))
                });
            }
        });
        if let Some(r) = &self.report {
            let time = chrono::DateTime::parse_from_rfc3339(&r.sampled_at)
                .map(|dt| {
                    dt.with_timezone(&chrono::Local)
                        .format("%H:%M:%S")
                        .to_string()
                })
                .unwrap_or_else(|_| r.sampled_at.clone());
            ui.strong(format!("{} TCP connections at {time}", r.connections.len()));
            if !r.connections.is_empty() {
                ui.horizontal(|ui| {
                    ui.monospace("Process ID");
                    ui.monospace("Remote address and port");
                });
                let row_height = ui.text_style_height(&egui::TextStyle::Monospace);
                egui::ScrollArea::both()
                    .id_salt("connections")
                    .max_height(172.0)
                    .auto_shrink([false, true])
                    .show_rows(ui, row_height, r.connections.len(), |ui, rows| {
                        for c in &r.connections[rows] {
                            let address = if c.remote_ip.contains(':') {
                                format!("[{}]", c.remote_ip)
                            } else {
                                c.remote_ip.clone()
                            };
                            let row = format!("{:<12}{address}:{}", c.pid, c.remote_port);
                            ui.add(egui::Label::new(RichText::new(row).monospace()).extend());
                        }
                    });
            }
            ui.label(RichText::new(&r.explanation).small().color(MUTED));
            egui::CollapsingHeader::new("Domains in recent BlueStacks logs").show(ui, |ui| {
                for d in &r.log_domains {
                    ui.monospace(d);
                }
            });
        }
        ui.add_space(12.0);
        ui.strong("BlueStacks advertising endpoints");
        for domain in network::DOMAINS {
            ui.monospace(*domain);
        }
        ui.label(RichText::new("These are the only hostnames on the blocklist. Google Play, Google services and game domains remain allowed. Enable the PC option under Debloat & tune, or use the per-instance option below.").color(MUTED));
        ui.add_space(16.0);
        ui.separator();
        ui.strong("Advanced Android filtering (KernelSU or Magisk root required)");
        ui.label(
            RichText::new(
                "KernelSU: grant Shell root in its Manager and keep Magic Mount-rs enabled.",
            )
            .color(MUTED),
        );
        if ui
            .checkbox(
                &mut self.root_hosts,
                "Block these BlueStacks ad endpoints inside this instance",
            )
            .changed()
        {
            self.plan = None;
            self.applied = None;
        }
        if ui
            .checkbox(
                &mut self.root_isolate,
                "Block the BlueStacks launcher's Internet access",
            )
            .changed()
        {
            self.plan = None;
            self.applied = None;
        }
        ui.label(RichText::new("Launcher isolation blocks new online recommendations, including the home screen's 'Popular games to play' row, and the launcher's search and store connections. Cached tiles may remain visible. Games and Google Play keep their own network access. Restart Android to refresh the launcher and activate hosts filtering; removing the hosts overlay also requires a restart.").color(MUTED));
        self.preview_details(ui);
    }
    fn preview_details(&mut self, ui: &mut egui::Ui) {
        if self.tab == Tab::Android {
            self.android_results(ui);
        }
        if let Some(applied) = &self.applied
            && !applied.report.issues.is_empty()
        {
            ui.group(|ui| {
                ui.strong("Some options need attention");
                ui.label("Successful independent changes remain applied. Review again to retry the remaining options.");
                egui::ScrollArea::vertical().id_salt("apply_issues").max_height(150.0).show(ui, |ui| {
                    for issue in &applied.report.issues {
                        ui.add(egui::Label::new(RichText::new(format!("{}: {}", issue.label, issue.error)).color(Color32::from_rgb(244, 204, 128))).wrap());
                    }
                });
            });
        }
        if let Some(plan) = &self.plan {
            ui.add_space(14.0);
            ui.separator();
            let heading = ui.strong(format!(
                "Review: {} pending",
                Self::changes(Self::change_count(plan))
            ));
            if self.scroll_to_preview {
                heading.scroll_to_me(Some(egui::Align::Min));
                self.scroll_to_preview = false;
            }
            if !plan.operations.is_empty() {
                if self.needs_adb_setup() {
                    ui.label("Enable local access for Android tools only. Your cleanup choices will stay separate.");
                } else if plan.requires_shutdown() {
                    ui.label("Save your game first. Apply closes all BlueStacks windows and saves a recovery copy.");
                }
            }
            if !plan.issues.is_empty() {
                ui.strong("Unavailable options will be skipped; other changes can still apply.");
                for issue in &plan.issues {
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("{}: {}", issue.label, issue.error))
                                .color(Color32::from_rgb(244, 204, 128)),
                        )
                        .wrap(),
                    );
                }
            }
            for (index, op) in plan.operations.iter().enumerate() {
                let title = match &op.target {
                    Target::Directory { path, .. } => format!(
                        "Move {} to recovery",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ),
                    Target::RegistryTree { key, .. } => format!(
                        "Remove registration for {}",
                        key.rsplit('\\').next().unwrap_or(key)
                    ),
                    _ => op.label.clone(),
                };
                egui::CollapsingHeader::new(RichText::new(title).color(ACCENT))
                    .id_salt(("change", &op.label, index))
                    .show(ui, |ui| match &op.target {
                        Target::Config { edits, .. } => {
                            for edit in edits {
                                ui.monospace(format!(
                                    "{}   {} → {}",
                                    edit.key, edit.before, edit.after
                                ));
                            }
                        }
                        Target::File { path } | Target::Directory { path, .. } => {
                            ui.monospace(path.display().to_string());
                        }
                        Target::RegistryTree { key, .. } => {
                            ui.monospace(key);
                        }
                        Target::ScheduledHelper { helper, .. } => {
                            ui.monospace("BlueStacksHelper_nxt");
                            ui.monospace(helper.display().to_string());
                            ui.label("Enabled → Paused");
                        }
                        Target::Registry(reg) => {
                            ui.monospace(format!("{}\\{}", reg.key, reg.name));
                        }
                        Target::RootModule => {
                            ui.label("Android network settings for this instance");
                        }
                        Target::Package { name } | Target::Setting { name } => {
                            ui.monospace(name);
                        }
                    });
            }
            for note in &plan.notes {
                ui.label(RichText::new(note).small().color(MUTED));
            }
        }
    }
}
impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.render(ui);
    }
}
pub fn run() -> Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1120.0, 820.0])
            .with_min_inner_size([300.0, 260.0])
            .with_clamp_size_to_monitor_size(true),
        ..Default::default()
    };
    eframe::run_native(
        concat!("BlueStacks Debloat ", env!("CARGO_PKG_VERSION")),
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
    .map_err(|e| anyhow::anyhow!(e.to_string()))
    .context("Start native desktop window")
}
