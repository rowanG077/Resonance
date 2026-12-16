//! Resident battle visual-effect media from the native battle archive.
use crate::world_texture::texture_key;
use crate::{compression, dol, output, world_gpl, world_texture};
use anyhow::{Context, Result, ensure};
use resonance_asset_writer::texture::Pixels;
use resonance_content::battle_model::document::Model;
use resonance_content::{battle_effect::EffectTexture, font::UiTexture};
use std::collections::BTreeMap;
use std::{fs, path::Path};

pub(crate) const ATLAS_SLOTS: [usize; 5] = [10, 0, 11, 12, 1];

/// Resident effects, scenes and skills share the geometry layout. Each owner
/// decides which texture path to publish for the decoded native pixels.
pub(crate) fn static_model(
    source: &[u8],
    stem: &str,
    mut texture: impl FnMut(String, Vec<Pixels>) -> Result<String>,
) -> Result<(Vec<u8>, resonance_content::ScenePart)> {
    let tpl = world_texture::model_palette(source)?;
    let mut paths = Vec::new();
    let mut alpha = Vec::new();
    for index in 0..dol::u32(tpl, 4)? as usize {
        let pixels = world_texture::tpl_pixels(tpl, index, 0, false, true)?;
        alpha.push(world_texture::has_alpha(&pixels[0].rgba));
        paths.push(texture(format!("{stem}-texture-{index}.ktx2"), pixels)?);
    }
    let (glb, mut scene) = world_gpl::static_model(source, paths, alpha)?;
    scene.mesh = format!("{stem}.glb");
    Ok((glb, scene))
}

pub(crate) fn layer(
    scene: resonance_content::ScenePart,
) -> resonance_content::model_preview::PreviewPart {
    resonance_content::model_preview::PreviewPart {
        scene,
        animation: None,
        attached_to: None,
        additive: false,
        uv_offsets: Vec::new(),
    }
}

pub(crate) fn effect_model(
    scenes: impl IntoIterator<Item = resonance_content::ScenePart>,
) -> Model {
    Model {
        attachment_nodes: Default::default(),
        independent_layers: Default::default(),
        layers: scenes.into_iter().map(layer).collect(),
    }
}

pub(crate) fn member(bytes: &[u8], index: usize) -> Result<&[u8]> {
    let count = dol::u32(bytes, 0)? as usize;
    ensure!(
        (1..=64).contains(&count) && index < count,
        "invalid effect member table"
    );
    crate::native_archive::member(bytes, index, count)?
        .filter(|member| !member.is_empty())
        .with_context(|| format!("invalid effect member {index}"))
}

/// Convert one selected resident effect atlas page. Both the common and
/// technique banks use these atlas sources; the image has one owner.
pub fn cook_battle_effect_texture(
    root: &Path,
    library: &Path,
    source_member: usize,
    texture_index: usize,
) -> Result<()> {
    let slot = *ATLAS_SLOTS
        .get(source_member)
        .context("invalid resident effect texture source")?;
    let usual = resident_archive(root)?;
    let decoded = atlas_tpl(member(&usual, 4)?, source_member)?;
    let (ktx, _) = world_texture::tpl_texture(&decoded, texture_index)?;
    let target = library.join(format!(
        "battle/effects/common/textures/atlas-{slot}-{texture_index}-palette-0.ktx2"
    ));
    output::write(&target, &ktx)?;
    Ok(())
}

fn atlas_tpl(directory: &[u8], index: usize) -> Result<Vec<u8>> {
    let source = member(directory, index)?;
    if source.starts_with(&[0, 0x20, 0xaf, 0x30]) {
        Ok(source.to_vec())
    } else {
        compression::decode(source)
    }
}

pub(crate) fn resident_archive(root: &Path) -> Result<Vec<u8>> {
    Ok(fs::read(root.join("disc1/files/BTL/BTLusual.dat"))?)
}

