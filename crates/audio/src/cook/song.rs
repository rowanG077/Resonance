//! Decode arrangements into timed notes, modulation and pitch events.
//! Keeps musical ticks and exact event ordering; no MIDI conversion or playback.
pub use crate::data::Tempo;
use crate::{control::transpose, cook::read};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{cmp::Reverse, collections::BinaryHeap};

const LIMIT: usize = 1_000_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", content = "parameters", rename_all = "snake_case")]
pub enum EventKind {
    Pattern {
        program: Option<u8>,
        volume: Option<u8>,
    },
    Note {
        key: u8,
        velocity: u8,
        length: u16,
    },
    /// Original command byte: 0 = program, 1 = extended control 0x82,
    /// high bit set = controller/special sequence command. Kept losslessly.
    Command {
        command: u8,
        value: u8,
    },
    PitchBend(u16),
    Modulation(u16),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub tick: u32,
    pub track: u8,
    pub channel: u8,
    pub kind: EventKind,
}

#[derive(Default, Debug, Serialize, Deserialize)]
pub struct Track {
    pub id: u8,
    pub channel: u8,
    pub end_tick: u32,
    pub loop_region: Option<u16>,
    pub regions: Vec<u32>,
    pub events: Vec<Event>,
}

#[derive(Serialize, Deserialize)]
pub struct Song {
    pub initial_bpm_1024: u32,
    pub loop_start_tick: u32,
    pub tempos: Vec<Tempo>,
    pub tracks: Vec<Track>,
}

fn bpm(value: u32, fractional: bool) -> Result<u32> {
    let value = if fractional {
        value
    } else {
        value.checked_mul(1024).context("song tempo overflow")?
    };
    ensure!((1..=1024 * 1000).contains(&value), "invalid song tempo");
    Ok(value)
}

impl Track {
    fn push(&mut self, tick: u32, kind: EventKind) {
        self.events.push(Event {
            tick,
            track: self.id,
            channel: self.channel,
            kind,
        });
    }
}

