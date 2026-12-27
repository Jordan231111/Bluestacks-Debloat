use super::*;
pub(super) const TABS: &[(Tab, &str)] = &[
    (Tab::Overview, "Overview"),
    (Tab::Host, "Debloat & tune"),
    (Tab::Android, "Android apps"),
    (Tab::Cloud, "BlueStacks X"),
    (Tab::Network, "Network"),
    (Tab::Root, "Root BlueStacks"),
    (Tab::Backups, "Backups & restore"),
];

// InnerSize uses zoomed egui points. A saved text preference should enlarge
// the content without also growing the window beyond the Windows work area.
pub(super) fn initial_size(monitor: egui::Vec2, zoom: f32) -> egui::Vec2 {
    let margin = egui::vec2(32.0, 90.0) / zoom;
    (egui::vec2(1120.0, 820.0) / zoom)
        .min(monitor - margin)
        .max(egui::vec2(300.0, 260.0))
}
impl App {
    fn text_size_picker(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, compact: bool) {
        egui::ComboBox::from_id_salt("text_size")
            .selected_text(format!(
                "{}{}%",
                if compact { "" } else { "Text " },
                (self.text_scale * 100.0).round()
            ))
            .width(if compact { 80.0 } else { 100.0 })
            .show_ui(ui, |ui| {
                for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
                    if ui
                        .selectable_value(
                            &mut self.text_scale,
                            scale,
                            format!("{}%", (scale * 100.0) as u32),
                        )
                        .changed()
                    {
                        ctx.set_zoom_factor(scale);
                    }
                }
            })
            .response
            .on_hover_text("Text size");
    }
    pub(super) fn choose_tab(&mut self, tab: Tab, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        if self.tab != tab {
            self.saved_file = None;
            self.delete_backup = None;
            self.restore_backup = None;
            self.status = "Ready".into();
            self.clear_preview();
            self.error = None;
        }
        self.tab = tab;
        if tab == Tab::Backups {
            let root = self.root.clone();
            self.job(ctx, "Reading backups…", move |_| {
                Ok(Reply::Backups(backup_cleanup::list(&root)?))
            });
        }
    }
    fn instance_picker(&mut self, ui: &mut egui::Ui) {
        let old = self.instance.clone();
        egui::ComboBox::from_id_salt("instance")
            .width(ui.available_width().min(190.0))
            .selected_text(if self.instance.is_empty() {
                "Select an instance"
            } else {
                &self.instance
            })
            .show_ui(ui, |ui| {
                if let Some(s) = &self.snapshot {
                    for i in &s.instances {
                        ui.selectable_value(
                            &mut self.instance,
                            i.name.clone(),
                            format!("{} · {}", i.name, i.display_name),
                        );
                    }
                }
            });
        if old != self.instance {
            self.clear_preview();
            self.error = None;
            // Single-instance tools do not change the independent Android scan
            // and package choices for the multi-instance cleanup selection.
            self.root_info = None;
            self.root_status = None;
            self.root_repair = false;
        }
    }
    pub(super) fn render(&mut self, ui: &mut egui::Ui) {
        let context = ui.ctx().clone();
        let ctx = &context;
        self.receive();
        if ctx.input(|i| i.viewport().close_requested()) && !self.busy {
            self.save_preferences();
        }
        if !self.layout_initialized
            && let Some(m) = ctx.input(|i| i.viewport().monitor_size)
        {
            let size = initial_size(m, self.text_scale);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
            self.layout_initialized = true;
        }
        if self.busy {
            ctx.request_repaint_after(Duration::from_millis(100));
            if ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
        }
        let narrow = ctx.content_rect().width() < 930.0;
        let short = ctx.content_rect().height() < 360.0;
        egui::Panel::top("top").show(ui, |ui| {
            if !short || !narrow {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("B")
                            .size(if narrow { 22.0 } else { 26.0 })
                            .strong()
                            .color(ACCENT),
                    );
                    ui.label(
                        RichText::new("BlueStacks Debloat")
                            .size(if narrow { 18.0 } else { 21.0 })
                            .strong(),
                    );
                    ui.label(
                        RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                            .small()
                            .color(MUTED),
                    );
                    if platform::is_admin() {
                        if !narrow {
                            ui.label(RichText::new("Administrator").small().color(ACCENT));
                        }
                    } else if ui
                        .add_enabled(!self.busy, egui::Button::new("Restart as administrator"))
                        .clicked()
                    {
                        self.save_preferences();
                        match platform::elevate() {
                            Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                            Err(e) => self.error = Some(e.to_string()),
                        }
                    }
                    if !narrow {
                        self.text_size_picker(ui, ctx, false);
                    }
                });
            }
            if narrow {
                ui.add_enabled_ui(!self.busy, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let mut next = self.tab;
                        egui::ComboBox::from_id_salt("compact_nav")
                            .width(ui.available_width().min(120.0))
                            .selected_text(TABS.iter().find(|(t, _)| *t == self.tab).unwrap().1)
                            .show_ui(ui, |ui| {
                                for &(tab, label) in TABS {
                                    ui.selectable_value(&mut next, tab, label);
                                }
                            });
                        if next != self.tab {
                            self.choose_tab(next, ctx);
                        }
                        self.text_size_picker(ui, ctx, true);
                        if !short && matches!(self.tab, Tab::Host | Tab::Android) {
                            ui.label(
                                RichText::new(format!("{} selected", self.instances.len())).small(),
                            );
                        } else if matches!(self.tab, Tab::Network | Tab::Overview | Tab::Root) {
                            self.instance_picker(ui);
                        }
                    });
                });
            }
        });
        // Reserve the action bar before logs/content so neither can push it off-screen.
        let workflow = self.has_review_actions();
        let mut review_action = None;
        if workflow {
            egui::Panel::bottom("review_actions")
                .frame(
                    egui::Frame::new()
                        .fill(Color32::from_rgb(25, 39, 44))
                        .inner_margin(10.0),
                )
                .show(ui, |ui| review_action = self.action_bar(ui));
        }
        if !workflow || ctx.content_rect().height() >= 420.0 {
            egui::Panel::bottom("status").show(ui, |ui| {
                if !workflow {
                    ui.horizontal_wrapped(|ui| {
                        if self.busy {
                            ui.spinner();
                        } else {
                            let (rect, _) = ui
                                .allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                            ui.painter().circle_filled(rect.center(), 3.0, ACCENT);
                        }
                        ui.add(egui::Label::new(&self.status).wrap().truncate());
                    });
                }
                egui::CollapsingHeader::new("Activity and details").show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(110.0)
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            for l in &self.logs {
                                ui.add(egui::Label::new(RichText::new(l).monospace()).wrap());
                            }
                        });
                });
            });
        }
        if !narrow {
            egui::Panel::left("navigation")
                .exact_size(214.0)
                .resizable(false)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.add_enabled_ui(!self.busy, |ui| {
                            ui.add_space(12.0);
                            for &(tab, label) in TABS {
                                if ui
                                    .add_sized(
                                        [190.0, 36.0],
                                        egui::Button::new(label).selected(self.tab == tab),
                                    )
                                    .clicked()
                                {
                                    self.choose_tab(tab, ctx);
                                }
                            }
                            ui.add_space(20.0);
                            if matches!(self.tab, Tab::Host | Tab::Android) {
                                ui.label(
                                    RichText::new("DEBLOAT SELECTION").size(11.0).color(MUTED),
                                );
                                ui.strong(format!(
                                    "{} selected",
                                    Self::instance_count(self.instances.len())
                                ));
                                ui.label(
                                    RichText::new("Choose instances on this page.")
                                        .small()
                                        .color(MUTED),
                                );
                            } else if !matches!(self.tab, Tab::Cloud | Tab::Backups) {
                                ui.label(RichText::new("ANDROID INSTANCE").size(11.0).color(MUTED));
                                self.instance_picker(ui);
                            }
                            if matches!(self.tab, Tab::Network | Tab::Overview | Tab::Root)
                                && let Some(i) = self.snapshot.as_ref().and_then(|s| {
                                    s.instances.iter().find(|i| i.name == self.instance)
                                })
                            {
                                ui.label(
                                    RichText::new(format!("{} cores · {} MB", i.cpus, i.ram_mb))
                                        .small()
                                        .color(MUTED),
                                );
                            }
                            if ui.button("Refresh installation").clicked() {
                                self.root_info = None;
                                self.root_status = None;
                                self.scan(ctx);
                            }
                            if let Some(s) = &self.snapshot {
                                ui.label(
                                    RichText::new(format!("BlueStacks {}", s.installation.version))
                                        .small()
                                        .color(MUTED),
                                );
                                ui.label(
                                    RichText::new(if s.adb_enabled {
                                        "Android tools on"
                                    } else {
                                        "Android tools off"
                                    })
                                    .small()
                                    .color(if s.adb_enabled { ACCENT } else { MUTED }),
                                );
                            }
                        });
                    });
                });
        }
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(("page", self.tab))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_max_width(ui.available_width());
                    if let Some(path) = &self.saved_file {
                        let mut dismiss = false;
                        ui.horizontal_wrapped(|ui| {
                            ui.colored_label(ACCENT, format!("Saved {}",path.file_name().unwrap_or_default().to_string_lossy()));
                            if ui.small_button("Open folder").clicked() && let Some(dir) = path.parent()
                                && let Err(error) = platform::open_folder(dir) {
                                self.error = Some(format!("{error:#}"));
                            }
                            dismiss = ui.small_button("Dismiss").clicked();
                        });
                        if dismiss { self.saved_file = None; }
                    }
                    if self.backup_warning.is_some() {
                        egui::Frame::group(ui.style()).inner_margin(10.0).show(ui, |ui| {
                            ui.label(RichText::new("Backup cleanup needs attention").color(Color32::from_rgb(255, 196, 119)));
                            ui.label("A recovery point was kept because it needs inspection. Open Backups & restore for details.");
                            if ui.add_enabled(!self.busy, egui::Button::new("Inspect backups")).clicked() { self.choose_tab(Tab::Backups, ctx); }
                        });
                    }
                    if let Some(error) = self.error.clone() {
                        egui::Frame::group(ui.style())
                            .fill(Color32::from_rgb(67, 31, 36))
                            .inner_margin(10.0)
                            .show(ui, |ui| {
                                ui.strong("This action could not finish");
                                ui.label(error.lines().next().unwrap_or(&error));
                                ui.collapsing("Details", |ui| {
                                    ui.add(egui::Label::new(&error).wrap());
                                });
                                if ui.small_button("Dismiss").clicked() {
                                    self.error = None;
                                }
                            });
                        ui.add_space(10.0);
                    }
                    if self.snapshot.is_none() && !matches!(self.tab, Tab::Overview | Tab::Backups) {
                        ui.heading("Find BlueStacks 5");
                        ui.label("Open Overview to check the program and data folders.");
                        if ui.add_enabled(!self.busy, egui::Button::new("Open Overview")).clicked() {
                            self.choose_tab(Tab::Overview, ctx);
                        }
                        return;
                    }
                    ui.add_enabled_ui(!self.busy, |ui| match self.tab {
                        Tab::Overview => self.overview(ui, ctx),
                        Tab::Host => self.host(ui),
                        Tab::Android => self.android(ui, ctx),
                        Tab::Cloud => self.cloud(ui),
                        Tab::Network => self.network(ui, ctx),
                        Tab::Root => self.root_page(ui, ctx),
                        Tab::Backups => self.backups(ui, ctx),
                    });
                });
        });
        if let Some(action) = review_action {
            self.run_review_action(action, ctx);
        }
    }
}
