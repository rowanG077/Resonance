//! Carried controls and alternate weapons share the enemy artwork owner.
use super::*;
use crate::{battle_equipment, effect_atlas, monsters, texture};
use resonance_content::{
    Required,
    battle_effect::{EffectTexture, document::Definition as Effects},
    battle_model::{
        AttachmentAnimation, TrailMaterial, TrailTexture,
        document::{
            TrailStyle,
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

pub(crate) fn trail_material(enemy: &Enemy<'_>, slot: u8) -> Result<TrailMaterial> {
    let part = enemy
        .carried(slot)?
        .context("missing enemy ribbon source")?;
    let (settings, _) = controls(part)?;
    battle_equipment::material(settings)
}

pub(super) fn bind(job: Import<'_>, enemy: &Enemy<'_>, artwork: &mut Artwork) -> Result<()> {
    let inputs = job.inputs();
    for (&slot, model) in &artwork.attachments {
        let part = enemy
            .carried(slot)?
            .context("carried model has no source package")?;
        let (settings, animation) = controls(part)?;
        let scene = &model
            .layers
            .first()
            .context("carried model has no primary layer")?
            .scene;
        let trail = if scene.bone_names.is_empty() {
            let rig =
                resonance_content::animation::Skeleton::from_glb(&inputs.bytes(&scene.mesh)?)?;
            battle_equipment::trail_on_rig(&rig, settings)?
        } else {
            battle_equipment::trail(scene.bone_names.iter().map(String::as_str), settings)?
        };
        if let Some(trail) = trail {
            artwork.trails.insert(slot, trail);
        }
        if let Some(animation) = animation {
            artwork.uv_animation.insert(slot, animation);
        }
    }
    let metadata = enemy.metadata;
    let equipped = metadata[0x1f0];
    (equipped <= 8).require("enemy carried model count exceeds directory")?;
    for slot in equipped..8 {
        let Some(part) = enemy.carried(slot)? else {
            continue;
        };
        (equipped != 0).require("alternate weapon has no equipped attachment")?;
        (part.member(2)?.is_none() && part.member(4)?.is_none())
            .require("layered alternate weapon is not decoded")?;
        let (settings, animation) = controls(part)?;
        let body = part.name(1, "missing alternate weapon model")?;
        let motion = part.reference(3)?.map(|name| (0, name));
        let owner = format!("{}/weapon-variants/{slot}", monsters::enemy_key(enemy.id)?);
        let (mut scene, native, rig) = job.model(&owner).part(body, "body", motion.as_slice())?;
        crate::equipment::weapon_light(&mut scene, &native);
        scene.autoplay = motion.is_some();
        let trail = battle_equipment::trail_on_rig(&rig, settings)?;
        trail
            .is_some()
            .require("alternate weapon has no blade endpoints")?;
        let model = crate::battle_effect_media::layered(vec![PreviewPart {
            animation: motion.map(|(slot, _)| slot),
            additive: metadata[0x130] & 0x10 != 0,
            ..crate::battle_effect_media::layer(scene)
        }]);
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

/// Full cooks use the trails just bound to the model, before assigning named
/// styles. An isolated effect refresh needs only native endpoints and controls.
pub(crate) fn bind_effects(
    job: Import<'_>,
    enemy: &Enemy<'_>,
    artwork: Option<&Artwork>,
    effects: &mut Effects,
) -> Result<()> {
    let mut selected = BTreeMap::<u8, BTreeSet<[i16; 4]>>::new();
    for slot in 0..8 {
        let Some(part) = enemy.carried(slot)? else {
            continue;
        };
        let body = part.name(1, "carried ribbon has no model")?;
        let material = if let Some(art) = artwork {
            let trail = art
                .trails
                .get(&slot)
                .or_else(|| art.weapon_variants.get(&slot)?.trail.as_ref());
            let Some(trail) = trail else { continue };
            let TrailStyle::Inline(material) = trail.material else {
                bail!("expected an unbound enemy trail");
            };
            material
        } else {
            let rig = crate::model::Rig::read(&job.source.require(body)?)?;
            let endpoints = rig
                .joint_names()
                .iter()
                .filter(|name| name.get(..2).is_some_and(|p| p.eq_ignore_ascii_case("KI")))
                .count();
            if endpoints < 2 {
                continue;
            }
            (endpoints <= 3).require("too many carried ribbon endpoints")?;
            let (settings, _) = controls(part)?;
            battle_equipment::material(settings)?
        };
        if material.texture == Some(TrailTexture::Enemy { slot: 2 }) {
            selected
                .entry(material.palette)
                .or_default()
                .insert(material.uv);
        }
    }
    if selected.is_empty() {
        return Ok(());
    }
    let owner = format!("battle/enemies/{}/effects", enemy.name);
    let textures = effects
        .art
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
                palette_sets: vec![resonance_content::battle_effect::Palette::Choices(
                    Vec::new(),
                )],
            }]
        });
    let texture = textures
        .first_mut()
        .context("enemy local atlas has no image binding")?;
    let set = texture
        .palette_sets
        .first_mut()
        .context("enemy ribbon palette set is absent")?;
    (!matches!(set, resonance_content::battle_effect::Palette::Choices(pages) if pages.len() > 256)).require("enemy ribbon selectors do not cover shared palette space")?;
    let resource =
        monsters::reference(enemy.bytes, 0x1d0)?.context("enemy ribbon has no local atlas")?;
    let decoded = texture::base(job.source, resource)?;
    let directory = job.source.atlas()?;
    for (&selector, rectangles) in &selected {
        let pixels = restore_rectangles(&decoded, directory.get(resource), selector, rectangles)?;
        let relative = format!("{owner}/textures/weapon-trail-{selector}.ktx2");
        job.output.save_bytes(
            &relative,
            &resonance_formats::ktx2::encode_rgba8(512, 512, &pixels)?,
        )?;
        set.bind(selector, texture.images.len());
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
        (width > 0 && height > 0 && x >= 0 && y >= 0 && x + width <= SIDE && y + height <= SIDE)
            .require("enemy ribbon rectangle exceeds shared atlas")?;
        let cell = crate::battle_effects::Cell::remap(
            table,
            selector.into(),
            [x, y, x + width, y + height].map(|n| n as f32),
        )
        .context("enemy ribbon atlas changes texel scale")?;
        let [u, v] = cell.origin;
        (u >= 0
            && v >= 0
            && u + width <= source.width() as i32
            && v + height <= source.height() as i32)
            .require("enemy ribbon source rectangle exceeds packed atlas")?;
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
        let mut row = native_row!(64; 10 => 40u8, 19 => 128u8, 20 => 192i16);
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
        let table = crate::battle_fixtures::remaps(5, [([1., 1., 3., 3.], [4., 1., 6., 3.])]);
        let restore = |cells| restore_rectangles(&source, Some(&table), 5, &cells);
        let mut cells = BTreeSet::from([[1, 1, 2, 2]]);
        let image = restore(cells.clone())?;
        observe!(&image[(512 + 1) * 4..][..4] => &[4, 1, 7, 40], &image[..4] => &[3, 0, 7, 30]);
        cells.insert([2, 1, 2, 2]);
        assert!(restore(cells).is_err());
        Ok(())
    }
}
