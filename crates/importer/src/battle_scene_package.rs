//! Stored spell media. Scene rules, cut-ins and combat actions stay with Steam.

use crate::battle_effect_media::{self, AtlasEntry, store};
use crate::{character_models, dol, output, world_gpl, world_motion, world_texture};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    battle_effect::{EffectImage, EffectTexture},
    battle_model::document::Model,
};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn member(package: &[u8], field: usize) -> Result<Option<&[u8]>> {
    let offsets = (4..0x114)
        .step_by(4)
        .map(|at| dol::u32(package, at).map(|offset| offset as usize))
        .collect::<Result<Vec<_>>>()?;
    let start = offsets[(field - 4) / 4];
    if start == 0 {
        return Ok(None);
    }
    ensure!(
        start >= 0x114 && start < package.len(),
        "invalid scene member pointer"
    );
    let end = offsets
        .into_iter()
        .filter(|&offset| offset > start && offset <= package.len())
        .min()
        .unwrap_or(package.len());
    Ok(Some(
        package
            .get(start..end)
            .context("scene member exceeds package")?,
    ))
}

/// The model, outline and animation tracks must use the same rig. Store each
/// layer's animation locally, sharing identical media (including Nurse's four
/// identical models) without depending on an imported monster library.
pub(crate) fn model(
    package: &[u8],
    owner: &str,
    slot: usize,
    textures: &[String],
    files: &mut output::AssetFiles,
) -> Result<Model> {
    let body = member(package, 12 + slot * 4)?.context("missing effect model")?;
    let outline = member(package, 0x34 + slot * 4)?;
    let motions = (0..4)
        .map(|index| member(package, 0x5c + slot * 16 + index * 4))
        .collect::<Result<Vec<_>>>()?;
    let mut layers = Vec::new();
    for (layer, source) in std::iter::once(body).chain(outline).enumerate() {
        let (source, owns_palette) = world_gpl::layered_model(body, source)?;
        let shared = if layer == 0 || !owns_palette {
            textures
        } else {
            &[]
        };
        let stem = format!("{owner}/models/model-{slot}-layer-{layer}");
        let (mesh, mut scene) = battle_effect_media::static_model(&source, &stem, shared, files)?;
        scene.resource = layer as u16;
        if layer != 0 {
            world_gpl::outline(&mut scene, 65536);
        } else if outline.is_some() {
            world_gpl::opaque_untextured(&mut scene);
        }
        if motions.iter().any(Option::is_some) {
            scene.prepare_bones(&mesh)?;
            let bindings = world_gpl::animation_bindings(&source)?;
            scene.secondary_motion =
                character_models::dynamics(&mesh, &bindings, &scene.bone_names)?;
            for (index, motion) in motions.iter().enumerate() {
                let Some(motion) = motion else { continue };
                let bytes = world_motion::encode_bound(motion, &mesh, &bindings)?;
                let path = store(files, format!("{stem}-animation-{index}.glb"), bytes);
                let mut clip = output::clip(path, index as u16, None);
                clip.pose_chains = character_models::pose_chains(
                    motion,
                    &bindings,
                    &scene.bone_names,
                    &scene.secondary_motion,
                )?;
                scene.clips.push(clip);
            }
        }
        scene.mesh = store(files, scene.mesh, mesh);
        layers.push(scene);
    }
    Ok(battle_effect_media::effect_model(layers))
}

type SceneAtlas = (
    Vec<EffectTexture>,
    BTreeMap<u8, u8>,
    crate::output::AssetFiles,
);

