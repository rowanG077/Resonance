//! Native Unison rows directly into one named, editable battle document.
use crate::{
    battle_party_native::{action_pose, hit_rule},
    le::{half, signed, word},
    output,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    action, arte,
    battle_action::{ActionHit, ContactAttachments, MeleeContact},
    battle_normal::Event,
    battle_projectile::{DamageKind, HitShape},
    battle_rules::{Unison, UnisonMember, unison},
    battle_scene::document as scene,
    battle_unison::{NativeCatalogue as Catalogue, NativeCombination as Combination, Opener},
};
use std::{collections::BTreeMap, path::Path};
use symphonia_constants::PartyCharacterId;

fn float(bytes: &[u8], at: usize) -> Result<f32> {
    let value = f32::from_bits(word(bytes, at)?);
    ensure!(value.is_finite(), "non-finite Unison value");
    Ok(value)
}

fn opening_contact(rules: &[u8], row: &[u8]) -> Result<MeleeContact> {
    let row = row.get(..34).context("truncated Unison opening contact")?;
    ensure!(
        half(row, 32)? == u16::MAX && half(row, 22)? == 0,
        "unsupported Unison opening contact list"
    );
    let count = usize::from(row[3]);
    ensure!(
        (1..=4).contains(&count) && row[16] == 0 && row[19] <= 1,
        "unsupported Unison opening contact"
    );
    ensure!(
        row[18] == 0 && row[17] == 0 && word(rules, 8)? == 0,
        "unsupported Unison opening hit"
    );
    ensure!(
        half(rules, 0)? & !0x83ff == 0,
        "unsupported Unison opening hit flags"
    );
    ensure!(
        rules[13] <= 2,
        "unsupported opening power mode {}",
        rules[13]
    );
    ensure!(
        matches!(rules[2], 0 | 10),
        "unsupported Unison opening element {}",
        rules[2]
    );
    ensure!(
        rules[12] == 0 && rules[22..28] == [0; 6],
        "unsupported opening condition/effect"
    );
    Ok(MeleeContact {
        duration: u16::from(row[2]) + 1,
        attachments: ContactAttachments::Groups(row[4..4 + count].to_vec()),
        shape: HitShape::Box,
        radius: float(row, 8)?,
        height: float(row, 12)?,
        hit: ActionHit {
            bypass_guard: row[19] == 0,
            // Openers always allow the guard sound, even with flag 0x8000.
            suppress_guard_sound: false,
            ..hit_rule(rules, 0, DamageKind::Slash, row[20])?
        },
    })
}

/// Steam's shared opening action and per-character contact clocks.
pub struct OpenerSource<'a> {
    pub config: &'a [u8],
    pub rules: &'a [u8],
    pub pose: &'a [u8],
    pub contacts: [&'a [u8]; 2],
    pub commands: &'a [u8],
    pub contact_ticks: [u16; 9],
}

pub fn decode_openers(source: OpenerSource<'_>) -> Result<Vec<Opener>> {
    let pose = source
        .pose
        .get(..12)
        .context("truncated Unison opening pose")?;
    ensure!(source.rules.len() >= 28, "truncated Unison opening hit");
    ensure!(
        half(pose, 0)? == 0 && pose[6] == 8 && pose[7] == 255,
        "unsupported Unison opening pose"
    );
    let pose = action_pose(pose)?;
    ensure!(pose.rate.is_finite(), "non-finite Unison value");
    let elapsed = |tick: u16| -> Result<u16> {
        tick.checked_add(if tick == 0 {
            0
        } else {
            u16::from(pose.blend.saturating_sub(1))
        })
        .context("Unison opening timeline overflow")
    };
    let mut events = vec![(0, Event::Pose(pose))];
    let commands = source.commands;
    let mut at = 0;
    loop {
        let tick = signed(commands, at)?;
        if tick == -1 {
            break;
        }
        ensure!(tick >= 0, "invalid Unison command time");
        let (event, size) = match half(commands, at + 2)? {
            0 => (
                Event::Forward(f32::from(signed(commands, at + 4)?) / 10.),
                6,
            ),
            13 => (
                Event::Trail {
                    slot: half(commands, at + 4)?.try_into()?,
                    duration: half(commands, at + 6)?,
                },
                8,
            ),
            code => anyhow::bail!("unsupported Unison opening command {code}"),
        };
        events.push((elapsed(tick as u16)?, event));
        at += size;
    }
    let duration = half(source.config, 0)?;
    let recovery = half(source.config, 2)?;
    let contact_events = |row: &[u8]| -> Result<Vec<_>> {
        let mut result = events.clone();
        result.push((
            elapsed(half(row, 0)?)?,
            Event::Contact(opening_contact(source.rules, row)?),
        ));
        result.sort_by_key(|(tick, _)| *tick);
        Ok(result)
    };
    let common = Opener {
        duration,
        recovery,
        contact_ticks: duration,
        events: contact_events(source.contacts[0])?,
    };
    let mut openers = vec![common; 9];
    openers[PartyCharacterId::Genis.index()].events = contact_events(source.contacts[1])?;
    for (opener, ticks) in openers.iter_mut().zip(source.contact_ticks) {
        ensure!(ticks > 0, "empty Unison opening contact interval");
        opener.contact_ticks = ticks;
    }
    Ok(openers)
}

