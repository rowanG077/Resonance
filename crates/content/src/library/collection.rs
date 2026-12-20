//! Collections publish ordinary documents and named media through the same
//! layer and language selection as their loose counterparts.
use super::*;
use crate::Required;
use crate::media::{self, Binding};
use serde_json::Value;

pub const COLLECTION_SUFFIX: &str = ".collection.jsonc";

pub(super) enum Member {
    Document(Value),
    Media(Binding),
}

// Validate each batch on the worker that read it, before layer selection.
pub(super) fn read(
    layer: &Layer,
    path: &str,
    package: &PackageInventory,
) -> Result<Vec<(String, Member)>> {
    let bytes = layer
        .open(path)?
        .context("missing collection")?
        .read(crate::preparation::JSON_LIMIT)?;
    let Value::Object(rows) = decode_value(&bytes)? else {
        anyhow::bail!("expected an object mapping document paths to definitions");
    };
    let mut batch = Vec::with_capacity(rows.len());
    for (key, value) in rows {
        if key.contains('#') {
            media::validate_name(media::split_language(&key).1)?;
            let mut entry: Binding =
                serde_json::from_value(value).with_context(|| format!("media member {key}"))?;
            entry
                .validate()
                .with_context(|| format!("media member {key}"))?;
            if entry.silence().is_none() {
                entry.source.path = package
                    .supplier(entry.source.as_str())?
                    .with_context(|| format!("member {key} has missing source {}", entry.source))?
                    .clone();
            }
            batch.push((key, Member::Media(entry)));
            continue;
        }
        validate_path(&key)?;
        (key.ends_with(".jsonc")
            && !key.ends_with(COLLECTION_SUFFIX)
            && key != DESCRIPTOR
            && key != MANIFEST
            && !key.ends_with("/language.jsonc")
            && !key.split('/').any(|part| part.starts_with('.')))
        .require_with(|| format!("invalid collection member {key:?}"))?;
        batch.push((key, Member::Document(value)));
    }
    Ok(batch)
}

impl Layer {
    /// Only line patches need source text. Preserve comments and formatting
    /// on loose inputs and reconstruct the standalone writer's text for rows.
    pub(super) fn read_document(
        &self,
        path: &str,
        row: Option<Value>,
        keep_text: bool,
    ) -> Result<(Value, Option<Arc<[u8]>>)> {
        if let Some(value) = row {
            let bytes = keep_text
                .then(|| resonance_formats::json::to_vec(&value))
                .transpose()?
                .map(Arc::from);
            return Ok((value, bytes));
        }
        let bytes = self
            .open(path)?
            .with_context(|| format!("missing selected input {path}"))?
            .read(crate::preparation::JSON_LIMIT)?;
        let value = decode_value(&bytes)
            .with_context(|| format!("{} ({}): {path}", self.name, self.source.origin()))?;
        Ok((value, keep_text.then_some(bytes)))
    }
}
