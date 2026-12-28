# Changelog

## 1.1.6 — 2026-12-27

- Match BluestacksRoot v23.3's ten-file Android installation and boot timing. Recognize only the selected guest's new boot messages and recheck the Android identity after restart.
- Reject missing disks, disks owned by another instance, changed attachments and invalid one-time machine backups. Clear temporary staging files on early failures.
- Report incomplete root checks accurately, retry truncated ADB replies for idempotent commands and check the manager package after uninstall.

## 1.1.5 — 2026-12-26

- Open the home screen on startup with Recommended cleanup. Add independent choices for Discord activity and automatic desktop shortcuts. Show the actual shared settings on Overview, including switches BlueStacks turns back on.
- Add a manual pause and restore for the verified BlueStacks helper task. A helper-only operation keeps running players open.
- Skip unnecessary Android settings reads during package listing. Read animation scales together and preserve disabled or faster settings. Limit instance argument checks to players from the selected installation.
- Improve cloud directory checks, reduce redundant hashing, reject invalid disk ranges and return a failing exit status for a failed backup audit.
- Recognize running players launched through short Windows paths. Finish writing queued activity when the window closes so the final entries survive shutdown.
- Read the two disk attachment layouts present after an App Player upgrade, including a 1.14 master with 1.19 clones. Reject conflicting controller lists.
- Add an automated coverage report, CLI integration tests, isolated Android fixtures and disk recovery tests. Validate on BlueStacks 5.22.297.1001 with fresh Android 7 and 13 instances.

## 1.1.4 — 2026-12-26

- Align the native rooting flow with BluestacksRoot v23.3 at `eefcc3e`, using the same existing Magisk payload and guest templates.
- Refuse root edits while another player is running. Stop only the selected player and its verified VM helper.
- Match the companion's installer timeout, transfer retries, partial-install unroot fallback and full restore scope.
- Check the player backup's size, header and version before using it. Require complete root inventory and bootstrap scans.
- Keep per-instance unroot separate from restoring that instance's shared master and the installation-wide player.

## 1.1.3 — 2026-12-26

