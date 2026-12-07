//! Enemy action and on-contact scripts share a halfword-indexed command stream.
use super::{ArteKeys, byte, poses::Timing, section};
use crate::{audio_effects, battle_party_native::CommandReader, battle_voices, prelude::*};
use resonance_content::battle_action::Command as Op;
use resonance_content::{
    battle_action::{ActionPose, Condition, EnemyContactRecovery, EnemyEvent, SpellSlot},
    battle_voice::Sound,
};

fn stream(data: &[u8], start: u16) -> Result<&[u8]> {
    section(data, 14)?
        .get(usize::from(start) * 2..)
        .context("enemy command offset exceeds section")
}

fn next<'a>(source: &mut &'a [u8]) -> Result<Option<(i16, i16, &'a [u8])>> {
    let mut input = CommandReader(source, 0);
    let Some((at, opcode)) = input.header()? else {
        return Ok(None);
    };
    let width = match opcode {
        -5 | -3 | 22 | 31 => 4,
        0..=3 | 7 | 9 | 20 | 21 | 41 | 48 => 6,
        5 | 12 | 13 | 17..=19 | 23 | 26 | 28 | 38 | 39 | 43 | 44 => 8,
        27 | 29 | 45..=47 => 12,
        14 | 25 => 16,
        _ => bail!("enemy command {opcode} needs a decoder"),
    };
    let (row, tail) = source
        .split_at_checked(width)
        .context("truncated enemy command")?;
    *source = tail;
    Ok(Some((at, opcode, row)))
}

fn voice(mut input: CommandReader<'_>) -> Result<(Option<Sound>, bool)> {
    native!(priority = input.word()? => matches!(priority, 2 | 3), "invalid enemy voice priority");
    Ok((battle_voices::sound(input.word()?)?, priority == 3))
}

