//! Carried controls and alternate weapons share the enemy artwork owner.
use super::*;
use crate::{authoring::read_document, battle_equipment};
use crate::{
    effect_atlas, monsters, output, package::Package, preview_model, source::Source, texture,
};
use resonance_content::{
    battle_effect::{EffectTexture, document::Definition as Effects},
    battle_model::{
        AttachmentAnimation, TrailMaterial, TrailTexture,
        document::{
            Model,
            enemy::{Definition as Artwork, Variant},
        },
    },
    font::UiTexture,
    model_preview::PreviewPart,
};

fn controls<'a>(part: &'a Package<'_>) -> Result<(&'a [u8], Option<AttachmentAnimation>)> {
    let settings = part.data(0, "missing carried metadata")?;
    Ok((settings, battle_equipment::texture_animation(settings)?))
}

fn package(bytes: &[u8], slot: u8) -> Result<Option<Package<'_>>> {
    monsters::member(bytes, 0x160 + usize::from(slot) * 4)?
        .map(Package::parse)
        .transpose()
}

pub(crate) fn trail_material(bytes: &[u8], slot: u8) -> Result<TrailMaterial> {
    ensure!(slot < 8, "enemy ribbon slot exceeds directory");
    let part = package(bytes, slot)?.context("missing enemy ribbon source")?;
    let (settings, _) = controls(&part)?;
    battle_equipment::material(settings)
}

pub(super) fn bind(
    source: &Source,
    inputs: &Path,
    library: &Path,
    bytes: &[u8],
    id: u16,
    artwork: &mut Artwork,
) -> Result<()> {
    for (&slot, model) in &artwork.attachments {
        let part = package(bytes, slot)?.context("carried model has no source package")?;
        let (settings, animation) = controls(&part)?;
        let mesh = &model
            .layers
            .first()
            .context("carried model has no primary layer")?
            .scene
            .mesh;
        if let Some(trail) = battle_equipment::trail(&read_document(inputs, mesh)?, settings)? {
            artwork.trails.insert(slot, trail);
        }
        if let Some(animation) = animation {
            artwork.uv_animation.insert(slot, animation);
        }
    }
    let metadata = monsters::metadata(bytes)?;
    let equipped = metadata[0x1f0];
    ensure!(equipped <= 8, "enemy carried model count exceeds directory");
    for slot in equipped..8 {
        let Some(part) = package(bytes, slot)? else {
            continue;
        };
        ensure!(equipped != 0, "alternate weapon has no equipped attachment");
        ensure!(
            part.member(2)?.is_none() && part.member(4)?.is_none(),
            "layered alternate weapon is not decoded"
        );
        let (settings, animation) = controls(&part)?;
        let body = part.name(1, "missing alternate weapon model")?;
        let motion = part.reference(3)?.map(|name| (0, name));
        let owner = format!("{}/weapon-variants/{slot}", monsters::enemy_key(id)?);
        let (mut scene, native) =
            preview_model::part(source, library, body, &owner, "body", motion.as_slice())?;
        crate::equipment::weapon_light(&mut scene, &native);
        scene.autoplay = motion.is_some();
        let trail = battle_equipment::trail(&read_document(library, &scene.mesh)?, settings)?;
        ensure!(trail.is_some(), "alternate weapon has no blade endpoints");
        let model = Model {
            attachment_nodes: Default::default(),
            independent_layers: Default::default(),
            layers: vec![PreviewPart {
                scene,
                animation: motion.map(|(slot, _)| slot),
                attached_to: None,
                additive: metadata[0x130] & 0x10 != 0,
                uv_offsets: Vec::new(),
            }],
        };
        artwork.weapon_variants.insert(
            slot,
            Variant {
                model,
                trail,
                animation,
            },
        );
    }
    Ok(())
}

/// The effect category owns every atlas binding, including carried ribbons.
/// Read the same native metadata as the artwork owner without requiring that
/// owner to run afterward and repair a freshly published effect document.
pub(crate) fn bind_effects(
    source: &Source,
    library: &Path,
    bytes: &[u8],
    name: &str,
    effects: &mut Effects,
) -> Result<()> {
    let selected = trail_rectangles(source, bytes)?;
    if !selected.is_empty() {
        local_trail_images(source, library, bytes, name, &selected, effects)?;
    }
    Ok(())
}

fn trail_rectangles(source: &Source, bytes: &[u8]) -> Result<BTreeMap<u8, BTreeSet<[i16; 4]>>> {
    let mut selected = BTreeMap::<u8, BTreeSet<[i16; 4]>>::new();
    for slot in 0..8 {
        let Some(part) = package(bytes, slot)? else {
            continue;
        };
        let body = part.name(1, "carried ribbon has no model")?;
        let rig = crate::model::Rig::read(&source.require(body)?)?;
        let endpoints = rig
            .joint_names()
            .iter()
            .filter(|name| {
                name.as_bytes()
                    .get(..2)
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"KI"))
            })
            .count();
        if endpoints < 2 {
            continue;
        }
        ensure!(endpoints <= 3, "too many carried ribbon endpoints");
        let (settings, _) = controls(&part)?;
        let material = battle_equipment::material(settings)?;
        if material.texture == Some(TrailTexture::Enemy { slot: 2 }) {
            selected
                .entry(material.palette)
                .or_default()
                .insert(material.uv);
        }
    }
    Ok(selected)
}

