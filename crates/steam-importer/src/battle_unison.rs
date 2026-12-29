//! Unison attack recipes, opener timings and scene bindings from the Steam executable.
use crate::{
    battle_audio::Audio, battle_martial::track_sounds, battle_voices, characters, pe,
    source::Source, techniques, text::Menu,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    action,
    battle_normal::Event,
    battle_rules::{Unison, UnisonMember, unison},
    battle_scene::document as scene,
    battle_unison::{
        Callback, Execution, Feedback, Host, Origin, PairVoice, Prelude, Role, RolePlacement,
        RoleSource,
    },
    battle_voice::Sound,
    resources::NativeBindings,
};
use resonance_importer::{
    battle_unison::{self, NativeCombination, OpenerSource},
    output,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use symphonia_constants::{BattleSequenceId, PartyCharacterId};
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

pub(crate) fn cook(source: &Source, library: &Path, audio: &Audio<'_>) -> Result<()> {
    let menu = source.menu()?;
    let image = menu.image;
    let rows = combinations(&menu)?;
    let matching = techniques::primary_artes(image)?;
    let scenes = scene_mappings(source, &matching, &rows)?;
    let mut placements = BTreeMap::new();
    for (native, row) in techniques::technique_rows(image)? {
        let key = techniques::source_key(native.into())?;
        let ingredient = matching.target(pe::half(row, 0)?.into())?;
        let matches = (*ingredient != key).then(|| ingredient.clone());
        placements.insert(
            key,
            unison::Placement {
                matches,
                altitude: u32::from(row[0x53]),
                distance: pe::half(row, 0x54)?,
                duration: pe::half(row, 0x56)?,
                draw_resolved_start: false,
            },
        );
    }
    let mut combinations = Vec::new();
    for row in rows {
        let execution = match row.native_id {
            306 => innocent::read(image),
            319..=322 => extra_lower::read(image, &row),
            323..=326 => extra_upper::read(image, row.native_id),
            _ => stock::read(row.native_id, row.id),
        }
        .with_context(|| format!("Unison combination {}", row.id))?;
        let mut recipes = Vec::new();
        for [a, b] in row.recipes {
            recipes.push([
                matching.target(a.into())?.clone(),
                matching.target(b.into())?.clone(),
            ]);
        }
        combinations.push(unison::Combination {
            name: row.name,
            scene: scenes.target(row.native_id.into())?.clone(),
            execution: execution.try_map(audio)?,
            recipes,
            duration: row.duration,
            camera_pitch: row.camera_pitch,
        });
    }
    let document = Unison {
        host: host(image, &scenes)?,
        members: openers(image, library, audio)?,
        placements,
        combinations,
    };
    document.validate()?;
    output::json(&library.join(unison::MATCHING), &matching)?;
    output::json(
        &library.join(resonance_content::battle_unison::PATH),
        &document,
    )?;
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
    primary: &unison::NativeMatching,
    combinations: &[NativeCombination],
) -> Result<NativeBindings<scene::Definition>> {
    let image = &source.executable;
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
        } else if let Some(key) = primary.find(id.into()) {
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

fn openers(
    image: &pe::Image,
    library: &Path,
    audio: &Audio<'_>,
) -> Result<BTreeMap<resonance_content::characters::Key, UnisonMember>> {
    let tracks = battle_unison::decode_openers(OpenerSource {
        config: image.slice(0x8e3eb4, 24)?,
        rules: image.slice(0x8e3ecc, 28)?,
        pose: image.slice(0x8e3ee8, 24)?,
        contacts: [image.slice(0x8e3f00, 64)?, image.slice(0x8e3f40, 64)?],
        commands: image.slice(0x8e3f80, 24)?,
    })?;
    let extra = image.slice(0x471266, 4)?;
    let base = u16::from(image.byte(0x4712d5)?);
    let mut members = BTreeMap::new();
    for (original, mut track) in PartyCharacterId::ALL.into_iter().zip(tracks) {
        track_sounds(&mut track.events)?;
        let opener = action::Key::new(format!(
            "battle/artes/unison-openers/{}",
            original.resource_name().context("unnamed native opener")?
        ))?;
        output::action(
            library,
            &opener,
            action::Execution::Opener {
                track: Box::new(track),
            },
        )?;
        let index = original.index();
        let operand = 0x473010 + index as u32 * 8;
        let voice = battle_voices::sound(pe::word(image.slice(operand, 4)?, 0)?)?
            .map(audio)
            .transpose()?;
        members.insert(
            characters::source_key(original.into())?,
            UnisonMember {
                opener,
                contact_ticks: base + u16::from(extra.get(index).copied().unwrap_or_default()),
                voice,
            },
        );
    }
    Ok(members)
}

fn host(image: &pe::Image, scenes: &NativeBindings<scene::Definition>) -> Result<Host> {
    let negative = image.float(0x882a00)?;
    Ok(Host {
        placement: [
            [0., 0., negative],
            [negative, 0., 0.],
            [1., 0., 0.],
            [0., 0., 1.],
        ],
        minimum_distance: image.float(0x882dc8)?,
        short_weapon_penalty: image.double_as_float(0x882dd8)?,
        restore_height: image.float(0x882e7c)?,
        windup_rate: image.float(0x72f3b8)?,
        windup_color: [image.byte(0x46fdd2)?; 3],
        entry_recovery: u16::from(image.byte(0x472d35)?),
        combination_recovery: u16::from(image.byte(0x471ddf)?),
        prelude: Prelude {
            duration: u16::from(image.byte(0x471c7c)?),
            // Steam subtracts slot * spacing from first_x. Three scene
            // comparisons reverse the subtraction before placing the actors.
            first_x: image.double_as_float(0x883ef8)?,
            spacing: -image.double_as_float(0x882d60)?,
            mirrored_scenes: [0x47326b, 0x473275, 0x47327f]
                .into_iter()
                .map(|at| scenes.target(pe::word(image.slice(at, 4)?, 0)?).cloned())
                .collect::<Result<_>>()?,
            camera_eye: [0., image.float(0x8830a0)?, image.float(0x882f5c)?],
            camera_target: [0., image.float(0x8835c0)?, 0.],
            color: image.slice(0x473008, 3)?.try_into()?,
        },
    })
}

fn owner(name: &str) -> resonance_content::characters::Key {
    resonance_content::characters::Key::new(format!("characters/{name}"))
        .expect("static Unison owner name")
}

fn role(phases: &[(&str, u8)], angle: f32, distance: f32) -> Role {
    let (sin, cos) = angle.sin_cos();
    directed(phases, [cos, 0., sin], distance)
}

fn directed(phases: &[(&str, u8)], direction: [f32; 3], distance: f32) -> Role {
    Role {
        source: RoleSource::Phases(
            phases
                .iter()
                .map(|&(name, variant)| (owner(name), variant))
                .collect(),
        ),
        placement: Some(RolePlacement {
            direction,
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

fn pair_voice(a: &str, b: &str, speaker: u8, sound: Sound) -> PairVoice {
    PairVoice {
        characters: Some([owner(a), owner(b)]),
        speaker,
        sound,
    }
}

fn both_orders(a: &str, b: &str, sound: Sound) -> [PairVoice; 2] {
    [pair_voice(a, b, 0, sound), pair_voice(b, a, 0, sound)]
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

// Both participants own a feedback clock. Some scenes start it ahead
// of a projectile on the same tick, so preserve callback insertion order.
fn feedback(roles: &mut [Role; 2], at: u16, duration: u16, limit: u8) {
    for role in roles {
        role.events
            .push((at, Callback::Feedback(Feedback { duration, limit })));
    }
}

fn execution(
    mut roles: [Role; 2],
    voices: Vec<PairVoice>,
    color: [u8; 3],
    (at, duration, limit): (u16, u16, u8),
) -> Execution {
    feedback(&mut roles, at, duration, limit);
    for role in &mut roles {
        role.events.sort_by_key(|(at, _)| *at);
    }
    Execution {
        roles,
        color: Some(color),
        fallback_color: None,
        voices,
    }
}
