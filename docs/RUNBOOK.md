# Run, verify, restore

## Normal use

Double-click `BluestacksDebloat.exe` and accept the Windows UAC prompt. Use Overview to inspect or select custom folders. Administrator access is requested automatically when the app opens. If Android tools are off, **Android apps → Review ADB setup** prepares just the local access settings. Save your work, apply the setup, then start a scan on that page. You can also enable ADB in BlueStacks Settings → Advanced and refresh the instance list.

Applying or restoring PC changes normally stops the selected installation's players, Multi-instance Manager, ADB, BstkSVC and cloud companions. Pausing or restoring just the scheduled helper lets the players stay open. For root operations, close other players first. The app stops only the selected player and its verified VM helper. The app attempts to sync reachable Android instances, requests normal closure, then terminates remaining verified BlueStacks processes and waits for shutdown before writing. Save progress in running games before applying. Review alone does not stop anything. **Stop BlueStacks** in Overview also runs this automatic shutdown.

Read-only hosts/config files are handled automatically: the app temporarily clears the read-only attribute for replacement, preserves the file's access permissions and other attributes, and restores the original protection afterward. Brief file-sharing conflicts are retried. A failing independent option is reported and its attempted change is recovered; other successful options remain applied.

In **Overview**, choose **Check again** after restarting BlueStacks. The list shows the shared switches in the current configuration. Expand a group to see enabled or unrecognized keys. Some groups have separate feature and user switches, so one enabled flag alone does not mean a download or ad is active.

Choose options, review, and apply. Changing options or the selected instance invalidates the old review. Stale target values are preserved and reported; independent valid changes continue. Successful writes are read back before being reported as verified. The result shows applied, already-set, failed and skipped counts, with errors in Activity. Review again to retry only the remaining changes.

Cloud removal keeps its files and registrations together: a failure restores changes in that group and skips the rest of it. Root installation, repair and unroot remain ordered workflows and stop when a required stage fails. Failure to establish ownership, acquire an operation lock or maintain durable recovery can stop dependent work; the app does not write without a usable recovery record.

Hosts editing recognizes exact standalone marker lines, reuses equivalent existing IPv4/IPv6 blocks, and preserves custom entries and comments. It retains existing text bytes, BOM and line endings. Conflicting manual mappings, damaged marker pairs and unsupported encodings are reported without changing the hosts file; other independent options can still apply. Each hostname normally needs one IPv4 rule and one IPv6 rule.

To hide **Play & Win** and **Get Prime**, choose **Debloat & tune → Clear options → Hide title bar offers**. Review and apply before relaunching BlueStacks. This targets downloaded shortcuts in the Windows title bar. The Android service `gg.now.ads.service` handles a separate surface. Other downloaded buttons can disappear too. The edit affects every instance, invalidates the player signature and can be undone from **Backups & restore**. If the request path cannot be verified, the app skips this option. An emulator update can undo it.

BlueStacks normally refreshes feature flags from its server during startup. **Keep these choices after restart**, included in Maximum, uses a validated player patch to stop that refresh. It affects all instances; configuration remains writable for normal settings and runtime ports. A recovery copy restores the original player and flags. Basic choices without this option may be reset by BlueStacks.

**Review** and **Apply** stay in the fixed bottom bar on Debloat, BlueStacks X, Android apps, and Network. Review does not apply anything. The bar shows pending changes, no changes needed, or a verified completion message. Checkboxes select the next operation; they are not indicators of the installed state.

After cloud removal, start the emulator using **Start selected instance**, an existing BlueStacks 5 shortcut, or `HD-Player.exe --instance NAME`. Test launch, your installed games and Google Play. The X/Store executable and the separate Services companion are not needed to invoke the local player directly.

## Debloating several instances

In **Debloat & tune**, check the exact instances to change. **Select all** selects every discovered instance, including stopped ones; **Clear selection** disables Review until you choose an instance. The selection carries over to **Android apps**. CPU/RAM and notification/FPS options apply to each checked instance; shared PC options apply once. Host Apply closes every player in that installation, including unchecked instances.

In **Android apps**, review and apply local ADB setup if prompted, then use **Start & scan selected instances**. Stopped instances boot one at a time, are scanned, and close afterward. Players that were already running stay open. App rows show how many selected instances have each app enabled; missing apps on another Android version are left alone. Review uses the exact scan snapshot without another boot. Apply verifies each guest identity and current values, then shows a separate result and recovery copy for each instance. An unavailable instance does not block the other ready instances.

**Stop after current instance** completes the active instance and skips the rest of that queue. Recovery-storage failures also stop further queued writes. To retry failures or review new settings after Apply, scan again. Root and advanced Network controls use the separate single-instance picker.

