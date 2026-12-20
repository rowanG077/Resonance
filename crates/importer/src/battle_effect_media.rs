//! Effect model layers shared by the Steam importer and disc augmentation.
use crate::{prelude::*, world_gpl, world_texture};
use resonance_content::{ScenePart, battle_model::document::Model, model_preview::PreviewPart};

pub(crate) fn store(files: &mut output::AssetFiles, path: String, data: Vec<u8>) -> String {
    if let Some((previous, _)) = files.iter().find(|(_, bytes)| *bytes == data) {
        return previous.clone();
    }
    files.push((path.clone(), data));
    path
}

/// Model and outline layers can share the same palette. Keep matching Steam
/// material bindings, which include their full mip chain.
pub(crate) fn static_model(
    source: &[u8],
    stem: &str,
    textures: &[String],
    files: &mut output::AssetFiles,
) -> Result<world_gpl::Model> {
    let tpl = world_texture::model_palette(source)?;
    let (paths, alpha) = read_table(0..dol::u32(tpl, 4)? as usize, |index| {
        let pixels = world_texture::Texture::read(tpl, index)?.pixels(0, false, true)?;
        let path = match textures.get(index) {
            Some(path) => path.clone(),
            None => store(
                files,
                format!("{stem}-texture-{index}.ktx2"),
                crate::texture::lossless(&pixels)?,
            ),
        };
        Ok((path, world_texture::has_alpha(&pixels[0].rgba)))
    })?;
    let mut model = world_gpl::static_model(source, paths, alpha)?;
    model.scene.mesh = format!("{stem}.glb");
    Ok(model)
}

/// A battle effect controls its own animation and has no preview attachment.
pub fn layer(scene: ScenePart) -> PreviewPart {
    PreviewPart {
        scene,
        animation: None,
        attached_to: None,
        additive: false,
        uv_offsets: Vec::new(),
    }
}

/// Build effect artwork whose layers share the primary rig.
pub fn effect_model(scenes: impl IntoIterator<Item = ScenePart>) -> Model {
    layered(map_rows(scenes, layer))
}

/// An actor can add independently animated layers or attachment points
/// after grouping its primary model and outline on a shared timeline.
pub(crate) fn layered(layers: Vec<PreviewPart>) -> Model {
    Model {
        attachment_nodes: Default::default(),
        independent_layers: Default::default(),
        layers,
    }
}
