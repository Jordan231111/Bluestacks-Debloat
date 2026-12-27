# Architecture and research evidence

## Runtime

The application is Rust 2024 with a native egui/eframe desktop window and an optional Clap command line. There is no browser, localhost UI server, Electron, Python, Java or PowerShell runtime in the application. The executable uses Windows registry/file/process/TCP APIs and BlueStacks' existing HD-Adb for guest commands. The MSVC CRT is statically linked; Windows system DLLs and the graphics driver remain normal OS dependencies.

Slow discovery, hashing, ADB and changes run on a worker thread. The UI streams progress, disables competing operations and prevents ordinary window close while work is in progress. Operation locks prevent competing mutations in the same app state directory.

The optional scheduled helper control uses the Windows system copy of `schtasks.exe` and the single task `\BlueStacksHelper_nxt`. It checks the task command, executable location and arguments. The journal records the task state and a fingerprint of its definition, excluding the enable switch. Apply and restore recheck the definition and verify the resulting state. No custom task is created or removed.

## Operation model

`discovery` → `engine` → reviewable `Plan` → `transaction` journal → mutation → read-back verification.

Host apply/restore uses the installation-wide shutdown flow for players, managers, ADB and cloud helpers. Root operations use the companion's narrower `Stop-BlueStacksForOfflineEdit` behavior. They first refuse another or unidentified player, then stop the selected player followed by its verified BstkSVC helper. Both paths check process identity and verify closure. Cloud directory fingerprints are captured after shutdown so runtime log/database changes do not invalidate a removal preview. Kernel driver startup configuration is preserved.

The embedded manifest requests administrator privileges on launch. Atomic file replacement temporarily clears read-only protection, restores original file attributes on success or failure, and retains destination DACLs and alternate streams through `ReplaceFileW`. Sharing conflicts have a bounded retry; access permissions are not broadened.

Maximum also selects a reversible player patch for the remote configuration-refresh endpoint, preventing boot-time replacement of local feature flags. It checks PE section bounds, a unique terminated endpoint and an executable RIP-relative reference, and composes with the existing integrity patch in one backed-up file operation. The endpoint replacement has equal length and changes three bytes; the full player is available for exact recovery. Other cloud endpoints and the writable configuration file remain available.

The title bar option uses the same checks for the separate `/app_player/get_topbar_icons` path. It changes the request for downloaded buttons independently of configuration refresh. Both edits compose into one recoverable player replacement. A missing or ambiguous match skips only the affected option.

The transaction prepares recovery before its first mutation and journals each entry before writing it. Independent operations continue after a local failure. Dependent cloud-removal groups roll back their own completed entries on failure. Configuration values refer to ranges of the original UTF-8 file. Apply checks the individual edits against current values and copies unchanged ranges into the result in one forward pass. Directory removal is a hashed, same-volume move. Recovery-storage failures stop further writes and preserve resumable progress.

Startup checks recovery metadata and file presence. When older actions could expire, cleanup verifies the files in each group before counting that action or retiring it. An incomplete or corrupt member protects the batch without displacing an intact recovery action. A queued apply runs retention once, after the final instance. Manual integrity checks and restores always verify full file contents.

Hosts parsing is byte-preserving and recognizes only complete marker lines. Existing aliases are compared case-insensitively per address family; custom content is retained and conflicting mappings are rejected. New journals carry a format marker that makes a missing checksum an error, with a bounded metadata size and compatibility for legacy journals. Atomic replacement retains an original-file fallback for Windows partial-rename failures and rechecks expected contents before replacing a target.

ADB connection selection requires a current instance config, a live TCP listener owned by the corresponding HD-Player, and current process/log evidence. Protected player command lines are handled by timestamp/PID correlation against Player.log and per-instance startup headers. The selected Android identity is checked across preview/apply/restore, and before package/setting/root mutations. Private foreground ADB servers use 15037–15057, each with an exclusive port lock and an owned child-process handle. Read-only connection recovery can replace that owned child after a transient failure, with listener/PID/birth-time checks before reconnection. Client commands pass an explicit loopback server host to suppress implicit daemon auto-start. Shutdown disconnects the selected device and stops only the owned child. The application never kills a global ADB server on 5037 or borrows a companion tool's daemon.

Multi-instance host plans deduplicate selected names and generate one merged config edit plus one copy of each shared host operation. Android scans capture a per-instance guest identity and exact package/animation preview. Review filters those snapshots without reconnecting. Apply holds the operation lock across the queue, reconnects and checks identity before each transaction, and preserves stale-value checks. Only players started by the queue are closed using their owned child handles; pre-existing players stay open. Cancellation takes effect between instances. Unavailable guests remain visible while other guests proceed; structural/recovery failures stop further transactions. Journals from one Android batch share a validated UUID so retention keeps every member of each of the newest three recovery actions.

