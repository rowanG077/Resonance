//! Stored spell media. Scene rules, cut-ins and combat actions stay with Steam.

use crate::{
    battle_effect_media::{self, store},
    character_dynamics,
    prelude::*,
    world_gpl, world_motion, world_texture,
};
use resonance_content::{
    battle_effect::{EffectImage, EffectTexture, Palette},
    battle_model::document::Model,
};

pub(crate) fn member(package: &[u8], field: usize) -> Result<Option<&[u8]>> {
    (package.len() >= 0x114).require("truncated executable word")?;
    crate::native_archive::battle_member(package, field, 4..0x114, "invalid scene member pointer")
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
    let motions = read_rows(0..4, |index| member(package, 0x5c + slot * 16 + index * 4))?;
    let mut layers = Vec::new();
    for (layer, source) in std::iter::once(body).chain(outline).enumerate() {
        let (source, owns_palette) = world_gpl::layered_model(body, source)?;
        let shared = if layer == 0 || !owns_palette {
            textures
        } else {
            &[]
        };
        let stem = format!("{owner}/models/model-{slot}-layer-{layer}");
        let mut model = battle_effect_media::static_model(&source, &stem, shared, files)?;
        let scene = &mut model.scene;
        scene.resource = layer as u16;
        if layer != 0 {
            world_gpl::outline(scene, 65536);
        } else if outline.is_some() {
            world_gpl::opaque_untextured(scene);
        }
        if motions.iter().any(Option::is_some) {
            let original = model.geometry.skeleton()?;
            let bindings = &model.bindings;
            let names = map_rows(bindings, |(_, name)| name.clone());
            scene.secondary_motion =
                character_dynamics::bind(&model.geometry.nodes, &names, &scene.bone_names)?;
            for (index, motion) in motions.iter().enumerate() {
                let Some(motion) = motion else { continue };
                let motion = world_motion::Decoded::read(motion)?;
                let mut skeleton = original.clone();
                let bytes = motion.bind(&mut skeleton, bindings)?.encode(&skeleton)?;
                let path = store(files, format!("{stem}-animation-{index}.glb"), bytes);
                let mut clip = output::clip(path, index as u16, None);
                clip.pose_chains =
                    motion.pose_chains(bindings, &scene.bone_names, &scene.secondary_motion);
                scene.clips.push(clip);
            }
        }
        let (mesh, mut scene) = model.finish()?;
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
    requested: &BTreeMap<u8, BTreeSet<u8>>,
) -> Result<SceneAtlas> {
    (dol::u32(tpl, 0)? == 0x0020_af30).require("scene atlas is not a TPL")?;
    let count = dol::u32(tpl, 4)? as usize;
    let mut files = Vec::new();
    let mut seen = BTreeMap::new();
    let mut layers = read_rows(0..count, |index| {
        let texture = world_texture::Texture::read(tpl, index)?;
        let capacity = texture.capacity();
        let colors = texture.entries()?;
        let pages = if capacity == 0 {
            1
        } else {
            colors.div_ceil(capacity).max(1)
        };
        let mut images = Vec::<EffectImage>::new();
        let mut offsets = BTreeMap::new();
        let mut extra_page = pages;
        let mut image_at = |offset, page: Option<usize>, explicit| -> Result<usize> {
            let pixels = texture.pixels(offset, explicit, true)?;
            let key = world_texture::texture_key(&pixels);
            let path = output::shared_path(&mut seen, key, |_| {
                let page = page.unwrap_or_else(|| {
                    let page = extra_page;
                    extra_page += 1;
                    page
                });
                let path = format!("{owner}/textures/atlas-{slot}-{index}-palette-{page}.ktx2");
                files.push((path.clone(), crate::texture::lossless(&pixels)?));
                Ok(path)
            })?;
            Ok(images
                .iter()
                .position(|image| image.path == path)
                .unwrap_or_else(|| {
                    images.push(EffectImage {
                        path,
                        size: texture.size,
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
        // Only full pages belong to set zero. Resolve each sliding window
        // once before admitting the explicit tail selectors from the programs.
        let mut palette_sets = vec![selectors(&offsets, capacity)];
        if capacity != 0 {
            let last = colors.saturating_sub(capacity);
            for &stride in requested.keys().filter(|&&s| s != 0) {
                for offset in (0..=last).step_by(stride.into()).take(256) {
                    intern(&mut offsets, offset, |&at| image_at(at, None, false))?;
                }
            }
        }
        for (&stride, requested) in requested {
            for &selector in requested {
                let offset = usize::from(stride) * usize::from(selector);
                intern(&mut offsets, offset, |&at| image_at(at, None, true))?;
            }
        }
        for &stride in requested.keys() {
            palette_sets.push(selectors(
                &offsets,
                if stride == 0 { capacity } else { stride.into() },
            ));
        }
        Ok(EffectTexture {
            images,
            sampler: texture.sampler()?,
            palette_sets,
        })
    })?;
    (!layers.is_empty()).require("scene atlas has no textures")?;
    // All layers use the same set index. Compact equivalent sets in place,
    // preserving the first stride's index and the reserved default set.
    let mut next = 1;
    let sets = read_table(requested.keys().zip(1..), |(&stride, index)| {
        let shared = (0..next).find(|&other| {
            layers
                .iter()
                .all(|layer| layer.palette_sets[other] == layer.palette_sets[index])
        });
        let set = shared.unwrap_or_else(|| {
            for layer in &mut layers {
                layer.palette_sets.swap(next, index);
            }
            next += 1;
            next - 1
        });
        Ok((stride, u8::try_from(set)?))
    })?;
    for layer in &mut layers {
        layer.palette_sets.truncate(next);
    }
    Ok((layers, sets, files))
}

fn selectors(pages: &BTreeMap<usize, usize>, step: usize) -> Palette {
    if step == 0 {
        return Palette::Constant(0);
    }
    Palette::choices(map_rows(0..256, |selector| {
        pages.get(&(selector * step)).copied()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sliding_windows_do_not_overwrite_deduplicated_pages() -> Result<()> {
        let tpl = include_bytes!("battle_scene_package/duplicate-palettes.tpl");
        let strides = BTreeMap::from([(8, BTreeSet::new())]);
        let (atlases, sets, files) = atlas(tpl, "fixture", 0, &strides)?;
        let names = files.iter().map(|(path, _)| path).collect::<BTreeSet<_>>();
        assert_eq!(names.len(), files.len());
        let image = atlases[0].palette_image(sets[&8], 1)?;
        let (_, bytes) = files
            .iter()
            .find(|(path, _)| *path == atlases[0].images[image].path)
            .unwrap();
        let pixel = resonance_formats::texture::ktx2(bytes)?[0].rgba[..3].to_vec();
        assert!(
            pixel[0] >= 253 && pixel[1] <= 2 && pixel[2] <= 2,
            "sliding palette page must remain red: {pixel:?}"
        );
        Ok(())
    }
}
