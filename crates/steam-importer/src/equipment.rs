//! Steam weapon packages and inventory bindings.
use crate::{actor_model, package::Package, pe, preview_model, source::Source};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    CullFace,
    animation::Skeleton,
    battle_model::document::{EquipmentKey, Model, TrailStyle, WeaponDefinition},
    model_preview::PreviewPart,
};
use resonance_importer::{
    battle_equipment,
    battle_trails::{Palette, Sample},
    output,
};
use std::{collections::BTreeMap, path::Path};
use symphonia_constants::ItemId;

fn inline_metadata(bytes: &[u8]) -> bool {
    // 0x47D6BF treats a printable first byte as a reference to a BIN or PAC.
    // The alpha byte is overwritten with the trail's fade at 0x45695F.
    bytes.first().is_some_and(|&first| first < 0x20)
}

/// Steam copies the owner's submitted RGB to the primary weapon (0x47d8bd).
/// Only the additive-light draws use the raw baked light with that tint.
pub(crate) fn weapon_light(scene: &mut resonance_content::ScenePart, model: &crate::model::Model) {
    for (mesh, material) in model
        .meshes
        .iter()
        .filter(|mesh| !mesh.indices.is_empty())
        .zip(&mut scene.materials)
    {
        material.additive_light =
            model.materials.records[usize::from(mesh.material)].additive_light;
    }
}

/// Inventory weapons and temporary scene weapons use the same part layout.
/// The top-level directory may itself be the only part.
pub(crate) fn package(
    source: &Source,
    library: &Path,
    bytes: &[u8],
    owner: &str,
    owner_motions: &[(u16, String)],
) -> Result<WeaponDefinition> {
    let directory = Package::parse(bytes)?;
    let nested = !directory.member(0)?.is_some_and(inline_metadata)
        && directory
            .reference(0)?
            .is_some_and(|name| name.to_ascii_lowercase().ends_with(".pac"));
    let mut weapon = WeaponDefinition {
        parts: BTreeMap::new(),
        trails: BTreeMap::new(),
        uv_animation: BTreeMap::new(),
    };
    if !nested {
        add_part(
            source,
            library,
            owner,
            owner_motions,
            &directory,
            0,
            &mut weapon,
        )?;
        return Ok(weapon);
    }
    ensure!(directory.len() <= 4, "too many equipment parts");
    let mut seen = BTreeMap::new();
    for slot in 0..directory.len() {
        let Some(name) = directory.reference(slot)? else {
            continue;
        };
        let slot = slot as u8;
        if let Some(previous) = seen.insert(name, slot) {
            weapon.parts.insert(slot, weapon.parts[&previous].clone());
            if let Some(trail) = weapon.trails.get(&previous).cloned() {
                weapon.trails.insert(slot, trail);
            }
            if let Some(animation) = weapon.uv_animation.get(&previous).cloned() {
                weapon.uv_animation.insert(slot, animation);
            }
        } else {
            let bytes = source.require(name)?;
            let child = Package::parse(&bytes)?;
            add_part(
                source,
                library,
                owner,
                owner_motions,
                &child,
                slot,
                &mut weapon,
            )?;
        }
    }
    Ok(weapon)
}

