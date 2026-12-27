# Scope of the Rust edition

The executable's rule lists are in `src/rules.rs` (host settings), `src/adb.rs` (Android packages), `src/network.rs` (domains), and `src/cloud.rs` (cloud products). The preview is authoritative for the installed build.

## Default host choices

Recommended disables automatic Store startup, known gameplay and startup ad controls, programmatic ad features, selected statistics events and Smart Downloads. The [Store startup setting](https://support.bluestacks.com/hc/en-us/articles/33848976927885-How-to-change-your-startup-preference-in-BlueStacks-5) selects the normal home screen and keeps the Store available. Only existing settings with recognized values are edited. The tool preserves config ordering, quotes, whitespace, line endings and unrelated content, and refuses duplicate keys.

The home screen's **Popular games to play** tiles belong to the Android launcher. These host flags do not remove that row. Use **Network → Block the BlueStacks launcher's Internet access**, with working Magisk in the selected instance, and restart Android. On 5.22.288.1014 / Android 13, the tiles disappeared after isolation and stayed absent through two restarts; the empty heading and background remained. Other versions may retain cached tiles.

Optional cloud choices disable X integration, cloud-instance UI, nowBux/rewards, cloud recording uploads, AI integrations and related known flags. Notification and performance settings apply to the chosen instance; global flags affect all instances.

Optional manual CPU/RAM presets reserve host resources, offering up to 4 cores/4 GiB for Balanced, 8 cores/8 GiB for Gaming, or 2 cores/2 GiB for Low Memory. **Maximum keeps existing CPU and RAM allocations.** Its independent high-FPS choice sets a 240 FPS limit, enables high-frame-rate mode and disables emulator VSync; achievable FPS remains game/hardware-dependent. The renderer and resolution stay as configured.

## Cloud removal

Verified X/Store and Services installation folders, their specifically named user profiles/updater caches, matching Run values, exact product registrations, matching protocol commands and shortcuts that reference those actual cloud installation paths. Each folder is moved to a recovery location on the same volume; every file is hashed before the move and verified afterwards. Reparse points are refused.

The App Player's install/data folders, `.bstk` files, virtual disks, VM services/drivers and Android games are excluded. The app preserves custom scheduled tasks and existing Windows firewall rules. This app does not call the vendor's combined uninstall/cleanup utility.

## Optional Windows settings

- **Stop new desktop shortcuts** disables `bst.create_desktop_shortcuts` for future installs and preserves existing game shortcuts.
- **Stop sharing game activity with Discord** disables `bst.enable_discord_integration`. These two options are included in Maximum.
- **Pause the scheduled BlueStacks helper** is separate from both presets. On the tested installation, Windows schedules `BlueStacksHelper_nxt` every six hours. The app requires a single matching action for the selected installation’s `BlueStacksHelper.exe -sr`. It uses Windows Task Scheduler to pause or resume the task. It never deletes it. A different command, additional action or changed definition stops the operation. Maintenance checks may also pause. Restoring the backup resumes a previously enabled task.

## Android packages

Candidates include `gg.now.ads.service`, `com.uncube.gamevantage`, legacy BlueStacks App Center/finder IDs, and separately selectable Android Easter egg, Print Spooler and system-tracing UI. Only actually installed candidates are shown. Optional printing removal disables printing. Shorter animations cap slower settings at 0.5× and leave faster or disabled settings alone. Packages are disabled for Android user 0; their data is retained and their original enabled state is recorded exactly.

Launcher, Google Play, Google Services, billing, account components, keyboard and arbitrary games are never selected by regex or publisher name.

## Optional root network module

Magisk module ID: `bluestacks_debloat`, stored in `/data/adb/modules/bluestacks_debloat` within the selected instance. Its blocklist contains only `ads.bluestacks.com` and `adsdk.bluestacks.com`. Google and game hostnames are excluded. Updating an older managed block removes obsolete entries inside that owned block while preserving unrelated hosts content. This filtering feature uses no writable system remount or shared system-disk edit; the separate Root tab performs system-disk changes when installing Magisk.

Launcher isolation owns only the `BSD_LAUNCHER_V1` iptables/ip6tables chains. It derives the UID for `com.uncube.launcher3`, rejects privileged/shared UIDs, preserves loopback and the local host bridge, and rejects other traffic from that UID. The script recalculates the UID at boot. Unrelated firewall chains remain intact. Launcher search, remote recommendations and online Store functions are unavailable while isolated; installed apps can still launch.

## Optional player edits

**Hide title bar offers** disables the Windows player's request for downloaded title bar icons. It hides Play & Win and Get Prime on tested builds and may hide other downloaded shortcuts. It leaves the Android Store page, installed packages and membership status alone. This option is off in Recommended and on in Maximum. It changes three bytes in one validated request path and invalidates the player signature. Unknown or ambiguous builds are skipped. When both title bar and feature persistence edits are selected, they share one player recovery copy.


**Keep these choices after restart**, included in Maximum, stops the player's remote configuration-refresh request from overwriting selected local feature flags. It requires one exact NUL-terminated endpoint in a mapped PE data section and an executable RIP-relative reference. Only three bytes of that endpoint change, with the original player saved in recovery. This disables that configuration-refresh route for all instances and changes the player's signature; it does not make `bluestacks.conf` read-only or block shared cloud domains. BlueStacks updates may replace the patch. Restore its recovery copy to re-enable remote refresh.

Primary integrity strings plus nearby RIP-relative references identify CALL/TEST/JZ sequences inside the x64 `.text` section. PE bounds, call targets and branch destinations are checked. Only validated two-byte branch sites change. A complete backup is saved before an atomic replacement. There is no unanchored force mode and no broad fallback scan. Updates may require a new implementation; unsupported executables are refused.
