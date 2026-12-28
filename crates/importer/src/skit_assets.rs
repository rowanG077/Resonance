//! Skit resource keys and native bindings.
use anyhow::{Context, Result};
use resonance_content::{resources::NativeBindings, skit::document};
use std::collections::BTreeMap;

pub(crate) fn skit_name(id: u16) -> Option<&'static str> {
    symphonia_constants::SkitId::try_from(id)
        .ok()?
        .resource_name()
}

pub fn bindings(
    ids: impl IntoIterator<Item = u16>,
) -> Result<NativeBindings<document::Definition>> {
    let mut mappings = BTreeMap::new();
    for id in ids {
        let title = skit_name(id).with_context(|| format!("missing human title for skit {id}"))?;
        resonance_content::library::validate_path(title)?;
        mappings.insert(u32::from(id), document::Key::new(format!("skits/{title}"))?);
    }
    // Distinct native programs retain distinct owners when curated names repeat.
    let mut counts = BTreeMap::new();
    for key in mappings.values() {
        *counts.entry(key.clone()).or_insert(0) += 1;
    }
    for (&id, key) in &mut mappings {
        if counts[&*key] > 1 {
            *key = document::Key::new(format!("{key}-{id}"))?;
        }
    }
    NativeBindings::new(mappings)
}
