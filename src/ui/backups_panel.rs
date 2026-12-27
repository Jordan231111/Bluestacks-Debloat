use super::*;

impl App {
    pub(super) fn backups(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        Self::heading(
            ui,
            "Backups & restore",
            "Use a recovery copy to undo changes. Restore the most recent change first.",
        );
        ui.label("The newest three verified actions are kept. Each batch counts once. Older verified copies are removed automatically.");
        ui.horizontal_wrapped(|ui| {
            if ui.button("Check backup integrity").clicked() {
                let root = self.root.clone();
                self.job(ctx, "Checking recovery files and checksums…", move |_| {
                    Ok(Reply::Backups(backup_cleanup::audit(&root)?))
                });
            }
            if ui.button("Open backup folders").clicked()
                && let Err(error) = platform::open_folder(&self.root)
            {
                self.error = Some(format!("{error:#}"));
            }
        });
        ui.label(RichText::new("Host restores stop BlueStacks automatically. Start the original instance for Android restores. Root recovery returns Android data to its saved point in time.").color(MUTED));
        let mut restore = None;
        let mut delete = None;
        for backup in &self.backups {
            egui::Frame::group(ui.style()).inner_margin(12.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.strong(&backup.title);
                if backup.batch_id.is_some() { ui.label(RichText::new("Batch recovery · automatic cleanup keeps this batch together").small().color(ACCENT)); }
                let created = chrono::DateTime::parse_from_rfc3339(&backup.created)
                    .map(|date| date.with_timezone(&chrono::Local).format("%b %e, %Y at %H:%M:%S").to_string())
                    .unwrap_or_else(|_| "Unknown date".into());
                let status = match backup.status.as_str() {
                    "applied" | "Complete" => "Ready to restore",
                    "restored" | "Restored" => "Restored",
                    "partial" => "Some changes applied",
                    "apply_incomplete" | "restore_incomplete" => "Recovery unfinished",
                    other => other
                };
                ui.label(RichText::new(format!("{created}  ·  {status}")).small().color(MUTED));
                if let Some(problem) = &backup.problem {
                    ui.label(RichText::new("Recovery needs attention").color(Color32::from_rgb(255, 169, 157)));
                    ui.label(problem);
                } else if backup.verified {
                    ui.label(RichText::new("Recovery file checksums verified").color(ACCENT));
                } else {
                    ui.label(RichText::new("Files present. Use Check backup integrity to recheck their contents.").small().color(MUTED));
                }
                ui.horizontal_wrapped(|ui| {
                    let restorable = backup.problem.is_none() && !matches!(backup.status.as_str(), "restored" | "Restored" | "Deleting");
                    if ui.add_enabled(restorable, egui::Button::new("Restore backup…")).clicked() { self.restore_backup = Some(backup.path.clone()); self.delete_backup = None; }
                    if ui.add_enabled(backup.can_delete, egui::Button::new("Delete backup…")).clicked() { self.delete_backup = Some(backup.path.clone()); self.restore_backup = None; }
                    if ui.small_button("Open folder").clicked()
                        && let Err(error) = platform::open_folder(&backup.path)
                    { self.error = Some(format!("{error:#}")); }
                });
                if !backup.can_delete { ui.label(RichText::new("Protected: resolve or inspect this recovery before deletion.").small().color(MUTED)); }
                if self.restore_backup.as_ref() == Some(&backup.path) {
                    ui.colored_label(Color32::from_rgb(244,204,128), match backup.kind {
                        backup_cleanup::Kind::Root => "This will replace Android data with the saved copy. Any newer apps, games and saves on that disk will be lost.",
                        backup_cleanup::Kind::Debloat if backup.android_instance.is_some() => "Undo these changes in the original Android instance? Keep that instance running until the restore completes.",
                        backup_cleanup::Kind::Debloat => "Undo these PC changes? This closes BlueStacks. Save your work first."
                    });
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Confirm restore").clicked() { restore = Some((backup.path.clone(), backup.kind)); }
                        if ui.button("Cancel").clicked() { self.restore_backup = None; }
                    });
                }
                if self.delete_backup.as_ref() == Some(&backup.path) {
                    ui.label("Permanently delete this recovery point and its stored copies? You will lose the ability to undo this operation.");
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Delete permanently").clicked() { delete = Some(backup.path.clone()); }
                        if ui.button("Cancel").clicked() { self.delete_backup = None; }
                    });
                }
            });
        }
        if let Some((path, kind)) = restore {
            self.restore_backup = None;
            self.root_status = None;
            self.root_backups.clear();
            let root = self.root.clone();
            self.job(
                ctx,
                "Checking the full backup before restoring…",
                move |tx| {
                    let log = |s| {
                        let _ = tx.send(Event::Log(s));
                    };
                    let restored = match kind {
                        backup_cleanup::Kind::Debloat => transaction::restore(&path, &root, log),
                        backup_cleanup::Kind::Root => rooting::restore_backup(&path, &root, log),
                    };
                    if let Ok(records) = backup_cleanup::list(&root) {
                        let _ = tx.send(Event::BackupList(records));
                    }
                    restored?;
                    Ok(Reply::Done("Restoration verified.".into()))
                },
            );
        } else if let Some(path) = delete {
            self.delete_backup = None;
            let root = self.root.clone();
            self.job(ctx, "Deleting the selected recovery point…", move |tx| {
                backup_cleanup::delete(&root, &path)?;
                let _ = tx.send(Event::Log("Selected backup deleted.".into()));
                Ok(Reply::Backups(backup_cleanup::list(&root)?))
            });
        }
        if !self.busy && self.backups.is_empty() {
            ui.label("No recovery points have been created yet.");
        }
    }
}