impl Timing {
    pub(super) fn commands(
        &self,
        data: &[u8],
        start: u16,
        mut deadline: u16,
        artes: &ArteKeys,
        mut silent: impl FnMut(u16) -> Result<bool>,
    ) -> Result<(Vec<(u16, EnemyEvent)>, u16)> {
        use EnemyEvent::*;
        let mut source = stream(data, start)?;
        let mut events = Vec::new();
        let mut at = 0;
        while let Some((authored, opcode, row)) = next(&mut source)? {
            at = at.max(u16::try_from(authored).context("enemy command loop needs a decoder")?);
            let mut input = CommandReader(row, 4);
            if opcode == 17 {
                let extension = input.half()?;
                requirements!("enemy deadline extension needs a decoder" =>
                    extension <= i16::MAX as u16, extension == input.half()?, at <= deadline
                );
                deadline = deadline
                    .checked_add(extension)
                    .context("enemy deadline extension overflow")?;
                continue;
            }
            let tick = if at == 0 && matches!(opcode, 0..=3 | 5 | 12 | 25 | 26 | 29) {
                self.opening_hold
            } else {
                self.elapsed(at)
            };
            let start = tick.max(self.delay);
            let event = match opcode {
                -5 | -3 => {
                    ensure!(at <= deadline, "enemy hit wait exceeds its deadline");
                    let deadline = deadline
                        .checked_add(tick - at)
                        .context("enemy hit wait deadline overflow")?;
                    if opcode == -5 {
                        Command(Op::WaitForEffectiveHit { deadline })
                    } else {
                        WaitForHit { deadline }
                    }
                }
                0..=3 | 5 | 7 | 9 | 12 | 23 => {
                    let control = input.control(opcode, true)?;
                    // Slots beyond the equipped set can still be backed by an
                    // optional weapon model in the monster's package.
                    if opcode == 7 {
                        let slot = row[4];
                        if slot >= byte(section(data, 4)?, 0x1f0)?
                            && word(data, 0x160 + usize::from(slot) * 4)? == 0
                        {
                            continue;
                        }
                    }
                    Command(control)
                }
                13 => Command(Op::trail(input.half()?.try_into()?, input.half()?)),
                14 => {
                    let amount = signed(row, 6)?;
                    let mask = u64::from_le_bytes(row[8..16].try_into()?);
                    match mask {
                        4 => Command(Op::Stun),
                        0x1000 | 0x2000 if amount >= 0 => Command(Op::StatUp {
                            condition: if mask == 0x1000 {
                                Condition::AttackUp
                            } else {
                                Condition::DefenseUp
                            },
                            amount,
                        }),
                        _ => bail!("enemy condition command needs a decoder"),
                    }
                }
                18 => {
                    native! { le row;
                        check half(row, 4)? == 0, "enemy captured release mode needs a decoder";
                        hitstun: u16 @ 6 =>
                            hitstun <= i16::MAX as u16, "enemy captured hitstun needs a decoder";
                    }
                    Command(Op::ReleaseCaptured { hitstun })
                }
                19 => {
                    native!(visible = input.half()? =>
                    visible <= 1 && input.half()? == 0,
                    "enemy captured visibility mode needs a decoder");
                    Command(Op::CapturedVisibility(visible != 0))
                }
                20 => Command(Op::CapturedForward(input.speed()?)),
                21 => Command(Op::CapturedVertical(input.speed()?)),
                22 => {
                    // The effect, sound and pause require no command operands.
                    events.push((start, CommonEffect(13)));
                    events.push((start, Sound(audio_effects::id(310)?)));
                    Command(Op::BattlePause(60))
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
                    native!(member = input.half()? =>
                    input.half()? == 1, "enemy common effect attachment needs a decoder");
                    CommonEffect(member)
                }
                27 => {
                    let (sound, announcement) = voice(input)?;
                    if let Some(resonance_content::battle_voice::Sound::Stream(id)) = sound
                        && silent(id)?
                    {
                        continue;
                    }
                    Voice {
                        sound,
                        announcement,
                    }
                }
                28 => {
                    native!(cue = input.half()? =>
                    input.half()? == 0, "positional enemy sound needs a decoder");
                    Sound(audio_effects::id(cue)?)
                }
                29 => {
                    let rgb: [u16; 3] = read_array(|_| input.half())?;
                    requirements!("enemy tint mode needs a decoder" =>
                        matches!(input.half()?, 0 | 64 | 255)
                    );
                    Command(Op::Tint(read_array(|axis| Ok(rgb[axis].try_into()?))?))
                }
                31 => Command(Op::Defeat { rewards: false }),
                38 | 39 => {
                    native!(target = input.half()? =>
                    input.half()? == 0, "enemy spell release modifier needs a decoder");
                    ReleaseSpell {
                        technique: artes.target(u32::from(target))?.clone(),
                        slot: [SpellSlot::Primary, SpellSlot::Secondary][(opcode - 38) as usize],
                    }
                }
                41 => Command(Op::TurnMotion(input.speed()?)),
                43 | 44 => {
                    native!(target = input.half()? =>
                    input.half()? == 0, "enemy item modifier needs a decoder");
                    UseItem {
                        item: crate::items::source_key(u32::from(target))?,
                        party: opcode == 44,
                    }
                }
                45..=47 => {
                    let [x, height, retreat, mode] = read_array(|_| Ok(input.half()? as i16))?;
                    Command(match opcode {
                        45 => {
                            ensure!(mode == 0, "enemy position mode needs a decoder");
                            Op::SetPosition([x, height, retreat])
                        }
                        46 => {
                            requirements!("enemy target position mode needs a decoder" => x==0, mode==0);
                            Op::PositionFromTarget {
                                height: height.into(),
                                retreat: retreat.into(),
                            }
                        }
                        _ => Op::OffsetPosition { height, retreat },
                    })
                }
                48 => {
                    ensure!(half(row, 4)? == 0, "enemy facing mode needs a decoder");
                    Command(Op::FaceTarget)
                }
                _ => unreachable!("command width without a decoder"),
            };
            events.push((start, event));
        }
        Ok((events, deadline))
    }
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
            let mut input = CommandReader(row, 4);
            match opcode {
                0 | 1 => recovery.movement[opcode as usize] = Some(input.speed()?),
                9 => recovery.braking = Some(input.speed()?),
                5 => {
                    requirements!("enemy contact recovery collision mode needs a decoder" =>
                        half(row, 4)? == 1
                    );
                    recovery.pass_through_ticks = half(row, 6)?.try_into()?;
                    ensure!(
                        recovery.pass_through_ticks > 0,
                        "untimed enemy recovery collision bypass needs a decoder"
                    );
                }
                27 => {
                    let (sound, announcement) = voice(input)?;
                    ensure!(
                        !announcement,
                        "enemy recovery voice priority needs a decoder"
                    );
                    recovery.voice = sound;
                }
                _ => bail!("enemy contact recovery command {opcode} needs a decoder"),
            }
        }
    }
    Ok(recovery)
}

