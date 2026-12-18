//! Battle party IDs and costumes from native directory entries and maintained names.
use crate::{character_models, dol, text};
use anyhow::{Context, Result, ensure};
use resonance_content::{characters, resources::NativeBindings};
use std::{collections::BTreeMap, fs, path::Path};
use symphonia_constants::PartyCharacterId;

pub(crate) fn costume_name(character: u8, costume: u8) -> Result<&'static str> {
    Ok(character_models::costume(character, costume)?.battle_name())
}

pub(crate) fn source_key(
    character: u8,
    costume: u8,
) -> Result<resonance_content::battle_model::document::PartyKey> {
    let owner = PartyCharacterId::try_from(character)?
        .resource_name()
        .context("unnamed native party character")?;
    resonance_content::battle_model::document::PartyKey::new(format!(
        "battle/party/{owner}/{}",
        costume_name(character, costume)?
    ))
}

pub(crate) fn source_name(exe: &[u8], table: u32, character: u8, costume: u8) -> Result<String> {
    let pointer = dol::u32(
        dol::slice(
            exe,
            table + u32::from(character - 1) * 20 + u32::from(costume) * 4,
            4,
        )?,
        0,
    )?;
    text::string(exe, pointer)
}

/// Publish the stable lookup without converting any party media.
pub fn cook(extracted: &Path, library: &Path) -> Result<Vec<(u8, u8)>> {
    let exe = fs::read(extracted.join("disc1/sys/main.dol"))?;
    let files = extracted.join("disc1/files");
    let costumes = character_models::costumes()?;
    let mut party = BTreeMap::new();
    let mut selected = Vec::new();
    for character in 1..=9_u8 {
        let mut variants = BTreeMap::new();
        let mut sources = BTreeMap::new();
        for costume in 0..5_u8 {
            let body = source_name(&exe, 0x801f_ace4, character, costume)?;
            let motion = source_name(&exe, 0x801f_abf4, character, costume)?;
            let present = crate::native_archive::path(&files, &body)?.is_some()
                && crate::native_archive::path(&files, &motion)?.is_some();
            match costumes.get(&character).and_then(|row| row.get(&costume)) {
                Some(_) if present => {
                    let key = source_key(character, costume)?;
                    if let Some(previous) =
                        sources.insert(key.clone(), (body.clone(), motion.clone()))
                    {
                        ensure!(
                            previous == (body, motion),
                            "distinct native battle media share {key}"
                        );
                    } else {
                        selected.push((character, costume));
                    }
                    variants.insert(u32::from(costume), key);
                }
                None if !present => {}
                _ => anyhow::bail!(
                    "native party costume {character}:{costume} disagrees with maintained names"
                ),
            }
        }
        ensure!(
            variants.contains_key(&0),
            "party character {character} lacks a default body"
        );
        party.insert(
            characters::Key::new(format!(
                "characters/{}",
                PartyCharacterId::try_from(character)?
                    .resource_name()
                    .context("unnamed party character")?
            ))?,
            NativeBindings::new(variants)?,
        );
    }
    crate::output::json(&library.join("bindings/party-models.jsonc"), &party)?;
    Ok(selected)
}
