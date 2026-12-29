//! Decode the seven directional attacks for each party member from Steam tables.
use crate::{
    battle_martial::track_sounds,
    battle_voices::sound,
    pe::{half, word},
    source::Source,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    action,
    battle_action::{ActionPose, WeaponSlot},
    battle_martial::pose_tick,
    battle_normal::{
        Attack, Event, WeaponFlight,
        document::{Choices, Role},
    },
    battle_rules::Normal,
};
use resonance_importer::{
    battle_party_native as native,
    le::{float, signed},
    output,
};
use std::{collections::BTreeMap, path::Path};
use symphonia_constants::PartyCharacterId;

/// Profiles keep the input policy while the action owns the timeline.
pub(crate) type Normals = BTreeMap<PartyCharacterId, BTreeMap<Role, Normal>>;

pub(crate) fn cook(source: &Source, library: &Path) -> Result<Normals> {
    let image = source.executable.as_ref();
    let flights = weapon_flights(image.slice(0x8e78fc, 48)?)?;
    let directory = image.slice(0x8e9778, 9 * 12)?;
    let data = |address| -> Result<&[u8]> {
        ensure!(
            (0x8e7084..0x8e9778).contains(&address),
            "normal attack pointer outside tables"
        );
        image.slice(address, (0x8e9778 - address) as usize)
    };
    let mut characters = Normals::new();
    for (character, row) in PartyCharacterId::ALL
        .into_iter()
        .zip(directory.as_chunks::<12>().0)
    {
        let pointers = image.slice(word(row, 0)?, 7 * 16)?;
        let rules = data(word(row, 4)?)?;
        let selectors = image.slice(word(row, 8)?, 7 * 4)?;
        let attacks = Role::ALL
            .into_iter()
            .enumerate()
            .map(|(variant, role)| -> Result<_> {
                let pointer = |member: usize| data(word(pointers, variant * 16 + member * 4)?);
                let attack = decode(
                    library,
                    (character, role),
                    [pointer(0)?, pointer(1)?, pointer(2)?, pointer(3)?],
                    rules,
                    continuation(selectors, variant)?,
                    &flights,
                )?;
                Ok((role, attack))
            })
            .collect::<Result<_>>()
            .with_context(|| format!("{character:?} normal attacks"))?;
        characters.insert(character, attacks);
    }
    Ok(characters)
}

pub(crate) fn weapon_visibility(operand: u16) -> Result<Event> {
    // Slot and visibility are consecutive byte fields.
    let [slot, visible] = operand.to_le_bytes();
    ensure!(visible <= 1, "invalid weapon visibility");
    Ok(Event::WeaponVisibility {
        slot: WeaponSlot(slot),
        visible: visible != 0,
    })
}

pub(crate) fn voice(bytes: &[u8]) -> Result<(Event, usize)> {
    if half(bytes, 2)? == 42 {
        ensure!(
            (2..=3).contains(&half(bytes, 4)?),
            "invalid voice-choice priority"
        );
        let choice = resonance_content::battle_voice::Choice {
            first_chance: half(bytes, 6)?.try_into()?,
            sounds: [sound(word(bytes, 8)?)?, sound(word(bytes, 12)?)?],
        };
        choice.validate()?;
        return Ok((Event::WeightedVoice(choice), 16));
    }
    ensure!(
        half(bytes, 2)? == 27 && (2..=3).contains(&word(bytes, 4)?),
        "invalid voice priority"
    );
    Ok((Event::Voice(sound(word(bytes, 8)?)?), 12))
}

fn continuation(bytes: &[u8], index: usize) -> Result<Choices> {
    let row = bytes
        .get(index * 4..index * 4 + 4)
        .context("truncated normal selector")?;
    ensure!(
        row[0] as usize == index && row[1] & 0x80 == 0 && row[3] == 0,
        "unsupported normal selector"
    );
    ensure!(row[2] < 7 || row[2] == 255, "invalid normal fallback");
    Ok(Choices {
        directions: Role::ALL
            .into_iter()
            .filter(|role| row[1] & (1 << *role as u8) != 0)
            .collect(),
        fallback: Role::ALL.get(usize::from(row[2])).copied(),
    })
}