impl Song {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() <= 16 * 1024 * 1024, "song exceeds read limit");
        let [track_table, pattern_table, channels, tempo_table, flags] = read::words(bytes, 0)?;
        ensure!(
            flags & 0x8000_0000 == 0,
            "multi-section arrangements are not implemented yet"
        );
        let fractional = flags & 0x4000_0000 != 0;
        let initial_bpm_1024 = bpm(flags & 0x0fff_ffff, fractional)?;
        let loop_start_tick = read::u32(bytes, 20)?;
        let track_table = read::words::<64>(bytes, track_table as usize)?;
        let channels = read::slice(bytes, channels as usize, 64)?;
        let mut tempos: Vec<Tempo> = Vec::new();
        let mut at = tempo_table as usize;
        if at != 0 {
            loop {
                let tick = read::u32(bytes, at)?;
                if tick == u32::MAX {
                    break;
                }
                ensure!(tempos.len() < LIMIT, "song tempo budget exhausted");
                ensure!(
                    tempos.last().is_none_or(|last| last.tick <= tick),
                    "song tempos run backwards"
                );
                tempos.push(Tempo {
                    tick,
                    bpm_1024: bpm(read::u32(bytes, at + 4)?, fractional)?,
                });
                at += 8;
            }
        }
        let mut tracks = Vec::new();
        let mut total = 0;
        for (id, (at, &channel)) in track_table.into_iter().zip(channels).enumerate() {
            let mut at = at as usize;
            if at == 0 {
                continue;
            }
            ensure!(channel < 16, "song track {id} has an invalid MIDI channel");
            let mut track = Track {
                id: id as u8,
                channel,
                ..Default::default()
            };
            loop {
                ensure!(track.regions.len() < LIMIT, "song region budget exhausted");
                let entry = read::slice(bytes, at, 12)?;
                let tick = read::u32(entry, 0)?;
                let pattern = read::u16(entry, 8)?;
                if pattern >= 0xfffe {
                    // A stop marker is consumed after the pattern finishes;
                    // unlike a loop marker, its time word is unused (often 0).
                    if pattern == 0xfffe {
                        track.end_tick = tick;
                        let index = read::u16(entry, 10)?;
                        ensure!(
                            usize::from(index) < track.regions.len(),
                            "song loop region is out of bounds"
                        );
                        ensure!(loop_start_tick < tick, "song loop does not advance time");
                        track.loop_region = Some(index);
                    }
                    break;
                }
                track.regions.push(tick);
                let [program, volume] = [entry[4], entry[5]].map(|v| (v != 255).then_some(v));
                track.push(tick, EventKind::Pattern { program, volume });
                ensure!(
                    [entry[4], entry[5]].iter().all(|v| *v <= 127 || *v == 255),
                    "invalid pattern controls"
                );
                let offset =
                    read::u32(bytes, pattern_table as usize + usize::from(pattern) * 4)? as usize;
                track.end_tick = parse_pattern(bytes, offset, entry, &mut track, &mut total)
                    .with_context(|| format!("track {id}, pattern {pattern}"))?;
                at += 12;
            }
            ensure!(
                track.events.is_sorted_by_key(|event| event.tick),
                "overlapping/backward patterns are not supported"
            );
            tracks.push(track);
        }
        ensure!(!tracks.is_empty(), "song has no tracks");
        Ok(Self {
            initial_bpm_1024,
            loop_start_tick,
            tempos,
            tracks,
        })
    }

    /// First traversal only. Equal-time events follow existing queue entries.
    pub fn events(&self) -> Vec<Event> {
        self.traversal(false)
            .expect("first pass needs no loop markers")
            .collect()
    }

    /// Restart each track at its selected region, retaining the queue's tie order.
    /// Setup regions are not replayed merely because they share the song's clock.
    pub fn loop_events(&self) -> Result<Vec<Event>> {
        Ok(self.traversal(true)?.collect())
    }

    /// Bind one event at a time. Only the front of each track participates.
    /// A serial on each successor preserves insertion order across equal ticks.
    pub(super) fn traversal(&self, looping: bool) -> Result<impl Iterator<Item = Event>> {
        let mut tracks = Vec::new();
        let mut queue = BinaryHeap::new();
        for track in &self.tracks {
            let start = if looping {
                // Stopped tracks stay exhausted when the other tracks restart.
                let Some(region) = track.loop_region else {
                    continue;
                };
                track
                    .events
                    .iter()
                    .enumerate()
                    .filter(|(_, event)| matches!(event.kind, EventKind::Pattern { .. }))
                    .nth(usize::from(region))
                    .context("missing loop region event")?
                    .0
            } else {
                0
            };
            let events = &track.events[start..];
            if let Some(first) = events.first() {
                let serial = tracks.len();
                queue.push(Reverse((first.tick, serial, serial)));
                tracks.push(events);
            }
        }
        let mut serial = tracks.len();
        Ok(std::iter::from_fn(move || {
            let Reverse((_, _, i)) = queue.pop()?;
            let (event, rest) = tracks[i].split_first().unwrap();
            tracks[i] = rest;
            if let Some(next) = rest.first() {
                serial += 1;
                queue.push(Reverse((next.tick, serial, i)));
            }
            Some(event.clone())
        }))
    }

    pub fn playback_interval(&self) -> Result<(u32, u32)> {
        let end = self
            .tracks
            .iter()
            .map(|t| t.end_tick)
            .max()
            .context("song has no tracks")?;
        if self.tracks.iter().all(|t| t.loop_region.is_none()) {
            return Ok((0, end.checked_add(1).context("song end tick overflow")?));
        }
        ensure!(
            self.tracks.iter().all(|track| match track.loop_region {
                Some(_) => track.end_tick == end,
                None => track.events.last().is_none_or(|event| event.tick <= end),
            }),
            "song does not have one shared loop interval"
        );
        // Patterns finish before their loop markers are consumed. The shared
        // queue therefore drains after any events at or beyond the marker;
        // note-off deadlines and pattern terminators do not delay the rewind.
        let end = self
            .tracks
            .iter()
            .filter_map(|track| track.events.last())
            .fold(end, |end, event| end.max(event.tick));
        Ok((self.loop_start_tick, end))
    }
}