/// Read the ordered Steam recipes and resolve their localized captions.
pub fn decode_combinations(
    table: &[u8],
    mut caption: impl FnMut(u32) -> Result<String>,
) -> Result<Vec<Combination>> {
    ensure!(
        !table.is_empty() && table.len().is_multiple_of(64) && table.len() / 64 <= u8::MAX as usize,
        "invalid Unison combination table length"
    );
    table
        .as_chunks::<64>()
        .0
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let participants = usize::from(half(row, 6)?);
            ensure!(
                (2..=4).contains(&participants) && row[0x3a..0x3c] == [0; 2],
                "invalid Unison combination row"
            );
            let mut recipes = Vec::new();
            for source in row[8..56].as_chunks::<8>().0 {
                if source.iter().all(|&byte| byte == 0) {
                    continue;
                }
                ensure!(
                    source[participants * 2..].iter().all(|&byte| byte == 0),
                    "Unison recipe exceeds participant count"
                );
                recipes.push(
                    (0..participants)
                        .map(|i| half(source, i * 2))
                        .collect::<Result<Vec<_>>>()?,
                );
            }
            Ok(Combination {
                id: u8::try_from(index + 1)?,
                name: caption(word(row, 0)?)?,
                native_id: half(row, 4)?,
                participants: participants as u8,
                recipes,
                duration: half(row, 0x38)?,
                camera_pitch: float(row, 0x3c)?,
                execution: None,
            })
        })
        .collect()
}

/// Publish character openers, arte aliases, recipes and their native bindings
/// with the resource identities chosen by the source importer.
pub fn publish(
    library: &Path,
    native: Catalogue,
    arte: impl Fn(u32) -> Result<arte::document::Key>,
    scene: impl Fn(u16) -> Result<scene::Key>,
) -> Result<()> {
    native.validate()?;
    let audio = crate::battle_audio::sound_keys(library)?;
    let mut members = BTreeMap::new();
    let mut native_openers = BTreeMap::new();
    for (index, opener) in native.openers.into_iter().enumerate() {
        let original = PartyCharacterId::ALL[index];
        let owner = crate::characters::source_key(original.into())?;
        let key = action::Key::new(format!(
            "battle/artes/unison-openers/{}",
            original.resource_name().context("unnamed native opener")?
        ))?;
        output::resource(
            library,
            &key,
            &action::Definition {
                motions: BTreeMap::new(),
                execution: action::Execution::NativeUnisonOpener {
                    original_character: original,
                },
            },
        )?;
        let voice = native.voices[index].map(&audio).transpose()?;
        members.insert(
            owner,
            UnisonMember {
                opener: key,
                contact_ticks: opener.contact_ticks,
                voice,
            },
        );
        native_openers.insert(original, opener);
    }
    // The first technique row for a selector names the recipe ingredient.
    // Later aliases retain their own placement but match that ingredient.
    let mut ingredients = BTreeMap::new();
    let mut placements = BTreeMap::new();
    for (id, row) in native.placements {
        let key = arte(id.into())?;
        let ingredient = ingredients
            .entry(u32::from(row.native_id))
            .or_insert_with(|| key.clone());
        let matches = (*ingredient != key).then(|| ingredient.clone());
        placements.insert(
            key,
            unison::Placement {
                matches,
                altitude: row.altitude,
                distance: row.distance,
                duration: row.duration,
            },
        );
    }
    let matching = unison::NativeMatching::new(ingredients)?;
    let document = Unison {
        host: native.host,
        members,
        placements,
        combinations: named_combinations(native.combinations, &matching, scene)?,
    };
    document.validate()?;
    output::json(&library.join(unison::OPENERS), &native_openers)?;
    output::json(&library.join(unison::MATCHING), &matching)?;
    output::json(
        &library.join(resonance_content::battle_unison::PATH),
        &document,
    )
}

fn named_combinations(
    rows: Vec<Combination>,
    matching: &unison::NativeMatching,
    scene: impl Fn(u16) -> Result<scene::Key>,
) -> Result<Vec<unison::Combination>> {
    rows.into_iter()
        .map(|row| {
            Ok(unison::Combination {
                name: row.name,
                scene: scene(row.native_id)?,
                execution: row.execution,
                recipes: row
                    .recipes
                    .into_iter()
                    .map(|recipe| {
                        recipe
                            .into_iter()
                            .map(|id| matching.target(id.into()).cloned())
                            .collect::<Result<_>>()
                    })
                    .collect::<Result<_>>()?,
                participants: row.participants,
                duration: row.duration,
                camera_pitch: row.camera_pitch,
                native: Some(unison::NativeFamily {
                    scene: row.native_id,
                    recipe: row.id,
                }),
            })
        })
        .collect()
}