fn weapon_flights(bytes: &[u8]) -> Result<[WeaponFlight; 3]> {
    let mut profiles = Vec::with_capacity(3);
    for index in 0..3 {
        let row = bytes
            .get(index * 16..index * 16 + 16)
            .context("truncated weapon flight profile")?;
        ensure!(
            half(row, 2)? == 0,
            "unsupported weapon flight profile flags"
        );
        let profile = WeaponFlight {
            outbound_ticks: u16::try_from(signed(row, 0)?)
                .context("negative weapon flight duration")?,
            speed: float(row, 4)?,
            return_speed: float(row, 8)?,
            direction_y: float(row, 12)?,
        };
        ensure!(
            profile.outbound_ticks > 0 && profile.speed > 0. && profile.return_speed > 0.,
            "invalid weapon flight profile"
        );
        profiles.push(profile);
    }
    Ok(profiles.try_into().unwrap())
}

fn decode(
    library: &Path,
    owner: (PartyCharacterId, Role),
    [config, contacts, poses, commands]: [&[u8]; 4],
    rules: &[u8],
    continuation: Choices,
    flights: &[WeaponFlight; 3],
) -> Result<Normal> {
    let config = config
        .get(..24)
        .context("truncated normal attack configuration")?;
    let mut events = Vec::new();
    let mut holds = Vec::new();
    stream(poses, 12, -2, |at, row| {
        ensure!(
            row[7] == 255 && row[6] & !0x40 == 8,
            "unsupported normal attack pose"
        );
        let pose = native::action_pose(row)?;
        holds.push((at, pose.blend.saturating_sub(u8::from(at != 0))));
        events.push((at, Event::Pose(pose)));
        Ok(())
    })?;
    let lloyd_finisher = owner == (PartyCharacterId::Lloyd, Role::Finisher);
    if lloyd_finisher {
        ensure!(
            half(contacts, 0)? == 10
                && half(contacts, 32)? == 16
                && signed(contacts, 64)? == -1
                && contacts[2] == 6
                && contacts[34] == 6
                && contacts[4] == 0
                && contacts[36] == 1,
            "Lloyd finisher source contact sequence changed"
        );
    }
    let mut preceding_contacts = 0;
    stream(contacts, 32, -1, |at, row| {
        // Lloyd's second strike waits for the inclusive 10..16 window to retire.
        let at = if lloyd_finisher && at == 16 { 17 } else { at };
        let at = at
            .checked_add(preceding_contacts)
            .context("normal contact timeline overflow")?;
        let event = if row[2] as i8 > 0 {
            // Successive hit windows leave the previous window’s final contact active for a full update.
            preceding_contacts = preceding_contacts
                .checked_add(1)
                .context("too many normal contacts")?;
            Event::Contact(native::contact(rules, row)?)
        } else {
            ensure!(
                row[3] == 1 && row[19] == 1 && half(row, 22)? == 0,
                "unsupported thrown weapon contact"
            );
            let radius = float(row, 8)?;
            ensure!(
                row[16] == 0 && float(row, 12)? == radius,
                "unsupported thrown weapon contact shape"
            );
            Event::Throw {
                slot: WeaponSlot(row[4]),
                flight: flights[match row[2] as i8 {
                    -3 => 0,
                    -4 => 1,
                    -5 => 2,
                    emission => anyhow::bail!("unsupported normal contact emission {emission}"),
                }],
                radius,
                hit: native::hit(rules, row)?,
            }
        };
        events.push((at, event));
        Ok(())
    })?;
    let mut cursor = 0;
    loop {
        let at = signed(commands, cursor)?;
        if at == -1 {
            break;
        }
        let at = u16::try_from(at).context("unsupported normal command loop")?;
        let opcode = half(commands, cursor + 2)?;
        let operand = half(commands, cursor + 4)?;
        let (event, width) = match opcode {
            0 => (Event::Forward(f32::from(operand as i16) / 10.), 6),
            1 => (Event::Vertical(f32::from(operand as i16) / 10.), 6),
            7 => (weapon_visibility(operand)?, 6),
            27 => voice(&commands[cursor..])?,
            28 => {
                ensure!(
                    half(commands, cursor + 6)? == 1,
                    "unsupported normal sound mode"
                );
                (Event::sound(operand), 8)
            }
            other => anyhow::bail!("unsupported normal command {other}"),
        };
        events.push((at, event));
        cursor += width;
    }
    let elapsed = |at| pose_tick(at, &holds).context("normal attack timeline overflow");
    let opening_hold = holds
        .first()
        .filter(|(at, _)| *at == 0)
        .map_or(0, |(_, blend)| u16::from(*blend));
    for (at, event) in &mut events {
        *at = if *at == 0
            && matches!(
                event,
                Event::Forward(_) | Event::Vertical(_) | Event::WeaponVisibility { .. }
            ) {
            opening_hold
        } else {
            elapsed(*at)?
        };
    }
    let effect = u16::try_from(word(config, 16)?).context("normal attack effect exceeds u16")?;
    if effect != 0 {
        // Start the effect on the first update after the normal attack opens.
        events.push((1, Event::Effect(effect)));
    }
    events.sort_by_key(|(at, _)| *at);
    let duration = elapsed(half(config, 0)?)?;
    let input_until = elapsed(u16::from(config[8]))?;
    let chain = half(config, 4)?;
    // A frame-zero link with an authored successor runs after the opening pose blend.
    let chain_at = if chain != 0 {
        Some(elapsed(chain)?)
    } else if continuation != Choices::default() {
        Some(opening_hold)
    } else {
        None
    };
    let retry = half(config, 6)?;
    let chain_retry_at = (retry != 0).then(|| elapsed(retry)).transpose()?;
    let (character, role) = owner;
    let name = character
        .resource_name()
        .context("unnamed normal attack owner")?;
    let action = action::Key::new(format!("battle/artes/normals/{name}/{}", role.name()))?;
    track_sounds(&mut events)?;
    let track = Attack {
        duration,
        chain_at,
        combo_input_until: (chain_at.is_some() && input_until < duration).then_some(input_until),
        recovery: half(config, 2)?,
        recovery_pose: if config[9] != 0 {
            Some(ActionPose {
                clip: u16::from(config[9]),
                start: 0.,
                end: None,
                rate: float(config, 12)?,
                blend: 0,
                repeat: false,
            })
        } else {
            None
        },
        events,
    };
    output::action(
        library,
        &action,
        action::Execution::Normal {
            track: Box::new(track),
        },
    )?;
    Ok(Normal {
        action,
        continuation,
        buffer_aerial_input: false,
        chain_retry_at,
        reach: [half(config, 20)?, half(config, 22)?],
    })
}