fn parse_pattern(
    bytes: &[u8],
    offset: usize,
    region: &[u8],
    track: &mut Track,
    total: &mut usize,
) -> Result<u32> {
    let [pitch, modulation] = read::words(bytes, offset + 4)?.map(|v| v as usize);
    let base = read::u32(region, 0)?;
    let mut at = offset + 12;
    let mut tick = 0u32;
    let first = track.events.len();
    loop {
        *total += 1;
        ensure!(*total <= LIMIT, "song event budget exhausted");
        let [hi, lo, key, velocity] = read::array(bytes, at)?;
        tick = tick
            .checked_add(u32::from(u16::from_be_bytes([hi, lo])))
            .context("pattern tick overflow")?;
        if key == 255 && velocity == 255 {
            break;
        }
        at += 4;
        let kind = if key & 128 != 0 {
            EventKind::Command {
                command: velocity,
                value: key & 127,
            }
        } else if key == 0 && velocity == 0 {
            continue; // Time-only record, four bytes rather than a note.
        } else {
            ensure!(velocity <= 127, "invalid note velocity");
            let length = read::u16(bytes, at)?;
            at += 2;
            EventKind::Note {
                key: transpose(key, region[10] as i8),
                velocity: transpose(velocity, region[11] as i8),
                length,
            }
        };
        track.push(tick, kind);
    }
    // Delta streams use the same clock, with distinct origins and tie priorities.
    let pitch_event = EventKind::PitchBend as fn(u16) -> EventKind;
    for (mut stream, mut value, event) in [
        (pitch, 8192u16, pitch_event),
        (modulation, 0, EventKind::Modulation),
    ] {
        if stream == 0 {
            continue;
        }
        let mut time = 0u32;
        while let Some((dt, delta)) = stream_value(bytes, &mut stream)? {
            *total += 1;
            ensure!(*total <= LIMIT, "song controller budget exhausted");
            time = time
                .checked_add(u32::from(dt))
                .context("controller tick overflow")?;
            if time > tick {
                break;
            }
            value = value.wrapping_add_signed(delta);
            track.push(time, event(value));
        }
    }
    // Equal-tick events apply modulation first, then pitch, then notes.
    let local = &mut track.events[first..];
    local.sort_by_key(|event| {
        (
            event.tick,
            match event.kind {
                EventKind::Modulation(_) => 0,
                EventKind::PitchBend(_) => 1,
                _ => 2,
            },
        )
    });
    for event in local {
        event.tick = base.checked_add(event.tick).context("song tick overflow")?;
    }
    base.checked_add(tick).context("pattern end tick overflow")
}

