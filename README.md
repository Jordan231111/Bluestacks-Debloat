# BlueStacks Debloat

A native Windows app to clean up BlueStacks 5, remove its cloud companions, tune settings, and manage root.

**[Download BluestacksDebloat.exe](https://github.com/Jordan231111/Bluestacks-Debloat/releases/latest/download/BluestacksDebloat.exe)** · [Release notes](https://github.com/Jordan231111/Bluestacks-Debloat/releases/latest)

Windows 10/11 **64-bit**. Download and double-click the executable. No Rust installation or separate runtime is needed.

![BlueStacks Debloat desktop app](docs/images/desktop.png)

## What it does

| Feature | What you get |
|---|---|
| **Debloat** | Start on the home screen, reduce ads and usage reporting, stop Smart Downloads and disable selected optional Android apps. |
| **Check what changed** | See which shared switches are on, off or unavailable. Check again after a restart to spot settings BlueStacks reset. |
| **Windows options** | Control automatic desktop shortcuts, Discord activity sharing and the scheduled BlueStacks helper. |
| **Hide title bar offers** | Hide downloaded Play & Win and Get Prime shortcuts with an optional, reversible player edit. |
| **Multiple instances** | Select several instances, review once, and debloat them in a queue with a result and recovery copy for each. |
| **Remove BlueStacks X** | Remove X/Store and the separate cloud Services companion while keeping the local emulator and Android data. |
| **Maximum preset** | Select the available debloat and tuning options, including a 240 FPS limit. **CPU cores and RAM stay unchanged.** |
| **Root BlueStacks** | A dedicated Magisk tab with guided installation, repair, verification, unroot, and disk recovery. |
| **Network controls** | Inspect BlueStacks connections, block two BlueStacks advertising domains, and optionally isolate its launcher from the Internet. Google and game domains are excluded. |
| **Backups & restore** | Keep the newest 3 verified recovery actions automatically, including every instance in a batch. Check integrity, restore changes, or delete a backup manually. |

The interface adapts to smaller windows and Windows display scaling, with adjustable text size.

## Get started

1. Open the app, accept the Windows administrator prompt and select **Choose cleanup options**.
2. In **Debloat & tune**, check the instances you use. **Recommended** skips Store startup and selects ad settings, usage reporting and automatic downloads. It leaves the player executable, CPU, RAM and cloud apps alone.
3. Select **Review changes**. Expand any row to see the details. Save your games before applying PC changes. Review tells you when BlueStacks will close. The app creates a recovery copy and checks what changed.
4. For optional Android cleanup, open **Android apps**. If local tools are off, review and apply **ADB setup** here. Then scan, choose apps, review and apply. Stopped instances can run one at a time. Already running instances stay open.

**After restarting BlueStacks**, select **Overview → Check again**. The switches describe the current configuration. A feature can be available even if its user preference is off. The home screen can still show game suggestions from the launcher. Google account and sign-in components are excluded from cleanup.

**Just want to hide Play & Win and Get Prime?** In **Debloat & tune**, choose **Clear options** → **Hide title bar offers** → **Review changes** → **Apply**. The Windows player downloads these buttons separately from Android ads. This changes the digital signature of `HD-Player.exe` for the installation and may hide other downloaded shortcuts. Use **Backups & restore** to undo it. This option requires neither Android tools nor root.

Already using **KernelSU**? Enable **Shell** in KernelSU Manager and keep **Magic Mount-rs** enabled before using Network root controls. The **Root BlueStacks** tab installs Magisk. Leave it alone on a KernelSU instance.

Maximum also stops new app shortcuts and Discord activity sharing. It includes two reversible player edits for title bar offers and feature persistence. The scheduled helper is a separate manual choice because pausing it can affect maintenance checks. Review and apply each stage separately. Use **Backups & restore** to undo debloat changes, or the Root tab for disk recovery.

If one independent option fails, successful changes stay applied. The app shows what applied, failed or was skipped. Related cloud-removal steps and root-installation stages stay together for recovery.

## Before you use it

- Tested on **BlueStacks 5.22.297.1001** with fresh Nougat 32-bit and Android 13 instances. The [validation record](docs/VALIDATION.md) describes host cleanup, restoration, Android app states and the separate rooting tests on earlier builds.
- Rooting and binary patching are optional advanced features. Some games reject rooted devices. A higher FPS limit does not guarantee higher performance and can increase power use.
- Launcher isolation also disables its online recommendations, search, and Store features. It requires Magisk, or KernelSU with an active Magic Mount-rs metamodule.
- Recovery copies use disk space. Unfinished or damaged recovery points stay visible for inspection. Root recovery restores data to its saved point in time. This release is unsigned.

## Learn more

[Usage & recovery](docs/RUNBOOK.md) · [Rooting](docs/ROOTING.md) · [Exact changes](docs/WHAT-IT-REMOVES.md) · [CLI](docs/CLI.md) · [Build from source](docs/BUILDING.md)

The existing [CC BY-NC-ND 4.0 license](LICENSE) applies to this project. Bundled root tools retain their [own licenses and source attribution](assets/root/NOTICE.md). Root support derives from [BluestacksRoot](https://github.com/Jordan231111/BluestacksRoot). No proprietary BlueStacks executables or virtual disks are redistributed.
