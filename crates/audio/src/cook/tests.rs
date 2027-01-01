//! Fixtures shared by bank decoding and arrangement binding.
use super::song::{Event, EventKind, Song, Track};
use super::{
    bank::{Bank, Channel, MusicGroup, Page},
    decode::programs,
    parameters::test_sustains,
};
use crate::data::{Command, Resources};
use anyhow::Result;
pub(super) fn test_bank<'a>(pool: &'a [u8], samples: &'a [u8]) -> Result<Bank<'a>> {
    const DESCRIPTOR: [u8; 32] = {
        let mut bytes = [0; 32];
        bytes
            .split_at_mut(4)
            .0
            .copy_from_slice(&u32::MAX.to_be_bytes());
        bytes
    };
    Bank::from_sections([&DESCRIPTOR, pool, samples, &[]])
}

pub(super) fn big_endian(words: impl IntoIterator<Item = u32>) -> Vec<u8> {
    words.into_iter().flat_map(u32::to_be_bytes).collect()
}

pub(super) fn sound_notes(
    bank: &Bank<'_>,
    id: u16,
    limits: Option<(u8, u8)>,
) -> Result<Vec<crate::data::Note>> {
    let sound = bank.sound(id)?;
    let (priority, max_voices) = limits.unwrap_or((sound.priority, sound.max_voices));
    let page = Page {
        object: sound.object,
        priority,
        max_voices,
    };
    super::instrument::resolve(bank, page, sound.key, sound.volume, sound.pan)
}

pub(super) type Instruction = (u32, u32);
pub(super) fn macro_pool(programs: &[(u16, &[Instruction])]) -> Vec<u8> {
    let mut words = vec![16, 0, 0, 0]; // Only the macro list has a head.
    for &(id, code) in programs {
        words.extend([8 + code.len() as u32 * 8, u32::from(id) << 16]);
        words.extend(code.iter().flat_map(|&(a, b)| [a, b]));
    }
    words.push(u32::MAX);
    big_endian(words)
}

/// Send a root through both the bank reader and dependency resolver.
pub(super) fn compile(id: u16, code: &[Instruction]) -> Result<Resources> {
    let pool = macro_pool(&[(id, code)]);
    programs(&test_bank(&pool, &[])?, [id], &test_sustains())
}

pub(super) fn sources() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../local/extracted-discs/disc1/files/S")
}

/// Compare compiler output to an author's editable program. Checking the typed
/// values also covers fields omitted from the wire format at their defaults.
#[track_caller]
pub(super) fn expect_program(commands: &[Command], document: serde_json::Value) {
    assert_eq!(commands, crate::fixtures::authored(document));
}

pub(super) fn note(key: u8, velocity: u8, length: u16) -> EventKind {
    EventKind::Note {
        key,
        velocity,
        length,
    }
}

pub(super) fn pattern(program: Option<u8>, volume: Option<u8>) -> EventKind {
    EventKind::Pattern { program, volume }
}

pub(super) fn command(command: u8, value: u8) -> EventKind {
    EventKind::Command { command, value }
}

/// Map authored program numbers to instrument IDs on all non-drum channels.
pub(super) fn setup(bindings: &[(u8, u16)], channel: Channel) -> MusicGroup {
    let normal = bindings
        .iter()
        .map(|&(program, object)| {
            let page = Page {
                object,
                priority: 64,
                max_voices: 8,
            };
            (program, page)
        })
        .collect();
    MusicGroup {
        id: 0,
        normal,
        drums: Default::default(),
        setups: [(0, [channel; 16])].into(),
    }
}

/// Identical tracks start on their own channels and loop at the last region.
pub(super) fn arrangement(
    bpm: u32,
    loop_start_tick: u32,
    tracks: u8,
    end_tick: u32,
    regions: &[u32],
    events: &[(u32, EventKind)],
) -> Song {
    let tracks = (0..tracks)
        .map(|id| Track {
            id,
            channel: id,
            end_tick,
            loop_region: Some(regions.len() as u16 - 1),
            regions: regions.to_vec(),
            events: events
                .iter()
                .map(|(tick, kind)| Event {
                    tick: *tick,
                    track: id,
                    channel: id,
                    kind: kind.clone(),
                })
                .collect(),
        })
        .collect();
    Song {
        initial_bpm_1024: bpm * 1024,
        loop_start_tick,
        tempos: vec![],
        tracks,
    }
}
