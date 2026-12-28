//! Each converter owns a complete bank. Its staging file is a usable mod
//! collection. Library publication folds these banks into owner collections.
use crate::{collections, output};
use anyhow::{Context, Result};
use resonance_content::{
    library,
    media::{Binding, split_language, validate_name},
};
use serde_json::{Map, Value};
use std::{collections::BTreeMap, path::Path};

pub(crate) const SUFFIX: &str = ".media.collection.jsonc";

pub fn write(library: &Path, bank: &str, members: &BTreeMap<String, Binding>) -> Result<()> {
    library::validate_path(bank)?;
    let mut rows = BTreeMap::new();
    for (member, entry) in members {
        let name = format!("{bank}#{member}");
        validate_name(split_language(&name).1)?;
        entry.validate().with_context(|| name.clone())?;
        rows.insert(name, entry);
    }
    output::json(&library.join(format!("{bank}{SUFFIX}")), &rows)
}

fn rows(library: &Path, bank: &str) -> Result<Map<String, Value>> {
    library::validate_path(bank)?;
    let staged = format!("{bank}{SUFFIX}");
    if output::checked(&library.join(&staged))?.try_exists()? {
        return collections::read(library, &staged);
    }
    let owner = collections::destination(&staged).context("missing media collection owner")?;
    collections::read(library, &owner)
}

fn decode(name: &str, value: Value) -> Result<Binding> {
    let entry: Binding = serde_json::from_value(value).with_context(|| name.to_owned())?;
    entry.validate().with_context(|| name.to_owned())?;
    Ok(entry)
}

pub fn read(library: &Path, name: &str) -> Result<Binding> {
    validate_name(name)?;
    let (bank, _) = name.split_once('#').context("missing media member")?;
    let value = rows(library, bank)?
        .remove(name)
        .with_context(|| format!("missing cooked media {name}"))?;
    decode(name, value)
}

/// Read a bank once when several members share a conversion pass.
pub fn read_bank(library: &Path, bank: &str) -> Result<BTreeMap<String, Binding>> {
    let prefix = format!("{bank}#");
    let mut members = BTreeMap::new();
    for (name, value) in rows(library, bank)? {
        if let Some(member) = name.strip_prefix(&prefix) {
            validate_name(split_language(&name).1)?;
            members.insert(member.to_owned(), decode(&name, value)?);
        }
    }
    Ok(members)
}
