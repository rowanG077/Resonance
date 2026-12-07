//! Decode the seven directional attacks for each party member from Steam tables.
use crate::{battle_martial::CommandSet, battle_party_native as native, prelude::*};
use resonance_content::battle_action::Command as Op;
use resonance_content::{
    action,
    battle_action::WeaponSlot,
    battle_martial::pose_tick,
    battle_normal::{
        Attack, Event, WeaponFlight,
        document::{Choices, Role},
    },
    battle_rules::Normal,
};
use symphonia_constants::PartyCharacterId;

/// Profiles keep the input policy while the action owns the timeline.
pub(crate) type Normals = BTreeMap<PartyCharacterId, BTreeMap<Role, Normal>>;

pub(crate) fn cook(source: &Source, library: &Path) -> Result<Normals> {
    let image = source.executable.as_ref();
    let flights = weapon_flights(image.slice(0x8e78fc, 48)?)?;
    let directory = image.rows::<12>(0x8e9778, PartyCharacterId::ALL.len())?;
    let data = |address| -> Result<&[u8]> {
        ensure!(
            (0x8e7084..0x8e9778).contains(&address),
            "normal attack pointer outside tables"
        );
        image.slice(address, (0x8e9778 - address) as usize)
    };
    read_table(
        PartyCharacterId::ALL.into_iter().zip(directory),
        |(character, row)| {
            let pointers = image.rows::<16>(word(row, 0)?, Role::ALL.len())?;
            let rules = native::HitRules::local(data(word(row, 4)?)?);
            let selectors = image.slice(word(row, 8)?, Role::ALL.len() * 4)?;
            let variants = Role::ALL.into_iter().zip(pointers).enumerate();
            let attacks = read_table(variants, |(variant, (role, pointers))| {
                let pointer = |offset| data(word(pointers, offset)?);
                let attack = decode(
                    library,
                    (character, role),
                    [pointer(0)?, pointer(4)?, pointer(8)?, pointer(12)?],
                    rules,
                    continuation(selectors, variant)?,
                    &flights,
                )?;
                Ok((role, attack))
            })
            .with_context(|| format!("{character:?} normal attacks"))?;
            Ok((character, attacks))
        },
    )
}

fn continuation(bytes: &[u8], index: usize) -> Result<Choices> {
    let row = le::row::<4>(bytes, index).context("truncated normal selector")?;
    requirements! {
        "unsupported normal selector" => row[0] as usize == index, row[1] & 0x80 == 0, row[3] == 0;
        "invalid normal fallback" => row[2] < 7 || row[2] == 255;
    }
    Ok(Choices {
        directions: Role::ALL
            .into_iter()
            .filter(|role| row[1] & (1 << *role as u8) != 0)
            .collect(),
        fallback: Role::ALL.get(usize::from(row[2])).copied(),
    })
}

fn weapon_flights(bytes: &[u8]) -> Result<[WeaponFlight; 3]> {
    let read = |index: usize| -> Result<_> {
        native!(row = le::row::<16>(bytes, index).context("truncated weapon flight profile")? =>
            half(row, 2)? == 0, "unsupported weapon flight profile flags");
        let profile = WeaponFlight {
            outbound_ticks: u16::try_from(signed(row, 0)?)
                .context("negative weapon flight duration")?,
            speed: float(row, 4)?,
            return_speed: float(row, 8)?,
            direction_y: float(row, 12)?,
        };
        requirements!("invalid weapon flight profile" =>
            profile.outbound_ticks > 0, profile.speed > 0., profile.return_speed > 0.
        );
        Ok(profile)
    };
    Ok([read(0)?, read(1)?, read(2)?])
}