pub(crate) fn gcd(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// Resident effect declarations specify palette strides. They are used only
/// while converting the source TPL; the cooked images contain ordinary colors.
pub(crate) fn palette_strides(usual: &[u8]) -> Result<[usize; 5]> {
    let mut strides = [0; 5];
    for bank in [2, 3] {
        let bytes = member(usual, bank)?;
        ensure!(bytes.starts_with(b"ef1\0"), "invalid resident effect bank");
        let start = usize::from(dol::u16(bytes, 8)?);
        let end = (10..20)
            .step_by(2)
            .map(|at| dol::u16(bytes, at).map(usize::from))
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .filter(|&offset| offset > start)
            .min()
            .unwrap_or(bytes.len());
        ensure!(
            end >= start && (end - start).is_multiple_of(352),
            "invalid effect actor pool"
        );
        for actor in bytes
            .get(start..end)
            .context("resident effect actors exceed bank")?
            .as_chunks::<352>()
            .0
        {
            let Some(slot) = ATLAS_SLOTS
                .iter()
                .position(|&slot| slot == usize::from(actor[2]))
            else {
                continue;
            };
            let stride = usize::from(actor[6]);
            if stride != 0 {
                strides[slot] = if strides[slot] == 0 {
                    stride
                } else {
                    gcd(strides[slot], stride)
                };
            }
        }
    }
    Ok(strides)
}

/// Convert the five shared, resident TPL atlases directly to editable KTX2.
/// The native effect banks determine overlapping palette windows. Repeated
/// windows are emitted once, with their first page number retained as its name.
pub fn cook_battle_effect_atlases(root: &Path, library: &Path) -> Result<usize> {
    let usual = resident_archive(root)?;
    Ok(read_atlases(&usual, Some(library))?.1)
}

/// Export the thirteen shared effect meshes and their embedded textures.
/// The technique bank references these same meshes; it does not own a copy.
pub fn cook_battle_effect_models(root: &Path, library: &Path) -> Result<usize> {
    let usual = resident_archive(root)?;
    Ok(model_artwork(&usual, Some(library))?.len())
}

pub(crate) fn model_artwork(usual: &[u8], library: Option<&Path>) -> Result<BTreeMap<u8, Model>> {
    let directory = member(usual, 6)?;
    let count = dol::u32(directory, 0)? as usize;
    ensure!(count == 13, "unexpected resident effect model count");
    let mut seen = BTreeMap::<[u8; 32], String>::new();
    let mut artwork = BTreeMap::new();
    for index in 0..count {
        let model = member(directory, index)?;
        let stem = format!("battle/effects/common/models/model-{}-layer-0", index + 1);
        let (mesh, scene) = static_model(model, &stem, |path, pixels| {
            output::shared_path(&mut seen, texture_key(&pixels), |_| {
                if let Some(library) = library {
                    output::write(
                        &library.join(&path),
                        &resonance_asset_writer::gpu::encode(&pixels)?,
                    )?;
                }
                Ok(path)
            })
        })?;
        if let Some(library) = library {
            output::write(&library.join(&scene.mesh), &mesh)?;
        }
        artwork.insert(u8::try_from(index + 1)?, effect_model([scene]));
    }
    Ok(artwork)
}

pub(crate) struct AtlasEntry {
    pub effect: EffectTexture,
    pub capacity: usize,
    pub pages: BTreeMap<usize, usize>,
}

impl AtlasEntry {
    pub fn selectors(pages: &BTreeMap<usize, usize>, step: usize) -> Vec<Option<usize>> {
        if step == 0 {
            return vec![Some(0); 256];
        }
        (0..256)
            .map(|selector| pages.get(&(selector * step)).copied())
            .collect()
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

pub(crate) type ResidentAtlas = BTreeMap<u8, Vec<AtlasEntry>>;

/// Reconstruct each unique page once. Only media commands encode and write pixels.
pub(crate) fn read_atlases(usual: &[u8], library: Option<&Path>) -> Result<(ResidentAtlas, usize)> {
    let mut jobs = Vec::new();
    let strides = palette_strides(usual)?;
    let directory = member(usual, 4)?;
    let mut seen = BTreeMap::<[u8; 32], String>::new();
    let mut atlas = BTreeMap::<u8, Vec<AtlasEntry>>::new();
    for (source_member, &slot) in ATLAS_SLOTS.iter().enumerate() {
        let tpl = atlas_tpl(directory, source_member)?;
        let count = dol::u32(&tpl, 4)? as usize;
        let table = dol::u32(&tpl, 8)? as usize;
        let mut entries = Vec::new();
        for index in 0..count {
            let descriptor = dol::u32(&tpl, table + index * 8)? as usize;
            let width = u32::from(dol::u16(&tpl, descriptor + 2)?);
            let height = u32::from(dol::u16(&tpl, descriptor)?);
            let capacity = world_texture::tpl_palette_capacity(&tpl, index)?;
            let colors = world_texture::tpl_palette_entries(&tpl, index)?;
            let step = if capacity == 0 {
                0
            } else {
                gcd(capacity, strides[source_member]).max(1)
            };
            let pages = if capacity == 0 {
                1
            } else if step == capacity {
                colors.div_ceil(capacity).max(1)
            } else {
                colors.saturating_sub(capacity) / step + 1
            };
            let mut images = Vec::<UiTexture>::new();
            let mut offsets = BTreeMap::new();
            for page in 0..pages {
                let pixels = world_texture::tpl_pixels(&tpl, index, page * step, false, true)?;
                let path = output::shared_path(&mut seen, texture_key(&pixels), |_| {
                    let path = format!(
                        "battle/effects/common/textures/atlas-{slot}-{index}-palette-{page}.ktx2"
                    );
                    if library.is_some() {
                        jobs.push((path.clone(), pixels));
                    }
                    Ok(path)
                })?;
                let image = images
                    .iter()
                    .position(|item| item.path == path)
                    .unwrap_or_else(|| {
                        images.push(UiTexture {
                            path,
                            width,
                            height,
                        });
                        images.len() - 1
                    });
                offsets.insert(page * step, image);
            }
            entries.push(AtlasEntry {
                effect: EffectTexture {
                    images,
                    sampler: world_texture::sampler(&tpl, descriptor)?,
                    palette_sets: vec![AtlasEntry::selectors(&offsets, capacity)],
                },
                capacity,
                pages: offsets,
            });
        }
        atlas.insert(slot as u8, entries);
    }
    if let Some(library) = library {
        crate::parallel::for_each(&jobs, |_, (target, pixels)| {
            output::write(
                &library.join(target),
                &resonance_asset_writer::gpu::encode(pixels)?,
            )
        })?;
    }
    Ok((atlas, jobs.len()))
}
