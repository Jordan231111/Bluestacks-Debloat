//! Conservative port of BluestacksRoot/tools/bsr_engine.ps1's primary-anchor
//! detector. Rooting also uses the companion's named fallback anchors. The manual
//! patch stays primary-only. Neither path accepts forced matches or fixed offsets.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatchReport {
    pub offsets: Vec<usize>,
    pub already_patched: usize,
    pub sha256: String,
}
#[derive(Debug)]
struct Section {
    raw: usize,
    size: usize,
    rva: u32,
    text: bool,
}
fn u16at(b: &[u8], n: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(
        b.get(n..n + 2).context("Truncated PE")?.try_into()?,
    ))
}
fn u32at(b: &[u8], n: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        b.get(n..n + 4).context("Truncated PE")?.try_into()?,
    ))
}
fn sections(b: &[u8]) -> Result<Vec<Section>> {
    ensure!(
        b.len() >= 0x100 && b.starts_with(b"MZ"),
        "Not a PE executable"
    );
    let pe = u32at(b, 0x3c)? as usize;
    ensure!(b.get(pe..pe + 4) == Some(b"PE\0\0"), "Invalid PE header");
    ensure!(
        u16at(b, pe + 4)? == 0x8664,
        "Only x64 HD-Player builds are supported"
    );
    let n = u16at(b, pe + 6)? as usize;
    let opt = u16at(b, pe + 20)? as usize;
    ensure!(
        n > 0 && n < 97 && opt >= 32 && u16at(b, pe + 24)? == 0x20b,
        "Invalid PE optional header"
    );
    let table = pe + 24 + opt;
    ensure!(table + n * 40 <= b.len(), "Truncated PE section table");
    let mut sections = Vec::new();
    for i in 0..n {
        let s = table + i * 40;
        let raw = u32at(b, s + 20)? as usize;
        let size = u32at(b, s + 16)? as usize;
        ensure!(
            size == 0
                || raw >= table + n * 40 && raw.checked_add(size).is_some_and(|e| e <= b.len()),
            "Invalid section bounds"
        );
        sections.push(Section {
            raw,
            size,
            rva: u32at(b, s + 12)?,
            text: &b[s..s + 8] == b".text\0\0\0",
        });
    }
    Ok(sections)
}

pub fn inspect(b: &[u8]) -> Result<PatchReport> {
    inspect_integrity(b, false)
}

fn inspect_integrity(b: &[u8], fallback: bool) -> Result<PatchReport> {
    let sections = sections(b)?;
    let text: Vec<_> = sections.iter().filter(|s| s.text).collect();
    ensure!(text.len() == 1, "Expected one .text section");
    let text = text[0];
    let mut anchors = BTreeSet::new();
    for needle in [
        b"Verified the disk integrity!\0".as_slice(),
        b"Failed to verify the disk integrity!\0".as_slice(),
    ] {
        for (offset, _) in b
            .windows(needle.len())
            .enumerate()
            .filter(|(_, w)| *w == needle)
        {
            if let Some(s) = sections
                .iter()
                .find(|s| offset >= s.raw && offset < s.raw + s.size)
            {
                anchors.insert(s.rva as i64 + (offset - s.raw) as i64);
            }
        }
    }
    let mut result = integrity_sites(b, text, &anchors, 0xe0)?;
    if fallback && result.offsets.is_empty() && result.already_patched == 0 {
        // The companion uses these anchors only if no primary site matched.
        for needle in [
            b"plrDiskCheckThreadEntry\0".as_slice(),
            b"Shutting down: disk file have been illegally tampered with!\0",
            b"Failed to verify the file\0",
            b"In warmup mode: Stopping player.\0",
        ] {
            for (offset, _) in b
                .windows(needle.len())
                .enumerate()
                .filter(|(_, w)| *w == needle)
            {
                if let Some(section) = sections
                    .iter()
                    .find(|s| offset >= s.raw && offset + needle.len() <= s.raw + s.size)
                {
                    anchors.insert(section.rva as i64 + (offset - section.raw) as i64);
                }
            }
        }
        result = integrity_sites(b, text, &anchors, 0x700)?;
    }
    ensure!(
        (1..=8).contains(&(result.offsets.len() + result.already_patched)),
        "No validated integrity patch sites (or too many matches)"
    );
    Ok(result)
}