fn add_part(
    source: &Source,
    library: &Path,
    owner: &str,
    owner_motions: &[(u16, String)],
    part: &Package<'_>,
    slot: u8,
    weapon: &mut WeaponDefinition,
) -> Result<()> {
    ensure!(
        (5..=7).contains(&part.len()) && part.member(4)?.is_none(),
        "invalid equipment part directory"
    );
    let reference = |index| {
        if index < part.len() {
            part.reference(index)
        } else {
            Ok(None)
        }
    };
    let mut settings = part.member(0)?.context("missing equipment metadata")?;
    let external;
    if !inline_metadata(settings) {
        external =
            source.require(reference(0)?.context("missing equipment metadata reference")?)?;
        settings = &external;
    }
    ensure!(
        settings.len() == 64 && settings[10] == 0,
        "unsupported equipment appearance controls"
    );
    if let Some(animation) = battle_equipment::texture_animation(settings)? {
        weapon.uv_animation.insert(slot, animation);
    }
    let mut layers = Vec::new();
    let mut primary_rig = None;
    let mut independent_layers = std::collections::BTreeSet::new();
    for (member, motion_member, outline, additive) in [
        (1, 3, false, false),
        (2, 3, true, false),
        (5, 6, false, true),
    ] {
        let Some(body) = reference(member)? else {
            continue;
        };
        let motion = reference(motion_member)?;
        ensure!(
            additive || owner_motions.is_empty() || motion.is_none(),
            "equipment has both local and owner-linked motion"
        );
        let local_motion = motion.map(|name| (0, name.to_owned()));
        let motions = if additive || owner_motions.is_empty() {
            local_motion.as_slice()
        } else {
            owner_motions
        };
        let layer = u16::try_from(layers.len())?;
        let (mut scene, mut native) = preview_model::part_on_rig(
            source,
            library,
            body,
            owner,
            &format!("part-{slot}-layer-{layer}"),
            motions,
            if outline { primary_rig.as_ref() } else { None },
        )?;
        if member == 1 {
            weapon_light(&mut scene, &native);
        }
        if !outline && native.uses_half_range_color() {
            crate::battle_effects::normalize_model_color(library, &scene, &mut native)?;
        }
        if layer == 0 {
            let mesh = output::read(&library.join(&scene.mesh))?;
            let rig = Skeleton::from_glb(&mesh)?;
            if let Some(trail) = battle_equipment::trail_on_rig(&rig, settings)? {
                weapon.trails.insert(slot, trail);
            }
            primary_rig = Some(rig);
        }
        if outline {
            // The equipment package already winds its shell inward. Flipping
            // culling as for an expanded character would darken the body.
            actor_model::style_outline(&mut scene, CullFace::Back);
        }
        scene.resource = layer;
        scene.autoplay = motion.is_some();
        for material in &mut scene.materials {
            if additive {
                material.blend = true;
                material.depth_write = false;
                material.cull = CullFace::None;
            }
            if !outline {
                material.draw_order += u32::from(layer) * resonance_content::field::MODEL_DRAW_SPAN;
            }
        }
        if additive {
            independent_layers.insert(layer);
        }
        layers.push(PreviewPart {
            scene,
            animation: motion.map(|_| 0),
            attached_to: None,
            additive,
            uv_offsets: Vec::new(),
        });
    }
    ensure!(!layers.is_empty(), "equipment has no model layers");
    weapon.parts.insert(
        slot,
        Model {
            layers,
            attachment_nodes: Default::default(),
            independent_layers,
        },
    );
    Ok(())
}

struct NativeEquipment<'a> {
    item: u16,
    key: EquipmentKey,
    filename: &'a str,
}

fn source_key(item: u16) -> Result<EquipmentKey> {
    let name = match item {
        531 => "blue-shield-prop".to_owned(),
        532.. => format!("equipment-{item:04}"),
        _ => ItemId::try_from(item)?
            .resource_name()
            .context("unnamed equipment item")?
            .to_owned(),
    };
    EquipmentKey::new(format!("meshes/equipment/{name}"))
}

fn packages(source: &Source) -> Result<Vec<NativeEquipment<'_>>> {
    let image = source.executable.as_ref();
    for (address, bytes) in [
        (0x47cd15, &[0xba, 0x13, 2, 0, 0][..]),
        (0x47cd1f, &[0x81, 0xc1, 0x82, 0xfe, 0xff, 0xff]),
        (0x47cd33, &[0x81, 0xc1, 0x27, 0xff, 0xff, 0xff]),
        (0x47cd3b, &[0x81, 0xc1, 0x79, 0xff, 0xff, 0xff]),
        (0x47cd4b, &[0x8b, 0x14, 0x8d, 0, 0x38, 0x8e, 0]),
        (0x47cca0, &[0xb9, 0x18, 2, 0, 0]),
    ] {
        ensure!(
            image.slice(address, bytes.len())? == bytes,
            "Steam equipment selector changed at {address:#x}"
        );
    }
    let mut packages = Vec::new();
    for slot in 0..155u16 {
        let filename = image.text(pe::word(
            image.slice(0x8e3800 + u32::from(slot) * 4, 4)?,
            0,
        )?)?;
        if !source.contains(filename)? {
            // Slot 151 is an unused prop between the costume overrides.
            ensure!(
                slot == 151,
                "missing equipment source slot {slot}: {filename}"
            );
            continue;
        }
        let item = match slot {
            0..=138 => slot + 135,
            139..=149 => slot + 217,
            _ => slot + 382,
        };
        packages.push(NativeEquipment {
            item,
            key: source_key(item)?,
            filename,
        });
    }
    Ok(packages)
}

