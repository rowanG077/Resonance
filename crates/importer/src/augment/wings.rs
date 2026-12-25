//! Replace scripted wings as complete rigs. Resident and carried wings
//! keep their Steam motions and attachment settings.
use crate::{authoring::read_json, battle_effect_media, field_npc_models, native_archive, output};
use anyhow::{Context, Result};
use resonance_content::{
    JointMap, ScenePart,
    field::{COLETTE_WINGS_RESOURCE, LOCAL_MODEL_RESOURCES, document},
};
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

    // Battle and automatic flight share this resident model. The disc
    // package supplies only a subset of its Steam motion slots.
    let key = models.target(COLETTE_WINGS_RESOURCE)?;
    let mut resident: document::Model = read_json(assets, &key.entry_path())?;
    let part = resident
        .parts
        .first_mut()
        .context("missing resident wings")?;
    let package = source.read("col_wing.bin")?;
    let body = native_archive::member(&package, 0, 31)?.context("missing resident wing body")?;
    accessory(output, &format!("{key}/body"), body, part)?;
    output::resource(output, key, &resident)?;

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
    Ok(WINGS.len() + 3)
}

/// Keep the disc's paired UV sets and texture numbers together. Colette's
/// color page is texture 0 and scrolls, while both carried wings use texture
/// 0 as a stationary mask on the second stage.
pub(super) fn accessory(
    output: &Path,
    stem: &str,
    body: &[u8],
    part: &mut ScenePart,
) -> Result<()> {
    let mut files = Vec::new();
    let (mesh, mut native) = battle_effect_media::static_model(body, stem, &[], &mut files)?;
    let steam = part.materials.first().context("missing wing material")?;
    for material in &mut native.materials {
        material.draw_order += steam.draw_order;
        material.additive_light = steam.additive_light;
        material.depth_write = steam.depth_write;
        material.cull = steam.cull;
    }

    // The same wing joints are named hane* on disc and HANE* in Steam clips.
    let joints = JointMap::new(
        native
            .bone_names
            .iter()
            .map(|name| (name.clone(), Some(name.to_ascii_uppercase())))
            .collect(),
    );
    for clip in &mut part.clips {
        clip.joints = joints.clone();
    }
    part.mesh = native.mesh;
    part.textures = native.textures;
    part.materials = native.materials;
    output::write_files(output, files)?;
    output::write(&output.join(&part.mesh), &mesh)
}
