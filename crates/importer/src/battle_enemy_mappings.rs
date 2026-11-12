//! Native enemy directory IDs into readable battle resource names.
use crate::dol;
use anyhow::{Context, Result, ensure};
use resonance_content::{
    battle_enemy::document::{Entry, Key, NativeActions},
    resources::{Key as ResourceKey, NativeBindings},
};
use std::{collections::BTreeMap, fs, path::Path};
use symphonia_constants::MonsterId;

pub(crate) fn source_key(id: u16) -> Result<Key> {
    crate::authoring::source_key(MonsterId::try_from(u8::try_from(id)?)?)
}
pub(crate) fn native_actions_key(id: u16) -> Result<ResourceKey<NativeActions>> {
    crate::authoring::source_key(MonsterId::try_from(u8::try_from(id)?)?)
}

pub fn cook(root: &Path, library: &Path) -> Result<()> {
    let disc = root.join("disc1/files/BTL");
    let usual = fs::read(disc.join("BTLusual.dat"))?;
    ensure!(dol::u32(&usual, 0)? > 10, "enemy directory is absent");
    let start = dol::u32(&usual, 4 + 10 * 4)? as usize;
    let end = dol::u32(&usual, 4 + 11 * 4)? as usize;
    let directory = usual.get(start..end).context("invalid enemy directory")?;
    let length = fs::metadata(disc.join("BTLenemy.dat"))?.len();
    let mut names = BTreeMap::new();
    for id in MonsterId::ALL {
        let slot = usize::from(id.raw()) * 4;
        let first = u64::from(dol::u32(directory, slot)?);
        let last = u64::from(dol::u32(directory, slot + 4)?);
        ensure!(
            first < last && last <= length,
            "enemy {} has no native package",
            id.raw()
        );
        names.insert(u32::from(id.raw()), source_key(u16::from(id.raw()))?);
    }
    ensure!(names.len() == 251, "incomplete enemy catalogue");
    let mappings = NativeBindings::<Entry>::new(names)?;
    let native = crate::authoring::native_bindings::<NativeActions, MonsterId>()?;
    crate::output::json(
        &library.join(resonance_content::battle_enemy::document::NATIVE_ACTIONS),
        &native,
    )?;
    let output = library.join("bindings/enemies.jsonc");
    crate::output::json(&output, &mappings)?;
    Ok(())
}