- Add **Hide title bar offers** for Play & Win and Get Prime ([#4](https://github.com/Jordan231111/Bluestacks-Debloat/issues/4)). It is available separately and in Maximum. Recommended leaves the player file alone.
- Find App Player 5 when BlueStacks Desktop is also installed. Avoid reading player logs when process identity is already known.
- Make Android tools setup independent of cleanup choices. Add `host --no-defaults` for running individual host options.
- Reuse package scans and verified guest connections. Keep the 240 FPS selection when a manual CPU and RAM preset is also set.
- Improve review labels, text contrast, export feedback, network table layout and recovery confirmation. Save the network sample displayed on screen.
- Protect damaged recovery batches as a unit, skip unnecessary full startup hashes and avoid shutting down players when retrying an already restored backup.
- Remove the Store link handler without requesting full control of the parent registry key. Preserve unrelated cloud shortcuts and reject a restore if a conflicting registration reappears.
- Let PowerShell finish a piped launch while the player stays open.

## 1.1.2 — 2026-11-06

- Support the Network tab's hosts filter and launcher isolation on KernelSU with an active Magic Mount-rs metamodule, alongside the existing Magisk backend.
- Check real shell root, KernelSU UAPI/runtime and the active mount backend before applying changes; no Magisk placeholder is installed.
- Label the owned network module correctly for SELinux enforcing and explain how to authorize Shell in KernelSU Manager.
- Verify maximum debloat, version detection, both network controls, persistence and reversible network changes on BlueStacks 5.22.288.1014 / Android 13 with KernelSU.

## 1.1.1 — 2026-11-05

- Recover interrupted Android package and animation writes with bounded retries, instance identity checks before every attempt, and exact read-back verification.
- Recover transient ADB failures during root-network checks and firewall activation. Confirmed Android command failures and permission errors are not retried as transport faults.
- Refresh instance status and allocations after background operations, clear obsolete errors when changing tools or instances, and prefer a selected or running instance when a saved target was deleted.
- Explain which Network option handles the home screen's “Popular games to play” tiles and show actionable guidance when Magisk is missing.
- Label the Root tab's disk-size figure as an estimate for a new backup, rather than implying that recovery copies already occupy that space.
- Validate Maximum, Android apps, a fresh Magisk installation, and both network controls on BlueStacks 5.22.288.1014 / Android 13 across two full player restarts. Changes remain applied; the ad tiles disappear while the empty heading remains.

## 1.1.0 — 2026-11-03

- Move to stable Rust 1.99.1 and update all direct dependencies and the transitive lockfile; the dependency audit has no known vulnerabilities or warnings.
- Upgrade the UI to eframe/egui 0.37, preserve clipboard/link support, remove the unmaintained font parser, and compact navigation at enlarged text sizes.
- Recover failed private ADB daemons without borrowing or implicitly starting an untracked server; recheck player ownership before reconnecting.
- Resolve cloned instances' shared root disks by their registered image UUIDs, preserving private data-disk selection and rejecting ambiguous or snapshot-only bindings.
- Report configured ADB port conflicts before starting an instance, and skip booting already-clean entries during mixed batch Apply.
- Fix Android tools rejecting the correct instance after daylight-saving changes or shared-log rotation; retain process ownership and stale-PID checks.
- Retry interrupted read-only ADB commands, including transient Android 13 transport failures.
- Check both supported BlueStacks launcher packages, including older Android images.
- Select multiple instances with explicit checkboxes, Select all, Clear selection and instance search.
- Apply host settings for the selection in one configuration transaction; apply shared PC changes once.
- Scan and debloat Android instances in a queue, starting and closing stopped instances individually while keeping existing players open.
- Preserve delayed Android package/settings writes before closing queued players, including Nougat's writeback window.
- Review the exact Android scan snapshot without another boot; show per-instance results and allow stopping after the current instance.
- Keep every instance's recovery copy from a batch together under the newest-three-actions retention policy.
- Add `--instances`, `--all-instances` and `guest --start-offline` to the CLI.

## 1.0.3 — 2026-10-07

- Keep successful independent changes when another option fails, with applied/failed/skipped counts and recovery.
- Harden hosts editing against duplicates, conflicting mappings, damaged markers and encoding problems while preserving custom entries.
- Automatically stop BlueStacks players, managers, ADB and companion services before host changes, restore and rooting.
- Request Windows administrator access when the app opens.
- Fix Maximum debloat failing on read-only Windows hosts files; preserve permissions and attributes, and retry brief file locks.
- Keep Maximum's feature choices across restarts with a reversible, validated player patch that prevents remote configuration refresh.
- Allow reviewing cloud removal while the cloud app is running; capture its recovery files after automatic shutdown.

## 1.0.2 — 2026-10-07

- Clear a previous root verification result when rooting, unrooting, restoring, or checking an operation that fails.
- Stop automatic root-support retries after an inspection error so the problem stays readable.
- Enforce the backup limit after a failed apply has been fully rolled back as well.

Includes the visible Apply bar, automatic three-backup retention, and integrity checks from 1.0.1.

## 1.0.1 — 2026-10-07

- Keep Review and Apply visible in a fixed bottom bar, with pending counts and verified results.
- Automatically retain the newest three verified recovery points across debloat and root; add manual deletion and integrity checks.
- Surface damaged and incomplete backups, protect unresolved recovery, and resume interrupted deletion.
- Check every recovery file before restoring; checksum new journals and hash large disks during copying.

## 1.0.0 — 2026-10-07

- Rebuilt in Rust as a standalone Windows x64 executable, with an adaptive desktop UI and CLI.
- Added separate BlueStacks X/Store and cloud Services removal with recovery copies.
- Ported the companion Magisk workflow: install, repair, verify, unroot, and restore disks.
- Added Maximum debloat while preserving CPU/RAM, plus BlueStacks-only network controls.
- Added isolated ADB connections, exact instance checks, previews, verified backups, and conflict-aware recovery.

Validated on BlueStacks 5.22.265.1013. See [tested behavior and limits](docs/VALIDATION.md).

## 0.1.0 — historical script release

- Initial CMD launcher and PowerShell engine.
- Host configuration changes, Android package/hosts changes, and backup/undo.

The Rust release replaces this implementation and its broader network rules.
