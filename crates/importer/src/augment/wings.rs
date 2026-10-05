//! Replace the nine scripted wings as complete rigs. Colette's resident
//! flight and battle accessory has its own motion set and stays on Steam.
use crate::{authoring::read_json, field_npc_models, native_archive};
use anyhow::{Context, Result};
use resonance_content::field::document;
use std::path::Path;
use symphonia_constants::FieldModelId;

const WINGS: &[FieldModelId] = &[
    FieldModelId::ColetteWingsId131428,
    FieldModelId::BlueSparkleWings,
    FieldModelId::PinkSparkleWings1,
    FieldModelId::PinkSparkleWings2,
    FieldModelId::PurpleWings1,
    FieldModelId::PurpleWings2,
    FieldModelId::PurpleWings3,
    FieldModelId::OrangeWings,
    FieldModelId::RainbowSparkleWings,
];

pub(super) fn install(source: &mut super::Disc, assets: &Path, output: &Path) -> Result<usize> {
    let models: document::ModelMappings = read_json(assets, document::MODELS)?;
    let bank = source.read("npc_all.bin")?;
    for wing in WINGS {
        let id = wing.raw();
        let package = native_archive::group_member(&bank, (id & 0xffff) as usize)?
            .with_context(|| format!("missing wing model {id}"))?;
        // All five slot selectors survive. The pink rigs share a single
        // motion across them, with the entrance handled by the wing controller.
        field_npc_models::convert(output, id, models.target(id)?, package)?;
    }
    Ok(WINGS.len())
}
