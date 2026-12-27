use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, ops::Range, path::Path};

#[derive(Clone, Debug)]
pub struct Config {
    text: String,
    values: BTreeMap<String, Range<usize>>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Edit {
    pub key: String,
    pub before: String,
    pub after: String,
}

impl Config {
    pub fn read(path: &Path) -> Result<Self> {
        Self::parse(
            std::fs::read_to_string(path).with_context(|| format!("Read {}", path.display()))?,
        )
    }

    pub fn parse(text: String) -> Result<Self> {
        ensure!(
            !text.contains('\0') && !text.starts_with("\u{feff}\u{feff}"),
            "Malformed configuration encoding; no values were read"
        );
        let mut values = BTreeMap::new();
        let mut offset = 0;
        for raw in text.split_inclusive('\n') {
            let line = raw.trim_end_matches(['\r', '\n']);
            let line = if offset == 0 {
                line.trim_start_matches('\u{feff}')
            } else {
                line
            };
            let bom = if offset == 0 && text.starts_with('\u{feff}') {
                3
            } else {
                0
            };
            if let Some((left, right)) = line.split_once('=') {
                let key = left.trim();
                if !key.is_empty() && !key.starts_with('#') {
                    let trimmed = right.trim();
                    let leading = right.len() - right.trim_start().len();
                    let start = offset + bom + left.len() + 1 + leading;
                    let (value, range) = if trimmed.starts_with('"') {
                        ensure!(
                            trimmed.ends_with('"') && trimmed.len() >= 2,
                            "Malformed value for {key}"
                        );
                        (
                            &trimmed[1..trimmed.len() - 1],
                            start + 1..start + trimmed.len() - 1,
                        )
                    } else {
                        (trimmed, start..start + trimmed.len())
                    };
                    ensure!(!value.contains('"'), "Malformed value for {key}");
                    ensure!(
                        values.insert(key.to_owned(), range).is_none(),
                        "Duplicate config key: {key}"
                    );
                }
            }
            offset += raw.len();
        }
        Ok(Self { text, values })
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(|range| &self.text[range.clone()])
    }
    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.values.keys()
    }
    pub fn bytes(&self) -> &[u8] {
        self.text.as_bytes()
    }

    /// Validate a single change without allocating a copy of the config. A restore
    /// can also encounter a setting already returned to its original value.
    pub(crate) fn check_edit(&self, edit: &Edit, reverse: bool) -> Result<Option<Range<usize>>> {
        ensure!(
            !edit.after.contains(['\n', '\r', '"', '\0'])
                && !edit.before.contains(['\n', '\r', '"', '\0']),
            "Invalid config value"
        );
        let Some(range) = self.values.get(&edit.key) else {
            bail!("Config key disappeared: {}", edit.key)
        };
        let value = &self.text[range.clone()];
        if reverse && value == edit.before {
            return Ok(None);
        }
        let expected = if reverse { &edit.after } else { &edit.before };
        ensure!(
            value == expected,
            "{} changed since preview (expected {:?}, found {:?}); rescan first",
            edit.key,
            expected,
            value
        );
        Ok(Some(range.clone()))
    }