fn integrity_sites(
    b: &[u8],
    text: &Section,
    anchors: &BTreeSet<i64>,
    window: usize,
) -> Result<PatchReport> {
    let mut offsets = Vec::new();
    let mut already_patched = 0;
    for t in text.raw + 5..(text.raw + text.size).saturating_sub(3) {
        if b[t - 5] != 0xe8
            || b[t..t + 2] != [0x84, 0xc0]
            || !(b[t + 2] == 0x74 || b[t + 2..t + 4] == [0x90, 0x90])
        {
            continue;
        }
        // Validate CALL target and short conditional destination inside executable code.
        let call = text.rva as i64
            + (t - text.raw) as i64
            + i32::from_le_bytes(b[t - 4..t].try_into()?) as i64;
        if call < text.rva as i64 || call >= text.rva as i64 + text.size as i64 {
            continue;
        }
        if b[t + 2] == 0x74 {
            let dest = t as i64 + 4 + b[t + 3] as i8 as i64;
            if dest < text.raw as i64 || dest >= (text.raw + text.size) as i64 {
                continue;
            }
        }
        let lo = text.raw.max(t.saturating_sub(window));
        let hi = (text.raw + text.size - 7).min(t + window);
        let matched = (lo..hi).any(|p| {
            matches!(b[p], 0x48 | 0x4c) && b[p + 1] == 0x8d && b[p + 2] & 0xc7 == 0x05 && {
                let dest = text.rva as i64
                    + (p + 7 - text.raw) as i64
                    + i32::from_le_bytes(b[p + 3..p + 7].try_into().unwrap()) as i64;
                anchors.contains(&dest)
            }
        });
        if matched {
            if b[t + 2] == 0x90 {
                already_patched += 1;
            } else {
                offsets.push(t + 2);
            }
        }
    }
    Ok(PatchReport {
        offsets,
        already_patched,
        sha256: crate::platform::hash(b),
    })
}
pub(crate) fn companion_patched(b: &[u8]) -> Result<(Vec<u8>, PatchReport)> {
    apply_integrity(b, inspect_integrity(b, true)?)
}
pub fn patched(b: &[u8]) -> Result<(Vec<u8>, PatchReport)> {
    apply_integrity(b, inspect(b)?)
}
fn apply_integrity(b: &[u8], report: PatchReport) -> Result<(Vec<u8>, PatchReport)> {
    let mut out = b.to_vec();
    for &offset in &report.offsets {
        out[offset..offset + 2].copy_from_slice(&[0x90, 0x90]);
    }
    Ok((out, report))
}

/// Prevent the optional remote configuration refresh from overwriting selected
/// local feature flags. The equal-length URL change leaves code/layout intact.
/// Require one NUL-terminated endpoint in mapped data and a real .text reference.
pub fn persistent_features(b: &[u8]) -> Result<(Vec<u8>, PatchReport)> {
    let mut output = b.to_vec();
    let offset = PlayerEndpoint::Features.disable(&mut output)?;
    Ok((
        output,
        PatchReport {
            offsets: offset.into_iter().collect(),
            already_patched: usize::from(offset.is_none()),
            sha256: crate::platform::hash(b),
        },
    ))
}

#[derive(Clone, Copy)]
pub(crate) enum PlayerEndpoint {
    Features,
    TitleBar,
}

impl PlayerEndpoint {
    /// Change only an exact request path. No code, shared server name or
    /// subscription state is touched. Validate before changing even one byte.
    pub(crate) fn disable(self, b: &mut [u8]) -> Result<Option<usize>> {
        match self {
            Self::Features => disable_endpoint(
                b,
                b"/app_player/get_conf_updates\0",
                b"/app_player/bsd_conf_updates\0",
            ),
            Self::TitleBar => disable_endpoint(
                b,
                b"/app_player/get_topbar_icons\0",
                b"/app_player/bsd_topbar_icons\0",
            ),
        }
    }
}

