//! Enemy action and on-contact scripts share a halfword-indexed command stream.
use super::{byte, elapsed, float, section, signed};
use crate::{
    battle_voices,
    pe::{half, word},
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    battle_action::{
        ActionPose, Condition, EnemyContactRecovery, EnemyEvent, SpellSlot, WeaponSlot,
    },
    battle_voice::Sound,
};

fn stream(data: &[u8], start: u16) -> Result<&[u8]> {
    section(data, 14)?
        .get(usize::from(start) * 2..)
        .context("enemy command offset exceeds section")
}

fn next<'a>(source: &mut &'a [u8]) -> Result<Option<(i16, i16, &'a [u8])>> {
    let at = signed(source, 0)?;
    if at == -1 {
        return Ok(None);
    }
    let opcode = signed(source, 2)?;
    let width = match opcode {
        -5 | -3 | 22 | 31 => 4,
        0..=3 | 7 | 9 | 20 | 21 | 41 | 48 => 6,
        5 | 12 | 13 | 17..=19 | 23 | 26 | 28 | 38 | 39 | 43 | 44 => 8,
        27 | 29 | 45..=47 => 12,
        14 | 25 => 16,
        _ => anyhow::bail!("enemy command {opcode} needs a decoder"),
    };
    let (row, tail) = source
        .split_at_checked(width)
        .context("truncated enemy command")?;
    *source = tail;
    Ok(Some((at, opcode, row)))
}

fn speed(row: &[u8]) -> Result<f32> {
    Ok(f32::from(signed(row, 4)?) / 10.)
}

fn voice(row: &[u8]) -> Result<(Option<Sound>, bool)> {
    let priority = word(row, 4)?;
    ensure!(matches!(priority, 2 | 3), "invalid enemy voice priority");
    Ok((battle_voices::sound(word(row, 8)?)?, priority == 3))
}