    pub fn edit(&self, edits: &[Edit], reverse: bool) -> Result<Vec<u8>> {
        let mut replacements = Vec::with_capacity(edits.len());
        let mut length = self.text.len();
        let mut seen = std::collections::BTreeSet::new();
        for edit in edits {
            ensure!(seen.insert(&edit.key), "Duplicate edit: {}", edit.key);
            if let Some(range) = self.check_edit(edit, reverse)? {
                let replacement = if reverse { &edit.before } else { &edit.after };
                length = length - range.len() + replacement.len();
                replacements.push((range, replacement.as_bytes()));
            }
        }
        // Copy untouched bytes once, even when many values change length.
        replacements.sort_unstable_by_key(|(range, _)| range.start);
        let mut output = Vec::with_capacity(length);
        let mut cursor = 0;
        for (range, value) in replacements {
            output.extend_from_slice(&self.bytes()[cursor..range.start]);
            output.extend_from_slice(value);
            cursor = range.end;
        }
        output.extend_from_slice(&self.bytes()[cursor..]);
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unsorted_edits_round_trip_empty_and_multibyte_values_exactly() {
        let original = "\u{feff}z=\"\"\r\n# café\nsize = 1000 \na=\"世界\"";
        let edits = [("a", "世界", "a"), ("size", "1000", "24"), ("z", "", "λ")].map(
            |(key, before, after)| Edit {
                key: key.into(),
                before: before.into(),
                after: after.into(),
            },
        );
        let config = Config::parse(original.into()).unwrap();
        let result = String::from_utf8(config.edit(&edits, false).unwrap()).unwrap();
        assert_eq!(result, "\u{feff}z=\"λ\"\r\n# café\nsize = 24 \na=\"a\"");
        let updated = Config::parse(result).unwrap();
        assert_eq!(updated.edit(&edits, true).unwrap(), original.as_bytes());
        assert_eq!(config.edit(&edits, true).unwrap(), original.as_bytes());
        assert!(
            config
                .edit(&[edits[0].clone(), edits[0].clone()], false)
                .is_err()
        );
    }
    #[test]
    fn restore_rejects_injected_recovery_values() {
        let config = Config::parse("a=0\nuntouched=1\n".into()).unwrap();
        for before in ["1\nuntouched=0", "1\rnew=1", "\"1\""] {
            assert!(
                config
                    .edit(
                        &[Edit {
                            key: "a".into(),
                            before: before.into(),
                            after: "0".into()
                        }],
                        true
                    )
                    .is_err()
            );
        }
    }
    #[test]
    fn nul_and_duplicate_bom_are_rejected_before_editing() {
        assert!(Config::parse("a=1\0b=2\n".into()).is_err());
        assert!(Config::parse("\u{feff}\u{feff}a=1\n".into()).is_err());
    }
    #[test]
    fn preserves_bytes_and_only_selected_instance() {
        let c = Config::parse(
            "# keep\r\nbst.instance.Pie64.x = \"1\"\r\nbst.instance.Pie64_1.x=\"1\"".into(),
        )
        .unwrap();
        let e = Edit {
            key: "bst.instance.Pie64.x".into(),
            before: "1".into(),
            after: "0".into(),
        };
        assert_eq!(
            c.edit(&[e], false).unwrap(),
            b"# keep\r\nbst.instance.Pie64.x = \"0\"\r\nbst.instance.Pie64_1.x=\"1\""
        );
    }
    #[test]
    fn rejects_ambiguous_config_and_stale_preview() {
        assert!(Config::parse("x=1\nx=0\n".into()).is_err());
        let c = Config::parse("x=2\n".into()).unwrap();
        assert!(
            c.edit(
                &[Edit {
                    key: "x".into(),
                    before: "1".into(),
                    after: "0".into()
                }],
                false
            )
            .is_err()
        );
    }
    #[test]
    fn restore_preserves_new_runtime_values() {
        let c = Config::parse("ad=0\nport=5565\n".into()).unwrap();
        let e = Edit {
            key: "ad".into(),
            before: "1".into(),
            after: "0".into(),
        };
        assert_eq!(c.edit(&[e], true).unwrap(), b"ad=1\nport=5565\n");
    }
    #[test]
    fn bom_and_unquoted_are_preserved() {
        let c = Config::parse("\u{feff}flag = true\n".into()).unwrap();
        assert_eq!(c.get("flag"), Some("true"));
        let e = Edit {
            key: "flag".into(),
            before: "true".into(),
            after: "false".into(),
        };
        assert_eq!(
            String::from_utf8(c.edit(&[e], false).unwrap()).unwrap(),
            "\u{feff}flag = false\n"
        );
    }
}
