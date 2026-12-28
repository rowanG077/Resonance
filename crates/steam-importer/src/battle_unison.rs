//! Unison attack recipes, opener timings and scene bindings from the Steam executable.
use crate::{audio_effects, battle_voices, output, pe, source::Source, techniques, text::Menu};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    battle_normal::Event,
    battle_scene::document as scene,
    battle_unison::{
        Callback, Execution, Feedback, Host, NativeCatalogue, NativeCombination, NativeOpener,
        NativePlacement, Origin, PairVoice, Prelude, Role, RolePlacement, RoleSource,
    },
    resources::NativeBindings,
};
use resonance_importer::battle_unison::{self, OpenerSource};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use symphonia_constants::BattleSequenceId;
mod extra_lower;
mod extra_upper;
mod innocent;
mod stock;

pub(crate) fn localized(source: &Source, english: &Path, stage: &Path) -> Result<()> {
    use resonance_content::battle_unison::{Catalogue, PATH};
    let mut catalogue: Catalogue = resonance_importer::authoring::read_json(english, PATH)?;
    let scenes: NativeBindings<scene::Definition> =
        resonance_importer::authoring::read_json(english, scene::TECHNIQUES)?;
    let translated = combinations(&source.menu()?)?;
    ensure!(
        catalogue.combinations.len() == translated.len(),
        "Unison recipe count changed"
    );
    for (row, native) in catalogue.combinations.iter_mut().zip(translated) {
        ensure!(
            scenes.target(native.native_id.into())? == &row.scene,
            "Unison recipe order changed"
        );
        row.name = native.name;
    }
    catalogue.validate()?;
    output::json(&stage.join(PATH), &catalogue)
}

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let menu = source.menu()?;
    let mut combinations = combinations(&menu)?;
    for row in &mut combinations {
        row.execution = match row.native_id {
            306 => Some(innocent::read(menu.image)?),
            319..=322 => Some(extra_lower::read(menu.image, row)?),
            323..=326 => Some(extra_upper::read(menu.image, row.native_id)?),
            _ => stock::read(row)?,
        };
    }
    let mut placements = BTreeMap::new();
    for (index, row) in techniques::technique_rows(menu.image)? {
        let id = techniques::logical_id(index.into());
        placements.insert(
            id.try_into()?,
            NativePlacement {
                native_id: pe::half(row, 0)?,
                altitude: u32::from(row[0x53]),
                distance: pe::half(row, 0x54)?,
                duration: pe::half(row, 0x56)?,
            },
        );
    }
    let scenes = scene_mappings(source, menu.image, &combinations)?;
    let (host, voices) = host(menu.image, &scenes)?;
    let catalogue = NativeCatalogue {
        host,
        voices,
        openers: openers(menu.image)?,
        combinations,
        placements,
    };
    battle_unison::publish(library, catalogue, techniques::logical_key, |id| {
        scenes.target(id.into()).cloned()
    })?;
    output::json(&library.join(scene::TECHNIQUES), &scenes)
}

fn combinations(menu: &Menu<'_>) -> Result<Vec<NativeCombination>> {
    let image = menu.image;
    let start = pe::word(image.slice(0x472e58, 4)?, 0)?;
    let end = pe::word(image.slice(0x472f90, 4)?, 0)?;
    ensure!(
        start == 0x8de490 && end == 0x8debd0,
        "Unison recipe bounds changed"
    );
    let table = image.slice(start, (end - start) as usize)?;
    let captions = menu.directory(0x8e3e9c)?;
    battle_unison::decode_combinations(table, |index| menu.caption(captions, index))
}

pub(crate) fn scene_mappings(
    source: &Source,
    image: &pe::Image,
    combinations: &[NativeCombination],
) -> Result<NativeBindings<scene::Definition>> {
    let primary = techniques::primary_actions(image)?;
    let mut names = Vec::new();
    // Publish physical package identities separately from their later artwork owner.
    let sequences = (201..=298u16)
        .chain(combinations.iter().map(|row| row.native_id))
        .collect::<BTreeSet<_>>();
    for id in sequences {
        let pointer = pe::word(image.slice(0x8e98a8 + u32::from(id) * 4, 4)?, 0)?;
        if pointer == 0 {
            continue;
        }
        let filename = image.text(pointer)?;
        ensure!(
            source.contains(filename)?,
            "missing scene package {filename}"
        );
        let name = if let Some(name) = BattleSequenceId::try_from(id)
            .ok()
            .and_then(BattleSequenceId::resource_name)
        {
            name.to_owned()
        } else if let Some(&arte) = primary.get(&id) {
            let key = techniques::logical_key(arte.into())?;
            let name = key
                .as_str()
                .strip_prefix("battle/artes/")
                .context("invalid scene arte owner")?;
            format!("{name}-{id:04}")
        } else {
            // Steam's additional Unison scenes have no standalone arte.
            // Use stable names across languages, including the shared scenes.
            let name = match id {
                319 => "mirage-infliction-and-moonlight-fury",
                320 => "critical-blade",
                321 => "rock-pillar",
                322 => "savage-mirage-and-savage-fury",
                323 => "wyrm-wrath",
                324 => "gospel",
                325 => "gungnir",
                326 => "purgatory-seal",
                _ => anyhow::bail!("unnamed Steam battle sequence {id}"),
            };
            format!("{name}-{id:04}")
        };
        names.push((
            u32::from(id),
            scene::Key::new(format!("battle/scenes/{name}"))?,
        ));
    }
    NativeBindings::new(names)
}

