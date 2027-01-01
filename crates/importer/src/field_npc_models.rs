//! The Steam archives retain a few actors in the same format as the disc wings.
use crate::prelude::*;
use crate::{field_core, world_gpl, world_motion, world_texture};
use resonance_content::field::document::{Model, ModelKey};
use symphonia_constants::FieldModelId;

/// Other small field selectors resolve through MAP section 7.
pub fn uses_standalone_model(id: u32) -> bool {
    id == FieldModelId::EncounterSkullIselia.raw() || id == FieldModelId::Noishe.raw()
}

pub fn convert(library: &Path, id: u32, owner: &ModelKey, package: &[u8]) -> Result<()> {
    convert_with_textures(library, id, owner, package, |palette, index| {
        let path = format!("{owner}/textures/body-texture-{index}.ktx2");
        let levels = world_texture::Texture::read(palette, index)?.pixels(0, false, true)?;
        let transparent = world_texture::has_alpha(&levels[0].rgba);
        let bytes = resonance_formats::gpu::encode(&levels)?;
        library.save_bytes(&path, &bytes)?;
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
    world_gpl::is_model(body).require_with(|| format!("invalid actor model {owner}"))?;
    let palette = world_texture::model_palette(body)?;
    let (textures, alpha) = read_table(0..dol::u32(palette, 4)? as usize, |index| {
        texture(palette, index)
    })?;
    let model = world_gpl::static_model(body, textures, alpha)?;

    // Several slots share the same motion, sometimes stored at different offsets.
    let skeleton = std::cell::LazyCell::new(|| model.geometry.skeleton());
    let mut selected = Vec::new();
    let mut motions = BTreeMap::new();
    let mut clips = output::Clips::new(format!("{base}/motions"));
    for index in 2..dol::u32(package, 0)? as usize {
        let Some(native) = field_core::optional_section(package, index)? else {
            continue;
        };
        let slot = 4 + index as u16 * 4;
        let name = crate::character_models::motion_name(slot, false);
        let clip = clips.bind(&mut motions, native, &name, slot, |clips, native| {
            let mut skeleton = skeleton
                .as_ref()
                .map_err(|error| anyhow::anyhow!("{error:#}"))?
                .clone();
            let motion = world_motion::Decoded::read(native)
                .and_then(|motion| motion.bind(&mut skeleton, &model.bindings))
                .with_context(|| format!("{owner} motion slot {slot}"))?;
            let path = clips.push(&name, &motion, &skeleton)?;
            Ok(output::clip(path, slot, None))
        })?;
        selected.push(clip);
    }
    clips.write(library)?;

    let (glb, mut part) = model.finish()?;
    part.mesh = format!("{base}/meshes/body.glb");
    library.save_bytes(&part.mesh, &glb)?;
    part.clips = selected;
    let mut parts = vec![part];
    if let Some(outline) = field_core::optional_section(package, 1)? {
        // Steam's retained outline shares the body palette and skeleton.
        let layer = world_gpl::with_primary_palette(body, outline)?;
        let textures = &parts[0].textures;
        let model = world_gpl::static_model(&layer, textures.clone(), vec![false; textures.len()])?;
        let (glb, mut part) = model.finish()?;
        part.mesh = format!("{base}/meshes/outline.glb");
        library.save_bytes(&part.mesh, &glb)?;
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
    library.publish(owner, &model)
}
