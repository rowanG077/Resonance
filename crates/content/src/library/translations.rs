//! A localization diff edits the current file for one resource and language.
use super::*;
use crate::preparation::JSON_LIMIT;
use serde_json::Value;
use symphonia_script::value::Value as Managed;

/// A full file stands on its own. A sparse translation is applied to the
/// value it was written over, so deleting a pointer exposes that value.
struct File {
    bytes: Arc<[u8]>,
    base: Option<Managed>,
}

pub(super) struct Documents {
    // Retain source text only for files targeted by a diff.
    files: BTreeMap<String, Option<File>>,
}

impl Documents {
    pub(super) fn new(layers: &[Layer]) -> Self {
        Self {
            files: layers
                .iter()
                .flat_map(|layer| layer.translations.documents())
                .filter(|(_, file)| file.ends_with(".patch"))
                .map(|(path, _)| (path.clone(), None))
                .collect(),
        }
    }

    pub(super) fn is_diff_target(&self, path: &str) -> bool {
        self.files.contains_key(path)
    }

    pub(super) fn replace(&mut self, path: &str, bytes: Option<Arc<[u8]>>) {
        if let Some(file) = self.files.get_mut(path) {
            *file = bytes.map(|bytes| File { bytes, base: None });
        }
    }

    /// A script that changes a document invalidates its original source text.
    pub(super) fn edit(&mut self, path: &str, before: Option<&Managed>, after: &Managed) {
        if let Some(file) = self.files.get_mut(path)
            && before != Some(after)
        {
            *file = None;
        }
    }

    pub(super) fn apply(
        &mut self,
        layer: &Layer,
        path: &str,
        physical: &str,
        row: Option<Value>,
        live: &Managed,
    ) -> Result<Value> {
        let current = self.files.get_mut(path);
        let (input, base) = if let Some(target) = physical.strip_suffix(".patch") {
            let current = current.context("missing localization diff target")?;
            let file = match current {
                Some(file) => file,
                None => {
                    // Match the exact representation printed by --check-mods.
                    let mut bytes = serde_json::to_vec(live)?;
                    bytes.push(b'\n');
                    current.insert(File {
                        bytes: bytes.into(),
                        base: None,
                    })
                }
            };
            file.bytes = apply_text_patch(layer, target, &file.bytes, JSON_LIMIT)?;
            let value = decode_value(&file.bytes).with_context(|| format!("decode {physical}"))?;
            (value, file.base.as_ref())
        } else {
            let (value, bytes) = layer.read_document(physical, row, current.is_some())?;
            if let Some(current) = current {
                *current = bytes.map(|bytes| File {
                    bytes,
                    base: Some(live.clone()),
                });
            }
            (value, Some(live))
        };

        let Some(base) = base else {
            return Ok(input);
        };
        let changes: BTreeMap<String, Value> =
            serde_json::from_value(input).with_context(|| format!("decode {physical}"))?;
        let mut value = Value::from(base.clone());
        // JSON Pointer order applies a parent before its nested overrides.
        for (pointer, replacement) in changes {
            let slot = value
                .pointer_mut(&pointer)
                .with_context(|| format!("unknown property {pointer:?} in {physical}"))?;
            *slot = replacement;
        }
        Ok(value)
    }
}