fn decode(
    library: &Path,
    owner: (PartyCharacterId, Role),
    [config, contacts, poses, commands]: [&[u8]; 4],
    rules: native::HitRules<'_>,
    continuation: Choices,
    flights: &[WeaponFlight; 3],
) -> Result<Normal> {
    let config = config
        .first_chunk::<24>()
        .context("truncated normal attack configuration")?;
    let mut events = Vec::new();
    let mut holds = Vec::new();
    let mut poses = native::Timeline::<12>(poses, 0);
    while let Some((at, row)) = poses.next(native::TrackClock::Normal)? {
        let at = at as u16;
        requirements!("unsupported normal attack pose" => row[7] == 255, row[6] & !0x40 == 8);
        let pose = native::action_pose(row)?;
        holds.push((at, pose.blend.saturating_sub(u8::from(at != 0))));
        events.push((at, Event::Pose(pose)));
    }
    let lloyd_finisher = owner == (PartyCharacterId::Lloyd, Role::Finisher);
    if lloyd_finisher {
        requirements!("Lloyd finisher source contact sequence changed" =>
            half(contacts, 0)? == 10, half(contacts, 32)? == 16,
            signed(contacts, 64)? == -1,
            contacts[2] == 6, contacts[34] == 6, contacts[4] == 0, contacts[36] == 1
        );
    }
    let mut preceding_contacts = 0;
    let mut contacts = native::Timeline::<32>(contacts, 0);
    while let Some((at, row)) = contacts.next(native::TrackClock::Normal)? {
        let at = at as u16;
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
            Event::Contact(rules.contact(row, native::ContactKind::Action)?)
        } else {
            requirements!("unsupported thrown weapon contact" =>
                row[3] == 1, row[19] == 1, half(row, 22)? == 0
            );
            let radius = float(row, 8)?;
            requirements!("unsupported thrown weapon contact shape" =>
                row[16] == 0, float(row, 12)? == radius
            );
            Event::Throw {
                slot: WeaponSlot(row[4]),
                flight: flights[match row[2] as i8 {
                    -3 => 0,
                    -4 => 1,
                    -5 => 2,
                    emission => bail!("unsupported normal contact emission {emission}"),
                }],
                radius,
                hit: rules.hit(row)?,
            }
        };
        events.push((at, event));
    }
    CommandSet::Normal.read(commands, 0, &mut events, Ok)?;
    let elapsed = |at| pose_tick(at, &holds).context("normal attack timeline overflow");
    let opening_hold = holds
        .first()
        .filter(|(at, _)| *at == 0)
        .map_or(0, |(_, blend)| u16::from(*blend));
    for (at, event) in &mut events {
        *at = if *at == 0
            && matches!(
                event,
                Event::Command(Op::Move { .. }) | Event::Command(Op::WeaponVisibility(_))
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
    let track = Attack {
        duration,
        chain_at,
        combo_input_until: (chain_at.is_some() && input_until < duration).then_some(input_until),
        recovery: half(config, 2)?,
        recovery_pose: if config[9] != 0 {
            Some(native::whole_clip(config[9], float(config, 12)?, 0, false))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directional_choices_preserve_valid_masks_and_reject_out_of_range_roles() -> Result<()> {
        let choices = continuation(&[0, 14, 4, 0], 0)?;
        observe!(
            choices.mask() => 14,
            choices.directions => [Role::Rising, Role::Thrust, Role::Low].into(),
            choices.fallback => Some(Role::Finisher),
            continuation(&[0, 0, 255, 0], 0)? => Choices::default(),
            continuation(&[0, 128, 255, 0], 0).is_err(),
            continuation(&[0, 0, 7, 0], 0).is_err(),
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires an installed game at RESONANCE_TEST_STEAM"]
    fn installed_attack_recovery_uses_the_clip_byte_and_float_rate() -> Result<()> {
        let source = crate::tests::english_source()?;
        let output = tempfile::tempdir()?;
        let normals = cook(source, output.path())?;
        use Role::{Finisher, Low, Neutral, Thrust};
        let sheena_effects = [23, 0, 24, 25, 0, 27, 28];
        for owner in PartyCharacterId::ALL {
            let mut recoveries = Vec::new();
            for role in Role::ALL {
                let action = output.path().entry(&normals[&owner][&role].action)?;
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
            let expected: &[_] = if owner == PartyCharacterId::Colette {
                &[
                    (Neutral, 34, 0.4),
                    (Thrust, 91, 0.4),
                    (Low, 91, 0.4),
                    (Finisher, 35, 0.4),
                ]
            } else {
                &[]
            };
            assert_eq!(recoveries, expected, "{owner}");
        }
        Ok(())
    }
}
