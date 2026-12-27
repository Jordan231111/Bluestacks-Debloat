# Root BlueStacks from the Rust app

Select **Android 9 / Pie64**, **Android 11 / Rvc64**, or **Android 13 / Tiramisu64**, open **Root BlueStacks**, and click **Root this instance** as administrator. Existing working Magisk root is detected. The repair option deliberately runs the full installation again.

Save game progress and close other instances first. The workflow refuses another running player, stops only the selected player and its verified BstkSVC helper, then restarts the selected instance through the installation stages. Recovery copies are created before changes. CPU and RAM settings are preserved. The bundled APK, bootstrap and filesystem tools are checked against the current companion distribution's SHA-256 values before use.

## Native workflow

| Stage | Behavior |
|---|---|
| Preflight | Resolve actual `.bstk` disk references, require a supported instance, inspect VHD/VHDX content, check disk space and take the app/companion operation locks. |
| Recovery | Save and hash-check the system disk, selected Android data disk, player, config and machine file. A journal records progress before changes. |
| Preparation | Apply the guarded player patch if necessary, enable the temporary root/ADB flags, attach the VHD through Windows APIs, stage its ext4 partition and install the checked Magisk system files and bootstrap. |
| Installation | Boot the correct instance, verify ADB ownership/identity, install the manager and populate `/data/adb/magisk`. Set the per-instance root flag. |
| Initialization | Reboot, confirm the Magisk daemon and grant local shell UID 2000 access through Magisk's policy database. |
| Cleanup | Remove temporary bootstrap `su`, restore the stock bindmount script and verify system file bytes, ownership and permissions. |
| Finalization | Turn emulator root off, retain shareable readonly system/boot disk modes and leave the instance's Android data writable. |
| Verification | Cold-boot, verify Magisk root and its `su` link, inspect standard `su` locations and sweep for the exact bootstrap hash. |

Host orchestration and disk access are Rust. No PowerShell or `.cmd` root engine is invoked. The exact guest init/shell templates and open-source helper binaries are embedded; they are extracted into a temporary workspace automatically. The original `BluestacksRoot` checkout is not needed by the compiled executable.

## Comparing with blueStackRoot.cmd v23.3

The companion's **Auto** sequence is **Prep → Data → Clean → Finalize → Verify**. The desktop shows six steps because it reports the two boots inside **Data** separately. For the closest comparison use **Reinstall and repair**. Normal installation first checks for a working Magisk installation when local ADB is enabled and can stop there.

| Area | What to expect |
|---|---|
| Files | The normal APK extraction stages ten files. The optional uninstaller is excluded. The batch launcher can select an external APK. The Rust app uses its checked, bundled APK. |
| Disk selection | Both reject a root disk assigned to a different instance under `Engine`. Rust also requires current disk attachments by UUID and checks them again after shutdown. It refuses a missing or ambiguous attachment. |
| Startup | A launch with no signs of life gets 90 seconds. A slow guest gets up to 600 seconds for installation or 540 for removal. A fresh `[Ready]` for the selected guest limits the remaining ADB wait to two minutes. |
| Verification | Both require working Magisk root, the expected link, a complete inventory and a clean helper scan. Rust also checks the guest identity after reboot and reports the Magisk version. Connection retries and file transfers use the native ADB client. |
| Host settings | Rust keeps ADB local and leaves Windows Defender settings alone. The companion launcher can configure Defender exclusions. |
| Failure and recovery | The companion reports the failed stage for manual recovery. Rust additionally journals the current operation and attempts rollback from those copies. Per-instance unroot in Rust also boots the guest again to check the result. |

## Shared disks and unroot

Clones may use the same `Root.vhd`. The companion's gate script is preserved: Magisk starts only for an instance whose own `/data` contains the root flag. Rooting one instance does not create that flag in other instances.

**Unroot this instance** removes its Magisk flag, framework data/modules and manager, then reboots and checks the result. A partial preparation can use the same bootstrap fallback as BluestacksRoot. If installation stopped after Prep, use full restore to remove the temporary files on the shared master. Per-instance unroot leaves that master intact so other instances retain their root. This also removes root-dependent debloat filtering in the selected instance.

**Restore this master and shared player** matches BluestacksRoot’s `Undo -Full`. It cleans the selected guest, restores that guest’s shared system disk from `Root.vhd.bsrbak` and restores `HD-Player.exe.bak`. The player backup must match the installed size and version. All guests using this master lose root. Other Android masters remain unchanged and may stop booting if they still need the modified player. Use per-instance unroot to keep rooted peers working.

Full restore also attempts the host restoration if guest cleanup fails, then reports the unfinished cleanup. It does not claim that other Android versions are restored or verified.

## Recovery

Root journals and disk copies live under `%LOCALAPPDATA%\BluestacksDebloat\root-backups`. The Root tab lists them separately from smaller debloat backups. Restore newer root operations first.

Backups & restore lists both kinds together, supports integrity checks and manual deletion, and automatically keeps the newest three verified completed points total. Unfinished or damaged recovery stays visible for inspection. New journals have checksums, and every recorded recovery file is checked before a manual restore begins.

A root recovery copy includes the full selected Android data disk. Restoring it returns that instance's apps/data to the saved point in time. Config recovery targets root/ADB keys while preserving unrelated configuration. Applying and restoring root changes require the relevant instances to be closed; the root workflow handles shutdown itself.

Failed root operations attempt recovery automatically. A failure before committing the staged system partition leaves the source system disk unchanged. Backup hashes are checked before recovery; incomplete recovery remains visible in the journal and is not reported as success.

## CLI

```powershell
.\BluestacksDebloat.exe --instance Rvc64 root inspect
.\BluestacksDebloat.exe --instance Rvc64 root install --apply
.\BluestacksDebloat.exe --instance Rvc64 root install --repair --apply
.\BluestacksDebloat.exe --instance Rvc64 root verify
.\BluestacksDebloat.exe --instance Rvc64 root unroot --apply
.\BluestacksDebloat.exe --instance Rvc64 root full-unroot --apply
.\BluestacksDebloat.exe root-backups
.\BluestacksDebloat.exe root-restore 'C:\Users\YOU\AppData\Local\BluestacksDebloat\root-backups\OPERATION'
```

Root/install/unroot commands without `--apply` show information only. Verification can start the selected instance and returns a nonzero exit code if Magisk root is absent or verification is incomplete. In PowerShell automation, pipe GUI-subsystem executable output to `Out-String` or use `Start-Process -Wait -PassThru` when waiting for its exit code.

The corresponding component sources and checksums are described in [payload provenance](../assets/root/NOTICE.md). The native sequence is aligned with `tools/bsr_magisk.ps1` and `tools/bsr_engine.ps1` at BluestacksRoot commit `eefcc3e` (v23.3). Bundled payloads, guest templates, file modes and the per-instance gate match that source. The desktop app retains its per-operation disk journals, automatic recovery from those snapshots and private ADB server ownership. Its preparation enables local ADB with remote access off.