## Backups

The app automatically keeps the **newest three verified completed recovery actions**, across normal and root operations. All per-instance copies from one Android batch count as one action and remain available together. This runs on desktop startup and after changes. Before removing older points, it checks the retained recovery files. Unfinished, unrecognized, or damaged recovery records are reported and protected when they need inspection; these can temporarily exceed the limit. There is no retention setting.

Use **Delete backup** to permanently remove a completed point and its recorded cloud recovery copies. Opening Backups checks metadata and file presence. **Check backup integrity** streams each file through SHA-256 and shows missing, truncated, or corrupt content. All recovery files are checked before an explicit restore changes live files. New journals contain their own checksum; v1.0.0 journals remain readable, but their original metadata did not have that checksum.

Cleanup records its exact file list before deletion and resumes an interrupted deletion. Unknown files, links/junctions, unexpected archive paths, and modified cloud recovery folders stop cleanup and remain visible for inspection. Cleanup failures are reported separately from successful configuration changes.

Journals, file backups and UI logs live under `%LOCALAPPDATA%\BluestacksDebloat`. Each operation has a timestamp and UUID, so backups do not overwrite one another. Directory recovery copies live beside their original cloud folder under `.BlueStacksDebloat-backups` to preserve same-volume rename semantics. The journal records their paths.

Use **Backups & restore** and select the exact operation. Restore recent overlapping operations in reverse order. Config restoration edits only the recorded keys, preserving newer runtime ports/counters. Whole binary/file and registry restores refuse to overwrite newer differing content. A conflict leaves its recovery data available and reports `restore_incomplete`; resolve the reported conflict before retrying.

If power is lost, an `applying` journal records the operation that may have been interrupted. Restore checks both the saved before and after states and can resume repeatedly. Do not edit journals or move/delete recovery folders while you need rollback.

Android backups include the exact instance and a hashed Android identity. Start that same instance before restoring. An instance recreated under the same name is rejected if its identity differs. Root-network restore removes the owned firewall chain immediately; reboot Android to remove an active hosts overlay. It does not unroot the instance or remove another root module.

## Troubleshooting

| Message / symptom | Action |
|---|---|
| Missing or ambiguous installation | Set both Program and Data folders in Overview. Program must contain HD-Player/HD-Adb; Data must contain bluestacks.conf. |
| Instance offline | Start the selected instance and wait for its home screen. |
| ADB port belongs to another instance | Refresh after boot. Do not assume every configured `5555` belongs to the selected instance. |
| Configured ADB port is already in use | Stop the instance or application using that port, or clone the instance in Multi-instance Manager to obtain an independent port. Fresh Nougat masters can both default to 5555. The queue refuses the conflicting startup before launching it. |
| Root denied / timed out | Grant Shell in KernelSU Manager, or approve the normal Magisk shell request in that instance, then retry. Basic debloat remains available without root. |
| Shutdown cannot be verified | No offline changes start. The error identifies the process/service that Windows could not stop. |
| Cloud file in use after automatic shutdown | Retry after the reported lock is released; completed changes are rolled back and recovery is retained. |
| Preview became stale | Refresh and preview again. |
| Optional patch has no validated signatures | Leave patching unchecked. Do not force offsets from another version. |
| Launcher search or Store fails | This is an expected effect of launcher network isolation. Use Google Play directly or restore the root-network operation. |
| Ads return after an update | Inspect and preview again; updates can replace flags, APKs and cloud products. |

Use **Capture network snapshot** followed by **Save this snapshot** to export the displayed sample. Network reports and Android screenshots are saved locally under the app's data folder. They are not uploaded. Review them before sharing; screenshots can contain personal content.

For root installation, repair, unroot and full disk recovery, use the [rooting runbook](ROOTING.md). The Root tab performs shutdown, staged installation and verification in one operation. Its large disk recovery copies are distinct from ordinary debloat backups.

On a small laptop display, navigation moves to the top and controls stack vertically. Use the Text selector for 100–200% text sizing; scroll within the page for additional options. Windows DPI scaling remains active. Selecting **Maximum debloat** does not alter CPU/RAM allocations; those are explicitly manual controls.

## Existing KernelSU installations

Use Network root controls after enabling Shell in KernelSU Manager. The supported backend requires KernelSU UAPI 6 or newer and an active Magic Mount-rs metamodule. The app checks the running backend before changing anything. Apply Maximum and Android apps normally; do not use Root BlueStacks to install Magisk over KernelSU. Restoring a network operation removes only this app's recorded module and firewall state.
