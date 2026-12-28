//! Keep the Steam scene controllers, projectile rules, cues and bindings.
//! The disc contributes only local particle programs and their visual media.
mod enemies;
mod sprites;

use crate::{
    authoring::read_json,
    battle_effect_media,
    battle_effect_recipes::{self, NativeBank},
    battle_scene_package::{self as scene, member},
    compression, dol, native_archive, output,
    rel::Rel,
    world_texture,
};
use anyhow::{Context, Result, ensure};
use resonance_asset_writer::texture;
use resonance_content::battle_effect::{
    EffectOperation, ScheduledEvent, declaration::Declaration, document::Definition,
    visual::ParticleTexture,
};
use resonance_content::battle_model::document::Model;
use std::{collections::BTreeSet, path::Path};
use symphonia_constants::{ArenaId, BattleSequenceId, BattleSkillId, FIRST_SPELL_ACTION};

// These shared scenes have denser disc emitters or missing sprite frames
// (Fiery Beast). Their particle art is self-contained. Leave resident banks
// alone: the two games pack their atlases and number their effects differently.
const PARTICLES: &[BattleSequenceId] = {
    use BattleSequenceId::*;
    &[
        Indignation,
        GravityWell,
        PrismSword,
        Nurse,
        Keenness,
        Photon,
        Ray,
        HolyLance,
        Revitalize,
        HolySong,
        Judgment,
        Sacrifice,
        DarkSphere,
        BloodyLance,
        SummonIce,
        HolyJudgment,
        PhotonTempest,
        FieryBeast,
    ]
};

pub(super) fn install(source: &mut super::Disc, assets: &Path, output: &Path) -> Result<usize> {
    let module = Rel::read(source.read("US_r_Top2Btl.rel")?)?;
    let directory = module.slice(5, 0xfe0, 0x1e4)?;
    let magic = source.read("BTL/BTLmagic.dat")?;
    let mut count = 0;
    for id in BattleSequenceId::ALL {
        let slot = usize::from(id.raw() - FIRST_SPELL_ACTION);
        let package = package(&magic, directory, slot)?;
        count += spell(assets, output, id, package).with_context(|| format!("spell {id}"))?;
    }
    // Grand Fall is the second stored skill. Its three model textures are
    // reduced on Steam, but its projectile and skill definitions are intact.
    let skills = source.read("BTL/BTLskill.dat")?;
    let grand_fall = package(&skills, module.slice(5, 0x11c4, 16)?, 2)?;
    let body = member(grand_fall, 12)?.context("missing Grand Fall model")?;
    let name = BattleSkillId::GrandFall.resource_name().unwrap();
    let bank: Definition = read_json(assets, &format!("battle/skills/{name}/effects.jsonc"))?;
    let art = bank.artwork.context("missing Grand Fall artwork")?;
    let model = art
        .models
        .get(&0)
        .context("missing Grand Fall effect model")?;
    count += model_textures(assets, output, body, model)?;

    let arena = ArenaId::TetheallaSnowfield;
    let archive = source.read("BTL/BTLbg.dat")?;
    let stage = compression::cabinet(package(
        &archive,
        module.slice(5, 0x3b90, 0x188)?,
        usize::from(arena.raw()),
    )?)?;
    let section = |index| {
        native_archive::member(&stage, index, dol::u32(&stage, 0)? as usize)?
            .context("missing snowfield effect section")
    };
    let owner = format!("battle/arenas/{}", arena.resource_name().unwrap());
    let path = format!("{owner}/effects.jsonc");
    let mut snow = read_json(assets, &path)?;
    let files = particles(&mut snow, section(9)?, section(10)?, &owner, 9)?;
    output::write_files(output, files)?;
    output::json(&output.join(path), &snow)?;
    Ok(count + 1 + enemies::install(source, assets, output)?)
}