fn stream(
    bytes: &[u8],
    width: usize,
    end: i16,
    mut row: impl FnMut(u16, &[u8]) -> Result<()>,
) -> Result<()> {
    for offset in (0..bytes.len()).step_by(width) {
        let at = signed(bytes, offset)?;
        if at == end {
            return Ok(());
        }
        row(
            u16::try_from(at).context("unsupported normal stream loop")?,
            bytes
                .get(offset..offset + width)
                .context("truncated normal stream")?,
        )?;
    }
    anyhow::bail!("unterminated normal stream")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directional_choices_preserve_valid_masks_and_reject_out_of_range_roles() -> Result<()> {
        let choices = continuation(&[0, 14, 4, 0], 0)?;
        assert_eq!(choices.mask(), 14);
        assert_eq!(
            choices.directions,
            [Role::Rising, Role::Thrust, Role::Low].into()
        );
        assert_eq!(choices.fallback, Some(Role::Finisher));
        assert_eq!(continuation(&[0, 0, 255, 0], 0)?, Choices::default());
        assert!(continuation(&[0, 128, 255, 0], 0).is_err());
        assert!(continuation(&[0, 0, 7, 0], 0).is_err());
        Ok(())
    }

    #[test]
    #[ignore = "requires an installed game at RESONANCE_TEST_STEAM"]
    fn installed_attack_recovery_uses_the_clip_byte_and_float_rate() -> Result<()> {
        let source = crate::tests::english_source()?;
        let output = tempfile::tempdir()?;
        let normals = cook(source, output.path())?;
        let sheena_effects = [23, 0, 24, 25, 0, 27, 28];
        for owner in PartyCharacterId::ALL {
            let mut recoveries = Vec::new();
            for role in Role::ALL {
                let path = normals[&owner][&role].action.entry_path();
                let action: action::Definition =
                    resonance_importer::authoring::read_json(output.path(), &path)?;
                let action::Execution::Normal { track } = action.execution else {
                    anyhow::bail!("expected a normal action");
                };
                if owner == PartyCharacterId::Sheena {
                    let expected = sheena_effects[role as usize];
                    let actual = track.events.iter().find_map(|(tick, event)| match event {
                        Event::Effect(id) if *tick == 1 => Some(*id),
                        _ => None,
                    });
                    assert_eq!(actual, (expected != 0).then_some(expected));
                }
                if let Some(pose) = track.recovery_pose {
                    recoveries.push((role, pose.clip, pose.rate));
                }
            }
            if owner == PartyCharacterId::Colette {
                assert_eq!(
                    recoveries,
                    [
                        (Role::Neutral, 34, 0.4),
                        (Role::Thrust, 91, 0.4),
                        (Role::Low, 91, 0.4),
                        (Role::Finisher, 35, 0.4)
                    ]
                );
            } else {
                assert!(recoveries.is_empty());
            }
        }
        Ok(())
    }
}
