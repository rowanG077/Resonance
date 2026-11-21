//! Normal attacks, martial actions and Unison tracks use the same timed command stream.
use crate::{audio_effects, battle_voices::sound, prelude::*};
use resonance_content::{battle_action::WeaponSlot, battle_normal::Event};
use symphonia_constants::TechniqueId;

#[derive(Clone, Copy)]
pub(crate) enum CommandSet {
    Martial(Option<TechniqueId>),
    Participant,
    Normal,
    Opener,
}

impl CommandSet {
    pub(crate) fn append(
        self,
        row: &[u8],
        commands: &[u8],
        events: &mut Vec<(u16, Event)>,
    ) -> Result<()> {
        self.read(commands, word(row, 24)? as usize * 2, events, Ok)
    }

    pub(crate) fn read(
        self,
        commands: &[u8],
        mut cursor: usize,
        events: &mut Vec<(u16, Event)>,
        elapsed: impl Fn(u16) -> Result<u16>,
    ) -> Result<()> {
        use CommandSet::*;
        let martial = matches!(self, Martial(_));
        let mut command_at = 0;
        loop {
            let at = signed(commands, cursor)?;
            if at == -1 {
                break;
            }
            let operand = |offset| half(commands, cursor + offset);
            let at = match self {
                Opener => {
                    ensure!(at >= 0, "invalid Unison command time");
                    at as u16
                }
                Normal => u16::try_from(at).context("unsupported normal command loop")?,
                Martial(_) | Participant => {
                    // An overdue command still waits for earlier commands in its stream.
                    command_at = command_at
                        .max(u16::try_from(at).context("unsupported action command control")?);
                    command_at
                }
            };
            let opcode = operand(2)?;
            if matches!(self, Normal) {
                operand(4)?;
            }
            let speed = || signed(commands, cursor + 4).map(|value| f32::from(value) / 10.);
            let (event, width) = match (self, opcode) {
                (_, 0) => (Event::Forward(speed()?), 6),
                (Martial(_) | Participant | Normal, 1) => (Event::Vertical(speed()?), 6),
                (Martial(_) | Participant, 3) => (Event::Gravity(speed()?), 6),
                (Martial(_) | Participant, 5) => {
                    ensure!(
                        operand(4)? <= 1 && operand(6)? == 0,
                        "unsupported action collision mode"
                    );
                    (Event::PassThrough(operand(4)? != 0), 8)
                }
                (Martial(_) | Normal, 7) => (weapon_visibility(operand(4)?)?, 6),
                (Martial(_) | Participant, 9) => {
                    let braking = speed()?;
                    ensure!(braking >= 0., "negative action braking");
                    (Event::Braking(braking), 6)
                }
                (Martial(_), 12) => {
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
                (set @ (Martial(_) | Participant | Opener), 13) => (
                    Event::Trail {
                        slot: if matches!(set, Opener) {
                            operand(4)?.try_into()?
                        } else {
                            operand(4)?.try_into().context("trail slot exceeds limit")?
                        },
                        duration: operand(6)?,
                    },
                    8,
                ),
                (Martial(_), 23) => {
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
                (Participant, 27) => {
                    ensure!(
                        word(commands, cursor + 4)? == 2,
                        "unsupported participant voice priority"
                    );
                    voice(&commands[cursor..])?
                }
                (Normal, 27) | (Martial(_), 27 | 42) => voice(&commands[cursor..])?,
                (Normal, 28) => {
                    ensure!(operand(6)? == 1, "unsupported normal sound mode");
                    (Event::sound(operand(4)?), 8)
                }
                (Martial(_) | Participant, 28) => {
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
                (Martial(_), 37) => {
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
                (Martial(Some(TechniqueId::Mirage)), 40) => (Event::Turn(speed()?), 6),
                (Opener, _) => bail!("unsupported Unison opening command {opcode}"),
                (Normal, _) => bail!("unsupported normal command {opcode}"),
                (Participant, _) => bail!("unsupported combination command {opcode}"),
                (Martial(_), _) => bail!("martial command {opcode} is not prepared"),
            };
            events.push((elapsed(at)?, event));
            cursor += width;
        }
        Ok(())
    }
}

fn weapon_visibility(operand: u16) -> Result<Event> {
    // Slot and visibility are consecutive byte fields.
    let [slot, visible] = operand.to_le_bytes();
    ensure!(visible <= 1, "invalid weapon visibility");
    Ok(Event::WeaponVisibility {
        slot: WeaponSlot(slot),
        visible: visible != 0,
    })
}

fn voice(bytes: &[u8]) -> Result<(Event, usize)> {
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