fn openers(image: &pe::Image) -> Result<Vec<NativeOpener>> {
    let mut extra = [0; 9];
    extra[..4].copy_from_slice(image.slice(0x471266, 4)?);
    let base = u16::from(image.slice(0x4712d5, 1)?[0]);
    let mut openers = battle_unison::decode_openers(OpenerSource {
        config: image.slice(0x8e3eb4, 24)?,
        rules: image.slice(0x8e3ecc, 28)?,
        pose: image.slice(0x8e3ee8, 24)?,
        contacts: [image.slice(0x8e3f00, 64)?, image.slice(0x8e3f40, 64)?],
        commands: image.slice(0x8e3f80, 24)?,
        contact_ticks: extra.map(|extra| base + u16::from(extra)),
    })?;
    for opener in &mut openers {
        for (_, event) in &mut opener.track.events {
            if let Event::Contact(contact) = event {
                contact.hit.sound = contact.hit.sound.map(audio_effects::id).transpose()?;
            }
        }
    }
    Ok(openers)
}

fn host(
    image: &pe::Image,
    scenes: &NativeBindings<scene::Definition>,
) -> Result<(Host, [Option<resonance_content::battle_voice::Sound>; 9])> {
    let negative = scalar(image, 0x882a00)?;
    let mut voices = std::array::from_fn(|_| None);
    for (index, voice) in voices.iter_mut().enumerate() {
        let operand = 0x473010 + index as u32 * 8;
        *voice = battle_voices::sound(pe::word(image.slice(operand, 4)?, 0)?)?;
    }
    let host = Host {
        placement: [
            [0., 0., negative],
            [negative, 0., 0.],
            [1., 0., 0.],
            [0., 0., 1.],
        ],
        minimum_distance: scalar(image, 0x882dc8)?,
        short_weapon_penalty: double(image, 0x882dd8)?,
        restore_height: scalar(image, 0x882e7c)?,
        windup_rate: scalar(image, 0x72f3b8)?,
        windup_color: [image.slice(0x46fdd2, 1)?[0]; 3],
        entry_recovery: u16::from(image.slice(0x472d35, 1)?[0]),
        combination_recovery: u16::from(image.slice(0x471ddf, 1)?[0]),
        prelude: Prelude {
            duration: u16::from(image.slice(0x471c7c, 1)?[0]),
            // Steam subtracts slot * spacing from first_x. Three scene
            // comparisons reverse the subtraction before placing the actors.
            first_x: double(image, 0x883ef8)?,
            spacing: -double(image, 0x882d60)?,
            mirrored_scenes: [0x47326b, 0x473275, 0x47327f]
                .into_iter()
                .map(|at| scenes.target(pe::word(image.slice(at, 4)?, 0)?).cloned())
                .collect::<Result<_>>()?,
            camera_eye: [0., scalar(image, 0x8830a0)?, scalar(image, 0x882f5c)?],
            camera_target: [0., scalar(image, 0x8835c0)?, 0.],
            color: image.slice(0x473008, 3)?.try_into()?,
        },
    };
    Ok((host, voices))
}

fn scalar(image: &pe::Image, at: u32) -> Result<f32> {
    Ok(f32::from_le_bytes(image.slice(at, 4)?.try_into()?))
}

fn double(image: &pe::Image, at: u32) -> Result<f32> {
    image.double_as_float(at)
}

fn owner(name: &str) -> resonance_content::characters::Key {
    resonance_content::characters::Key::new(format!("characters/{name}"))
        .expect("static Unison owner name")
}

fn role(phases: &[(&str, u8)], angle: f32, distance: f32) -> Role {
    let (sin, cos) = angle.sin_cos();
    Role {
        source: RoleSource::Phases(
            phases
                .iter()
                .map(|&(name, variant)| (owner(name), variant))
                .collect(),
        ),
        placement: Some(RolePlacement {
            direction: [cos, 0., sin],
            distance,
        }),
        visible: true,
        temporary_weapons: None,
        form_phase: None,
        opening_voice: None,
        forward_feedback: None,
        events: Vec::new(),
    }
}

fn effect(member: u16, origin: Origin, follow: bool) -> Callback {
    Callback::Effect {
        member,
        origin,
        scale: Some(1.),
        follow,
    }
}

fn projectile(member: u8, hit_variant: u8, origin: Origin) -> Callback {
    Callback::Projectile {
        member,
        hit_variant,
        origin,
        heading: None,
        height: None,
    }
}

fn voice(image: &pe::Image, operand: u32) -> Result<Callback> {
    Ok(Callback::Ordinary(Event::Voice(battle_voices::sound(
        pe::word(image.slice(operand, 4)?, 0)?,
    )?)))
}

fn execution(
    mut roles: [Role; 2],
    voices: Vec<PairVoice>,
    color: [u8; 3],
    (at, duration, limit): (u16, u16, u8),
) -> Execution {
    // Each native participant owns its own feedback clock.
    for role in &mut roles {
        role.events
            .push((at, Callback::Feedback(Feedback { duration, limit })));
        role.events.sort_by_key(|(at, _)| *at);
    }
    Execution {
        roles,
        color: Some(color),
        fallback_color: None,
        voices,
    }
}