/// Item and costume selectors use the same native table as the model cook.
pub(crate) fn source_bindings(source: &Source) -> Result<BTreeMap<u32, Option<EquipmentKey>>> {
    let image = source.executable.as_ref();
    let mut mappings = BTreeMap::new();
    for package in packages(source)? {
        ensure!(
            mappings
                .insert(u32::from(package.item), Some(package.key))
                .is_none(),
            "duplicate equipment item"
        );
    }
    // Blue Shield also has a distinct, battle-only prop role.
    mappings.insert(531, Some(source_key(531)?));
    for (item, row) in image
        .slice(0x8d00c8, 531 * 60)?
        .chunks_exact(60)
        .enumerate()
    {
        if matches!(row[0x1a], 32..=34) {
            ensure!(
                mappings.insert(item as u32, None).is_none(),
                "nonvisual equipment has a model"
            );
        }
    }
    Ok(mappings)
}

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let image = source.executable.as_ref();
    // Genis weapon channels share the owner's native motion bank, starting at slot 60.
    let name_ptr = pe::word(image.slice(0x9191c0 + 2 * 7 * 4, 4)?, 0)?;
    let bytes = source.require(image.text(name_ptr)?)?;
    let genis = Package::parse(&bytes)?;
    let mut owner_motions = Vec::new();
    for member in 62..genis.len() {
        if let Some(name) = genis.reference(member)? {
            owner_motions.push(((member - 2) as u16, name.to_owned()));
        }
    }
    let packages = packages(source)?;
    let count = packages.len();
    let mut weapons = BTreeMap::new();
    for NativeEquipment {
        item,
        key,
        filename,
    } in packages
    {
        let motions =
            if item < 531 && image.slice(0x8d00c8 + u32::from(item) * 60 + 0x1a, 1)?[0] == 17 {
                owner_motions.as_slice()
            } else {
                &[]
            };
        let bytes = source.require(filename)?;
        let definition = package(source, library, &bytes, key.as_str(), motions)
            .with_context(|| format!("equipment {item} ({filename})"))?;
        weapons.insert(item, (key, definition));
    }
    let palette = Palette::publish(library, |sample| match sample {
        Sample::Equipment(id, part) => {
            let (_, weapon) = weapons.get(&id).context("missing equipment")?;
            let trail = weapon
                .trails
                .get(&part)
                .context("missing equipment trail")?;
            let TrailStyle::Inline(material) = trail.material else {
                anyhow::bail!("expected a native equipment trail");
            };
            Ok(material)
        }
        Sample::Enemy(id, part) => {
            let bytes = source.require(crate::monsters::package(image, id)?)?;
            crate::battle_enemies::trail_material(&bytes, part)
        }
    })?;
    for (item, (key, mut definition)) in weapons {
        palette.assign(definition.trails.values_mut());
        output::resource(library, &key, &definition)?;
        if item == ItemId::BlueShield.raw() {
            output::resource(library, &source_key(531)?, &definition)?;
        }
    }
    eprintln!("  Equipment: {count} source packages");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::battle_model::AttachmentTextureAnimation::{Atlas, Scroll};

    #[test]
    fn scroll_offsets_and_frame_sequences_keep_their_storage_types() -> Result<()> {
        let mut row = vec![0; 64];
        row[19] = 255;
        row[0] = 1;
        row[4] = 2;
        row[28..30].copy_from_slice(&(-120i16).to_le_bytes());
        row[20..22].copy_from_slice(&448i16.to_le_bytes());
        assert_eq!(battle_equipment::material(&row)?.uv[0], 448);
        assert!(matches!(
            battle_equipment::texture_animation(&row)?.unwrap().primary,
            Some(Scroll {
                offset_milli_uv: [0, -120],
                ..
            })
        ));
        row[4] = 4;
        row[6] = 4;
        row[11] = 4;
        row[28..32].copy_from_slice(&[3, 2, 1, 0]);
        assert!(matches!(
            battle_equipment::texture_animation(&row)?.unwrap().primary,
            Some(Atlas { frames, .. }) if frames == [3, 2, 1, 0]
        ));
        Ok(())
    }
}
