//! Keep the Steam scene controllers, projectile rules, cues and bindings.
//! The disc contributes only local particle programs and their visual media.
mod enemies;
mod sprites;

use crate::prelude::*;
use crate::{
    battle_effects::{DiscAtlas, NativeBank},
    battle_scene_package::{self as scene, member},
    compression, native_archive,
    rel::Rel,
    world_texture,
};
use resonance_content::battle_effect::{
    EffectOperation, ScheduledEvent, document::Definition, visual::ParticleTexture,
};
use resonance_content::battle_model::document::Model;
use resonance_formats::texture;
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

pub(super) fn install(
    source: &mut super::Disc,
    assets: output::Inputs<'_>,
    output: &Path,
) -> Result<usize> {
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
    let bank: Definition = assets.load(&format!("battle/skills/{name}/effects.jsonc"))?;
    let art = bank.art.context("missing Grand Fall artwork")?;
    let model = lookup!(art.models[&0] => "missing Grand Fall effect model")?;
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
    let mut snow = assets.load(&path)?;
    let files = particles(&mut snow, section(9)?, section(10)?, &owner, 9)?;
    output.write_files(files)?;
    write_effects(assets, output, &path, &snow)?;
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
    lookup!(archive[start..end] => "battle package exceeds archive")
}

fn write_effects(
    assets: output::Inputs<'_>,
    output: &Path,
    path: &str,
    bank: &Definition,
) -> Result<()> {
    output.save(path, bank)?;
    // A document replacement also replaces its translations. Retain the game's text.
    resonance_content::library::validate_path(path)?;
    for language in Language::ALL {
        let name = resonance_content::localization::path(language, path);
        if let Some(bytes) = assets.optional_bytes(&name)? {
            output.save_bytes(name, &bytes)?;
        }
    }
    Ok(())
}

#[test]
fn effect_replacement_keeps_translations_in_custom_collections() -> Result<()> {
    use resonance_content::library::{Library, init_mod};
    use serde_json::json;
    let temp = tempfile::tempdir()?;
    let base = temp.path().join("assets");
    let layer = temp.path().join("augmentation");
    let effects = "battle/scenes/indignation/effects.jsonc";
    let french = resonance_content::localization::path(Language::French, effects);
    crate::descriptor::cook(&base)?;
    base.save(
        "custom.collection.jsonc",
        &json!({
            effects: {}, french: {"": {"programs":[[]]}}
        }),
    )?;
    let members = Library::open(&base, &[])?.base_members();
    let inputs = output::Inputs {
        root: &base,
        members: Some(&members),
    };
    init_mod(&layer)?;
    write_effects(inputs, &layer, effects, &inputs.load(effects)?)?;
    let installed = Library::open_paths_with_languages(&base, &[layer], "french", "english")?;
    assert_eq!(installed.document::<Definition>(effects)?.programs.len(), 1);
    Ok(())
}

fn spell(
    assets: output::Inputs<'_>,
    output: &Path,
    id: BattleSequenceId,
    package: &[u8],
) -> Result<usize> {
    let owner = format!("battle/scenes/{}", id.resource_name().unwrap());
    let path = format!("{owner}/effects.jsonc");
    let mut bank: Definition = assets.load(&path)?;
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
    let art = bank.art.as_mut().context("missing spell artwork")?;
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
    output.write_files(files)?;
    if changed {
        write_effects(assets, output, &path, &bank)?;
    }
    Ok(usize::from(changed) + textures)
}

/// Matching model slots share texture order. Keep Steam's smaller mip levels
/// and skip repacked art and differently sized placeholders.
fn model_textures(
    assets: output::Inputs<'_>,
    output: &Path,
    body: &[u8],
    model: &Model,
) -> Result<usize> {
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
    let mut count = 0;
    for (index, path) in textures.iter().enumerate() {
        let texture = world_texture::Texture::read(tpl, index)?;
        let bytes = assets.bytes(path)?;
        let [width, height] = texture::dimensions(&bytes)?;
        let larger = texture.size == [width * 2, height * 2];
        let check_coverage = texture.size == [width, height] && texture.format == 5;
        if !larger && !check_coverage {
            continue;
        }
        let top = texture.base()?;
        let mut levels = texture::ktx2(&bytes)?;
        if larger {
            levels.insert(0, top);
        } else if truncated_coverage(&top, &levels[0]) {
            levels[0] = top;
        } else {
            continue;
        }
        output.save_bytes(path, &crate::texture::lossless(&levels)?)?;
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
    let native = NativeBank::disc(source)?;
    let mut programs = Vec::new();
    for (index, steam) in bank.programs.iter_mut().enumerate() {
        let mut disc = native.program(index, None)?;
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

    let art = bank.art.as_mut().context("missing effect artwork")?;
    let mixed = bank.programs.iter().flatten().any(visual);
    let target = if mixed {
        // Keep the original atlas for the remaining Steam emitters.
        7
    } else {
        bank.actors.clear();
        bank.template_names.clear();
        art.textures.clear();
        slot
    };
    let unpacked;
    let tpl = if atlas.starts_with(&[0, 0x20, 0xaf, 0x30]) {
        atlas
    } else {
        unpacked = compression::decode(atlas)?;
        &unpacked
    };
    let atlas = DiscAtlas {
        tpl,
        owner,
        source: slot,
        target,
    };
    native.emit(bank, programs, &[], Some(atlas))
}
