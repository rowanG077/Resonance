//! A localization diff edits the current file for one resource and language.
use super::*;
use serde_json::Value;
use symphonia_script::value::Value as Managed;

/// A full file stands on its own. A sparse translation is applied to the
/// value it was written over, so deleting a pointer exposes that value.
pub(super) struct Original {
    bytes: Arc<[u8]>,
    base: Option<Managed>,
}

impl Original {
    pub(super) fn new(bytes: Arc<[u8]>) -> Box<Self> {
        Box::new(Self { bytes, base: None })
    }
}

pub(super) fn apply(
    layer: &Layer,
    physical: &str,
    row: Option<Value>,
    live: &Managed,
    keep: bool,
    current: &mut Option<Box<Original>>,
) -> Result<Value> {
    let (input, base) = if let Some(target) = physical.strip_suffix(".patch") {
        let file = match current {
            Some(file) => file,
            None => {
                // Match the exact representation printed by --check-mods.
                let mut bytes = serde_json::to_vec(live)?;
                bytes.push(b'\n');
                current.insert(Original::new(bytes.into()))
            }
        };
        file.bytes = apply_text_patch(layer, target, &file.bytes, JSON_LIMIT)?;
        let value = decode_value(&file.bytes).with_context(|| format!("decode {physical}"))?;
        (value, file.base.as_ref())
    } else {
        let (value, bytes) = layer.read_document(physical, row, keep)?;
        *current = bytes.map(|bytes| {
            Box::new(Original {
                bytes,
                base: Some(live.clone()),
            })
        });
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
