//! Martial actions and stored Unison participants use the same timed command stream.
use crate::{
    audio_effects, battle_normal,
    pe::{half, word},
};
use anyhow::{Context, Result, ensure};
use resonance_content::battle_normal::Event;
use resonance_importer::le::signed;
use symphonia_constants::TechniqueId;

pub(crate) enum CommandSet {
    Martial(Option<TechniqueId>),
    Participant,
}

impl CommandSet {
    pub(crate) fn append(
        self,
        row: &[u8],
        commands: &[u8],
        events: &mut Vec<(u16, Event)>,
    ) -> Result<()> {
        let martial = matches!(self, Self::Martial(_));
        let mut cursor = word(row, 24)? as usize * 2;
        let mut command_at = 0;
        loop {
            let at = signed(commands, cursor)?;
            if at == -1 {
                break;
            }
            let at = u16::try_from(at).context("unsupported action command control")?;
            // An overdue command still waits for earlier commands in its stream.
            command_at = command_at.max(at);
            let operand = |offset| half(commands, cursor + offset);
            let speed = || signed(commands, cursor + 4).map(|value| f32::from(value) / 10.);
            let (event, width) = match operand(2)? {
                0 => (Event::Forward(speed()?), 6),
                1 => (Event::Vertical(speed()?), 6),
                3 => (Event::Gravity(speed()?), 6),
                5 => {
                    ensure!(
                        operand(4)? <= 1 && operand(6)? == 0,
                        "unsupported action collision mode"
                    );
                    (Event::PassThrough(operand(4)? != 0), 8)
                }
                7 if martial => (battle_normal::weapon_visibility(operand(4)?)?, 6),
                9 => {
                    let braking = speed()?;
                    ensure!(braking >= 0., "negative action braking");
                    (Event::Braking(braking), 6)
                }
                12 if martial => {
                    let enabled = operand(4)?;
                    let duration = operand(6)? as i16;
                    ensure!(
                        enabled <= 1 && duration >= 0,
                        "invalid martial reaction armor"
                    );
                    (
                        Event::ReactionArmor(if enabled == 0 { 0 } else { duration as u16 }),
                        8,
                    )
                }
                13 => (
                    Event::Trail {
                        slot: operand(4)?.try_into().context("trail slot exceeds limit")?,
                        duration: operand(6)?,
                    },
                    8,
                ),
                23 if martial => {
                    let enabled = operand(4)?;
                    ensure!(enabled <= 1, "invalid martial secondary wind mode");
                    (
                        Event::SecondaryWind {
                            enabled: enabled != 0,
                            duration: operand(6)?,
                        },
                        8,
                    )
                }
                27 => {
                    ensure!(
                        martial || word(commands, cursor + 4)? == 2,
                        "unsupported participant voice priority"
                    );
                    battle_normal::voice(&commands[cursor..])?
                }
                42 if martial => battle_normal::voice(&commands[cursor..])?,
                28 => {
                    ensure!(operand(6)? == 0, "unsupported action sound mode");
                    // Martial tracks bind all cues together after attaching callbacks.
                    let cue = operand(4)?;
                    let cue = if martial {
                        cue
                    } else {
                        audio_effects::id(cue)?
                    };
                    (Event::sound(cue), 8)
                }
                37 if martial => {
                    let duration = operand(4)?;
                    let distance = operand(6)?;
                    ensure!(
                        distance == operand(8)?,
                        "martial camera distance range is not prepared"
                    );
                    ensure!(
                        duration != 0 && distance != 0,
                        "martial camera distance and duration must be positive"
                    );
                    (
                        Event::CameraDistance {
                            distance: f32::from(distance),
                            duration,
                            focus_offset: None,
                        },
                        10,
                    )
                }
                40 if matches!(self, Self::Martial(Some(TechniqueId::Mirage))) => {
                    (Event::Turn(speed()?), 6)
                }
                opcode if !martial => anyhow::bail!("unsupported combination command {opcode}"),
                opcode => anyhow::bail!("martial command {opcode} is not prepared"),
            };
            events.push((command_at, event));
            cursor += width;
        }
        Ok(())
    }
}

#[test]
fn shared_commands_preserve_order_and_participant_restrictions() -> Result<()> {
    use CommandSet::{Martial, Participant};
    let decode = |set: CommandSet, words: &[u16]| -> Result<_> {
        let bytes: Vec<_> = words.iter().copied().flat_map(u16::to_le_bytes).collect();
        let mut events = Vec::new();
        set.append(&[0; 28], &bytes, &mut events)?;
        Ok(events)
    };
    // The sound is overdue and command cue zero selects the first SYS recording.
    for (set, expected) in [(Martial(None), 0), (Participant, 512)] {
        let events = decode(set, &[6, 0, 15, 2, 28, 0, 0, u16::MAX])?;
        assert!(matches!(events.as_slice(),
            [(6, Event::Forward(1.5)), (6, Event::Sound { cue, .. })] if *cue == expected
        ));
    }
    // Normal weapon visibility and priority-three voices only apply to martial tracks here.
    for words in [&[0, 7, 0, u16::MAX][..], &[0, 27, 3, 0, 0, 0, u16::MAX]] {
        decode(Martial(None), words)?;
        assert!(decode(Participant, words).is_err());
    }
    Ok(())
}
