//! Restore the wings' second UV set and multiply stage. Where only texture
//! resolution or coverage changed, keep the Steam rig and replace individual pages.
use super::sprites;
use crate::{
    authoring::read_json, battle_effect_media, compression, dol, native_archive, output, world_gpl,
    world_motion,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    battle_effect::document::Definition, battle_enemy::document as enemy, resources::NativeBindings,
};
use std::{
    io::{Read, Seek, SeekFrom},
    path::Path,
};
use symphonia_constants::MonsterId;

const WINGS: &[MonsterId] = &[
    MonsterId::KratosAurion215,
    MonsterId::ZelosWilder,
    MonsterId::Yggdrasill236,
    MonsterId::Yggdrasill237,
    MonsterId::Yggdrasill238,
    MonsterId::Mithos239,
];

const TEXTURES: &[MonsterId] = &[
    MonsterId::InsectPlant,
    MonsterId::CarnivorousPlant,
    MonsterId::PhantomKnight,
    MonsterId::HellKnight,
    MonsterId::IceWarrior,
    MonsterId::HammerKnuckle,
    MonsterId::Iubaris,
    MonsterId::Kilia,
    MonsterId::Fenrir,
    MonsterId::Undine,
    MonsterId::Volt,
    MonsterId::Luna,
    MonsterId::Aska,
    MonsterId::EnergyStone,
    MonsterId::Plantix,
];

pub(super) fn install(
    source: &mut crate::augment::Disc,
    assets: &Path,
    output: &Path,
) -> Result<usize> {
    let usual = source.read("BTL/BTLusual.dat")?;
    let directory = native_archive::member(&usual, 10, dol::u32(&usual, 0)? as usize)?
        .context("missing enemy directory")?;
    let mut archive = source.file("BTL/BTLenemy.dat")?;
    let enemies: NativeBindings<enemy::Entry> = read_json(assets, enemy::MAPPINGS)?;
    let mut count = sprites::resident(assets, output, &usual)?;
    let ids = WINGS
        .iter()
        .chain(TEXTURES)
        .chain(sprites::ENEMIES.iter().map(|(id, _)| id))
        .collect::<std::collections::BTreeSet<_>>();
    for id in ids {
        let key = enemies.target(id.raw().into())?;
        let mut entry: enemy::Entry = read_json(assets, &key.entry_path())?;
        let effects = entry.effects.as_ref().context("missing enemy effects")?;
        let path = effects.entry_path();
        let mut bank: Definition = read_json(assets, &path)?;
        let slot = usize::from(id.raw()) * 4;
        let start = dol::u32(directory, slot)?;
        let end = dol::u32(directory, slot + 4)?;
        archive.seek(SeekFrom::Start(start.into()))?;
        let mut compressed = vec![0; (end - start) as usize];
        archive.read_exact(&mut compressed)?;
        let package = compression::decode(&compressed)?;
        ensure!(package.starts_with(b"em8\0"), "invalid enemy package");
        if let Some((_, sprite)) = sprites::ENEMIES.iter().find(|(key, _)| key == id) {
            if sprite.restore(
                output,
                &path,
                &mut bank,
                member(&package, 0x1cc)?,
                member(&package, 0x1d0)?,
            )? {
                super::write_effects(assets, output, &path, &bank)?;
            }
            count += 1;
        }
        let art = bank
            .artwork
            .as_mut()
            .context("missing enemy effect artwork")?;
        if TEXTURES.contains(id) {
            for (&slot, model) in &art.models {
                let field = 0x180 + 4 * usize::from(slot);
                // Luna has an additional model on Steam.
                if dol::u32(&package, field)? == 0 {
                    continue;
                }
                let body = member(&package, field)?;
                count += super::model_textures(assets, output, body, model)?;
            }
        }
        if !WINGS.contains(id) {
            continue;
        }
        if matches!(
            id,
            MonsterId::Yggdrasill236 | MonsterId::Yggdrasill237 | MonsterId::Yggdrasill238
        ) {
            // The smaller wings loop on kk01 and kk02 independently of the
            // large fading effect. Only the weapon in slot 0 has UV motion.
            let enemy_art = entry.artwork.as_mut().context("missing enemy artwork")?;
            for slot in [1, 2] {
                let carried = member(&package, 0x160 + 4 * usize::from(slot))?;
                let body =
                    native_archive::member(carried, 1, 5)?.context("missing carried wing")?;
                let layer = enemy_art
                    .attachments
                    .get_mut(&slot)
                    .and_then(|model| model.layers.first_mut())
                    .context("missing carried wing layer")?;
                let stem = format!("{key}/models/wing-{slot}");
                crate::augment::wings::accessory(output, &stem, body, &mut layer.scene)?;
                count += 1;
            }
            output::resource(output, key, &entry)?;
        }
        let wing = art.models.get_mut(&0).context("missing enemy wing model")?;
        let body = member(&package, 0x180)?;
        let stem = format!("{}/models/wings", effects.as_str());
        let mut files = Vec::new();
        let (glb, mut scene) = battle_effect_media::static_model(body, &stem, &[], &mut files)?;
        output::write_files(output, files)?;
        output::write(&output.join(&scene.mesh), &glb)?;
        let bindings = world_gpl::animation_bindings(body)?;
        let primary = wing.layers.first().context("missing wing layer")?;
        for clip in &primary.scene.clips {
            // Yggdrasill uses the effect model's own motion. Attached wings
            // select their motion from the enemy's ordinary animation table.
            let slot = clip.resource_slot;
            let field = if slot == 0 {
                0x1b0
            } else {
                0x20 + usize::from(slot) * 4
            };
            let motion = world_motion::encode_bound(member(&package, field)?, &glb, &bindings)?;
            let path = format!("{stem}-{slot}.glb");
            output::write(&output.join(&path), &motion)?;
            scene.clips.push(output::clip(path, slot, None));
        }
        *wing = battle_effect_media::effect_model([scene]);
        super::write_effects(assets, output, &path, &bank)?;
        count += 1;
    }
    Ok(count)
}

// The enemy's offset table mixes meshes and animations in no fixed file order.
fn member(package: &[u8], field: usize) -> Result<&[u8]> {
    let start = dol::u32(package, field)? as usize;
    ensure!(
        start >= 0x1e8 && start < package.len(),
        "invalid enemy member"
    );
    let mut end = package.len();
    for at in (0x18..0x1e8).step_by(4) {
        let other = dol::u32(package, at)? as usize;
        if other > start && other < end {
            end = other;
        }
    }
    Ok(&package[start..end])
}
