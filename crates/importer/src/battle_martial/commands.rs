//! Normal attacks, martial actions and Unison tracks use the same timed command stream.
use crate::{audio_effects, battle_party_native::CommandReader, battle_voices::sound, prelude::*};
use resonance_content::battle_action::Command as Op;
use resonance_content::battle_normal::Event;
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
        cursor: usize,
        events: &mut Vec<(u16, Event)>,
        elapsed: impl Fn(u16) -> Result<u16>,
    ) -> Result<()> {
        use CommandSet::*;
        use Event::*;
        let mut input = CommandReader(commands, cursor);
        let mut command_at = 0;
        while let Some((at, opcode)) = input.header()? {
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
            let opcode = opcode as u16;
            if matches!(self, Normal) {
                half(commands, input.1)?;
            }
            let event = match (self, opcode) {
                (_, 0)
                | (Martial(_) | Participant | Normal, 1)
                | (Martial(_) | Participant, 3 | 5 | 9)
                | (Martial(_) | Normal, 7)
                | (Martial(_), 12 | 23) => Command(input.control(opcode as i16, false)?),
                (Martial(_) | Participant | Opener, 13) => {
                    let slot = input.half()?.try_into();
                    Command(Op::trail(
                        if matches!(self, Opener) {
                            slot?
                        } else {
                            slot.context("trail slot exceeds limit")?
                        },
                        input.half()?,
                    ))
                }
                (Normal | Martial(_) | Participant, 27) => {
                    let priority = input.word()?;
                    native! {
                        check !matches!(self, Participant) || priority == 2,
                            "unsupported participant voice priority";
                        check matches!(priority, 2 | 3), "invalid voice priority";
                    }
                    Voice(sound(input.word()?)?)
                }
                (Normal | Martial(_) | Participant, 28) => {
                    let [cue, mode] = input.pair()?;
                    if matches!(self, Normal) {
                        ensure!(mode == 1, "unsupported normal sound mode");
                    } else {
                        ensure!(mode == 0, "unsupported action sound mode");
                    }
                    Event::sound(audio_effects::id(cue)?)
                }
                (Martial(_), 37) => {
                    let [duration, distance] = input.pair()?;
                    native! {
                        check distance == input.half()?,
                            "martial camera distance range is not prepared";
                        check duration != 0 && distance != 0,
                            "martial camera distance and duration must be positive";
                    }
                    Command(Op::CameraDistance {
                        distance: f32::from(distance),
                        duration,
                        focus_offset: None,
                    })
                }
                (Martial(Some(TechniqueId::Mirage)), 40) => Command(Op::Turn(input.speed()?)),
                (Martial(_), 42) => {
                    ensure!(
                        matches!(input.half()?, 2 | 3),
                        "invalid voice-choice priority"
                    );
                    let choice = resonance_content::battle_voice::Choice {
                        first_chance: input.half()?.try_into()?,
                        sounds: [sound(input.word()?)?, sound(input.word()?)?],
                    };
                    choice.validate()?;
                    WeightedVoice(choice)
                }
                (Opener, _) => bail!("unsupported Unison opening command {opcode}"),
                (Normal, _) => bail!("unsupported normal command {opcode}"),
                (Participant, _) => bail!("unsupported combination command {opcode}"),
                (Martial(_), _) => bail!("martial command {opcode} is not prepared"),
            };
            events.push((elapsed(at)?, event));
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
    for set in [Martial(None), Participant] {
        let events = decode(set, &[6, 0, 15, 2, 28, 0, 0, u16::MAX])?;
        assert_eq!(
            events,
            [
                (6, Event::Command(Op::forward(1.5))),
                (6, Event::sound(512))
            ]
        );
    }
    // Normal weapon visibility and priority-three voices only apply to martial tracks here.
    for words in [&[0, 7, 0, u16::MAX][..], &[0, 27, 3, 0, 0, 0, u16::MAX]] {
        decode(Martial(None), words)?;
        assert!(decode(Participant, words).is_err());
    }
    Ok(())
}