fn package<'a>(archive: &'a [u8], directory: &[u8], slot: usize) -> Result<&'a [u8]> {
    let start = dol::u32(directory, slot * 4)? as usize;
    let end = directory[(slot + 1) * 4..]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&bytes| u32::from_be_bytes(bytes) as usize)
        .find(|&offset| offset > start)
        .context("missing battle package end")?;
    archive
        .get(start..end)
        .context("battle package exceeds archive")
}

fn write_effects(assets: &Path, output: &Path, path: &str, bank: &Definition) -> Result<()> {
    output::json(&output.join(path), bank)?;
    output::copy_localizations(assets, output, path)
}

fn spell(assets: &Path, output: &Path, id: BattleSequenceId, package: &[u8]) -> Result<usize> {
    let owner = format!("battle/scenes/{}", id.resource_name().unwrap());
    let path = format!("{owner}/effects.jsonc");
    let mut bank: Definition = read_json(assets, &path)?;
    let mut files = Vec::new();
    let mut changed = false;
    let mut textures = 0;
    if PARTICLES.contains(&id) {
        let program = member(package, 4)?.context("missing spell programs")?;
        let atlas = member(package, 8)?.context("missing spell atlas")?;
        files = particles(&mut bank, program, atlas, &owner, 6)?;
        changed = true;
    }
    if let Some((_, sprite)) = sprites::SPELLS.iter().find(|(scene, _)| *scene == id) {
        changed |= sprite.restore(
            output,
            &path,
            &mut bank,
            member(package, 4)?.context("missing spell programs")?,
            member(package, 8)?.context("missing spell atlas")?,
        )?;
        textures += 1;
    }
    let art = bank.artwork.as_mut().context("missing spell artwork")?;
    for (&slot, model) in &mut art.models {
        let slot = usize::from(slot);
        if slot >= 10 {
            continue;
        }
        let Some(body) = member(package, 12 + slot * 4)? else {
            continue;
        };
        textures += model_textures(assets, output, body, model)?;
        if member(package, 0x34 + slot * 4)?.is_some() && model.layers.len() == 1 {
            *model = scene::model(
                package,
                &owner,
                slot,
                &model.layers[0].scene.textures,
                &mut files,
            )?;
            changed = true;
        }
    }
    output::write_files(output, files)?;
    if changed {
        write_effects(assets, output, &path, &bank)?;
    }
    Ok(usize::from(changed) + textures)
}

/// Matching model slots share texture order. Keep Steam's smaller mip levels
/// and skip repacked art and differently sized placeholders.
fn model_textures(assets: &Path, output: &Path, body: &[u8], model: &Model) -> Result<usize> {
    let tpl = world_texture::model_palette(body)?;
    let textures = &model
        .layers
        .first()
        .context("missing model layer")?
        .scene
        .textures;
    if dol::u32(tpl, 4)? as usize != textures.len() {
        return Ok(0);
    }
    let table = dol::u32(tpl, 8)? as usize;
    let mut count = 0;
    for (index, path) in textures.iter().enumerate() {
        let header = dol::u32(tpl, table + index * 8)? as usize;
        let bytes = crate::authoring::read_document(assets, path)?;
        let [width, height] = texture::dimensions(&bytes)?;
        let size = [
            u32::from(dol::u16(tpl, header + 2)?),
            u32::from(dol::u16(tpl, header)?),
        ];
        let larger = size == [width * 2, height * 2];
        let check_coverage = size == [width, height] && dol::u32(tpl, header + 4)? == 5;
        if !larger && !check_coverage {
            continue;
        }
        let top = world_texture::tpl_base_image(tpl, index)?;
        let mut levels = texture::ktx2(&bytes)?;
        if larger {
            levels.insert(0, top);
        } else if truncated_coverage(&top, &levels[0]) {
            levels[0] = top;
        } else {
            continue;
        }
        output::write(&output.join(path), &battle_effect_media::texture(&levels)?)?;
        count += 1;
    }
    Ok(count)
}