#[cfg(test)]
mod tests {
    use super::*;
    use EnemyEvent::{CommonEffect, Sound as PlaySound};
    use resonance_content::{arte::document::Key, battle_action::WeaponSlot};

    fn decode(source: &[u8], opening: u16, keys: &ArteKeys) -> Result<Vec<(u16, EnemyEvent)>> {
        let mut data = native_row!(0x1f8; 14 => 0x1f8u16).to_vec();
        data.extend(source);
        let (events, deadline) =
            Timing::with_opening(opening).commands(&data, 0, 20, keys, |_| Ok(false))?;
        assert_eq!(deadline, 20);
        Ok(events)
    }

    scenarios! {
        operand_free_activation_emits_the_native_burst(bytes = [0, 0, 22, 0, 255, 255]) {
            { let events = decode(bytes, 0, &Default::default())?; } => [
                events => [(0, CommonEffect(13)), (0, PlaySound(822)), (0, EnemyEvent::Command(Op::BattlePause(60)))],
            ];
        }
        spell_releases_resolve_to_named_artes(
            data = [5, 0, opcode, 0, 204, 0, 0, 0, 255, 255];
            (opcode, slot) in [(38, SpellSlot::Primary), (39, SpellSlot::Secondary)]
        ) {
            {
                let technique = Key::new("battle/artes/fire-ball")?;
                let keys = ArteKeys::new([(204, technique.clone())])?;
                let release = EnemyEvent::ReleaseSpell { technique, slot };
            } => [
                decode(data, 0, &keys)? => [(5, release)],
                decode(data, 0, &Default::default()).is_err(),
            ];
        }
    }

    #[test]
    fn item_commands_resolve_named_items_and_preserve_scope() -> Result<()> {
        let data = [5, 0, 43, 0, 1, 0, 0, 0, 8, 0, 44, 0, 39, 0, 0, 0, 255, 255];
        let events = decode(&data, 0, &Default::default())?;
        let expected = [(5, "items/apple-gel", false), (8, "items/hourglass", true)];
        assert_eq!(events.len(), expected.len());
        for ((at, event), (tick, name, party)) in events.into_iter().zip(expected) {
            let item = resonance_content::items::Key::new(name)?;
            assert_eq!((at, event), (tick, EnemyEvent::UseItem { item, party }));
        }
        Ok(())
    }

    #[test]
    fn command_storage_preserves_wide_voice_ids_and_halfword_repeat() -> Result<()> {
        let source = native_row!(30;
            2 => 27u16, 4 => 3u32, 8 => 0x500003u32,
            14 => 25u16, 16 => 1u16, 18 => 31u16, 20 => 0.5f32,
            24 => 0x9999u16, 26 => 1u16, 28 => u16::MAX,
        );
        observe!(decode(&source, 4, &Default::default())? => [
            (0, EnemyEvent::Voice { sound: Some(Sound::Stream(0xcf03)), announcement: true }),
            (4, EnemyEvent::CarriedPose { slot: WeaponSlot(1), clip: 31, rate: 0.5, repeat: true }),
        ]);
        Ok(())
    }
}