pub(super) fn commands(
    data: &[u8],
    start: u16,
    mut deadline: u16,
    holds: &[(u16, u8)],
    opening_hold: u16,
    artes: &super::ArteKeys,
) -> Result<(Vec<(u16, EnemyEvent)>, u16)> {
    use EnemyEvent::*;
    let mut source = stream(data, start)?;
    let mut events = Vec::new();
    let mut at = 0;
    while let Some((authored, opcode, row)) = next(&mut source)? {
        at = at.max(u16::try_from(authored).context("enemy command loop needs a decoder")?);
        if opcode == 17 {
            let extension = half(row, 4)?;
            ensure!(
                extension <= i16::MAX as u16 && extension == half(row, 6)? && at <= deadline,
                "enemy deadline extension needs a decoder"
            );
            deadline = deadline
                .checked_add(extension)
                .context("enemy deadline extension overflow")?;
            continue;
        }
        let tick = if at == 0 && matches!(opcode, 0..=3 | 5 | 12 | 25 | 26 | 29) {
            opening_hold
        } else {
            elapsed(at, holds)
        };
        let event = match opcode {
            -5 | -3 => {
                ensure!(at <= deadline, "enemy hit wait exceeds its deadline");
                let deadline = deadline
                    .checked_add(tick - at)
                    .context("enemy hit wait deadline overflow")?;
                if opcode == -5 {
                    WaitForEffectiveHit { deadline }
                } else {
                    WaitForHit { deadline }
                }
            }
            0 => Forward(speed(row)?),
            1 => Vertical(speed(row)?),
            2 => Acceleration(speed(row)?),
            3 => Gravity(speed(row)?),
            5 => {
                let enabled = half(row, 4)?;
                ensure!(enabled <= 1, "enemy body collision mode needs a decoder");
                PassThrough {
                    enabled: enabled != 0,
                    duration: half(row, 6)?.try_into()?,
                }
            }
            7 => {
                let slot = row[4];
                let visible = row[5];
                ensure!(slot < 8 && visible <= 1, "invalid enemy weapon visibility");
                if slot >= byte(section(data, 4)?, 0x1f0)?
                    && word(data, 0x160 + usize::from(slot) * 4)? == 0
                {
                    continue;
                }
                WeaponVisibility {
                    slot: WeaponSlot(slot),
                    visible: visible != 0,
                }
            }
            9 => Braking(speed(row)?),
            12 => {
                let enabled = half(row, 4)?;
                let duration = half(row, 6)?;
                ensure!(
                    (enabled, duration) == (0, 0)
                        || (enabled == 1 && (1..=i16::MAX as u16).contains(&duration)),
                    "enemy reaction armor mode needs a decoder"
                );
                ReactionArmor(duration)
            }
            13 => Trail {
                slot: half(row, 4)?.try_into()?,
                duration: half(row, 6)?,
            },
            14 => {
                let amount = signed(row, 6)?;
                let mask = u64::from_le_bytes(row[8..16].try_into()?);
                match mask {
                    4 => Stun,
                    0x1000 | 0x2000 if amount >= 0 => StatUp {
                        condition: if mask == 0x1000 {
                            Condition::AttackUp
                        } else {
                            Condition::DefenseUp
                        },
                        amount,
                    },
                    _ => anyhow::bail!("enemy condition command needs a decoder"),
                }
            }
            18 => {
                ensure!(
                    half(row, 4)? == 0,
                    "enemy captured release mode needs a decoder"
                );
                let hitstun = half(row, 6)?;
                ensure!(
                    hitstun <= i16::MAX as u16,
                    "enemy captured hitstun needs a decoder"
                );
                ReleaseCaptured { hitstun }
            }
            19 => {
                let visible = half(row, 4)?;
                ensure!(
                    visible <= 1 && half(row, 6)? == 0,
                    "enemy captured visibility mode needs a decoder"
                );
                CapturedVisibility(visible != 0)
            }
            20 => CapturedForward(speed(row)?),
            21 => CapturedVertical(speed(row)?),
            22 => {
                // The effect, sound and pause require no command operands.
                events.push((tick, CommonEffect(13)));
                events.push((tick, Sound(310)));
                BattlePause(60)
            }
            23 => {
                let enabled = half(row, 4)?;
                let duration = half(row, 6)?;
                ensure!(
                    enabled <= 1 && duration <= i16::MAX as u16,
                    "invalid enemy secondary wind"
                );
                SecondaryWind {
                    enabled: enabled != 0,
                    duration,
                }
            }
            25 => {
                let rate = float(row, 8)?;
                let repeat = half(row, 14)?; // +12 is unused.
                ensure!(rate > 0. && repeat <= 1, "invalid enemy carried pose");
                CarriedPose {
                    slot: half(row, 4)?.try_into()?,
                    clip: half(row, 6)?,
                    rate,
                    repeat: repeat != 0,
                }
            }
            26 => {
                ensure!(
                    half(row, 6)? == 1,
                    "enemy common effect attachment needs a decoder"
                );
                CommonEffect(half(row, 4)?)
            }
            27 => {
                let (sound, announcement) = voice(row)?;
                Voice {
                    sound,
                    announcement,
                }
            }
            28 => {
                ensure!(half(row, 6)? == 0, "positional enemy sound needs a decoder");
                Sound(half(row, 4)?)
            }
            29 => {
                ensure!(
                    matches!(half(row, 10)?, 0 | 64 | 255),
                    "enemy tint mode needs a decoder"
                );
                let channel = |at| -> Result<u8> { Ok(half(row, at)?.try_into()?) };
                Tint([channel(4)?, channel(6)?, channel(8)?])
            }
            31 => Defeat { rewards: false },
            38 | 39 => {
                ensure!(
                    half(row, 6)? == 0,
                    "enemy spell release modifier needs a decoder"
                );
                ReleaseSpell {
                    technique: artes.target(u32::from(half(row, 4)?))?.clone(),
                    slot: if opcode == 38 {
                        SpellSlot::Primary
                    } else {
                        SpellSlot::Secondary
                    },
                }
            }
            41 => TurnMotion(speed(row)?),
            43 | 44 => {
                ensure!(half(row, 6)? == 0, "enemy item modifier needs a decoder");
                UseItem {
                    item: crate::items::source_key(u32::from(half(row, 4)?))?,
                    party: opcode == 44,
                }
            }
            45 => {
                ensure!(half(row, 10)? == 0, "enemy position mode needs a decoder");
                SetPosition([signed(row, 4)?, signed(row, 6)?, signed(row, 8)?])
            }
            46 => {
                ensure!(
                    half(row, 4)? == 0 && half(row, 10)? == 0,
                    "enemy target position mode needs a decoder"
                );
                PositionFromTarget {
                    height: signed(row, 6)?,
                    retreat: signed(row, 8)?,
                }
            }
            47 => OffsetPosition {
                height: signed(row, 6)?,
                retreat: signed(row, 8)?,
            },
            48 => {
                ensure!(half(row, 4)? == 0, "enemy facing mode needs a decoder");
                FaceTarget
            }
            _ => unreachable!("command width without a decoder"),
        };
        events.push((tick, event));
    }
    Ok((events, deadline))
}

