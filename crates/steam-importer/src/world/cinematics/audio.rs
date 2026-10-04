//! Scene setup selects a looping sound. The update switch plays a separate
//! schedule of one-shots, including duplicate hits on the same tick.
use super::{audio_effects, is_crash, pe, world};
use anyhow::{Context, Result};
use world::{CinematicAudio as Audio, CinematicAudioEvent as Event};

// Steam reserves sound slot 1 for travel. The overworld mixer uses slot 15.
const TRAVEL: u8 = 15;

pub(super) fn read(
    image: &pe::Image,
    id: u16,
    presentation: &mut world::CinematicPresentation<i16>,
) -> Result<()> {
    let word = |at| pe::word(image.slice(at, 4)?, 0);
    let key = |native| -> Result<i16> { Ok(audio_effects::id(native)?.try_into()?) };
    // At 0x4af8cc the ship and Thoda cases share a tail. The Rheaird
    // loop pushes EBX itself, initialized before the switch.
    let start = match super::setup(image, id)? {
        0x4af8d3 | 0x4af9a9 => Some((0x4af924, 0x4af92b, 0x4af922)),
        0x4af93f => Some((0x4af958, 0x4af95f, 0x4af956)),
        0x4af9b5 | 0x4afa2b => Some((0x4af8bf, 0x4af95f, 0x4afb05)),
        0x4afb45 => Some((0x4afb8e, 0x4af92b, 0x4afb8c)),
        0x4afb97 => Some((0x4afba9, 0x4afbb0, 0x4afba7)),
        _ => None,
    };
    if let Some((cue, pan, volume)) = start {
        presentation.initial_audio.push(Audio::Sound {
            sound: key(word(cue)?.try_into()?)?,
            pan: image.byte(pan)?,
            volume: image.byte(volume)?,
            slot: Some(TRAVEL),
            repeat: true,
        });
    }
    presentation.end_audio.push(Audio::Stop { slot: TRAVEL });

    // The automatic-channel helper at 0x52e5b0 plays centered at the
    // configured effects level. The mixer applies that level separately.
    let full = image.double_as_float(0x8829c0)? as u8;
    let pan = image.byte(0x52e5fa)?;
    let hit = |native| -> Result<_> {
        Ok(Audio::Sound {
            sound: key(native)?,
            pan,
            volume: full,
            slot: None,
            repeat: false,
        })
    };
    let events = &mut presentation.audio;
    if is_crash(image, id)? {
        // The first voice ducks the engines, then the shake triggers the
        // second impact. Both branches precede the regular cue table.
        let tick = word(0x8df990)?;
        events.push(Event {
            tick,
            before_dialogue: true,
            action: hit(word(0x4b04b5)?.try_into()?)?,
        });
        // GameCube rounds the ducked engine volume up as the first voice starts.
        let divisor = 1u8
            .checked_shl(image.byte(0x4b04cb)?.into())
            .context("invalid volume shift")?;
        events.push(Event {
            tick,
            before_dialogue: true,
            action: Audio::Volume {
                slot: TRAVEL,
                volume: full.div_ceil(divisor),
            },
        });
        events.push(Event {
            tick: word(0x4b07b8)?,
            before_dialogue: true,
            action: hit(word(0x4b07e5)?.try_into()?)?,
        });
    }
    let Some(index) = id.checked_sub(516) else {
        return Ok(());
    };
    match word(0x4b0dd0 + 4 * u32::from(index))? {
        0x4b0c72 => {} // no sound handler
        0x4b0b82 => events.push(Event {
            tick: word(0x4b0b8e)?,
            before_dialogue: false,
            action: hit(word(0x4b0ba4)?.try_into()?)?,
        }),
        // These two handlers push a cue and jump to 0x4b0c47, which plays
        // on the travel channel. The second recording has its own loop.
        at @ (0x4b0c0f | 0x4b0c2c) => events.push(Event {
            tick: image.byte(at + 12)?.into(),
            before_dialogue: false,
            action: Audio::Sound {
                sound: key(word(at + 23)?.try_into()?)?,
                pan: image.byte(0x4b0c4d)?,
                volume: image.byte(at + 21)?,
                slot: Some(TRAVEL),
                repeat: false,
            },
        }),
        at => {
            // Contiguous MOVs initialize (tick, cue) pairs up to EBP-8.
            let origin = i32::from(image.byte(at + 2)? as i8);
            let count = usize::try_from(-origin - 4)? / 4;
            let rows = super::super::stack_array(image, origin, &[(at, count, 7)])?;
            for row in rows.chunks_exact(4) {
                events.push(Event {
                    tick: pe::half(row, 0)?.into(),
                    before_dialogue: false,
                    action: hit(pe::half(row, 2)?)?,
                });
            }
        }
    }
    events.sort_by_key(|event| (event.tick, !event.before_dialogue));
    Ok(())
}
