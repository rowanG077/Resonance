//! Restore Lloyd's scrolling sparkle layer over the stationary Steam feathers.
use crate::{model, source::Source, ui_images};
use anyhow::{Context, Result, ensure};
use resonance_asset_writer::ktx2;
use resonance_content::field::{LOCAL_MODEL_RESOURCES, document};
use resonance_importer::{authoring::read_json, output};
use std::path::Path;
use symphonia_constants::{FieldId, FieldModelId};

pub(super) fn cook(source: &Source, output: &Path, models: &document::ModelMappings) -> Result<()> {
    let mask = sparkle_mask(source)?;
    // Great Seed uses the shared model. The Tower has its own copy and clips.
    let tower = FieldId::TowerOfSalvation0152.resource_name().unwrap();
    let actors: document::Actors = read_json(output, &format!("fields/{tower}/actors.jsonc"))?;
    for (key, descriptor) in [
        (
            models.target(FieldModelId::BlueFeather.raw())?,
            "npc_all_b359_OBJ000.TOMDLB_D",
        ),
        (
            actors.native_models.target(LOCAL_MODEL_RESOURCES.start)?,
            "ela_d05_b000_OBJ000.TOMDLB_D",
        ),
    ] {
        let mut model: document::Model = read_json(output, &key.entry_path())?;
        let [part] = model.parts.as_mut_slice() else {
            anyhow::bail!("unexpected feather parts in {key}");
        };
        let [material] = part.materials.as_mut_slice() else {
            anyhow::bail!("unexpected feather materials in {key}");
        };
        ensure!(
            part.textures.len() == 1 && material.multiply.is_none(),
            "unexpected feather stages in {key}"
        );
        // The feather controller scrolls texture 1 on all three passes.
        let mut binding = material.color.clone().context("missing feather sampler")?;
        binding.texture = 1;
        material.multiply = Some(binding);
        material.depth_write = true;
        let path = format!("{key}/textures/body-texture-1.ktx2");
        output::write(&output.join(&path), &mask)?;
        part.textures.push(path);
        output::write(&output.join(&part.mesh), &feather_mesh(source, descriptor)?)?;
        output::resource(output, key, &model)?;
    }
    Ok(())
}

fn sparkle_mask(source: &Source) -> Result<Vec<u8>> {
    // Blue Sparkle Wings repeats the motif in red. Map its 24–255 range
    // to the original mask's 126–255 opacity, leaving feather RGB untouched.
    let mut image = ui_images::read(source, "NPC_ALL_B357_PIC000_PIC000.totexb_d")?;
    ensure!(
        image.dimensions() == (64, 64),
        "unexpected wing sparkle sheet"
    );
    for pixel in image.pixels_mut() {
        let intensity = f32::from(pixel[0].saturating_sub(24)) / 231.;
        *pixel = image::Rgba([255, 255, 255, 126 + (intensity * 129.).round() as u8]);
    }
    Ok(ktx2::encode_rgba8(64, 64, image.as_raw())?)
}

fn feather_mesh(source: &Source, descriptor: &str) -> Result<Vec<u8>> {
    let mut native = model::Model::read(source, descriptor)?;
    let [mesh] = native.meshes.as_mut_slice() else {
        anyhow::bail!("unexpected feather mesh in {descriptor}");
    };
    let [uvs] = mesh.texcoords.as_slice() else {
        anyhow::bail!("unexpected feather UVs in {descriptor}");
    };
    // Steam shifts whole triangles by integer repeats. Removing those shifts
    // before fitting UV1 puts every corner within 0.028 texel of the original.
    let sparkles = uvs
        .iter()
        .map(|[u, v]| {
            [
                u.rem_euclid(1.) * 7.841 - 2.746,
                v.rem_euclid(1.) * 2.07975 - 0.3981,
            ]
        })
        .collect();
    mesh.texcoords.push(sparkles);
    // Replace Steam's baked dimming with RGB565 white and let the mask fade it.
    mesh.colors
        .fill([248. / 255., 252. / 255., 248. / 255., 1.]);
    native.glb(&native.materials.tints())
}
