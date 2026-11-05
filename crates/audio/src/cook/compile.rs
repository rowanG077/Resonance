//! Compile original resources to the device-independent musical model.
use crate::cook::{
    bank::{Bank, MusicSetup, Page},
    instrument, song,
};
use crate::{
    data::{self, Event, EventKind, Note, Resources, Score},
    music_voice::Controls,
};
use anyhow::{Context, Result, bail};
use std::collections::BTreeSet;

pub use crate::cook::decode::programs;

pub fn music(
    bank: &Bank<'_>,
    song: &song::Song,
    setup: &MusicSetup,
    sustains: &crate::cook::parameters::Sustains,
) -> Result<(Resources, Score)> {
    let score = score(song, setup, |page, key, velocity| {
        page.map_or_else(
            || Ok(Vec::new()),
            |page| instrument::resolve(bank, page, key, velocity, 64),
        )
    })?;
    let roots: BTreeSet<_> = score
        .first_events
        .iter()
        .chain(&score.loop_events)
        .flat_map(|e| match &e.kind {
            EventKind::Notes { voices, .. } => voices.as_slice(),
            _ => &[],
        })
        .map(|v| v.macro_id)
        .collect();
    let resources = self::programs(bank, roots, sustains)?;
    score.validate(&resources)?;
    Ok((resources, score))
}

/// Bind every note to its cooked instrument voices.
pub fn score(
    song: &song::Song,
    setup: &MusicSetup,
    mut resolve: impl FnMut(Option<Page>, u8, u8) -> Result<Vec<Note>>,
) -> Result<Score> {
    let (loop_start_tick, end_tick) = song.playback_interval()?;
    let mut programs = setup.channels.map(|c| c.program);
    let first = song.events();
    let first_events = events(setup, &first, &mut programs, &mut resolve)?;
    let loop_events = events(setup, &song.loop_events()?, &mut programs, &mut resolve)?;
    Ok(Score {
        origin: data::ScoreOrigin::Sequence,
        initial_bpm_1024: song.initial_bpm_1024,
        loop_start_tick,
        end_tick,
        tempos: song.tempos.clone(),
        controls: setup.channels.map(|c| {
            let mut controls = Controls::default();
            controls.set_coarse(7, c.volume);
            controls.set_coarse(10, c.pan);
            controls.post = [c.reverb, c.chorus];
            controls
        }),
        first_events,
        loop_events,
    })
}

fn events(
    setup: &MusicSetup,
    events: &[song::Event],
    programs: &mut [u8; 16],
    resolve: &mut impl FnMut(Option<Page>, u8, u8) -> Result<Vec<Note>>,
) -> Result<Vec<Event>> {
    let mut output = Vec::new();
    for event in events {
        use song::EventKind as Original;
        let current_program = programs
            .get_mut(usize::from(event.channel))
            .with_context(|| {
                format!(
                    "invalid song channel {} at tick {}",
                    event.channel, event.tick
                )
            })?;
        let kind = match event.kind {
            Original::Pattern { program, volume } => {
                if let Some(program) = program
                    && setup.page(event.channel, program).is_some()
                {
                    *current_program = program;
                }
                let Some(value) = volume else {
                    continue;
                };
                EventKind::Volume { value }
            }
            Original::Command { command: 0, value } => {
                if setup.page(event.channel, value).is_some() {
                    *current_program = value;
                }
                continue;
            }
            Original::Command { command, value } => match command {
                135 => EventKind::Volume { value },
                138 => EventKind::Pan { value },
                139 => EventKind::Expression { value },
                219 => EventKind::Auxiliary { bus: 0, value },
                221 => EventKind::Auxiliary { bus: 1, value },
                _ => bail!("unsupported score command {command} at tick {}", event.tick),
            },
            Original::PitchBend(value) => EventKind::PitchBend { value },
            Original::Modulation(value) => EventKind::Modulation { value },
            Original::Note {
                key,
                velocity,
                length,
            } => {
                let voices = resolve(setup.page(event.channel, *current_program), key, velocity)?;
                EventKind::Notes {
                    source: data::VoiceSource::Sequence {
                        group: setup.group,
                        program: *current_program,
                        drums: event.channel == 9,
                    },
                    voices,
                    length,
                }
            }
        };
        output.push(Event {
            tick: event.tick,
            channel: event.channel,
            kind,
        });
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cook::tests::{command, note, pattern, setup};

    fn arrangement() -> (song::Song, MusicSetup) {
        let events = [
            (0, note(60, 90, 2)),
            (1, pattern(Some(2), None)),
            (2, pattern(None, Some(100))),
            (3, note(61, 91, 2)),
            (4, command(0, 5)),
            (5, note(62, 92, 2)),
            (6, command(0, 99)),
            (7, song::EventKind::Modulation(100)),
        ];
        let song = crate::cook::tests::arrangement(120, 2, 1, 8, &[1, 2], &events);
        let setup = setup(&[(2, 12), (5, 15)], Default::default());
        (song, setup)
    }

    #[test]
    fn score_binding_keeps_program_state_across_loops() -> Result<()> {
        let (song, setup) = arrangement();
        let mut calls = Vec::new();
        let score = score(&song, &setup, |page, key, velocity| {
            calls.push((page.map(|page| page.object), key, velocity));
            Ok(page
                .into_iter()
                .map(|page| Note {
                    macro_id: page.object,
                    key,
                    velocity,
                    pan: 64,
                    priority: page.priority,
                    max_voices: page.max_voices,
                })
                .collect())
        })?;
        assert_eq!(score.origin, data::ScoreOrigin::Sequence);
        assert_eq!(
            calls,
            [
                (None, 60, 90),
                (Some(12), 61, 91),
                (Some(15), 62, 92),
                (Some(15), 61, 91),
                (Some(15), 62, 92),
            ]
        );
        assert!(
            matches!(&score.first_events[0].kind,EventKind::Notes{voices,..} if voices.is_empty())
        );
        for (events, ticks, programs) in [
            (&score.first_events, &[0, 2, 3, 5, 7][..], &[0, 2, 5][..]),
            (&score.loop_events, &[2, 3, 5, 7][..], &[5, 5][..]),
        ] {
            assert!(events.iter().map(|e| e.tick).eq(ticks.iter().copied()));
            let voices = events.iter().filter_map(|event| match event.kind {
                EventKind::Notes { source, .. } => Some(source),
                _ => None,
            });
            let expected = programs.iter().map(|&program| data::VoiceSource::Sequence {
                group: setup.group,
                program,
                drums: false,
            });
            assert_eq!(voices.collect::<Vec<_>>(), expected.collect::<Vec<_>>());
        }
        Ok(())
    }

    #[test]
    fn score_binding_rejects_invalid_deserialized_channels() {
        let (mut song, setup) = arrangement();
        for channel in [16, 255] {
            song.tracks[0].events[1].channel = channel;
            let error = score(&song, &setup, |_, _, _| Ok(Vec::new()))
                .err()
                .unwrap();
            assert_eq!(
                error.to_string(),
                format!("invalid song channel {channel} at tick 1")
            );
        }
    }
}
