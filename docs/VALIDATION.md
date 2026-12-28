# Validation record

## 1.1.6 root workflow comparison — 2026-12-27

Two fresh Android 13 instances on BlueStacks **5.22.297.1001** used the same settings and shared system disk. The comparison used [BluestacksRoot v23.3 at eefcc3e](https://github.com/Jordan231111/BluestacksRoot/tree/eefcc3e8c80672e9ac0a19a6c9544ecceb4d2ad2). The four embedded workflow scripts matched the source files after line-ending normalization. The three binary assets and four guest templates matched byte for byte. The local manager APK selected by the launcher also matched the embedded APK.

The reference run invoked the companion's PowerShell stage functions directly with the shipped CMD as the payload source. This excluded its interactive menu and Defender setup. The native run used the release build with repair selected to run all stages. The shared system disk and player were restored to their initial hashes between fresh runs. Each time includes the tool's own backups and verification. Separate inventory checks are excluded.

| Android 13 comparison | Rust | Companion Auto |
|---|---:|---:|
| Fresh guest, Rust first | 127.4 s | 151.3 s |
| Reinstall after per-instance removal, companion first | 100.6 s | 120.9 s |

These are individual wall-clock observations on one PC. The repeat runs reused the existing shared master and initialized Android data. The Rust repeat included the ADB corrections made after the first run. Guest boot and package manager timings vary.

- The batch verifier accepted the Rust installation. Rust verified the batch installation after a cold boot. Both reported Kitsune 31.0 (31000), the Magisk link, no competing root binaries and no bootstrap matches. The player executable, ten Android data files and nine system files had identical hashes across implementations.
- Repeating the normal Rust install on a working guest took 18.9 seconds and created no new recovery copy. Per-instance unroot and a separate negative check passed. Restoring that operation brought working root back after a cold boot. Full restore reproduced the starting shared player and master hashes.
- Batch per-instance Undo reported `DELETE_FAILED_INTERNAL_ERROR`. After a restart the manager, daemon and Magisk link were absent. A separate native check received a partial ADB status. The follow-up build validates the actual package state and treats missing status digits as incomplete transport replies. The [rooting guide](ROOTING.md) documents intentional differences.
- Both reinstalls reproduced all 19 hashes. Per-instance removal in the updated Rust build survived a restart, and an independent check found no manager, daemon or Magisk link. The companion-rooted peer still passed verification after its own cold start. Companion full restore then reproduced the starting master and player hashes, and the last guest booted with no manager, daemon or Magisk link. All five Rust recovery records passed their integrity audits.
- The 156 automated tests include the new disk ownership, stale selection, boot log, ADB status and negative CLI verification cases. The live comparison covered Android 13 only. It did not exercise Android 9 or 11, custom APK selection or the launcher's Defender settings.

## 1.1.5 cleanup, performance and coverage — 2026-12-26

The official Windows download and [BlueStacks 5.22 release notes](https://support.bluestacks.com/hc/en-us/articles/34359017537549-BlueStacks-5-22-Release-Notes) pointed to **5.22.297.1001**. The installer and updated player both passed Windows signature verification. The test used two fresh instances on that build, Android 7.1.1 (Nougat 32-bit) and Android 13.

### Live results

- Recommended applied 13 local settings. On the next boot the player opened the home screen. Nine remote feature flags changed back, and the launcher still displayed its own recommendations. Overview now shows per-group status so these changes can be checked after restart.
- Maximum applied 48 changes including the real Store, Services, their startup entries, profiles, registrations and shortcuts. A repeat review reported zero changes. Restoring matched all 13 original operation states and 890 file hashes across the affected folders, player, settings, hosts file, shortcuts and original Android data disks.
- A separate restart test used 24 host changes including feature persistence and seven guest changes. Both queues reviewed clean after cold boots. The only package state difference was the Nougat Android ad service. The Play Store, Google account and framework services, browser, WebView, keyboard, billing and launcher package states were unchanged. No account login was attempted. The seven original guest values, host settings and signed player were restored.
- Verified that the scheduled helper could be paused, reviewed as already paused and restored to the exact prior task definition. Both running player PIDs survived a helper-only apply and restore. The helper is deliberately manual because pausing scheduled checks may also affect maintenance.
- Five paired wall-clock runs on the same two running guests compared 1.1.4 with the optimized Android scan path. The build order alternated. Median package listing fell from 2.84 s to 2.20 s. Median guest review was similar at 2.68 s and 2.66 s. Each review found the same seven changes. These local samples exclude boot time.
- The separate disposable-copy Store test passed. Root installation and rooted network writes were not rerun on this build. Earlier root validation is recorded below.
- The upgrade left the original Android 13 master with a 1.14 machine file and the fresh guest with a 1.19 file. Read-only root inspection confirmed all four machines resolve the right shared master and individual Android data disk. Regression tests also reject ambiguous controller lists.

### Automated coverage

The [coverage script](../tools/coverage.ps1) measured only mapped production lines under `src` on Windows. It excluded the test sources and manual live runs. The baseline used a separate build of commit `8379320`. Totals can vary slightly with Windows process and error paths.

| Area | Baseline | 1.1.5 |
|---|---:|---:|
| All production code | 50.9% (4,386 / 8,622) | 68.0% (6,200 / 9,111) |
| Android bridge | 9.8% | 70.8% |
| Android queues | 47.7% | 88.8% |
| Cloud cleanup | 14.2% | 88.9% |
| CLI entry point | 0.0% | 71.9% |
| Virtual disks | 14.0% | 49.9% |

The 147 automated tests include isolated CLI and Android fixtures, exact instance ownership, recovery after a changed guest identity, 128 host option combinations, malformed partition tables and preservation of neighboring disk bytes. All five CLI tests also passed with a Windows 8.3 alias for the temporary directory. Rooted network controls and live disk attachment remain less covered than the ordinary cleanup paths.

Closing the window previously left a background writer running. The regression test confirmed that all 512 queued lines reach disk in order even though the UI holds only the latest 500. Running that test alongside queue cancellation 30 times left the temporary directory empty.

## 1.1.4 rooting alignment — 2026-12-26

Compared the native root stages with BluestacksRoot v23.3 at `eefcc3e8c80672e9ac0a19a6c9544ecceb4d2ad2`. All existing embedded payloads and guest templates matched. The companion's patch and the native patch produced identical player bytes on the installed build.

Live checks used a fresh Android 13 guest on BlueStacks **5.22.166.1003**. Android 9 and 11 were unavailable for this run.

- Completed preparation, manager installation, data population, initialization, bootstrap cleanup, finalization and verification. Kitsune reported `31.0-kitsune` (31000), UID 0 and `su` linked to Magisk, with empty competing-root and bootstrap inventories. Emulator root flags were off. The manager screen showed Installed behind its first-launch notification request, which was left unanswered.
- The initial 45-second installer budget timed out and the journal restored the prior files. Using the companion's 180-second transfer budget completed installation. Both a further cold start and the already-installed check passed without creating another recovery copy.
- A planted copy of the exact bootstrap binary caused verification to fail. Verification passed again after removal. A root request targeting another instance preserved the running player's PID and start time and created no root journal.
- Per-instance unroot removed Magisk and survived a cold start. The CLI returned nonzero for the resulting no-root verification.
- Deliberately stopped after system preparation, with no manager or Magisk data installed. Full unroot recovered the selected shared master and player. Their hashes matched the initial baseline. The Nougat master and both original instances' data disks also matched their initial hashes.
- An attempt to restore the oldest operation first was refused. Restoring all three root operations in reverse order succeeded, and every recovery file passed its integrity audit. The original test disk and machine files matched their saved hashes. Root and ADB settings returned to their original values.
- Checked the updated root page and full-restore scope in the native UI. Removed the disposable guest after verification. The existing application recovery profile and companion repository were preserved.

The native app retains its per-operation recovery journals, explicit instance selection and private ADB ownership. The companion's Windows launcher and Defender setup are outside this root-stage alignment. This run does not establish power-loss recovery or compatibility with every BlueStacks build.

## 1.1.3 desktop and Android checks — 2026-12-26

Windows x64, BlueStacks **5.22.166.1003** alongside BlueStacks Desktop **16.0.4.1016**. Two fresh guests were used, Nougat 32-bit and Android 13. Test sessions stored recovery data separately from the normal profile.

- Reproduced [issue #4](https://github.com/Jordan231111/Bluestacks-Debloat/issues/4) on Android 13 without `gg.now.ads.service`. Play & Win and Get Prime both disappeared from the title bar after applying the single player edit and cold starting. The Android Store still loaded. Repeat review showed zero changes. Restoring the original player matched its SHA-256 and brought both buttons back on restart. The reporter's exact build **5.22.291.1008** was unavailable.
- Exercised all seven desktop tabs. Checked the 150% startup layout with local ADB disabled, the one-setting ADB setup preview, Maximum and cloud previews, instance selection, Android scan, review, apply, backup integrity check, restore confirmation and restored status. The saved network sample had the same timestamp and 108 connections as the displayed sample.
- Applied seven guest changes in one mixed queue. The already running player stayed open, and the stopped guest booted and closed after each stage. Both recovery copies verified. A repeat review showed zero pending changes. Restoring both returned the exact seven original values, also checked after a restart.
- Checked the unsupported Nougat root screen and inspected the Android 13 shared disk mapping and backup estimate. The stock guest returned no verified Magisk root, and root-only network preview correctly declined to apply filters. Root installation, disk rollback and rooted network writes were outside this run.
- Exercised removal and recovery of a disposable Services folder. Ran the opt-in copy test against the installed player, configuration and Store tree. This caught the initial `-1` notification setting before the successful rerun.
- Tested Maximum against the actual installed BlueStacks X. The first full run exposed an access error on the Windows protocol registration. The cloud group rolled back, and the other changes were restored. After narrowing the registry operation, all **40 changes** verified with zero failures or skips. The Store, shortcut and two registrations were absent, and the next preview returned zero changes and zero issues. Immediate restore matched **699 file hashes** (695 Store files, player, config, shortcut and hosts file) and both registry snapshots. The restored journal passed its integrity check.
- Compared the previous 1.1.2 release executable with the optimized 1.1.3 build on the same running Android 13 instance. Five paired CLI previews of `guest --recommended --animations` alternated build order. Each returned three changes and zero issues. Median wall time including CLI startup fell from **2.75 s to 1.46 s**. These are local measurements, and boot time is excluded.
- Verified a piped `launch` returned in under 0.1 seconds while the player stayed open. After testing, the player matched its original SHA-256 and both ADB settings were restored to off.

## 1.1.2 KernelSU compatibility — 2026-11-06

Tested on BlueStacks **5.22.288.1014 / Android 13**, App Player 3, with KernelSU-Next 33457, canonical SUSFS 2.3.0 and SELinux enforcing. Maximum host and Android changes were applied before the final KernelSU installation; Magisk installation was excluded.

- Maximum host settings, reviewed Android packages and animations, Android hosts filtering and launcher IPv4/IPv6 isolation were applied and inspected. Network restore and reapply succeeded.
- Fixed-version detection remained correct with both supported Debloat player edits and the KernelSU lifecycle patch present.
- Hosts filtering and launcher isolation survived repeated Android reboots and a cold KernelSU update. Final previews for all three stages returned **zero changes and zero issues**.
- Root-network detection validated actual UID 0, the KernelSU runtime and the active Magic Mount-rs backend. The owned module files use `system_file` labels under enforcing SELinux.
- Formatting, Clippy with warnings denied and **104 tests** passed. The existing Magisk installation workflow was not rerun for this compatibility change; its earlier results remain below.

Private integration records are in the KernelSU-BlueStacks workspace under `.work/incident-v020`, including the final `release-debloat-*-preview.json` files. This is a measured compatibility profile, not a promise for every emulator build or mount backend.

## 1.1.1 Android 13 live verification — 2026-11-05

This run used **BlueStacks 5.22.288.1014**, launcher **10.42.288.1001**, and the installed **Tiramisu64 / Android 13** instance. Successful changes were left applied, as requested; no restore/unroot cycle was performed in this run.

- The original UI applied Maximum's two remaining host changes and all four Android changes (disable `com.android.traceur` and set the three animation scales to `0.5`). Host ad flags and cloud cleanup were already configured, and the home-screen recommendation tiles remained until launcher isolation.
- A fresh root operation completed all six stages and verified Kitsune Magisk 31 with the temporary bootstrap removed.
- The original Network Apply reproduced a legacy HD-Adb protocol reset during a read-only root check. The updated build applied both Android hosts filtering and launcher isolation through the native UI successfully. Earlier activity logs showed the same transport faults during package/settings writes; those exact idempotent writes now use bounded retries with identity checks and read-back verification.
- **Two full stop/start cycles** independently reported zero host changes, zero Android changes, and no network-policy update needed. Magisk, the Android hosts overlay and both IPv4/IPv6 owner rules remained active. The selected instance kept 4 CPU cores and 8192 MiB RAM, high-FPS mode at 240 and VSync disabled. The game-ad tiles were absent after both restarts; the empty “Popular games to play” heading remained.
- Settings, Google Play and Chrome launched with Android's `Status: ok`. Screenshots showed the Play sign-in page and Chrome first-run page. Account sign-in, downloads and games were outside this check.
- The rolled-back, unsuccessful Network recovery point was deleted. The completed root/network recovery points passed integrity checks before their later deletion through the UI; automatic retention removed superseded points. Original system/player copies used for root recovery were retained.
- Pie64's displayed “7.3 GiB” was confirmed to be the sum of its live system/data disks and player executable, an estimate for a future backup. It remained visible with empty managed backup folders. The label now explicitly says “Estimated new backup size” and directs users to Backups & restore for actual saved points.
- The updated code passed formatting, Clippy with warnings denied and **103 tests**, including retry/ownership regressions, instance fallback, runtime UI refresh and 840 layout combinations.
- Fault injection terminated only the probe's private ADB daemon during a package write, an animation write and a root-network check. All three operations recovered and verified their original target values. A dependency audit reported zero known Rust dependency vulnerabilities and zero warnings.

Private logs, before/after screenshots and both restart inspections were excluded from Git. The multi-version and restore results below describe earlier runs. Only the checks listed for 1.1.1 were repeated for that build.

Local validation was performed on Windows 10 IoT Enterprise LTSC x64, BlueStacks **5.22.265.1013**. Version 1.1.0 adds disposable **Nougat32, Nougat64, Pie64, Rvc64 and Tiramisu64** tests to the original three-version validation below. The final build pins stable Rust **1.99.1**, edition 2024. This is a local validation record, not a claim of compatibility with every BlueStacks release or game.

## Updated toolchain and stress verification — 2026-11-04

All direct dependencies were checked against the crates.io stable releases and updated, including eframe/egui 0.37, sysinfo 0.40, winreg 0.56, SHA-2 0.11 and ZIP 9.3. The transitive lockfile was refreshed. The UI now uses eframe's root-UI/panel APIs, with clipboard and hyperlink support explicitly enabled. The new font stack removes the unmaintained ttf-parser dependency. The SHA-256 text representation and owned registry snapshots preserve existing recovery formats; both retained legacy recovery points passed their full integrity audit.

- **100 reconnect/package/animation inspections** passed across **five concurrent Android variants**. Median complete inspection was **3.052 seconds**, maximum **9.004 seconds** under this load.
- **Two complete five-variant cycles** applied every installed reviewed optional package and animation option, verified values after cold boots, reapplied without writes or extra recovery points, restored every recorded value, and verified the restoration after another cold boot. Wrong-identity refusal, an unavailable queue entry, grouped recovery retention and cancellation were checked as well.
- A **forced private-daemon exit** recovered with a new owned child and unchanged guest identity. Commands explicitly name the loopback server host to prevent adb from implicitly starting an untracked daemon. Transient setup faults restart only the owned foreground child.
- The fresh Nougat masters exposed a vendor **5555 port collision** when started together. Startup now reports an occupied configured port before launching. The concurrency runs used disposable clones with separate ports; the serial queue continues to support the masters individually.
- **840 automated layouts** exercised all seven tabs at four window sizes, five text scales and normal/error/busy states with 40 instance rows. No layout panic, invalid clip rectangle or unintended worker operation occurred.
- The native OpenGL window stayed responsive through **40 size changes**. A native UI fixture selected 12 instances, reviewed/applied 13 settings, reported zero further changes and restored the configuration byte-for-byte. Enlarged-text navigation was compacted to leave more room for content.
- Native root system-file preparation and read-back verification passed on an **expendable copied 8 GiB system partition**, including the staged commit. The original master was not written. A complete live root-install/unroot cycle was not repeated; the original root-cycle evidence below still describes its tested scope.
- Read-only root inspection passed for all four retained instances, including a clone whose system image is registered in its master machine. Root disk lookup now follows only current hardware image UUIDs through the shared machine registry. Regression cases reject unattached guesses and conflicting registrations, ignore snapshot-only images, and verify XML-escaped paths and shared-instance detection.

Stress reports were excluded from Git. This summary records the results after cleanup of the temporary Android instances, copied disks, fixture files and stress executables.

## 1.1.0 Android and multi-instance validation — 2026-11-03

Five fresh instances were created through BlueStacks' Multi-instance Manager, including downloading the two missing Nougat images. Android recovery and UI fixtures used isolated application-state directories. The original running Android 11 player remained open throughout guest testing.

| Check | Observed result |
|---|---|
| Reproduce the broken Android tab | The correct Android 11 port was refused because BlueStacks logged a stale `-0400` offset while Windows used `-0500`. Instance identification and package scanning passed after correction. |
| Idle player after shared-log rotation | Per-instance UTC startup headers retained the original player's identity after Player.log rotated. The native Android tab scanned its four reviewed optional packages and produced a review. |
| All five Android variants | Scan, review and apply succeeded on Nougat 32-bit, Nougat 64-bit, Android 9, Android 11 and Android 13. The final batch applied and verified 18 changes; package availability varied by version. |
| Persistence after cold boots | All five instances were closed and booted again. Every repeated review returned zero changes and no instance errors. This caught and corrected premature closure before delayed framework writes. Nougat uses a writeback hold and sync because its power command is blocked. |
| Exact recovery | Every batch recovery passed its integrity audit. Each instance was started, restored, closed and scanned again; recorded package and animation before/after values matched the original preview exactly. |
| Wrong Android identity | A deliberately mismatched identity was rejected before a transaction or package/settings mutation. |
| Partial batch | A deliberate unavailable entry between valid entries remained visible while all five real instances applied successfully. |
| Cancellation | Stopping after the first complete scan left the remaining four explicitly unscanned, with no temporary players left open. |
| Shared host transaction | A three-instance fixture verified one shared config write, deduplicated selection, unchanged CPU/RAM and unchecked-instance values, and exact restore. Empty and unknown selections were rejected. |
| Recovery retention | Five recovery copies from one batch survived as one recovery action. Regression tests also retired an entire old batch together. |
| Desktop workflow | Native UI checks covered explicit selection, Select all, Clear selection disabling Review, host review without writes, Android scanning/review, and fixed actions at 600×700 and 800×620 with 200% text. |
| Temporary-instance cleanup | All five test instances, including both newly downloaded Nougat masters, were deleted through the Manager. Only the original Pie64, Rvc64 and Tiramisu64 remain; their configuration keys match the pre-test copy. The original player PID and birth time were preserved. |

Private scans, previews, apply reports, backup audits, cold-boot results, exact-restore comparisons, cancellation and cleanup records were excluded from Git. The full root installation/unroot cycle was not repeated for 1.1.0.

## Automated checks

- `cargo fmt --all -- --check`
- `cargo clippy --locked --all-targets -- -D warnings`
- `cargo test --locked --all-targets`: **97 tests** (96 library tests and one 840-layout UI stress test).
- Optimized Windows x64 build with a static MSVC CRT.
- `cargo audit` (2026-11-04): **zero known Rust dependency vulnerabilities and zero warnings** after the complete dependency refresh. This audit does not cover the separate embedded root helper binaries.

Tests cover config byte preservation and stale previews, instance isolation, preserving CPU/RAM in Maximum, migrating away from legacy Google block entries, backup corruption (including same-length root configuration corruption), conflict-aware restore/retry, recovery despite journal-write failure, malformed/unsupported PE images, exact/idempotent binary edits, embedded payload checksums/extraction, partition bounds and short disk reads, and system-file ownership/mode verification.

Version 1.0.3 adds Windows read-only/hidden/system attribute, DACL and alternate-stream preservation tests; locked-file failure and rollback checks; deferred cloud-snapshot restore; and process ownership/exit-race checks. A native process fixture proves owned BstkSVC/HD-Adb helpers stop while a similarly named process in a sibling folder stays running. The built executable's embedded manifest is checked for `requireAdministrator`.

Feature-persistence tests verify the exact three-byte change, idempotence, composition with the existing integrity patch, and rejection of duplicate endpoints, missing executable references, overlay-only strings and unsupported binaries.

Additional cases cover exact hosts marker boundaries, duplicate rules and input domains, aliases, IPv4/IPv6 loopback blocks, conflicting manual mappings, comments and custom entries inside the managed section, UTF-8 BOM and legacy comment bytes, LF/CRLF, absent final newlines, unsupported encodings and damaged marker pairs. Six hundred generated hosts fixtures check preservation and repeated-edit stability.

Partial-apply tests prove that 22 independent changes survive one locked-file failure and all successful changes restore correctly. Other cases cover dependent-group rollback, stale config keys and external edits, unsupported future player patches, already-completed changes, absent hosts files, unavailable recovery storage, interrupted journal writes, missing checksums, oversized/unknown journal formats and injected recovery values.

## Live behavior checked

For 1.0.3, the native UI applied Maximum to Tiramisu64 while the player and BstkSVC were running. It synced Android, stopped both processes, verified shutdown, and applied all 22 pending changes (20 configuration edits, Windows hosts, and feature persistence). The actual hosts file had read-only, hidden and system attributes; its complete attribute value and access-control descriptor matched afterward, unrelated hosts entries remained intact, and CPU/RAM allocations matched for every instance. Tiramisu64 then booted and passed instance-specific Android inspection; a post-boot Maximum review reported zero pending operations. The persistence patch's recovery also restored the original player and flags during a separate controlled check. All three retained recovery points passed their full integrity audit.

The 1.0.1 regression tests cover retention across root/debloat and mixed time zones, protected unfinished records, truncated files, same-length file corruption, valid-JSON journal corruption, interrupted deletion, unexpected files, cloud archive ownership, restore preflight, operation-lock conflicts, and streaming copies with concurrent writers excluded. New journals carry checksums; old 1.0.0 journals remain compatible.

The updated Review → Apply → verified-result → no-changes flow was exercised through the native UI against an isolated configuration fixture. Review left the file unchanged; Apply changed the selected key, preserved CPU/RAM, created a checked recovery point, and displayed success. Live retention reduced 15 existing recovery points to the newest three, all of which passed a full integrity audit.

The fixed buttons remained visible at 600×700 and at 800×620 with 200% text size. A deliberately corrupted fixture backup triggered a visible warning, failed its integrity check, and disabled Restore; manually deleting that fixture backup left the active configuration untouched.

| Check | Observed result |
|---|---|
| Native UI from an isolated folder containing only the executable | Starts, detects the installed emulator and responds to navigation. |
| Desktop and compact layouts | Checked at wide and smaller windows, including 600×700 and 800×620; 150% and 200% text sizing reflows navigation/content with scrolling. Native Windows DPI handling remains enabled. |
| BlueStacks X / Services removal | Program folders, cloud profiles/updater caches, matching Run value, registrations, protocol and shortcuts removed from active locations with recovery copies. |
| Cloud removal → restore → removal | Completed, with exact read-back checks. Local player and Android data remained available. |
| Android 9/11/13 after cloud removal | All three reached Android and supported instance-specific ADB queries/screenshots. |
| Concurrent instance inspection | Three simultaneous package inspections used separate owned ADB servers and completed. |
| Wrong-instance ADB selection | Refused before guest changes. |
| Android ad-service disable and animation settings | Applied, verified, restored to their exact previous states, and reapplied. |
| Rooted network policy | Per-instance module installation, IPv4/IPv6 launcher rules and hosts overlay checked. Cold boots preserved rules/overlay; Google Play reached its sign-in page. |
| Network scope update | Owned modules migrated to BlueStacks-only domains. User/other hosts entries are preserved. |
| Integrity patch equivalence | Patching the original local player backup with Rust produced byte-for-byte the installed companion-patched player. One branch site changed. |
| Native VHD inspection | Actual VHD backup attached read-only, correct 8 GiB disk/ext4 region detected and detached. |
| Native offline system preparation | Verified on an expendable copied system disk before live root testing. |
| Complete native root repair on Android 11 | All six stages passed, including cold boot, Magisk root, original bindmount restoration, no competing `su`, and no exact bootstrap remnants. |
| Per-instance unroot on Android 11 | Removed Magisk/its modules/manager and verified root absent after reboot. |
| Root installation from that unrooted state | Complete native installation and verification passed. |
| Root-operation recovery | Both the new-root and unroot operation copies restored successfully; Magisk verification passed after restoring the rooted state. |
| Shared-system restoration | Removed root across the three instances, restored every original master and player, and verified all three restored Android versions booted without the Magisk daemon/manager. |
| Shared-system recovery | Restored the full pre-test recovery copy after the all-instance restore, returning the existing rooted system/data/player files. |

The initial filesystem and legacy ADB integration failures during development were detected and recovered. The final filesystem command behavior matches the companion's directory/relative-filename semantics; installer success is captured from both stdout and stderr.

## Scope limits

The complete root-installation cycles in the table were performed for the original Rust release. Version 1.0.1 rechecks the changed recovery/copy routines and UI through the regression suite and isolated fixtures; it does not repeat the invasive full root installation on each Android version.

The complete native installation/repair/unroot cycle was exercised on Android 11. Android 9 and 13 were exercised for boot, ADB, existing root verification, root network controls and shared-system unroot/restore. MSI App Player and unrelated BlueStacks releases need independent live validation.

The Google Play test stops at the sign-in screen. No user's account credentials, purchases, game saves or game-specific anti-cheat behavior were used for testing. No game FPS benchmark or universal “all traffic is blocked” claim is made. Network snapshots are process-owned TCP endpoints plus recent-log domains, not decrypted traffic inspection.

Local private logs, raw test data and recovery copies are excluded from Git. Selected UI/Android screenshots in `docs/images` contain no account credentials.