fn stream_value(bytes: &[u8], at: &mut usize) -> Result<Option<(u16, i16)>> {
    if read::u16(bytes, *at)? == 0x8000 {
        *at += 2;
        return Ok(None);
    }
    // Both operands have seven or fifteen payload bits. Only the delta is signed.
    let mut next = || -> Result<(u16, u32)> {
        let [first] = read::array(bytes, *at)?;
        let (word, len) = if first & 128 == 0 {
            (u16::from(first), 1)
        } else {
            (read::u16(bytes, *at)? & 0x7fff, 2)
        };
        *at += len;
        Ok((word, if len == 1 { 9 } else { 1 }))
    };
    let (time, _) = next()?;
    let (delta, shift) = next()?;
    Ok(Some((time, ((delta << shift) as i16) >> shift)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cook::tests::{arrangement, command, note, pattern, setup, sources};
    use EventKind::*;

    #[test]
    fn stream_signed_seven_and_fifteen_bit_values_and_terminator() {
        let bytes = [1, 0x7f, 0x81, 0x23, 0xff, 0xfe, 0, 0x3f, 0x80, 0];
        let mut at = 0;
        assert_eq!(stream_value(&bytes, &mut at).unwrap(), Some((1, -1)));
        assert_eq!(stream_value(&bytes, &mut at).unwrap(), Some((291, -2)));
        assert_eq!(stream_value(&bytes, &mut at).unwrap(), Some((0, 63)));
        assert_eq!(stream_value(&bytes, &mut at).unwrap(), None);
        assert!(stream_value(&[0x81], &mut 0).is_err());
        assert!(stream_value(&[1, 0x80], &mut 0).is_err());
    }

    #[test]
    fn pattern_padding_deltas_transposition_and_controller_priority() {
        let mut bytes = vec![0; 12];
        bytes.extend([0, 3, 0, 0]); // Three ticks of padding.
        bytes.extend([0, 2, 60, 120, 0, 9]);
        bytes.extend([0, 0, 255, 255]);
        let stream = bytes.len() as u32;
        bytes[4..8].copy_from_slice(&stream.to_be_bytes());
        bytes[8..12].copy_from_slice(&stream.to_be_bytes());
        bytes.extend([5, 0x7f, 0x80, 0]);
        let mut region = [0; 12];
        region[0..4].copy_from_slice(&100u32.to_be_bytes());
        region[10] = 254;
        region[11] = 20;
        let mut track = Track {
            id: 3,
            channel: 7,
            end_tick: 200,
            ..Default::default()
        };
        parse_pattern(&bytes, 0, &region, &mut track, &mut 0).unwrap();
        let kinds = track
            .events
            .iter()
            .map(|event| event.kind.clone())
            .collect::<Vec<_>>();
        let position = |e: &Event| (e.tick, e.track, e.channel);
        resonance_content::observe!(
            kinds => [Modulation(65535), PitchBend(8191), note(58, 127, 9)],
            track.events.iter().all(|e| position(e) == (105, 3, 7)),
        );
    }

    #[test]
    fn simultaneous_tracks_keep_queue_insertion_order() {
        let events = [(0, PitchBend(8192)), (0, PitchBend(8192))];
        let mut song = arrangement(120, 1, 2, 10, &[0], &events);
        assert_eq!(
            song.events().iter().map(|e| e.track).collect::<Vec<_>>(),
            [0, 1, 0, 1]
        );
        assert_eq!(song.playback_interval().unwrap(), (1, 10));
        song.tracks[1].end_tick = 11;
        assert!(song.playback_interval().is_err());
    }

    #[test]
    fn arrangement_bounds_channels_and_loop_targets_are_checked() {
        let mut bytes = vec![0; 394];
        for (at, value) in [
            (0, 24u32),
            (4, 344),
            (8, 280),
            (16, 120),
            (20, 1),
            (24, 348),
            (344, 372),
            (348, 10),
            (360, 20),
        ] {
            bytes[at..at + 4].copy_from_slice(&value.to_be_bytes());
        }
        bytes[280] = 2;
        bytes[352..354].copy_from_slice(&[255, 255]);
        bytes[368..370].copy_from_slice(&0xfffeu16.to_be_bytes());
        bytes[384..394].copy_from_slice(&[0, 2, 60, 100, 0, 15, 0, 0, 255, 255]);
        let song = Song::parse(&bytes).unwrap();
        let event = Event {
            tick: 12,
            track: 0,
            channel: 2,
            kind: note(60, 100, 15),
        };
        resonance_content::observe!("bounded arrangement";
            song.initial_bpm_1024 => 120 * 1024;
            song.playback_interval().unwrap() => (1, 20);
            song.events()[1] => event;
            Song::parse(&bytes[..393]).is_err();
        );
        let mut late = bytes.clone();
        late[360..364].copy_from_slice(&11u32.to_be_bytes());
        let late = Song::parse(&late).unwrap();
        assert_eq!(late.playback_interval().unwrap(), (1, 12));
        assert_eq!(late.events(), song.events());
        let mut stopped = bytes.clone();
        stopped[360..364].fill(0); // Stop-marker timestamps are unused.
        stopped[368..370].copy_from_slice(&0xffffu16.to_be_bytes());
        let stopped = Song::parse(&stopped).unwrap();
        assert_eq!(stopped.playback_interval().unwrap(), (0, 13));
        assert_eq!(stopped.events(), song.events());
        assert!(stopped.loop_events().unwrap().is_empty());
        bytes[370..372].copy_from_slice(&7u16.to_be_bytes());
        assert!(Song::parse(&bytes).is_err());
        bytes[370..372].fill(0);
        bytes[280] = 16;
        assert!(Song::parse(&bytes).is_err());
        assert!(Song::parse(&[0; 20]).is_err());
    }

    #[test]
    fn loop_starts_at_selected_regions_without_replaying_setup_controls() {
        let events = [
            (0, pattern(Some(4), Some(100))),
            (0, command(138, 40)),
            (8, pattern(None, None)),
            (8, note(60, 100, 100)),
        ];
        let mut song = arrangement(140, 1, 2, 100, &[0, 8], &events);
        let events = song.loop_events().unwrap();
        assert_eq!(
            events.iter().map(|event| event.track).collect::<Vec<_>>(),
            [0, 1, 0, 1]
        );
        assert!(events.iter().all(|event| event.tick == 8));
        assert_eq!(events[0].kind, pattern(None, None));
        song.tracks[1].loop_region = None;
        song.tracks[1].end_tick = 8;
        assert_eq!(song.events().len(), 8);
        assert_eq!(song.playback_interval().unwrap(), (1, 100));
        assert!(
            song.loop_events()
                .unwrap()
                .iter()
                .all(|event| event.track == 0)
        );
    }

    #[test]
    #[ignore = "requires extracted retail arrangements; no audio playback"]
    fn song_census_preserves_terminal_events_and_shared_loop_boundaries() -> Result<()> {
        use crate::cook::{bank::Channel, compile};
        use crate::data::{EventKind as Cooked, Resources};
        use std::fs;

        let channel = Channel {
            volume: 127,
            pan: 64,
            ..Default::default()
        };
        let setup = setup(&[], channel);
        let resources = Resources {
            programs: Default::default(),
            samples: Default::default(),
        };
        let mut count = 0;
        let mut terminal_songs = 0;
        let root = sources();
        for path in fs::read_dir(root)? {
            let path = path?.path();
            if path.extension().and_then(|e| e.to_str()) != Some("song") {
                continue;
            }
            let name = path.file_name().unwrap().to_str().unwrap();
            let song = Song::parse(&fs::read(&path)?)?;
            let score = compile::score(&song, &setup, 0, |_, _, _| Ok(Vec::new()))?;
            score
                .validate(&resources)
                .with_context(|| name.to_owned())?;
            for events in [&score.first_events, &score.loop_events] {
                let terminal: Vec<_> = events
                    .iter()
                    .filter(|event| event.tick == score.end_tick)
                    .collect();
                match name {
                    "bgm_b005.song" | "bgm_t024.song" => {
                        let (end, channels) = if name == "bgm_b005.song" {
                            (49144, &[4, 5][..])
                        } else {
                            (28984, &[3][..])
                        };
                        resonance_content::observe!(name;
                            score.end_tick => end;
                            terminal.iter().map(|e| e.channel).collect::<Vec<_>>() => channels;
                            terminal.iter().all(|e| matches!(e.kind, Cooked::PitchBend { value: 8192 }));
                        );
                    }
                    "bgm_b012.song" => {
                        let track = song.tracks.iter().find(|track| track.id == 16).unwrap();
                        resonance_content::observe!(name;
                            score.end_tick => 62016;
                            terminal.len() => 1;
                            terminal[0].channel => 12;
                            matches!(terminal[0].kind, Cooked::Notes { length: 80, .. });
                            track.end_tick => 62008;
                            track.events.last().unwrap().kind => note(83, 90, 80);
                        );
                    }
                    _ => assert!(terminal.is_empty(), "unexpected boundary events in {name}"),
                }
            }
            terminal_songs += usize::from(
                score
                    .first_events
                    .last()
                    .is_some_and(|event| event.tick == score.end_tick),
            );
            count += 1;
        }
        assert_eq!(count, 118);
        assert_eq!(terminal_songs, 3);
        Ok(())
    }
}