fn disable_endpoint<const N: usize>(
    b: &mut [u8],
    original: &[u8; N],
    patched: &[u8; N],
) -> Result<Option<usize>> {
    let sections = sections(b)?;
    let mut texts = sections.iter().filter(|s| s.text);
    let text = texts.next().context("Missing .text section")?;
    ensure!(texts.next().is_none(), "Expected one .text section");
    let mut matches = b
        .windows(N)
        .enumerate()
        .filter(|(_, value)| *value == original || *value == patched);
    let (offset, found) = matches
        .next()
        .context("This version of HD-Player does not have the expected request path")?;
    ensure!(
        matches.next().is_none(),
        "More than one matching player request path"
    );
    let already = found == patched;
    let data = sections
        .iter()
        .find(|s| {
            !s.text
                && offset >= s.raw
                && offset
                    .checked_add(N)
                    .is_some_and(|end| end <= s.raw + s.size)
        })
        .context("Player request path is outside a mapped data section")?;
    let endpoint_rva = data.rva as i64 + (offset - data.raw) as i64;
    let referenced = (text.raw..(text.raw + text.size).saturating_sub(6)).any(|at| {
        matches!(b[at], 0x48 | 0x4c)
            && b[at + 1] == 0x8d
            && b[at + 2] & 0xc7 == 0x05
            && text.rva as i64
                + (at + 7 - text.raw) as i64
                + i32::from_le_bytes(b[at + 3..at + 7].try_into().unwrap()) as i64
                == endpoint_rva
    });
    ensure!(referenced, "Player request path has no validated reference");
    if already {
        return Ok(None);
    }
    b[offset..offset + N].copy_from_slice(patched);
    Ok(Some(offset))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Vec<u8> {
        let mut b = vec![0; 0x900];
        b[..2].copy_from_slice(b"MZ");
        b[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        b[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
        b[0x86..0x88].copy_from_slice(&2u16.to_le_bytes());
        b[0x94..0x96].copy_from_slice(&0xf0u16.to_le_bytes());
        b[0x98..0x9a].copy_from_slice(&0x20bu16.to_le_bytes());
        for (at, name, rva, raw, size) in [
            (0x188, b".text\0\0\0", 0x1000u32, 0x200u32, 0x200u32),
            (0x1b0, b".rdata\0\0", 0x2000, 0x500, 0x100),
        ] {
            b[at..at + 8].copy_from_slice(name);
            b[at + 12..at + 16].copy_from_slice(&rva.to_le_bytes());
            b[at + 16..at + 20].copy_from_slice(&size.to_le_bytes());
            b[at + 20..at + 24].copy_from_slice(&raw.to_le_bytes());
        }
        b[0x280] = 0xe8;
        b[0x281..0x285].copy_from_slice(&(-69i32).to_le_bytes());
        b[0x285..0x289].copy_from_slice(&[0x84, 0xc0, 0x74, 0x20]);
        b[0x2a0..0x2a3].copy_from_slice(&[0x48, 0x8d, 0x0d]);
        b[0x2a3..0x2a7].copy_from_slice(&0xf59i32.to_le_bytes());
        let s = b"Verified the disk integrity!\0";
        b[0x500..0x500 + s.len()].copy_from_slice(s);
        b
    }
    fn feature_fixture() -> Vec<u8> {
        let mut b = fixture();
        let endpoint = b"/app_player/get_conf_updates\0";
        b[0x540..0x540 + endpoint.len()].copy_from_slice(endpoint);
        b[0x320..0x323].copy_from_slice(&[0x48, 0x8d, 0x0d]);
        b[0x323..0x327].copy_from_slice(&0xf19i32.to_le_bytes());
        b
    }
    #[test]
    fn title_bar_is_independent_idempotent_and_refuses_ambiguous_data() {
        let mut b = feature_fixture();
        let path = b"/app_player/get_topbar_icons\0";
        b[0x580..0x580 + path.len()].copy_from_slice(path);
        let endpoint = PlayerEndpoint::TitleBar;
        let original = b.clone();
        assert!(endpoint.disable(&mut b).is_err());
        assert_eq!(b, original);
        b[0x330..0x333].copy_from_slice(&[0x48, 0x8d, 0x0d]);
        b[0x333..0x337].copy_from_slice(&0xf49i32.to_le_bytes());
        let before = b.clone();
        assert_eq!(endpoint.disable(&mut b).unwrap(), Some(0x580));
        assert_eq!(before.iter().zip(&b).filter(|(a, b)| a != b).count(), 3);
        assert_eq!(endpoint.disable(&mut b).unwrap(), None);
        assert_eq!(
            PlayerEndpoint::Features.disable(&mut b).unwrap(),
            Some(0x540)
        );
        b[0x5c0..0x5c0 + path.len()].copy_from_slice(path);
        let previous = b.clone();
        assert!(endpoint.disable(&mut b).is_err());
        assert_eq!(b, previous);
    }
    #[test]
    fn feature_patch_is_targeted_idempotent_and_composes_with_integrity_patch() {
        let before = feature_fixture();
        let (after, report) = persistent_features(&before).unwrap();
        assert_eq!(report.offsets, vec![0x540]);
        assert_eq!(before.iter().zip(&after).filter(|(a, b)| a != b).count(), 3);
        let (again, report) = persistent_features(&after).unwrap();
        assert_eq!(again, after);
        assert_eq!(report.already_patched, 1);
        let (both, _) = patched(&after).unwrap();
        assert_eq!(persistent_features(&both).unwrap().0, both);
        assert_eq!(inspect(&both).unwrap().already_patched, 1);
    }
    #[test]
    fn feature_patch_rejects_ambiguous_unreferenced_and_overlay_matches() {
        let mut b = feature_fixture();
        let endpoint = b"/app_player/get_conf_updates\0";
        b[0x580..0x580 + endpoint.len()].copy_from_slice(endpoint);
        assert!(persistent_features(&b).is_err());
        let mut b = feature_fixture();
        b[0x320] = 0;
        assert!(persistent_features(&b).is_err());
        let mut b = fixture();
        b[0x800..0x800 + endpoint.len()].copy_from_slice(endpoint);
        assert!(persistent_features(&b).is_err());
        assert!(persistent_features(b"unsupported").is_err());
    }
    #[test]
    fn patch_changes_only_validated_branch_and_is_idempotent() {
        let b = fixture();
        let (out, report) = patched(&b).unwrap();
        assert_eq!(report.offsets, vec![0x287]);
        let changed: Vec<_> = b
            .iter()
            .zip(&out)
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(changed, vec![0x287, 0x288]);
        let (again, report) = patched(&out).unwrap();
        assert_eq!(out, again);
        assert!(report.offsets.is_empty());
        assert_eq!(report.already_patched, 1);
    }
    #[test]
    fn root_workflow_uses_companion_fallback_only_when_primary_does_not_match() {
        let mut b = fixture();
        b[0x500..0x540].fill(0);
        let anchor = b"plrDiskCheckThreadEntry\0";
        b[0x500..0x500 + anchor.len()].copy_from_slice(anchor);
        assert!(
            patched(&b).is_err(),
            "Manual patch keeps its primary-only behavior"
        );
        let (after, report) = companion_patched(&b).unwrap();
        assert_eq!(report.offsets, vec![0x287]);
        assert_eq!(b.iter().zip(&after).filter(|(a, b)| a != b).count(), 2);
        assert_eq!(companion_patched(&after).unwrap().0, after);
        b[0x2a3..0x2a7].copy_from_slice(&0i32.to_le_bytes());
        assert!(companion_patched(&b).is_err());
    }
    #[test]
    fn rejects_a_nearby_string_without_a_valid_reference() {
        let mut b = fixture();
        b[0x2a3..0x2a7].copy_from_slice(&0i32.to_le_bytes());
        assert!(inspect(&b).is_err());
    }
    #[test]
    fn arbitrary_and_truncated_binaries_are_rejected_without_panics() {
        for len in 0..1024 {
            let mut b = vec![0; len];
            if len >= 2 {
                b[..2].copy_from_slice(b"MZ");
            }
            assert!(inspect(&b).is_err());
        }
    }
    #[test]
    fn no_binary_patch_without_anchor() {
        let mut b = vec![0; 1024];
        b[..2].copy_from_slice(b"MZ");
        b[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        assert!(patched(&b).is_err());
    }
}
