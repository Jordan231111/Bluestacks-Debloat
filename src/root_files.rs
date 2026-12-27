use crate::{
    platform,
    root_assets::Assets,
    virtual_disk::{Disk, copy_exact},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::Duration,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_SHARE_READ, MOVEFILE_WRITE_THROUGH, MoveFileExW, ReplaceFileW,
};

struct HashingReader {
    file: File,
    hash: Sha256,
}
impl Read for HashingReader {
    fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
        let n = self.file.read(bytes)?;
        self.hash.update(&bytes[..n]);
        Ok(n)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Backup {
    pub source: PathBuf,
    pub saved: PathBuf,
    pub sha256: String,
    pub length: u64,
}
pub fn hash_file(path: &Path) -> Result<String> {
    let mut f = File::open(path)?;
    let mut b = vec![0; 4 * 1024 * 1024];
    let mut hash = Sha256::new();
    loop {
        let n = f.read(&mut b)?;
        if n == 0 {
            break;
        }
        hash.update(&b[..n]);
    }
    Ok(platform::hex(&hash.finalize()))
}
pub fn copy_file(source: &Path, dest: &Path, log: &mut impl FnMut(String)) -> Result<String> {
    let parent = dest.parent().context("Backup target has no parent")?;
    fs::create_dir_all(parent)?;
    let temp = parent.join(format!(".bsd-copy-{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| {
        // Keep writers/deleters out while hashing the same bytes that are copied.
        let file = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(source)?;
        let size = file.metadata()?.len();
        let mut input = HashingReader {
            file,
            hash: Sha256::new(),
        };
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        let mut bucket = 0;
        copy_exact(&mut input, &mut output, size, &mut |done, total| {
            let p = done.saturating_mul(100) / total.max(1);
            if p >= bucket + 10 {
                bucket = p;
                log(format!(
                    "Copying {}: {p}%",
                    source.file_name().unwrap_or_default().to_string_lossy()
                ));
            }
        })?;
        output.sync_all()?;
        drop(output);
        log(format!(
            "Verifying the recovery copy of {}",
            source.file_name().unwrap_or_default().to_string_lossy()
        ));
        let hash = platform::hex(&input.hash.finalize());
        ensure!(hash_file(&temp)? == hash, "Disk backup verification failed");
        let ok = unsafe {
            if dest.exists() {
                ReplaceFileW(
                    platform::wide(dest).as_ptr(),
                    platform::wide(&temp).as_ptr(),
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    std::ptr::null(),
                )
            } else {
                MoveFileExW(
                    platform::wide(&temp).as_ptr(),
                    platform::wide(dest).as_ptr(),
                    MOVEFILE_WRITE_THROUGH,
                )
            }
        };
        ensure!(
            ok != 0,
            "Replace {}: {}",
            dest.display(),
            std::io::Error::last_os_error()
        );
        Ok(hash)
    })();
    if temp.exists() {
        let _ = fs::remove_file(temp);
    }
    result
}
pub fn backup(source: &Path, dest: &Path, log: &mut impl FnMut(String)) -> Result<Backup> {
    ensure!(!dest.exists(), "Refusing to overwrite an operation backup");
    let sha256 = copy_file(source, dest, log)?;
    Ok(Backup {
        source: source.into(),
        saved: dest.into(),
        sha256,
        length: dest.metadata()?.len(),
    })
}
pub fn restore(b: &Backup, log: &mut impl FnMut(String)) -> Result<()> {
    ensure!(
        b.saved.metadata()?.len() == b.length && hash_file(&b.saved)? == b.sha256,
        "Recovery copy is incomplete or changed: {}",
        b.saved.display()
    );
    ensure!(
        copy_file(&b.saved, &b.source, log)? == b.sha256,
        "Restored file hash differs"
    );
    Ok(())
}

/// Match the companion's size, PE-header and installed-version checks before
/// accepting HD-Player.exe.bak, which may have survived a BlueStacks update.
pub(crate) fn validate_player_backup(player: &Path, backup: &Path) -> Result<()> {
    let current = fs::metadata(player)?;
    let saved = fs::metadata(backup)?;
    ensure!(
        saved.is_file() && saved.len() >= 512 && saved.len() == current.len(),
        "Player backup size does not match the installed player"
    );
    let mut file = File::open(backup)?;
    let mut header = [0; 64];
    file.read_exact(&mut header)?;
    ensure!(header.starts_with(b"MZ"), "Invalid player backup header");
    let offset = u32::from_le_bytes(header[60..64].try_into()?) as u64;
    ensure!(
        offset >= 64 && offset <= saved.len() - 24,
        "Invalid player backup offset"
    );
    file.seek(SeekFrom::Start(offset))?;
    let mut signature = [0; 4];
    file.read_exact(&mut signature)?;
    ensure!(&signature == b"PE\0\0", "Invalid player backup signature");
    ensure!(
        file_version(player)? == file_version(backup)?,
        "Player backup version does not match the installed player. Refusing to restore a different build."
    );
    Ok(())
}

fn file_version(path: &Path) -> Result<(u32, u32)> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
    };
    let path = platform::wide(path);
    let size = unsafe { GetFileVersionInfoSizeW(path.as_ptr(), std::ptr::null_mut()) };
    ensure!(size > 0, "Cannot read player version");
    let mut bytes = vec![0u32; (size as usize).div_ceil(4)];
    ensure!(
        unsafe { GetFileVersionInfoW(path.as_ptr(), 0, size, bytes.as_mut_ptr().cast()) } != 0,
        "Cannot read player version data"
    );
    let mut value = std::ptr::null_mut();
    let mut length = 0;
    ensure!(
        unsafe {
            VerQueryValueW(
                bytes.as_ptr().cast(),
                platform::wide("\\").as_ptr(),
                &mut value,
                &mut length,
            )
        } != 0
            && !value.is_null()
            && length as usize >= std::mem::size_of::<VS_FIXEDFILEINFO>(),
        "Missing player version"
    );
    // VerQueryValue returns a pointer into bytes, kept alive until after this read.
    let version = unsafe { std::ptr::read_unaligned(value.cast::<VS_FIXEDFILEINFO>()) };
    ensure!(
        version.dwSignature == 0xfeef04bd,
        "Invalid player version signature"
    );
    Ok((version.dwFileVersionMS, version.dwFileVersionLS))
}

