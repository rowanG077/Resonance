//! One native selector table serves titles, field bodies, battle and victory.
//! Costumes keep their own field model even when their battle packages alias.
use crate::prelude::*;
use resonance_content::{battle_model::document::PartyKey, field::document::ModelKey};
use symphonia_constants::PartyCharacterId;

pub(crate) struct Member {
    pub role: PartyCharacterId,
    pub name: &'static str,
    pub costumes: Vec<Costume>,
}

pub(crate) struct Costume {
    pub slot: u8,
    pub field: ModelKey,
    pub field_pointer: u32,
    pub package: String,
    pub battle: PartyKey,
    pub variant: String,
}

pub(crate) fn read(image: &PeImage) -> Result<Vec<Member>> {
    read_rows(PartyCharacterId::ALL, |role| {
        let id = role.raw();
        let name = role.resource_name().context("unnamed battle character")?;
        let mut packages = BTreeMap::new();
        let costumes = read_rows(0..7u8, |slot| {
            let at = (u32::from(id - 1) * 7 + u32::from(slot)) * 4;
            let package = image.pointer(0x9191c0 + at)?;
            let names = crate::character_models::costume(id, slot)?;
            let variant = packages
                .entry(package.to_ascii_lowercase())
                .or_insert(names.battle.unwrap_or(names.name))
                .clone();
            Ok(Costume {
                slot,
                field: crate::character_models::named_key(id, slot)?,
                field_pointer: 0x8cfe80 + at,
                package: package.to_owned(),
                battle: PartyKey::new(format!("battle/party/{name}/{variant}"))?,
                variant,
            })
        })?;
        Ok(Member {
            role,
            name,
            costumes,
        })
    })
}

pub(crate) fn cook(job: Import<'_>) -> Result<()> {
    let characters: BTreeMap<_, _> = read_table(job.source.roster()?, |member| {
        let character = member.role.raw();
        let costumes = read_rows(&member.costumes, |row| {
            let costume = row.slot;
            (extension(&row.package, "pac") && job.source.contains(&row.package)?)
                .require_with(|| format!("missing battle costume package {character}:{costume}"))?;
            Ok((u32::from(row.slot), row.battle.clone()))
        })?;
        Ok((
            crate::characters::source_key(member.role.into())?,
            NativeBindings::new(costumes)?,
        ))
    })?;
    job.output.save("bindings/party-models.jsonc", &characters)
}
