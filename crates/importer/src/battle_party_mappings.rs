//! Native battle package selections in the same costume mappings as GC.
use crate::prelude::*;
use resonance_content::battle_model::document::PartyKey;
use symphonia_constants::PartyCharacterId;

pub(crate) fn costume(image: &PeImage, character: u8, costume: u8) -> Result<(&str, String)> {
    let package = source_name(image, character, costume)?;
    let mut slot = costume;
    for earlier in 0..costume {
        if source_name(image, character, earlier)?.eq_ignore_ascii_case(package) {
            slot = earlier;
            break;
        }
    }
    let variant = crate::character_models::costumes()?
        .get(&character)
        .and_then(|row| row.get(&slot))
        .map(|row| row.battle_name().to_owned())
        .unwrap_or_else(|| format!("costume-{slot}"));
    Ok((package, variant))
}

pub(crate) fn source_key(image: &PeImage, character: u8, costume: u8) -> Result<PartyKey> {
    let name = PartyCharacterId::try_from(character)?
        .resource_name()
        .context("unnamed battle character")?;
    let (_, variant) = self::costume(image, character, costume)?;
    party_key(name, &variant)
}

pub(crate) fn party_key(name: &str, variant: &str) -> Result<PartyKey> {
    PartyKey::new(format!("battle/party/{name}/{variant}"))
}

pub(crate) fn source_name(image: &PeImage, character: u8, costume: u8) -> Result<&str> {
    requirements!("invalid battle costume" => (1..=9).contains(&character), costume < 7);
    let index = u32::from(character - 1) * 7 + u32::from(costume);
    image.pointer(0x9191c0 + index * 4)
}

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let image = source.executable.as_ref();
    let characters: BTreeMap<_, _> = read_table(1..=9u8, |character| {
        let costumes = read_rows(0..7u8, |costume| {
            let package = source_name(image, character, costume)?;
            requirements!("missing battle costume package {character}:{costume}" =>
                package.to_ascii_lowercase().ends_with(".pac"), source.contains(package)?
            );
            Ok((u32::from(costume), source_key(image, character, costume)?))
        })?;
        Ok((
            crate::characters::source_key(character.into())?,
            NativeBindings::new(costumes)?,
        ))
    })?;
    library.save("bindings/party-models.jsonc", &characters)
}
