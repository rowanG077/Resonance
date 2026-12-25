//! Replace the scripted wings as complete rigs. Colette's resident
//! flight and battle accessory has its own motion set and stays on Steam.
use crate::{authoring::read_json, field_npc_models, native_archive, output};
use anyhow::{Context, Result};
use resonance_content::field::{LOCAL_MODEL_RESOURCES, document};
use std::path::Path;
use symphonia_constants::{FieldId, FieldModelId};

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

    // Great Seed uses the shared BlueFeather. The Tower's first local actor
    // is the same disc package under a field-specific selector.
    let feather = FieldModelId::BlueFeather.raw();
    let package = native_archive::group_member(&bank, (feather & 0xffff) as usize)?
        .context("missing Lloyd wing model")?;
    let tower = FieldId::TowerOfSalvation0152.resource_name().unwrap();
    let actors: document::Actors = read_json(assets, &format!("fields/{tower}/actors.jsonc"))?;
    let local = LOCAL_MODEL_RESOURCES.start;
    for (id, key) in [
        (feather, models.target(feather)?),
        (local, actors.native_models.target(local)?),
    ] {
        // The first UV set fits Steam's full mip chain. The second UV set
        // scrolls the disc's opacity mask independently of the feathers.
        let model: document::Model = read_json(assets, &key.entry_path())?;
        let color = model
            .parts
            .first()
            .and_then(|part| part.textures.first())
            .with_context(|| format!("missing feather texture for {key}"))?;
        field_npc_models::convert_with_textures(output, id, key, package, |palette, index| {
            if index == 0 {
                return Ok((color.clone(), true));
            }
            let path = format!("{key}/textures/body-texture-{index}.ktx2");
            output::write(
                &output.join(&path),
                &super::lossless_texture(palette, index)?,
            )?;
            Ok((path, true))
        })?;
    }
    Ok(WINGS.len() + 2)
}