// On some translucent models (e.g. Aqua Laser) Steam stores the three
// RGB5A3 alpha bits shifted left without expanding them to the full range.
// Compare both readings across the page to tolerate DDS block compression.
fn truncated_coverage(disc: &texture::Pixels, steam: &texture::Pixels) -> bool {
    let mut expanded = 0u64;
    let mut shifted = 0u64;
    let mut varying = false;
    let (original, _) = disc.rgba.as_chunks::<4>();
    let (cooked, _) = steam.rgba.as_chunks::<4>();
    for (native, imported) in original.iter().zip(cooked) {
        let alpha = native[3];
        varying |= alpha != disc.rgba[3];
        if alpha != 255 {
            expanded += u64::from(imported[3].abs_diff(alpha));
            shifted += u64::from(imported[3].abs_diff(alpha & 0xe0));
        }
    }
    varying && shifted < expanded
}

fn spawns(events: &[ScheduledEvent]) -> usize {
    events
        .iter()
        .filter(|event| matches!(event.operation, EffectOperation::Spawn { .. }))
        .count()
}

fn visual(event: &ScheduledEvent) -> bool {
    matches!(
        event.operation,
        EffectOperation::Spawn { .. } | EffectOperation::SetMotion { .. }
    )
}

fn particles(
    bank: &mut Definition,
    source: &[u8],
    atlas: &[u8],
    owner: &str,
    slot: u8,
) -> Result<output::AssetFiles> {
    let native = NativeBank::read(source)?;
    let mut programs = Vec::new();
    for (index, steam) in bank.programs.iter_mut().enumerate() {
        let mut disc = native.simple_program(index)?;
        // Some summons have a richer Steam opening and richer disc impacts.
        // SetMotion addresses a spawn ordinal, so keep each visual list intact.
        if spawns(&disc) >= spawns(steam) {
            steam.retain(|event| !visual(event));
            disc.retain(visual);
            programs.push(disc);
        } else {
            programs.push(Vec::new());
        }
    }

    let art = bank.artwork.as_mut().context("missing effect artwork")?;
    let mixed = bank.programs.iter().flatten().any(visual);
    let target = if mixed {
        // Keep the original atlas for the remaining Steam emitters.
        7
    } else {
        bank.templates.clear();
        bank.template_names.clear();
        art.textures.clear();
        slot
    };
    let mut strides = BTreeSet::new();
    let mut requested = BTreeSet::new();
    for ((source_slot, stride), selectors) in native.palette_requests(&programs)? {
        ensure!(source_slot == slot, "nonlocal effect atlas");
        strides.insert(stride);
        requested.extend(selectors.into_iter().map(|selector| (stride, selector)));
    }
    let unpacked;
    let tpl = if atlas.starts_with(&[0, 0x20, 0xaf, 0x30]) {
        atlas
    } else {
        unpacked = compression::decode(atlas)?;
        &unpacked
    };
    let (textures, palettes, files) = scene::atlas(tpl, owner, target, &strides, &requested)?;
    art.textures.insert(target, textures);
    let (names, templates) =
        battle_effect_recipes::name_programs(&native, &mut programs, &[], |actor, declaration| {
            if let Declaration::Particle { visual, .. } = declaration
                && let ParticleTexture::Atlas {
                    slot, palette_set, ..
                } = &mut visual.texture
            {
                *slot = target;
                *palette_set = palettes[&native.actor(actor)?[6]];
            }
            Ok(())
        })?;
    let first = bank.templates.len();
    bank.templates.extend(templates);
    for name in names {
        bank.template_names
            .push(if mixed { format!("disc-{name}") } else { name });
    }
    for (steam, mut disc) in bank.programs.iter_mut().zip(programs) {
        for event in &mut disc {
            if let EffectOperation::Spawn { particle, .. } = &mut event.operation {
                *particle = u8::try_from(first + usize::from(*particle))?;
            }
        }
        steam.extend(disc);
        steam.sort_by_key(|event| event.at);
    }
    Ok(files)
}