pub(super) fn contact_recovery(
    data: &[u8],
    start: u16,
    pose: Option<ActionPose>,
) -> Result<EnemyContactRecovery> {
    let mut recovery = EnemyContactRecovery {
        pose,
        movement: [None; 2],
        braking: None,
        pass_through_ticks: 0,
        voice: None,
        expressions: section(data, 4)?
            .get(0xdb..0xdf)
            .context("truncated enemy expressions")?
            .try_into()?,
    };
    if start != 0 {
        let mut source = stream(data, start)?;
        while let Some((at, opcode, row)) = next(&mut source)? {
            ensure!(at == 0, "delayed enemy contact recovery needs a decoder");
            match opcode {
                0 | 1 => recovery.movement[opcode as usize] = Some(speed(row)?),
                9 => recovery.braking = Some(speed(row)?),
                5 => {
                    ensure!(
                        half(row, 4)? == 1,
                        "enemy contact recovery collision mode needs a decoder"
                    );
                    recovery.pass_through_ticks = half(row, 6)?.try_into()?;
                    ensure!(
                        recovery.pass_through_ticks > 0,
                        "untimed enemy recovery collision bypass needs a decoder"
                    );
                }
                27 => {
                    let (sound, announcement) = voice(row)?;
                    ensure!(
                        !announcement,
                        "enemy recovery voice priority needs a decoder"
                    );
                    recovery.voice = sound;
                }
                _ => anyhow::bail!("enemy contact recovery command {opcode} needs a decoder"),
            }
        }
    }
    Ok(recovery)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(source: &[u8]) -> Vec<u8> {
        let mut data = vec![0; 0x1f8];
        data[14..16].copy_from_slice(&0x1f8u16.to_le_bytes());
        data.extend_from_slice(source);
        data
    }

    #[test]
    fn operand_free_activation_emits_the_native_burst() -> Result<()> {
        let data = package(&[0, 0, 22, 0, 255, 255]);
        let (events, deadline) = commands(&data, 0, 20, &[], 0, &Default::default())?;
        assert_eq!(deadline, 20);
        assert_eq!(
            events,
            [
                (0, EnemyEvent::CommonEffect(13)),
                (0, EnemyEvent::Sound(310)),
                (0, EnemyEvent::BattlePause(60)),
            ]
        );
        Ok(())
    }

    #[test]
    fn spell_releases_resolve_to_named_artes() -> Result<()> {
        let data = package(&[5, 0, 39, 0, 204, 0, 0, 0, 255, 255]);
        let technique = resonance_content::arte::document::Key::new("battle/artes/fire-ball")?;
        let keys = resonance_content::resources::NativeBindings::new([(204, technique.clone())])?;
        let (events, _) = commands(&data, 0, 20, &[], 0, &keys)?;
        assert_eq!(
            events,
            [(
                5,
                EnemyEvent::ReleaseSpell {
                    technique,
                    slot: SpellSlot::Secondary
                }
            )]
        );
        assert!(commands(&data, 0, 20, &[], 0, &Default::default()).is_err());
        Ok(())
    }

    #[test]
    fn item_commands_resolve_named_items_and_preserve_scope() -> Result<()> {
        let data = package(&[5, 0, 43, 0, 1, 0, 0, 0, 8, 0, 44, 0, 39, 0, 0, 0, 255, 255]);
        let (events, _) = commands(&data, 0, 20, &[], 0, &Default::default())?;
        assert_eq!(
            events,
            [
                (
                    5,
                    EnemyEvent::UseItem {
                        item: resonance_content::items::Key::new("items/apple-gel")?,
                        party: false,
                    }
                ),
                (
                    8,
                    EnemyEvent::UseItem {
                        item: resonance_content::items::Key::new("items/hourglass")?,
                        party: true,
                    }
                ),
            ]
        );
        Ok(())
    }

    #[test]
    fn command_storage_preserves_wide_voice_ids_and_halfword_repeat() -> Result<()> {
        let mut source = [0; 30];
        source[2..4].copy_from_slice(&27u16.to_le_bytes());
        source[4..8].copy_from_slice(&3u32.to_le_bytes());
        source[8..12].copy_from_slice(&0x500003u32.to_le_bytes());
        source[14..16].copy_from_slice(&25u16.to_le_bytes());
        source[16..18].copy_from_slice(&1u16.to_le_bytes());
        source[18..20].copy_from_slice(&31u16.to_le_bytes());
        source[20..24].copy_from_slice(&0.5f32.to_le_bytes());
        source[24..26].copy_from_slice(&0x9999u16.to_le_bytes());
        source[26..28].copy_from_slice(&1u16.to_le_bytes());
        source[28..30].copy_from_slice(&u16::MAX.to_le_bytes());
        let (events, _) = commands(&package(&source), 0, 20, &[], 4, &Default::default())?;
        assert_eq!(
            events,
            [
                (
                    0,
                    EnemyEvent::Voice {
                        sound: Some(Sound::Stream(0xcf03)),
                        announcement: true
                    }
                ),
                (
                    4,
                    EnemyEvent::CarriedPose {
                        slot: WeaponSlot(1),
                        clip: 31,
                        rate: 0.5,
                        repeat: true
                    }
                ),
            ]
        );
        Ok(())
    }
}
