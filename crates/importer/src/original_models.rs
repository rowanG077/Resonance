//! Original model variants without a global field-resource ID retain named owners.
use crate::{battle_party_model, compression, field_npc_models, mesh_mappings::ModelTarget};
use anyhow::{Context, Result};
use std::{fs, path::Path};
use symphonia_constants::PartyCharacterId;

pub fn cook(extracted: &Path, library: &Path) -> Result<()> {
    for character in PartyCharacterId::ALL {
        let name = character
            .resource_name()
            .context("unnamed party character")?;
        let package = battle_party_model::motion_bank(extracted, character.raw(), 0)?;
        // The native low-detail files contain exactly these two CAB geometry
        // sections. Select this source once, including its correct battle motions.
        let owner = ModelTarget::Model(format!("originals/party/{name}"));
        field_npc_models::convert_package(library, &owner, &package, None, true)
            .with_context(|| format!("original {name} battle model"))?;
    }
    for (source, name, battle) in [
        ("BTL/BTLrutee.cab", "characters/rutee", true),
        ("mv_terr.bin", "unidentified/mv-terr", false),
        ("ring_trans.bin", "unidentified/ring-trans", false),
        ("sym_angel.bin", "symbols/angel", false),
        ("sym_aqua.bin", "symbols/aqua", false),
        ("sym_dragon.bin", "symbols/dragon", false),
        ("sym_human.bin", "symbols/human", false),
        ("sym_mech.bin", "symbols/mech", false),
        ("sym_myst.bin", "symbols/myst", false),
        ("sym_plant.bin", "symbols/plant", false),
    ] {
        let owner = ModelTarget::Model(format!("originals/{name}"));
        let bytes = fs::read(extracted.join("disc1/files").join(source))?;
        let package = if bytes.starts_with(b"MSCF") {
            compression::cabinet(&bytes)?
        } else {
            bytes
        };
        field_npc_models::convert_package(library, &owner, &package, None, battle)
            .with_context(|| format!("original model {name}"))?;
    }
    Ok(())
}