pub(crate) fn atlas(
    tpl: &[u8],
    owner: &str,
    slot: u8,
    strides: &BTreeSet<u8>,
    requested: &BTreeSet<(u8, u8)>,
) -> Result<SceneAtlas> {
    ensure!(dol::u32(tpl, 0)? == 0x0020_af30, "scene atlas is not a TPL");
    let count = dol::u32(tpl, 4)? as usize;
    let table = dol::u32(tpl, 8)? as usize;
    let mut files = Vec::<(String, Vec<u8>)>::new();
    let mut seen = BTreeMap::<[u8; 32], String>::new();
    let mut entries = Vec::new();
    for index in 0..count {
        let descriptor = dol::u32(tpl, table + index * 8)? as usize;
        let width = u32::from(dol::u16(tpl, descriptor + 2)?);
        let height = u32::from(dol::u16(tpl, descriptor)?);
        let capacity = world_texture::tpl_palette_capacity(tpl, index)?;
        let colors = world_texture::tpl_palette_entries(tpl, index)?;
        let pages = if capacity == 0 {
            1
        } else {
            colors.div_ceil(capacity).max(1)
        };
        let mut images = Vec::<EffectImage>::new();
        let mut offsets = BTreeMap::new();
        let mut extra_page = pages;
        let mut image_at = |offset, page: Option<usize>, explicit| -> Result<usize> {
            let pixels = world_texture::tpl_pixels(tpl, index, offset, explicit, true)?;
            let key = world_texture::texture_key(&pixels);
            let path = output::shared_path(&mut seen, key, |_| {
                let page = page.unwrap_or_else(|| {
                    let page = extra_page;
                    extra_page += 1;
                    page
                });
                let path = format!("{owner}/textures/atlas-{slot}-{index}-palette-{page}.ktx2");
                files.push((path.clone(), battle_effect_media::texture(&pixels)?));
                Ok(path)
            })?;
            Ok(images
                .iter()
                .position(|image| image.path == path)
                .unwrap_or_else(|| {
                    images.push(EffectImage {
                        path,
                        size: [width, height],
                        source: None,
                        region: None,
                    });
                    images.len() - 1
                }))
        };
        for page in 0..pages {
            let offset = page * capacity;
            offsets.insert(offset, image_at(offset, Some(page), false)?);
        }
        // Extra sliding/tail windows must not become default selector pages.
        let default = AtlasEntry::selectors(&offsets, capacity);
        if capacity != 0 {
            let window = colors.min(capacity);
            for &stride in strides.iter().filter(|&&stride| stride != 0) {
                for selector in 0..=u8::MAX {
                    let offset = usize::from(selector) * usize::from(stride);
                    if offset + window > colors {
                        break;
                    }
                    if let std::collections::btree_map::Entry::Vacant(e) = offsets.entry(offset) {
                        e.insert(image_at(offset, None, false)?);
                    }
                }
            }
        }
        for &(stride, selector) in requested {
            let offset = usize::from(stride) * usize::from(selector);
            if stride != 0 && !offsets.contains_key(&offset) {
                offsets.insert(offset, image_at(offset, None, true)?);
            }
        }
        let entry = AtlasEntry {
            effect: EffectTexture {
                images,
                sampler: world_texture::sampler(tpl, descriptor)?,
                palette_sets: vec![default],
            },
            capacity,
            pages: offsets,
        };
        entries.push(entry);
    }
    ensure!(!entries.is_empty(), "scene atlas has no textures");
    let mut sets = BTreeMap::new();
    for &stride in strides {
        let set = AtlasEntry::register(&mut entries, |capacity| {
            if stride == 0 {
                capacity
            } else {
                usize::from(stride)
            }
        })?;
        sets.insert(stride, set);
    }
    Ok((
        entries.into_iter().map(|entry| entry.effect).collect(),
        sets,
        files,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sliding_windows_do_not_overwrite_deduplicated_pages() -> Result<()> {
        let tpl = include_bytes!("battle_scene_package/duplicate-palettes.tpl");
        let strides = BTreeSet::from([8]);
        let (atlases, sets, files) = atlas(tpl, "fixture", 0, &strides, &Default::default())?;
        let names = files.iter().map(|(path, _)| path).collect::<BTreeSet<_>>();
        assert_eq!(names.len(), files.len());
        let image = atlases[0].palette_image(sets[&8], 1)?;
        let (_, bytes) = files
            .iter()
            .find(|(path, _)| *path == atlases[0].images[image].path)
            .unwrap();
        let pixel = resonance_asset_writer::texture::ktx2(bytes)?[0].rgba[..3].to_vec();
        assert!(
            pixel[0] >= 253 && pixel[1] <= 2 && pixel[2] <= 2,
            "sliding palette page must remain red: {pixel:?}"
        );
        Ok(())
    }
}
