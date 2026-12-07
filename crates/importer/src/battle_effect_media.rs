//! Effect model layers shared by the Steam importer and disc augmentation.
use crate::{prelude::*, world_gpl, world_texture};
use resonance_content::{
    ScenePart,
    battle_effect::{EffectTexture, Palette},
    battle_model::document::Model,
    model_preview::PreviewPart,
};
use resonance_formats::texture::Pixels;

/// Different references can name the same native resource. Decode and
/// publish on the first successful visit, retaining the original slot.
pub(crate) fn intern<K: Ord, T>(
    cache: &mut BTreeMap<K, T>,
    key: K,
    read: impl FnOnce(&K) -> Result<T>,
) -> Result<&T> {
    use std::collections::btree_map::Entry;
    Ok(match cache.entry(key) {
        Entry::Occupied(slot) => slot.into_mut(),
        Entry::Vacant(slot) => {
            let item = read(slot.key())?;
            slot.insert(item)
        }
    })
}

/// Lossless pages keep the coverage and color layers in a particle's mask intact.
pub(crate) fn texture(levels: &[Pixels]) -> Result<Vec<u8>> {
    let slices = map_rows(levels, |level| level.rgba.as_slice());
    Ok(resonance_formats::ktx2::encode_levels(
        levels[0].width,
        levels[0].height,
        &slices,
    )?)
}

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
) -> Result<(Vec<u8>, ScenePart)> {
    let tpl = world_texture::model_palette(source)?;
    let mut paths = Vec::new();
    let mut alpha = Vec::new();
    for index in 0..dol::u32(tpl, 4)? as usize {
        let pixels = world_texture::tpl_pixels(tpl, index, 0, false, true)?;
        alpha.push(world_texture::has_alpha(&pixels[0].rgba));
        let path = if let Some(path) = textures.get(index) {
            path.clone()
        } else {
            store(
                files,
                format!("{stem}-texture-{index}.ktx2"),
                texture(&pixels)?,
            )
        };
        paths.push(path);
    }
    let mut model = world_gpl::static_model(source, paths, alpha)?;
    model.scene.mesh = format!("{stem}.glb");
    Ok((model.glb, model.scene))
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

pub(crate) struct AtlasEntry {
    pub effect: EffectTexture,
    pub capacity: usize,
    pub pages: BTreeMap<usize, usize>,
}

impl AtlasEntry {
    pub fn selectors(pages: &BTreeMap<usize, usize>, step: usize) -> Palette {
        if step == 0 {
            return Palette::Constant(0);
        }
        Palette::choices(map_rows(0..256, |selector| {
            pages.get(&(selector * step)).copied()
        }))
    }

    /// A palette set is shared only if every texture has the same selector map.
    pub fn register(entries: &mut [Self], step: impl Fn(usize) -> usize) -> Result<u8> {
        let maps = entries
            .iter()
            .map(|entry| Self::selectors(&entry.pages, step(entry.capacity)))
            .collect::<Vec<_>>();
        let count = entries[0].effect.palette_sets.len();
        if let Some(set) = (0..count).find(|&set| {
            entries
                .iter()
                .zip(&maps)
                .all(|(entry, map)| entry.effect.palette_sets[set] == *map)
        }) {
            return Ok(u8::try_from(set)?);
        }
        for (entry, map) in entries.iter_mut().zip(maps) {
            entry.effect.palette_sets.push(map);
        }
        Ok(u8::try_from(count)?)
    }
}