Before closing an owned player, the queue requests framework shutdown and confirms the matching VM's PoweredOff record or an offline ADB transport. Nougat blocks power commands; it instead gets a 12-second writeback hold, filesystem sync and identity recheck. That same fallback handles explicitly rejected power commands on newer images. `sync` alone cannot persist framework changes still in memory: Android schedules [package restriction writes after 10 seconds](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android10-release/services/core/java/com/android/server/pm/PackageManagerService.java) and [settings writes with a maximum 2-second delay](https://android.googlesource.com/platform/frameworks/base/+/a340bfd/packages/SettingsProvider/src/com/android/providers/settings/SettingsState.java).

Player-log timestamps are interpreted using Windows' local timezone rules because BlueStacks can retain its pre-transition DST suffix. Each instance's BstkCore.log UTC startup header, executable and PID preserve evidence across shared-log rotation. Process birth time and future-time bounds reject stale/recycled PID evidence; readable process arguments provide instance evidence for players in the exact installation directory. Read-only ADB commands have bounded transport retries; package/setting mutations are not blindly repeated.

## Companion-project review

The local `BluestacksRoot` repository was inspected in detail: `tools/bsr_host.ps1`, `tools/bsr_engine.ps1`, resolver/process/ADB helpers, `docs/BLUESTACKS_ROOTING_DEEP_DIVE.md`, and the patch flow. The Rust implementation incorporates the useful invariants:

- Registry InstallDir / DataDir / UserDefinedDir records and native/WOW64 views.
- DataDir can point into `Engine`; locate the folder actually containing `bluestacks.conf`.
- Clone/instance names are explicit; runtime ADB ports are preferred over configured defaults.
- Shared Root.vhd files are not appropriate targets for per-instance runtime debloat.
- HD-Player can hide its executable/command line from ordinary WMI queries; process birth time prevents stale log PIDs from matching a new process.
- Private ADB server ownership avoids disrupting another Android session.
- The integrity patch has primary string anchors and pre-existing NOP detection.

The old debloat script stopped the emulator before guest operations, stopped processes in dry-run mode, ignored ADB failure status, matched packages broadly, and copied incomplete backup state into a mutable `latest` directory. Those execution paths were replaced rather than wrapped.

The full Magisk host workflow is now ported in `rooting.rs`, `virtual_disk.rs`, `root_files.rs` and `root_assets.rs`. Windows VHD APIs replace PowerShell storage cmdlets. MBR/GPT bounds, GPT checksums and the ext4 marker identify the staging region. Every written system file is checked for bytes, owner, mode and links before committing. Commit scans the staging image and writes only changed blocks. Full data-disk recovery copies extend the companion's backup coverage.

Root disk discovery parses machine XML and follows current hardware image UUIDs. A clone can keep only its private data-disk registration locally while its shared system disk is registered in a master listed by BstkGlobal.xml. Lookup reads those registered machine files, resolves relative paths against each registration file, and requires a unique existing attached image. Historical snapshot references and matching filenames with unrelated UUIDs cannot select a root target.

The filesystem tool requires its directory/relative-filename command semantics; this was verified against an expendable copied VHD. Legacy HD-Adb can report installer success on stderr, so APK installation/uninstallation capture both streams and require explicit completion. Binary screenshots and shell output remain separate. Shell commands use the non-PTY `exec-out` path with an exit marker.

The UI uses logical points with native DPI handling, compact navigation on narrow windows, stacked controls, wrapped actions and scrollable content. The text-size preference is independent of Windows DPI. Instance/path/text preferences survive normal close and administrator restart. Maximum selects high FPS and debloat controls while keeping the CPU/RAM allocation preset unchanged; this invariant is tested.

## Local inspection

Inspected BlueStacks 5.22.265.1013 with Pie64, Rvc64 and Tiramisu64 entries. Existing config provided the exact rule names. The launcher package was inspected locally to understand the recommendation path: `/app_player/get_suggested_apps`, promotion/statistics calls and the failure behavior that hides the recommendation area. This supported a narrowly scoped launcher UID filter rather than blocking the shared hostnames that also serve required APIs. No decompiled vendor source/APK is redistributed.

Live Android enumeration distinguished `gg.now.ads.service` from launcher, billing, Google and account packages. The local X folder existed despite missing X uninstall registration, and Services had a separate HKCU uninstall record and Run entry. Removal therefore uses verified product markers and exact registrations, and keeps the App Player installation independent.

Network inspection is a connection/log snapshot, not TLS interception or a claim to classify all encrypted traffic. Endpoint associations are not inferred from IP address alone.

## Primary references

- [BlueStacks' documented gameplay ad preference](https://support.bluestacks.com/hc/en-us/articles/10721739047309-How-to-disable-ads-in-BlueStacks-5).
- [Android ADB documentation](https://developer.android.com/tools/adb), including package and shell operations.
- [Magisk module developer guide](https://topjohnwu.github.io/Magisk/guides.html), for system overlays and service scripts.
- [Rust Windows MSVC prerequisites](https://rust-lang.github.io/rustup/installation/windows-msvc.html).
- [BluestacksRoot](https://github.com/Jordan231111/BluestacksRoot), for project-specific installation, ADB and disk architecture evidence.
