//! Native battle package selections in the same costume mappings as GC.
use crate::{output, pe, source::Source};
use anyhow::{Context, Result, ensure};
use resonance_content::{battle_model::document::PartyKey, resources::NativeBindings};
use std::{collections::BTreeMap, path::Path};
use symphonia_constants::PartyCharacterId;

pub(crate) fn costume_name(image: &pe::Image, character: u8, costume: u8) -> Result<String> {
    let package = source_name(image, character, costume)?;
    for earlier in 0..costume {
        if source_name(image, character, earlier)?.eq_ignore_ascii_case(package) {
            return costume_name(image, character, earlier);
        }
    }
    Ok(resonance_importer::character_models::costumes()?
        .get(&character)
        .and_then(|row| row.get(&costume))
        .map(|row| row.battle_name().to_owned())
        .unwrap_or_else(|| format!("costume-{costume}")))
}

pub(crate) fn source_key(image: &pe::Image, character: u8, costume: u8) -> Result<PartyKey> {
    let name = PartyCharacterId::try_from(character)?
        .resource_name()
        .context("unnamed battle character")?;
    let variant = costume_name(image, character, costume)?;
    PartyKey::new(format!("battle/party/{name}/{variant}"))
}

pub(crate) fn source_name(image: &pe::Image, character: u8, costume: u8) -> Result<&str> {
    ensure!(
        (1..=9).contains(&character) && costume < 7,
        "invalid battle costume"
    );
    let index = u32::from(character - 1) * 7 + u32::from(costume);
    image.text(pe::word(image.slice(0x9191c0 + index * 4, 4)?, 0)?)
}

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let image = source.executable.as_ref();
    let mut characters = BTreeMap::new();
    for character in 1..=9u8 {
        let mut costumes = BTreeMap::new();
        for costume in 0..7u8 {
            let package = source_name(image, character, costume)?;
            ensure!(
                package.to_ascii_lowercase().ends_with(".pac") && source.contains(package)?,
                "missing battle costume package {character}:{costume}"
            );
            let target = source_key(image, character, costume)?;
            costumes.insert(u32::from(costume), target);
        }
        characters.insert(
            crate::characters::source_key(character.into())?,
            NativeBindings::new(costumes)?,
        );
    }
    output::json(&library.join("bindings/party-models.jsonc"), &characters)
}