fn local_trail_images(
    source: &Source,
    library: &Path,
    package: &[u8],
    name: &str,
    selected: &BTreeMap<u8, BTreeSet<[i16; 4]>>,
    effects: &mut Effects,
) -> Result<()> {
    let owner = format!("battle/enemies/{name}/effects");
    let textures = effects
        .artwork
        .as_mut()
        .context("enemy effect artwork is missing")?
        .textures
        .entry(2)
        .or_insert_with(|| {
            vec![EffectTexture {
                images: Vec::new(),
                sampler: resonance_content::texture::Sampler {
                    wrap: [resonance_content::TextureWrap::Clamp; 2],
                    ..Default::default()
                },
                palette_sets: vec![vec![None; 256]],
            }]
        });
    let texture = textures
        .first_mut()
        .context("enemy local atlas has no image binding")?;
    let set = texture
        .palette_sets
        .first_mut()
        .context("enemy ribbon palette set is absent")?;
    ensure!(
        set.len() == 256,
        "enemy ribbon selectors do not cover shared palette space"
    );
    let resource =
        monsters::reference(package, 0x1d0)?.context("enemy ribbon has no local atlas")?;
    let descriptor = texture::Descriptor::read(&source.require(resource)?)?;
    let decoded = descriptor.decode(&source.require(&descriptor.payload)?)?;
    let image = source.executable.as_ref();
    let directory = effect_atlas::Directory::read(image)?;
    for (&selector, rectangles) in selected {
        let pixels = restore_rectangles(
            &decoded.levels[0],
            directory.get(resource),
            selector,
            rectangles,
        )?;
        let relative = format!("{owner}/textures/weapon-trail-{selector}.ktx2");
        output::write(
            &library.join(&relative),
            &resonance_formats::ktx2::encode_rgba8(512, 512, &pixels)?,
        )?;
        set[usize::from(selector)] = Some(texture.images.len());
        texture.images.push(
            UiTexture {
                path: relative,
                width: 512,
                height: 512,
            }
            .into(),
        );
    }
    Ok(())
}

fn restore_rectangles(
    source: &resonance_formats::texture::Pixels,
    table: Option<&effect_atlas::Table>,
    selector: u8,
    rectangles: &BTreeSet<[i16; 4]>,
) -> Result<Vec<u8>> {
    const SIDE: i32 = 512;
    let source = image::ImageBuffer::from_raw(source.width, source.height, source.rgba.as_slice())
        .context("truncated enemy ribbon atlas")?;
    let mut image = image::RgbaImage::new(512, 512);
    let mut occupied = vec![0u8; 512 * 512];
    for &rect in rectangles {
        let [x, y, width, height] = rect.map(i32::from);
        ensure!(
            width > 0 && height > 0 && x >= 0 && y >= 0 && x + width <= SIDE && y + height <= SIDE,
            "enemy ribbon rectangle exceeds shared atlas"
        );
        let cell = crate::battle_effects::Cell::remap(
            table,
            selector.into(),
            [x, y, x + width, y + height].map(|n| n as f32),
        )
        .context("enemy ribbon atlas changes texel scale")?;
        let [u, v] = cell.origin;
        ensure!(
            u >= 0
                && v >= 0
                && u + width <= source.width() as i32
                && v + height <= source.height() as i32,
            "enemy ribbon source rectangle exceeds packed atlas"
        );
        cell.restore(
            &source,
            &mut image,
            1,
            Some((
                &mut occupied,
                "enemy ribbon rectangles have incompatible interiors",
            )),
        )?;
    }
    Ok(image.into_raw())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carried_weapons_keep_effect_interval_and_trail_alpha() -> Result<()> {
        let mut bytes = vec![1, 0, 0, 0, 8, 0, 0, 0];
        let mut row = [0; 64];
        row[10] = 40;
        row[19] = 128;
        row[20..22].copy_from_slice(&192i16.to_le_bytes());
        bytes.extend(row);
        let package = Package::parse(bytes)?;
        let (settings, animation) = controls(&package)?;
        assert_eq!(settings[19], 128);
        assert_eq!(battle_equipment::material(settings)?.uv[0], 192);
        assert_eq!(animation.unwrap().effect_every_ticks.unwrap().get(), 41);
        row[10] = 0;
        assert!(battle_equipment::texture_animation(&row)?.is_none());
        Ok(())
    }

    #[test]
    fn ribbon_restoration_keeps_remapped_texels_and_filter_border() -> Result<()> {
        let source = resonance_formats::texture::Pixels {
            width: 8,
            height: 4,
            rgba: (0..4u8)
                .flat_map(|y| (0..8u8).flat_map(move |x| [x, y, 7, x * 10]))
                .collect(),
        };
        let table = effect_atlas::Table {
            rows: vec![effect_atlas::Remap {
                palette: 5,
                source: [1., 1., 3., 3.],
                packed: [4., 1., 6., 3.],
            }],
        };
        let image = restore_rectangles(&source, Some(&table), 5, &BTreeSet::from([[1, 1, 2, 2]]))?;
        assert_eq!(&image[(512 + 1) * 4..][..4], &[4, 1, 7, 40]);
        assert_eq!(&image[..4], &[3, 0, 7, 30]);
        assert!(
            restore_rectangles(
                &source,
                Some(&table),
                5,
                &BTreeSet::from([[1, 1, 2, 2], [2, 1, 2, 2]])
            )
            .is_err()
        );
        Ok(())
    }
}
