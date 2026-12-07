//! Decode independent UI sections with local recovery for optional artwork.
use crate::font::UiTexture;
use anyhow::{Context, Result};
use std::collections::BTreeMap;
#[cfg(test)]
mod tests;

// A section is the unit of recovery. Null sections are absent. When an
// individual entry can be dropped, deserialize it separately so a malformed
// role or texture cannot mask the rest of the map.
use serde::de::DeserializeOwned;
use serde_json::Value;

impl crate::diagnostics::Diagnostics {
    pub(crate) fn decode<T: DeserializeOwned>(
        &self,
        scope: &str,
        value: Value,
    ) -> Result<Option<T>> {
        self.attempt(scope, serde_json::from_value(value).map_err(Into::into))
    }

    pub(crate) fn section<T: DeserializeOwned + Default>(
        &self,
        scope: &str,
        value: Value,
    ) -> Result<T> {
        if value.is_null() {
            return Ok(T::default());
        }
        Ok(self.decode(scope, value)?.unwrap_or_default())
    }

    pub(crate) fn art_rows<K: DeserializeOwned + Ord, V: DeserializeOwned>(
        &self,
        scope: &str,
        value: Value,
    ) -> Result<BTreeMap<K, V>> {
        let rows: BTreeMap<String, Value> = self.section(scope, value)?;
        let mut accepted = BTreeMap::new();
        for (key, value) in rows {
            // Deserialize a one-entry object so the key gets Serde map-key semantics.
            let name = format!("{scope} {key}");
            let entry = Value::Object([(key, value)].into_iter().collect());
            if let Some(row) = self.decode::<BTreeMap<K, V>>(&name, entry)? {
                accepted.extend(row);
            }
        }
        Ok(accepted)
    }
}

/// Capture and validate the selected image without changing authored coordinates.
pub fn prepare_image<B: AsRef<[u8]>>(
    image: &UiTexture,
    mut read: impl FnMut(&str) -> Result<B>,
) -> Result<()> {
    image.validate()?;
    read(&image.path)
        .and_then(|bytes| resonance_formats::texture::dimensions(bytes.as_ref()))
        .with_context(|| format!("UI image {}", image.path))?;
    Ok(())
}
pub fn ordered<T>(mut values: BTreeMap<String, T>, names: &[&str]) -> Result<Vec<T>> {
    let result = names
        .iter()
        .map(|name| {
            values
                .remove(*name)
                .with_context(|| format!("missing UI role {name}"))
        })
        .collect::<Result<_>>()?;
    anyhow::ensure!(
        values.is_empty(),
        "unknown UI role: {}",
        values.keys().next().unwrap()
    );
    Ok(result)
}