#[derive(Clone, Debug)]
pub struct SystemFile {
    pub path: String,
    pub source: PathBuf,
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
}
fn dfs_path(path: &Path) -> Result<String> {
    let p = path.to_string_lossy().replace('\\', "/");
    ensure!(
        !p.contains(['"', '\r', '\n']),
        "Unsupported debugfs path characters"
    );
    Ok(format!("\"{p}\""))
}
fn dfs(assets: &Assets, image: &Path, args: &[String]) -> Result<String> {
    let mut command = args.to_vec();
    command.push(image.to_string_lossy().replace('\\', "/"));
    Ok(String::from_utf8_lossy(&platform::run_merged(
        &assets.debugfs,
        &command,
        Duration::from_secs(120),
    )?)
    .into_owned())
}
pub fn edit_system(
    vhd: &Path,
    assets: &Assets,
    files: &[SystemFile],
    remove: &[&str],
    log: &mut impl FnMut(String),
) -> Result<()> {
    let mut disk = Disk::attach(vhd, false)?;
    let region = disk.ext4()?;
    let image = assets
        .directory
        .join(format!("system-{}.img", uuid::Uuid::new_v4()));
    let result = (|| {
        log(format!(
            "Staging the Android system partition ({:.1} GiB)",
            region.length as f64 / 1073741824.0
        ));
        let mut bucket = 0;
        disk.carve(region, &image, |done, total| {
            let p = done * 100 / total;
            if p >= bucket + 10 {
                bucket = p;
                log(format!("Reading system image: {p}%"));
            }
        })?;
        let mut commands = [
            "/android",
            "/android/system",
            "/android/system/etc",
            "/android/system/etc/init",
            "/android/system/etc/init/magisk",
        ]
        .into_iter()
        .map(|p| format!("mkdir {p}"))
        .collect::<Vec<_>>();
        for f in files {
            ensure!(
                f.path.starts_with("/android/system/") && !f.path.contains(['"', '\n', '\r', ' ']),
                "Invalid Android system target"
            );
            let (parent, name) = f.path.rsplit_once('/').context("Missing system parent")?;
            commands.push(format!("cd {parent}"));
            commands.push(format!("rm {name}"));
            commands.push(format!("write {} {name}", dfs_path(&f.source)?));
            commands.push(format!("sif {name} mode 0{:o}", 0o100000 | f.mode));
            commands.push(format!("sif {name} uid {}", f.uid));
            commands.push(format!("sif {name} gid {}", f.gid));
            commands.push(format!("sif {name} links_count 1"));
        }
        for path in remove {
            ensure!(
                path.starts_with("/android/system/"),
                "Invalid removal target"
            );
            commands.push(format!("rm {path}"));
        }
        let cmdfile = assets.directory.join("filesystem-commands.txt");
        platform::atomic_write(&cmdfile, commands.join("\n").as_bytes())?;
        let batch = dfs(
            assets,
            &image,
            &[
                "-w".into(),
                "-f".into(),
                cmdfile.to_string_lossy().replace('\\', "/"),
            ],
        )?;
        for (index, f) in files.iter().enumerate() {
            let stat = dfs(assets, &image, &["-R".into(), format!("stat {}", f.path)])?;
            ensure!(
                stat_matches(&stat, f.source.metadata()?.len(), f.mode, f.uid, f.gid),
                "System-file metadata verification failed: {}\n{stat}\nFilesystem tool output:\n{batch}",
                f.path
            );
            let extracted = assets.directory.join(format!("verify-{index}.bin"));
            if extracted.exists() {
                fs::remove_file(&extracted)?;
            }
            dfs(
                assets,
                &image,
                &[
                    "-R".into(),
                    format!("dump {} {}", f.path, dfs_path(&extracted)?),
                ],
            )?;
            ensure!(
                hash_file(&extracted)? == hash_file(&f.source)?,
                "System-file content verification failed: {}",
                f.path
            );
            fs::remove_file(extracted)?;
        }
        for path in remove {
            let stat = dfs(assets, &image, &["-R".into(), format!("stat {path}")])?;
            ensure!(
                !stat.contains("Inode:") && stat.contains("File not found"),
                "Could not verify bootstrap removal: {path}\n{stat}"
            );
        }
        ensure!(
            image.metadata()?.len() == region.length,
            "Filesystem tool resized its staging image"
        );
        log("System edits verified; committing the staged partition".into());
        let mut bucket = 0;
        disk.write_back(region, &image, |done, total| {
            let p = done * 100 / total;
            if p >= bucket + 10 {
                bucket = p;
                log(format!("Writing system image: {p}%"));
            }
        })?;
        Ok(())
    })();
    let detached = disk.detach();
    if image.exists() {
        let _ = fs::remove_file(&image);
    }
    result?;
    detached?;
    Ok(())
}
pub fn prep_files(a: &Assets) -> Vec<SystemFile> {
    let mut result = Vec::new();
    for name in [
        "magisk32",
        "magisk64",
        "magiskinit",
        "magiskpolicy",
        "stub.apk",
    ] {
        result.push(SystemFile {
            path: format!("/android/system/etc/init/magisk/{name}"),
            source: a.databin.join(name),
            mode: 0o700,
            uid: 0,
            gid: 0,
        });
    }
    for (name, path, mode, uid) in [
        ("config", "/android/system/etc/init/magisk/config", 0o700, 0),
        (
            "bsr_boot.sh",
            "/android/system/etc/init/magisk/bsr_boot.sh",
            0o700,
            0,
        ),
        (
            "bootanim.rc",
            "/android/system/etc/init/bootanim.rc",
            0o664,
            1000,
        ),
        (
            "bindmount.bootstrap",
            "/android/system/bin/bindmount",
            0o755,
            0,
        ),
    ] {
        result.push(SystemFile {
            path: path.into(),
            source: a.templates.join(name),
            mode,
            uid,
            gid: uid,
        });
    }
    for path in ["/android/system/etc/bsr_su", "/android/system/xbin/su"] {
        result.push(SystemFile {
            path: path.into(),
            source: a.bootstrap.clone(),
            mode: 0o6755,
            uid: 0,
            gid: 0,
        });
    }
    result
}
pub fn clean_files(a: &Assets) -> Vec<SystemFile> {
    vec![SystemFile {
        path: "/android/system/bin/bindmount".into(),
        source: a.templates.join("bindmount.stock"),
        mode: 0o775,
        uid: 1000,
        gid: 1000,
    }]
}
fn stat_matches(stat: &str, length: u64, mode: u32, uid: u32, gid: u32) -> bool {
    let mode_ok = regex::Regex::new(r"Mode:\s*([0-7]+)")
        .unwrap()
        .captures(stat)
        .and_then(|c| u32::from_str_radix(&c[1], 8).ok())
        == Some(mode);
    mode_ok
        && stat.contains("Inode:")
        && [
            ("Size", length),
            ("User", uid as u64),
            ("Group", gid as u64),
            ("Links", 1),
        ]
        .iter()
        .all(|(key, v)| {
            regex::Regex::new(&format!(r"\b{key}:\s*{v}\b"))
                .unwrap()
                .is_match(stat)
        })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn player_backup_requires_matching_size_header_and_version() {
        let temp = tempfile::tempdir().unwrap();
        let source = PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("System32/cmd.exe");
        let backup = temp.path().join("player.bak");
        fs::copy(&source, &backup).unwrap();
        validate_player_backup(&source, &backup).unwrap();
        let mut bytes = fs::read(&backup).unwrap();
        bytes[0] = 0;
        fs::write(&backup, &bytes).unwrap();
        assert!(validate_player_backup(&source, &backup).is_err());
        fs::write(&backup, &bytes[..bytes.len() - 1]).unwrap();
        assert!(validate_player_backup(&source, &backup).is_err());
        fs::copy(&source, &backup).unwrap();
        // VS_FIXEDFILEINFO is the canonical version resource, even in a backup
        // whose extension is no longer .exe.
        let mut bytes = fs::read(&backup).unwrap();
        let signature = 0xfeef04bdu32.to_le_bytes();
        let offset = bytes.windows(4).position(|b| b == signature).unwrap();
        bytes[offset + 8] ^= 1;
        fs::write(&backup, &bytes).unwrap();
        assert!(validate_player_backup(&source, &backup).is_err());
    }
    #[test]
    fn metadata_verification_rejects_wrong_owner_or_mode() {
        let stat = "Inode: 12 Type: regular Mode: 06755\nUser: 0 Group: 0 Size: 4968\nLinks: 1";
        assert!(stat_matches(stat, 4968, 0o6755, 0, 0));
        assert!(!stat_matches(stat, 4968, 0o755, 0, 0));
        assert!(!stat_matches(stat, 4968, 0o6755, 1000, 0));
    }
    #[test]
    fn backup_round_trip_checks_corruption() {
        let t = tempfile::tempdir().unwrap();
        let a = t.path().join("source");
        let b = t.path().join("backup");
        fs::write(&a, b"original").unwrap();
        let backup = backup(&a, &b, &mut |_| {}).unwrap();
        fs::write(&a, b"changed").unwrap();
        restore(&backup, &mut |_| {}).unwrap();
        assert_eq!(fs::read(&a).unwrap(), b"original");
        fs::write(&b, b"corrupt").unwrap();
        assert!(restore(&backup, &mut |_| {}).is_err());
    }

    #[test]
    fn streamed_backup_hashes_multiple_chunks_and_excludes_concurrent_writers() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("disk");
        let saved = temp.path().join("saved");
        let bytes = (0..(8 * 1024 * 1024 + 17))
            .map(|i| (i % 251) as u8)
            .collect::<Vec<_>>();
        fs::write(&source, &bytes).unwrap();
        let mut denied = false;
        let backup = backup(&source, &saved, &mut |message| {
            if message.starts_with("Copying") {
                denied = true;
                assert!(OpenOptions::new().write(true).open(&source).is_err());
            }
        })
        .unwrap();
        assert!(denied);
        assert_eq!(backup.sha256, platform::hash(&bytes));
        assert_eq!(backup.length, bytes.len() as u64);
        assert_eq!(fs::read(saved).unwrap(), bytes);
    }
}
