use super::*;
impl App {
    pub(super) fn host_options(&self) -> HostOptions {
        match self.tab {
            Tab::Android => HostOptions {
                enable_adb: true,
                ..HostOptions::empty()
            },
            Tab::Cloud => HostOptions {
                remove_x: self.options.remove_x,
                remove_services: self.options.remove_services,
                ..HostOptions::empty()
            },
            _ => self.options.clone(),
        }
    }

    fn recommended(&mut self) {
        self.options = HostOptions::default();
        self.maximum_selected = false;
        self.root_hosts = false;
        self.root_isolate = false;
        self.animations = true;
        self.selected = self
            .packages
            .iter()
            .filter(|p| p.recommended && p.enabled <= 1)
            .map(|p| p.name.clone())
            .collect();
        self.clear_preview();
    }
    fn maximum(&mut self) {
        self.options = HostOptions::maximum();
        self.maximum_selected = true;
        self.animations = true;
        self.root_hosts = true;
        self.root_isolate = true;
        self.selected = self
            .packages
            .iter()
            .filter(|p| p.enabled <= 1)
            .map(|p| p.name.clone())
            .collect();
        self.clear_preview();
        self.status =
            "Maximum selected. CPU cores and RAM are preserved. Review each stage before applying."
                .into();
    }
    fn host_primary(&mut self, ui: &mut egui::Ui) {
        ui.strong("Ads and recommendations");
        if self.options.remove_x {
            ui.label(RichText::new("Store startup will stop with Store removal.").color(ACCENT));
        } else {
            ui.checkbox(
                &mut self.options.skip_store,
                "Skip the BlueStacks Store on startup",
            );
        }
        ui.checkbox(
            &mut self.options.ads,
            "Reduce BlueStacks ads and startup banners",
        );
        ui.label(
            RichText::new("In-game ad preferences apply only to the instances you checked.")
                .small()
                .color(MUTED),
        );
        ui.checkbox(
            &mut self.options.hide_title_bar_offers,
            "Hide title bar offers (player edit)",
        );
        ui.label(RichText::new("Hides downloaded shortcuts such as Play & Win and Get Prime. Edits HD-Player.exe for all instances and changes its digital signature. Undo in Backups & restore.").small().color(MUTED));
        ui.checkbox(
            &mut self.options.telemetry,
            "Reduce BlueStacks usage reporting",
        );
        ui.checkbox(
            &mut self.options.smart_downloads,
            "Stop automatic game downloads",
        );
        ui.add_space(6.0);
        ui.strong("Cloud apps and services");
        ui.checkbox(
            &mut self.options.cloud,
            "Disable cloud, rewards and AI integrations",
        );
        ui.checkbox(&mut self.options.remove_x, "Remove BlueStacks X / Store");
        ui.checkbox(
            &mut self.options.remove_services,
            "Remove the cloud Services companion",
        );
        ui.checkbox(
            &mut self.options.keep_features,
            "Keep these choices after restart (player patch)",
        );
        ui.label(RichText::new("Stops BlueStacks' online configuration refresh from resetting feature flags. Included in Maximum; reversible from Backups.").small().color(MUTED));
    }
    fn host_tuning(&mut self, ui: &mut egui::Ui) {
        ui.strong("Selected instances");
        ui.checkbox(&mut self.options.quiet, "Turn off notifications");
        ui.checkbox(
            &mut self.options.high_fps,
            "Enable up to 240 FPS and disable VSync",
        );
        ui.label(RichText::new("A higher limit can increase power use. Games and the display determine the frame rate you actually get.").small().color(MUTED));
        ui.collapsing("Change CPU and RAM limits", |ui| {
            ui.label(
                "These limits apply to each selected instance. Maximum keeps the original values.",
            );
            let presets = [
                (Performance::Keep, "Keep current CPU and RAM"),
                (Performance::Balanced, "Balanced · up to 4 cores / 4 GB"),
                (Performance::Gaming, "Gaming · up to 8 cores / 8 GB"),
                (Performance::LowMemory, "Low memory · up to 2 cores / 2 GB"),
            ];
            for (value, label) in presets {
                ui.radio_value(&mut self.options.performance, value, label);
            }
        });
        ui.add_space(12.0);
        ui.strong("Windows and connected apps");
        ui.checkbox(
            &mut self.options.disable_discord,
            "Stop sharing game activity with Discord",
        );
        ui.checkbox(
            &mut self.options.no_desktop_shortcuts,
            "Stop new desktop shortcuts",
        );
        ui.label(
            RichText::new("Applies to future installs. Existing shortcuts stay in place.")
                .small()
                .color(MUTED),
        );
        ui.checkbox(
            &mut self.options.pause_helper,
            "Pause the scheduled BlueStacks helper",
        );
        ui.label(
            RichText::new("Manual option. This can also pause maintenance checks. Restore the change to resume them.")
                .small()
                .color(MUTED),
        );
        ui.checkbox(&mut self.options.gpu, "Prefer the high-performance GPU");
        ui.checkbox(
            &mut self.options.enable_adb,
            "Enable local Android tools (ADB)",
        );
        ui.checkbox(
            &mut self.options.hosts,
            "Block BlueStacks ad endpoints on this PC",
        );
        ui.label(
            RichText::new("Only BlueStacks hostnames are included. Review them on Network.")
                .small()
                .color(MUTED),
        );
    }
    pub(super) fn host(&mut self, ui: &mut egui::Ui) {
        Self::heading(
            ui,
            "Debloat & tune",
            "Recommended reduces ads and opens the home screen first. Review the changes before applying.",
        );
        self.instance_selection(ui);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(
                    egui::Button::new("Recommended")
                        .selected(self.options == HostOptions::default()),
                )
                .clicked()
            {
                self.recommended();
            }
            if ui
                .add(egui::Button::new("Maximum debloat").selected(self.maximum_selected))
                .clicked()
            {
                self.maximum();
            }
            if ui.button("Clear options").clicked() {
                self.recommended();
                self.options = HostOptions::empty();
                self.selected.clear();
                self.animations = false;
            }
        });
        if self.maximum_selected && self.options.performance == Performance::Keep {
            egui::Frame::group(ui.style()).inner_margin(12.0).show(ui,|ui|{
            ui.strong("Maximum keeps your CPU and RAM settings");
            ui.label("Also selects cloud removal, a 240 FPS limit, local ADB, ad filtering, Discord activity and shortcut cleanup. Two reversible player edits hide title bar offers and keep your choices after restart.");
            ui.label(RichText::new("Review Android apps and Network separately. Android network filters need KernelSU or Magisk.").color(MUTED));
        });
        }
        ui.add_space(10.0);
        let before = self.options.clone();
        if ui.available_width() >= 730.0 {
            ui.columns(2, |columns| {
                self.host_primary(&mut columns[0]);
                self.host_tuning(&mut columns[1]);
            });
        } else {
            self.host_primary(ui);
            ui.add_space(12.0);
            self.host_tuning(ui);
        }
        ui.collapsing("Advanced player patch",|ui|{ui.checkbox(&mut self.options.patch,"Patch system-disk integrity checks");ui.label(RichText::new("The Root tab handles this automatically when rooting. It affects all instances and changes the player's signature. It is not a performance tweak.").small().color(MUTED));});
        if before != self.options {
            self.maximum_selected = false;
            self.clear_preview();
        }
        ui.add_space(12.0);
        self.preview_details(ui);
    }
}
