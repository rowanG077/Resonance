//! The Steam archives retain a few actors in the same format as the disc wings.
use crate::{dol, field_core, output, world_gpl, world_motion, world_texture};
use anyhow::{Context, Result, ensure};
use resonance_content::field::document::{Model, ModelKey};
use std::{collections::BTreeMap, path::Path};
use symphonia_constants::FieldModelId;

/// Other small field selectors resolve through MAP section 7.
pub fn uses_standalone_model(id: u32) -> bool {
    id == FieldModelId::EncounterSkullIselia.raw() || id == FieldModelId::Noishe.raw()
}

pub fn convert(library: &Path, id: u32, owner: &ModelKey, package: &[u8]) -> Result<()> {
    convert_with_textures(library, id, owner, package, |palette, index| {
        let path = format!("{owner}/textures/body-texture-{index}.ktx2");
        let (bytes, transparent) = world_texture::tpl_texture(palette, index)?;
        output::write(&library.join(&path), &bytes)?;
        Ok((path, transparent))
    })
}

/// Keep the mesh, texture selectors and motions together even when a texture
/// already exists in the base library.
pub(crate) fn convert_with_textures(
    library: &Path,
    id: u32,
    owner: &ModelKey,
    package: &[u8],
    texture: impl Fn(&[u8], usize) -> Result<(String, bool)>,
) -> Result<()> {
    let base = owner.as_str();
    let body = field_core::optional_section(package, 0)?.context("missing actor body")?;
    ensure!(world_gpl::is_model(body), "invalid actor model {owner}");
    let palette = world_texture::model_palette(body)?;
    let mut textures = Vec::new();
    let mut alpha = Vec::new();
    for index in 0..dol::u32(palette, 4)? as usize {
        let (path, transparent) = texture(palette, index)?;
        textures.push(path);
        alpha.push(transparent);
    }
    let (mesh, mut part) = world_gpl::static_model(body, textures, alpha)?;
    part.mesh = format!("{base}/meshes/body.glb");
    output::write(&library.join(&part.mesh), &mesh)?;

    // Several slots share the same motion, sometimes stored at different offsets.
    let bindings = world_gpl::animation_bindings(body)?;
    let mut motions = BTreeMap::new();
    for index in 2..dol::u32(package, 0)? as usize {
        let Some(native) = field_core::optional_section(package, index)? else {
            continue;
        };
        let slot = 4 + index as u16 * 4;
        let path = output::shared_path(&mut motions, native, |_| {
            let path = crate::character_models::motion_path(base, slot, false);
            let glb = world_motion::encode_bound(native, &mesh, &bindings)
                .with_context(|| format!("{owner} motion slot {slot}"))?;
            output::write(&library.join(&path), &glb)?;
            Ok(path)
        })?;
        part.clips.push(output::clip(path, slot, None));
    }

    let mut parts = vec![part];
    if let Some(outline) = field_core::optional_section(package, 1)? {
        // Steam's retained outline shares the body palette and skeleton.
        let layer = world_gpl::with_primary_palette(body, outline)?;
        let textures = &parts[0].textures;
        let (mesh, mut part) =
            world_gpl::static_model(&layer, textures.clone(), vec![false; textures.len()])?;
        part.mesh = format!("{base}/meshes/outline.glb");
        output::write(&library.join(&part.mesh), &mesh)?;
        part.resource = 1;
        part.clips = parts[0].clips.clone();
        world_gpl::outline(&mut part, 65536);
        parts.push(part);
    }
    let model = Model {
        character: None,
        native_resource: Some(id),
        service_motions: Default::default(),
        parts,
        collision: None,
        hidden_geometry: Vec::new(),
    };
    output::resource(library, owner, &model)
}
