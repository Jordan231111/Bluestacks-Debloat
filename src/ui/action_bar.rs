use super::*;

#[derive(Clone, Copy)]
pub(super) enum ReviewAction {
    Review,
    Apply,
}

pub(super) struct AppliedChanges {
    pub report: transaction::ApplyReport,
    pub time: String,
}

impl App {
    pub(super) fn changes(count: usize) -> String {
        format!("{count} {}", if count == 1 { "change" } else { "changes" })
    }
    pub(super) fn instance_count(count: usize) -> String {
        format!(
            "{count} {}",
            if count == 1 { "instance" } else { "instances" }
        )
    }
    pub(super) fn has_review_actions(&self) -> bool {
        matches!(
            self.tab,
            Tab::Host | Tab::Cloud | Tab::Android | Tab::Network
        )
    }

    pub(super) fn change_count(plan: &Plan) -> usize {
        plan.operations
            .iter()
            .map(|operation| match &operation.target {
                Target::Config { edits, .. } => edits.len(),
                _ => 1,
            })
            .sum()
    }

    pub(super) fn clear_preview(&mut self) {
        self.plan = None;
        self.applied = None;
        self.scroll_to_preview = false;
        self.batch_plan = None;
        self.batch_report = None;
    }

    pub(super) fn review_blocker(&self) -> Option<&'static str> {
        let Some(snapshot) = &self.snapshot else {
            return Some("Open Overview to find BlueStacks 5.");
        };
        if matches!(self.tab, Tab::Host | Tab::Android) && self.instances.is_empty() {
            return Some("Select at least one instance.");
        }
        match self.tab {
            Tab::Host if self.options == HostOptions::empty() => {
                Some("Choose an option or use Recommended.")
            }
            Tab::Cloud if !self.options.remove_x && !self.options.remove_services => {
                Some("Select a cloud app to remove.")
            }
            Tab::Network if !self.root_hosts && !self.root_isolate => {
                Some("Choose a filter below to review Android changes.")
            }
            Tab::Network | Tab::Cloud if self.instance.is_empty() => {
                Some("Choose an Android instance first.")
            }
            Tab::Android if snapshot.adb_enabled && self.scans.is_empty() => {
                Some("Scan the selected instances first.")
            }
            Tab::Android
                if snapshot.adb_enabled && self.scans.iter().all(|s| s.error.is_some()) =>
            {
                Some("Check the scan errors and try again.")
            }
            Tab::Android
                if snapshot.adb_enabled && self.selected.is_empty() && !self.animations =>
            {
                Some("Choose an app or select shorter animations.")
            }
            _ => None,
        }
    }

    pub(super) fn needs_adb_setup(&self) -> bool {
        self.tab == Tab::Android && self.snapshot.as_ref().is_some_and(|s| !s.adb_enabled)
    }

    pub(super) fn action_bar(&mut self, ui: &mut egui::Ui) -> Option<ReviewAction> {
        let count = self
            .batch_plan
            .as_ref()
            .map(batch::BatchPlan::change_count)
            .or_else(|| self.plan.as_ref().map(Self::change_count));
        let blocked = self.review_blocker();
        let setup = self.needs_adb_setup();
        let can_apply = !self.busy
            && self.error.is_none()
            && count.is_some_and(|count| count > 0)
            && (self.batch_plan.is_some()
                || self.plan.as_ref().is_some_and(|p| {
                    p.guest.is_some() || self.snapshot.as_ref().is_some_and(|s| s.admin)
                }));
        let mut action = None;
        let (title, hint, color) = if self.busy {
            (
                self.status.clone(),
                "Please wait for verification to finish.",
                MUTED,
            )
        } else if self.error.is_some() {
            (
                "Action needs attention".into(),
                "Check the error details. Review again before applying.",
                Color32::from_rgb(255, 169, 157),
            )
        } else if let Some(report) = &self.batch_report {
            (
                report.summary(),
                "Each instance has its own result and recovery copy below.",
                if report.has_issues() {
                    Color32::from_rgb(244, 204, 128)
                } else {
                    ACCENT
                },
            )
        } else if let Some(count) = count {
            if count == 0 {
                let unavailable = self.batch_plan.as_ref().is_some_and(|b| {
                    b.entries.iter().any(|e| {
                        e.error.is_some() || e.plan.as_ref().is_some_and(|p| !p.issues.is_empty())
                    })
                }) || self
                    .plan
                    .as_ref()
                    .is_some_and(|plan| !plan.issues.is_empty());
                (
                    if unavailable {
                        "Selected options need attention"
                    } else {
                        "No changes needed"
                    }
                    .into(),
                    if unavailable {
                        "Review the unavailable options below. Nothing has been applied."
                    } else {
                        "Selected settings are already configured."
                    },
                    if unavailable {
                        Color32::from_rgb(244, 204, 128)
                    } else {
                        ACCENT
                    },
                )
            } else {
                let hint = if self.batch_plan.is_some() {
                    "Apply processes the ready Android instances one at a time. See unavailable instances below."
                } else if self
                    .plan
                    .as_ref()
                    .is_some_and(|p| p.guest.is_none() && !p.requires_shutdown())
                {
                    "Only the scheduled helper changes. BlueStacks can stay open."
                } else if self.plan.as_ref().is_some_and(|p| p.guest.is_none()) {
                    if self.snapshot.as_ref().is_some_and(|s| s.admin) {
                        "Apply automatically closes BlueStacks and its companions before making these changes."
                    } else {
                        "Review only. Restart as administrator to apply host changes."
                    }
                } else {
                    "Review only. Click Apply to change the selected Android instance."
                };
                (
                    format!(
                        "{} ready — not applied yet{}",
                        Self::changes(count),
                        self.plan
                            .as_ref()
                            .filter(|plan| !plan.issues.is_empty())
                            .map(|plan| format!(
                                "; {} unavailable",
                                plan.issues.iter().map(|issue| issue.changes).sum::<usize>()
                            ))
                            .unwrap_or_default()
                    ),
                    hint,
                    Color32::from_rgb(244, 204, 128),
                )
            }
        } else if let Some(applied) = &self.applied {
            (
                format!(
                    "{} at {}",
                    applied.report.summary().trim_end_matches('.'),
                    applied.time
                ),
                if applied.report.has_issues() {
                    "Successful changes remain applied. Open Activity for errors, then Review to retry the remaining options."
                } else if self.tab == Tab::Android {
                    "Local Android tools are ready. Scan your selected instances above."
                } else if applied.report.backup.is_none() {
                    "No files were changed and no new recovery copy was needed."
                } else {
                    "Recovery saved. Use Backups & restore to undo this operation."
                },
                if applied.report.has_issues() {
                    Color32::from_rgb(244, 204, 128)
                } else {
                    ACCENT
                },
            )
        } else if let Some(reason) = blocked {
            (
                reason.into(),
                "Review becomes available when the selection is ready.",
                MUTED,
            )
        } else if setup {
            (
                "Set up local Android tools".into(),
                "Review checks ADB settings only. Applying will close BlueStacks.",
                MUTED,
            )
        } else {
            (
                "Ready for review".into(),
                "Review shows the exact changes. Nothing is applied until you choose Apply.",
                MUTED,
            )
        };
        let compact = ui.available_width() < 480.0;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !self.busy && blocked.is_none(),
                    egui::Button::new(if compact { "1. Review" } else if setup { "1. Review ADB setup" } else { "1. Review changes" })
                        .min_size(egui::vec2(0.0, 40.0)),
                )
                .on_hover_text("Checks the current settings and shows what would change. Does not apply changes.")
                .clicked()
            {
                action = Some(ReviewAction::Review);
            }
            let label = if compact {
                "2. Apply".into()
            } else if let Some(count) = count.filter(|count| *count > 0) {
                format!("2. Apply {}", Self::changes(count))
            } else {
                "2. Apply changes".into()
            };
            if ui
                .add_enabled(
                    can_apply,
                    egui::Button::new(RichText::new(label).strong())
                        .fill(Color32::from_rgb(35, 100, 91))
                        .min_size(egui::vec2(0.0, 40.0)),
                )
                .on_disabled_hover_text("Review your selections first. Host changes also require administrator access.")
                .clicked()
            {
                action = Some(ReviewAction::Apply);
            }
            if !self.busy && let Some(applied) = &self.applied
                && let Some(backup) = &applied.report.backup
                && ui.small_button("Open recovery copy").clicked()
                && let Err(error) = platform::open_folder(backup)
            {
                self.error = Some(format!("{error:#}"));
            }
        });
        if self.busy
            && let Some(control) = &self.queue_control
        {
            if control.cancelled() {
                ui.label("Stopping after this instance…");
            } else if ui.button("Stop after current instance").clicked() {
                control.cancel();
            }
        }
        if self.busy {
            ui.add(egui::Label::new(RichText::new(title).strong().color(color)).truncate());
        } else {
            ui.label(RichText::new(title).strong().color(color));
        }
        // At very short logical heights, keep both actions visible above all else.
        if ui.ctx().content_rect().height() >= 340.0 {
            ui.label(RichText::new(hint).small().color(MUTED));
        }
        action
    }

    pub(super) fn run_review_action(&mut self, action: ReviewAction, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        match action {
            ReviewAction::Review => {
                if self.review_blocker().is_some() {
                    return;
                }
                self.clear_preview();
                match self.tab {
                    Tab::Host | Tab::Cloud => self.preview_host(ctx),
                    Tab::Android if self.needs_adb_setup() => self.preview_host(ctx),
                    Tab::Android => {
                        if !self.scans.is_empty() {
                            let scans = self.scans.clone();
                            let selected = self.selected.iter().cloned().collect::<Vec<_>>();
                            let animations = self.animations;
                            let start = self.start_offline;
                            let control = batch::Control::default();
                            self.queue_control = Some(control.clone());
                            self.job(ctx, "Reviewing Android changes…", move |tx| {
                                Ok(Reply::BatchPreview(batch::review(
                                    &scans,
                                    &selected,
                                    animations,
                                    start,
                                    &control,
                                    |s| {
                                        let _ = tx.send(Event::Log(s));
                                    },
                                )?))
                            });
                        }
                    }
                    Tab::Network => {
                        if let Some(install) = self.install() {
                            let name = self.instance.clone();
                            let hosts = self.root_hosts;
                            let isolate = self.root_isolate;
                            self.job(ctx, "Reviewing root network changes…", move |_| {
                                Ok(Reply::Preview(engine::root_plan(
                                    &install, &name, hosts, isolate,
                                )?))
                            });
                        }
                    }
                    _ => {}
                }
            }
            ReviewAction::Apply => {
                if let Some(batch) = self.batch_plan.take() {
                    if self.error.is_some() || batch.change_count() == 0 {
                        self.batch_plan = Some(batch);
                        return;
                    }
                    let root = self.root.clone();
                    let control = batch::Control::default();
                    self.queue_control = Some(control.clone());
                    self.job(ctx, "Applying Android queue…", move |tx| {
                        Ok(Reply::BatchApplied(batch::apply(
                            batch,
                            &root,
                            &control,
                            |s| {
                                let _ = tx.send(Event::Log(s));
                            },
                        )?))
                    });
                    return;
                }
                if self.error.is_some()
                    || self.plan.as_ref().is_none_or(|p| p.operations.is_empty())
                {
                    return;
                }
                if let Some(plan) = self.plan.take() {
                    let root = self.root.clone();
                    self.applied = None;
                    self.job(ctx, "Applying and verifying changes…", move |tx| {
                        let report = transaction::apply(plan, &root, |s| {
                            let _ = tx.send(Event::Log(s));
                        })?;
                        Ok(Reply::Applied(report))
                    });
                }
            }
        }
    }
}
