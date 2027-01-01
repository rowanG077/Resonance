//! Each converter owns a complete bank. Its staging file is a usable mod
//! collection. Library publication folds these banks into owner collections.
use crate::collections;
use crate::prelude::*;
use resonance_content::{
    library,
    media::{Binding, split_language, validate_name},
};
use serde_json::{Map, Value};

pub(crate) const SUFFIX: &str = ".media.collection.jsonc";

pub fn write(library: &Path, bank: &str, members: &BTreeMap<String, Binding>) -> Result<()> {
    library::validate_path(bank)?;
    let rows: BTreeMap<_, _> = read_table(members, |(member, entry)| {
        let name = format!("{bank}#{member}");
        validate_name(split_language(&name).1)?;
        entry.validate().with_context(|| name.clone())?;
        Ok((name, entry))
    })?;
    library.save(format!("{bank}{SUFFIX}"), &rows)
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

/// A converter can reuse a pack filename still read by a different bank.
/// Redirect only the staged members, keeping the installed source intact.
pub(super) fn isolate(
    stage: &Path,
    root: &Path,
    files: &mut BTreeSet<String>,
    banks: Vec<String>,
    shared: BTreeSet<&str>,
) -> Result<()> {
    use sha2::{Digest, Sha256};
    let mut redirects = BTreeMap::new();
    for path in shared {
        let bytes = output::read(&stage.join(path))?;
        if bytes == output::read(&root.join(path))? {
            continue;
        }
        let (_, ext) = path.rsplit_once('.').context("missing media extension")?;
        let digest: String = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let copy = format!("_packed/shared/{digest}.{ext}");
        let target = root.join(&copy);
        if target.try_exists()? {
            (output::read(&target)? == bytes)
                .require_with(|| format!("different media already occupies {copy}"))?;
        } else if files.insert(copy.clone()) {
            stage.save_bytes(&copy, &bytes)?;
        } else {
            (output::read(&stage.join(&copy))? == bytes)
                .require_with(|| format!("conflicting staged media at {copy}"))?;
        }
        files.remove(path);
        redirects.insert(path, copy);
    }
    if redirects.is_empty() {
        return Ok(());
    }
    let mut unused = redirects.keys().copied().collect::<BTreeSet<_>>();
    for bank in banks {
        if !files.contains(&format!("{bank}{SUFFIX}")) {
            continue;
        }
        let mut members = read_bank(stage, &bank)?;
        let mut changed = false;
        for binding in members.values_mut() {
            if let Some(copy) = redirects.get(binding.source.as_str()) {
                unused.remove(binding.source.as_str());
                binding.source = copy.clone().into();
                changed = true;
            }
        }
        if changed {
            write(stage, &bank, &members)?;
        }
    }
    unused
        .is_empty()
        .require_with(|| format!("no staged consumer for shared media {unused:?}"))
}
