//! Checked SND readers adapted from the author's `tales-script-lang/src/snd.rs`.
//! Pool IDs are scoped by object type, as in the original linked tables.
use crate::cook::{dsp, read};
pub use crate::sample::Sample;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ObjectKind {
    Macro,
    Table,
    Keymap,
    Layer,
}

#[derive(Clone, Copy, Debug, Serialize, thiserror::Error)]
#[error("{kind:?} {id} is missing")]
pub struct MissingObject {
    pub kind: ObjectKind,
    pub id: u16,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Sound {
    pub object: u16,
    pub priority: u8,
    pub max_voices: u8,
    pub volume: u8,
    pub pan: u8,
    pub key: u8,
    pub volume_group: u8,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Page {
    pub object: u16,
    pub priority: u8,
    pub max_voices: u8,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Channel {
    pub program: u8,
    pub volume: u8,
    pub pan: u8,
    pub reverb: u8,
    pub chorus: u8,
}

#[derive(Serialize, Deserialize)]
pub struct MusicSetup {
    pub group: u16,
    pub normal: BTreeMap<u8, Page>,
    pub drums: BTreeMap<u8, Page>,
    pub channels: [Channel; 16],
}

impl MusicSetup {
    pub fn page(&self, channel: u8, program: u8) -> Option<Page> {
        if channel == 9 {
            &self.drums
        } else {
            &self.normal
        }
        .get(&program)
        .copied()
    }
}

/// A table can be read beyond its declared row, but never beyond its own pool.
/// Keep the row and its backing bytes together when inheriting resident objects.
#[derive(Clone, Copy)]
struct Object<'a> {
    pool: &'a [u8],
    size: usize,
}

impl<'a> Object<'a> {
    fn bytes(self) -> &'a [u8] {
        &self.pool[..self.size]
    }
}

#[cfg_attr(test, derive(Default))]
pub struct Bank<'a> {
    sections: [&'a [u8]; 4],
    sample_banks: Vec<[&'a [u8]; 2]>,
    objects: [BTreeMap<u16, Object<'a>>; 4],
    sounds: BTreeMap<u16, Sound>,
    music_groups: BTreeMap<u16, usize>,
}

impl<'a> Bank<'a> {
    pub fn parse(data: &'a [u8]) -> Result<Self> {
        ensure!(read::u32(data, 0)? == 4, "expected four SND sections");
        let mut sections = [&[][..]; 4];
        let mut ranges = Vec::new();
        for (index, section) in sections.iter_mut().enumerate() {
            let start = read::u32(data, 4 + index * 8)? as usize;
            let size = read::u32(data, 8 + index * 8)? as usize;
            // Some archive bank descriptors omit the pool; their public IDs
            // still exist, but instruments require separately loaded tables.
            if index == 1 && start == 0 && size == 0 {
                continue;
            }
            *section = read::slice(data, start, size)?;
            let end = start + size;
            ensure!(start >= 36 && size > 0, "invalid SND section {index}");
            ensure!(
                !ranges.iter().any(|&(a, b)| start < b && end > a),
                "overlapping SND sections"
            );
            ranges.push((start, end));
        }
        Self::from_sections(sections)
    }

    /// The same bank tables can be embedded separately from their PCM payload.
    pub fn from_sections(sections: [&'a [u8]; 4]) -> Result<Self> {
        let mut objects: [BTreeMap<u16, Object<'a>>; 4] = Default::default();
        for (kind, table) in objects.iter_mut().enumerate() {
            if sections[1].is_empty() {
                break;
            }
            let mut at = read::u32(sections[1], kind * 4)? as usize;
            // An unused list has a zero head. Its descriptor registers no IDs;
            // following zero would misread this directory and the macro list.
            if at == 0 {
                continue;
            }
            loop {
                let stride = read::u32(sections[1], at)?;
                if stride == u32::MAX {
                    break;
                }
                ensure!(stride >= 8, "invalid SND pool stride");
                let object = read::slice(sections[1], at, stride as usize)?;
                let id = read::u16(object, 4)?;
                let entry = Object {
                    pool: &sections[1][at + 8..],
                    size: object.len() - 8,
                };
                ensure!(
                    table.insert(id, entry).is_none(),
                    "duplicate pool ID {id} in kind {kind}"
                );
                at += stride as usize;
            }
        }
        let mut sounds = BTreeMap::new();
        let mut music_groups = BTreeMap::new();
        let mut seen = BTreeSet::new();
        let mut at = 0;
        loop {
            ensure!(seen.insert(at), "cyclic SND descriptor chain");
            let next = read::u32(sections[0], at)?;
            if next == u32::MAX && at != 0 {
                break;
            }
            let descriptor = read::slice(sections[0], at, 32)?;
            if read::u16(descriptor, 6)? == 0 {
                let id = read::u16(descriptor, 4)?;
                ensure!(
                    music_groups.insert(id, at).is_none(),
                    "duplicate music group {id}"
                );
            }
            if read::u16(descriptor, 6)? == 1 {
                let extra = read::u32(descriptor, 28)? as usize;
                let count = usize::from(read::u16(sections[0], extra)?);
                let records = read::slice(sections[0], extra + 4, count * 10)?;
                for record in records.as_chunks::<10>().0 {
                    let id = read::u16(record, 0)?;
                    let sound = Sound {
                        object: read::u16(record, 2)?,
                        priority: record[5],
                        max_voices: record[4],
                        volume: record[6],
                        pan: record[7],
                        key: record[8],
                        volume_group: record[9],
                    };
                    ensure!(
                        sound.volume <= 127 && sound.pan <= 127 && sound.key <= 127,
                        "invalid sound controls for {id}"
                    );
                    ensure!(
                        sounds.insert(id, sound).is_none(),
                        "ambiguous public sound ID {id}"
                    );
                }
            }
            if next == u32::MAX {
                break;
            }
            at = next as usize;
        }
        Ok(Self {
            sections,
            sample_banks: Vec::new(),
            objects,
            sounds,
            music_groups,
        })
    }

    pub fn sound(&self, id: u16) -> Result<Sound> {
        self.sounds
            .get(&id)
            .copied()
            .with_context(|| format!("sound {id} is missing"))
    }

    pub fn group(&self) -> Result<u16> {
        read::u16(self.sections[0], 4)
    }

    pub fn with_sample_payload(mut self, payload: &'a [u8]) -> Self {
        self.sections[3] = payload;
        self
    }

    pub fn music_setups(&self) -> Result<BTreeMap<u16, BTreeMap<u16, MusicSetup>>> {
        self.music_groups
            .iter()
            .map(|(&group, &at)| {
                let mut cursor = read::u32(self.sections[0], at + 36)? as usize;
                let mut setups = BTreeMap::new();
                loop {
                    let id = read::u16(self.sections[0], cursor)?;
                    if id == u16::MAX {
                        break;
                    }
                    ensure!(
                        setups.insert(id, self.music_setup(group, id)?).is_none(),
                        "duplicate music setup {id}"
                    );
                    cursor += 84;
                }
                Ok((group, setups))
            })
            .collect()
    }

    pub fn sound_ids(&self) -> impl Iterator<Item = u16> + '_ {
        self.sounds.keys().copied()
    }

    pub fn object_ids(&self, kind: ObjectKind) -> impl Iterator<Item = u16> + '_ {
        self.objects[kind as usize].keys().copied()
    }

    /// Local source IDs only; inventory does not decode sample payloads.
    pub fn sample_ids(&self) -> Result<BTreeSet<u16>> {
        let mut ids = BTreeSet::new();
        let mut at = 0;
        while read::u32(self.sections[2], at)? != u32::MAX {
            let entry = read::slice(self.sections[2], at, 32)?;
            ensure!(ids.insert(read::u16(entry, 0)?), "duplicate sample ID");
            at += 32;
        }
        Ok(ids)
    }

    /// Event sound banks can reference envelope tables from the resident common
    /// bank. Resolve those references offline, retaining local overrides.
    pub fn inherit_tables(&mut self, common: &Bank<'a>) {
        self.inherit_kind(common, ObjectKind::Table as usize);
    }

    fn inherit_kind(&mut self, resident: &Bank<'a>, kind: usize) {
        for (&id, &object) in &resident.objects[kind] {
            self.objects[kind].entry(id).or_insert(object);
        }
    }

    /// Loaded instrument pools share their numeric namespace. Preserve local
    /// overrides when adding the resident common and instrument banks.
    pub fn inherit_objects(&mut self, resident: &Bank<'a>) {
        for kind in 0..self.objects.len() {
            self.inherit_kind(resident, kind);
        }
    }

    /// Some physical banks omit their pool. Recover only definitions that are
    /// identical across every available provider; conflicting IDs stay missing.
    pub fn inherit_unique_objects(&mut self, residents: &[Bank<'a>]) {
        for kind in 0..self.objects.len() {
            let local: BTreeSet<_> = self.objects[kind].keys().copied().collect();
            let mut ambiguous = BTreeSet::new();
            for resident in residents {
                for (&id, &object) in &resident.objects[kind] {
                    if local.contains(&id) {
                        continue;
                    }
                    if self.objects[kind].get(&id).is_some_and(|old| {
                        old.bytes() != object.bytes()
                            || (kind == ObjectKind::Table as usize
                                && old.pool.get(..128) != object.pool.get(..128))
                    }) {
                        ambiguous.insert(id);
                    } else {
                        self.objects[kind].insert(id, object);
                    }
                }
            }
            for id in ambiguous {
                self.objects[kind].remove(&id);
            }
        }
    }

    /// Resident common and instrument samples are visible to event macros too.
    /// Keep each directory paired with its own payload and retain local IDs.
    pub fn inherit_samples(&mut self, resident: &Bank<'a>) {
        self.sample_banks
            .push([resident.sections[2], resident.sections[3]]);
        self.sample_banks.extend_from_slice(&resident.sample_banks);
    }

    pub fn object(&self, kind: ObjectKind, id: u16) -> Result<&'a [u8]> {
        Ok(self.entry(kind, id)?.bytes())
    }

    fn entry(&self, kind: ObjectKind, id: u16) -> Result<Object<'a>> {
        self.objects[kind as usize]
            .get(&id)
            .copied()
            .ok_or_else(|| MissingObject { kind, id }.into())
    }

    /// Pitch envelopes read twenty bytes from a table pointer even when the
    /// authored row is shorter. Resolve that layout here, bounded by the pool;
    /// only the decoded envelope parameters enter cooked assets.
    pub fn pitch_envelope(&self, id: u16) -> Result<&'a [u8]> {
        self.table_window(id, 20)
            .with_context(|| format!("pitch envelope {id} exceeds its source pool"))
    }

    /// Curves consume 128 adjacent values even when the named object is an
    /// envelope row. Preserve those authored lookups, bounded by its own pool.
    pub fn volume_curve(&self, id: u16) -> Result<&'a [u8]> {
        self.table_window(id, 128)
            .with_context(|| format!("volume curve {id} exceeds its source pool"))
    }

    fn table_window(&self, id: u16, length: usize) -> Result<&'a [u8]> {
        read::slice(self.entry(ObjectKind::Table, id)?.pool, 0, length)
    }

    /// Resolve a music group and setup into program pages and sixteen channel states.
    pub fn music_setup(&self, group: u16, setup: u16) -> Result<MusicSetup> {
        let at = *self
            .music_groups
            .get(&group)
            .with_context(|| format!("music group {group} is missing"))?;
        let project = self.sections[0];
        let descriptor = read::slice(project, at, 40)?;
        let pages = |at| -> Result<BTreeMap<u8, Page>> {
            let mut at = at;
            let mut result = BTreeMap::new();
            loop {
                let entry = read::slice(project, at, 6)?;
                let program = entry[4];
                if program == 255 {
                    break;
                }
                ensure!(program < 128, "invalid instrument program");
                let page = Page {
                    object: read::u16(entry, 0)?,
                    priority: entry[2],
                    max_voices: entry[3],
                };
                ensure!(
                    result.insert(program, page).is_none(),
                    "duplicate instrument program {program}"
                );
                at += 6;
            }
            Ok(result)
        };
        let normal = pages(read::u32(descriptor, 28)? as usize)?;
        let drums = pages(read::u32(descriptor, 32)? as usize)?;
        let mut at = read::u32(descriptor, 36)? as usize;
        let record = loop {
            let id = read::u16(project, at)?;
            ensure!(
                id != u16::MAX,
                "music setup {setup} is missing in group {group}"
            );
            let record = read::slice(project, at, 84)?;
            if id == setup {
                break record;
            }
            at += 84;
        };
        let mut channels = [Channel::default(); 16];
        for (channel, bytes) in channels.iter_mut().zip(record[4..].as_chunks::<5>().0) {
            ensure!(
                bytes.iter().all(|v| *v <= 127),
                "invalid music setup control"
            );
            *channel = Channel {
                program: bytes[0],
                volume: bytes[1],
                pan: bytes[2],
                reverb: bytes[3],
                chorus: bytes[4],
            };
        }
        Ok(MusicSetup {
            group,
            normal,
            drums,
            channels,
        })
    }

    fn sample_entry(&self, id: u16) -> Result<(&'a [u8], &'a [u8], &'a [u8])> {
        for [directory, payload] in std::iter::once([self.sections[2], self.sections[3]])
            .chain(self.sample_banks.iter().copied())
        {
            let mut at = 0;
            while read::u32(directory, at)? != u32::MAX {
                let entry = read::slice(directory, at, 32)?;
                if read::u16(entry, 0)? == id {
                    return Ok((directory, payload, entry));
                }
                at += 32;
            }
        }
        anyhow::bail!("sample {id} is missing")
    }

    pub fn sample_frames(&self, id: u16) -> Result<u32> {
        Ok(read::u32(self.sample_entry(id)?.2, 16)? & 0x00ff_ffff)
    }

    pub fn sample_format(&self, id: u16) -> Result<u8> {
        Ok((read::u32(self.sample_entry(id)?.2, 16)? >> 24) as u8)
    }

    pub fn sample(&self, id: u16) -> Result<Sample> {
        let (directory, payload, entry) = self.sample_entry(id)?;
        let format_count = read::u32(entry, 16)?;
        ensure!(format_count >> 24 == 0, "sample {id}: unsupported encoding");
        let count = format_count & 0x00ff_ffff;
        let metadata = read::slice(directory, read::u32(entry, 28)? as usize, 40)?;
        let mut coefficients = [[0i16; 2]; 8];
        for (index, pair) in coefficients.iter_mut().enumerate() {
            pair[0] = read::u16(metadata, 8 + index * 4)? as i16;
            pair[1] = read::u16(metadata, 10 + index * 4)? as i16;
        }
        let payload = read::slice(
            payload,
            read::u32(entry, 4)? as usize,
            dsp::encoded_size(count),
        )?;
        let rate_key = read::u32(entry, 12)?;
        let loop_start = read::u32(entry, 20)?;
        let loop_length = read::u32(entry, 24)?;
        ensure!(
            u64::from(loop_start) + u64::from(loop_length) <= u64::from(count),
            "sample loop exceeds payload"
        );
        Ok(Sample {
            key: (rate_key >> 24) as u8,
            rate: rate_key as u16,
            loop_start,
            loop_length,
            pcm: dsp::decode_range(
                payload,
                0..count,
                coefficients,
                dsp::State {
                    predictor_scale: metadata[2],
                    history: [0; 2],
                },
            )?,
            loop_pcm: if loop_length != 0 {
                dsp::decode_range(
                    payload,
                    loop_start..loop_start + loop_length,
                    coefficients,
                    dsp::State {
                        predictor_scale: metadata[3],
                        history: [
                            read::u16(metadata, 6)? as i16,
                            read::u16(metadata, 4)? as i16,
                        ],
                    },
                )?
            } else {
                Vec::new()
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cook::parameters::test_sustains as sustains;

    use crate::{
        cook::tests::{compile, expect_program, sources},
        data::{Command, Note},
    };
    use serde_json::json;

    /// Macro 88 and table 88 occupy distinct namespaces. Point both unused
    /// lists at the last sentinel and keep the sample directory outside the pool.
    fn fixture(table: &[u32], following: &[u32], padding: u32) -> Vec<u8> {
        let row = 8 + 4 * table.len() as u32;
        let end = 32 + row + 4 * following.len() as u32;
        let directory = 68 + end + padding;
        let mut words = vec![
            4,
            36,
            32,
            68,
            end + padding,
            directory,
            4,
            directory + 4,
            20,
            u32::MAX,
        ];
        words.resize(17, 0);
        words.extend([
            16,
            32,
            end - 4,
            end - 4,
            12,
            88 << 16,
            0x1234,
            u32::MAX,
            row,
            88 << 16,
        ]);
        words.extend(table);
        words.extend(following);
        let mut bytes = words
            .into_iter()
            .flat_map(u32::to_be_bytes)
            .collect::<Vec<_>>();
        bytes.extend((0..padding).map(|i| i as u8));
        bytes.extend(u32::MAX.to_be_bytes());
        bytes.extend([0; 20]);
        bytes
    }

    #[test]
    fn preserves_pool_namespaces_and_rejects_bad_ranges() {
        let mut bytes = fixture(&[], &[u32::MAX; 2], 0);
        let bank = Bank::parse(&bytes).unwrap();
        assert_eq!(
            bank.object(ObjectKind::Macro, 88).unwrap(),
            0x1234u32.to_be_bytes()
        );
        assert!(bank.object(ObjectKind::Table, 88).unwrap().is_empty());
        assert!(bank.pitch_envelope(88).is_err());
        assert!(Bank::parse(&bytes[..139]).is_err());
        bytes[12..16].copy_from_slice(&36u32.to_be_bytes());
        assert!(Bank::parse(&bytes).is_err());
    }

    #[test]
    fn zero_heads_do_not_alias_the_directory_and_macro_records() {
        let mut bytes = fixture(&[], &[u32::MAX; 2], 0);
        bytes[72..84].fill(0);
        let bank = Bank::parse(&bytes).unwrap();
        assert_eq!(bank.object_ids(ObjectKind::Macro).collect::<Vec<_>>(), [88]);
        for kind in [ObjectKind::Table, ObjectKind::Keymap, ObjectKind::Layer] {
            assert_eq!(bank.object_ids(kind).count(), 0);
            assert!(bank.object(kind, 0).is_err());
            assert!(bank.object(kind, 88).is_err());
        }
        assert!(bank.volume_curve(88).is_err());
    }

    #[test]
    fn pitch_envelope_resolves_its_full_read_without_crossing_the_pool() {
        // A short table followed by another record. The pitch consumer reads
        // twenty bytes, whereas ordinary table lookup keeps the declared size.
        let bytes = fixture(
            &[0xa703d308, 0x0000c800],
            &[12, 89 << 16, 0x01020304, u32::MAX],
            0,
        );
        let bank = Bank::parse(&bytes).unwrap();
        assert_eq!(bank.object(ObjectKind::Table, 88).unwrap().len(), 8);
        let data = bank.pitch_envelope(88).unwrap();
        assert_eq!(data, &bytes[108..128]);
        let envelope = crate::cook::parameters::timing(data).unwrap();
        assert_eq!(envelope.release_ms, 3072);
        assert_eq!(envelope.attack_velocity_scale, 89 << 8);
        assert!(bank.pitch_envelope(89).is_err());
    }

    #[test]
    fn volume_curve_reads_following_records_but_never_leaves_its_pool() {
        let mut bytes = fixture(&[0xb80b8813, 0x9909f401], &[u32::MAX], 132);
        let bank = Bank::parse(&bytes).unwrap();
        assert_eq!(bank.object(ObjectKind::Table, 88).unwrap().len(), 8);
        assert_eq!(bank.volume_curve(88).unwrap(), &bytes[108..236]);
        let mut inherited = Bank::default();
        inherited.inherit_tables(&bank);
        assert_eq!(inherited.volume_curve(88).unwrap(), &bytes[108..236]);
        // Rows match, but the data consumed beyond the declared row differs.
        let mut other = bytes.clone();
        other[130] ^= 1;
        let mut recovered = Bank::default();
        recovered.inherit_unique_objects(&[bank, Bank::parse(&other).unwrap()]);
        assert!(recovered.volume_curve(88).is_err());
        assert!(recovered.object(ObjectKind::Macro, 88).is_ok());
        bytes[16..20].copy_from_slice(&64u32.to_be_bytes());
        assert!(Bank::parse(&bytes).unwrap().volume_curve(88).is_err());
    }

    #[test]
    fn variable_selectors_preserve_mixer_targets() {
        for (opcode, target) in [
            (0x46, "post_auxiliary_a"),
            (0x47, "surround_pan"),
            (0x4a, "pre_auxiliary_a"),
            (0x4b, "pre_auxiliary_b"),
            (0x4c, "post_auxiliary_b"),
        ] {
            expect_program(
                &[first(0x1e00 | opcode, 0x100).unwrap()],
                json!([{
                    "operation":"select_control","target":target,"source":{"constant":0},"scale":0
                }]),
            );
        }
    }

    impl<'a> Bank<'a> {
        fn insert(&mut self, kind: ObjectKind, id: u16, bytes: &'a [u8]) {
            self.objects[kind as usize].insert(
                id,
                Object {
                    pool: bytes,
                    size: bytes.len(),
                },
            );
        }

        fn voices(&self, object: u16, priority: u8, velocity: u8) -> Result<Vec<Note>> {
            let page = Page {
                object,
                priority,
                max_voices: 8,
            };
            crate::cook::instrument::resolve(self, page, 60, velocity, 64)
        }
    }

    fn first(a: u32, b: u32) -> Result<Command> {
        Ok(compile(436, &[(a, b), (0, 0)])?.programs[&436][0])
    }

    #[test]
    fn beat_wait_and_second_sweep_preserve_operands_and_reject_unimplemented_modes() {
        let cases = [
            (
                0x01000104,
                0x01800000,
                json!({"operation":"beat_wait","ticks":384,"key_off":true,"sample_end":true}),
            ),
            (
                0x01000104,
                0xffff0000,
                json!({"operation":"beat_wait","key_off":true,"sample_end":true}),
            ),
            (
                4,
                0x01800101,
                json!({"operation":"wait","milliseconds":384,"from_start":true}),
            ),
            (
                0xfc18021e,
                0x000a0100,
                json!({"operation":"pitch_sweep","slot":"second","step_hz":-1000,"period":2,"wait_ms":10}),
            ),
        ];
        for (a, b, expected) in cases {
            expect_program(&[first(a, b).unwrap()], json!([expected]));
        }
        for upper in [0, 2000, 65535] {
            expect_program(
                &[first(0x00010107, upper << 16).unwrap()],
                json!([{
                    "operation":"random_wait","upper_ms":upper,"key_off":true
                }]),
            );
        }
        // Resident cue288 disables vibrato with an ignored negative depth byte.
        for b in [0, 0x100] {
            expect_program(
                &[first(0x0000fe1c, b).unwrap()],
                json!([{
                    "operation":"vibrato","period_ms":0,"depth_8":0
                }]),
            );
        }
        for (a, b) in [
            (0x00010004, 0x01800000),
            (0x00010007, 0x01800001),
            (4, 0x01800001),
            (0x1e, 0x000a0000),
            (0x0000011c, 0x00640000),
        ] {
            assert!(first(a, b).is_err(), "unsupported macro {a:08x} {b:08x}");
        }
    }

    #[test]
    fn resident_samples_keep_their_own_payload_and_local_ids_take_priority() {
        fn directory(records: &[(u16, u32)]) -> Vec<u8> {
            let metadata = records.len() * 32 + 4;
            let mut bytes = vec![0; metadata + 40];
            for (index, &(id, offset)) in records.iter().enumerate() {
                let row = &mut bytes[index * 32..][..32];
                row[..2].copy_from_slice(&id.to_be_bytes());
                row[4..8].copy_from_slice(&offset.to_be_bytes());
                row[12..16].copy_from_slice(&((60u32 << 24) | 32000).to_be_bytes());
                row[16..20].copy_from_slice(&14u32.to_be_bytes());
                row[28..32].copy_from_slice(&(metadata as u32).to_be_bytes());
            }
            bytes[metadata - 4..metadata].copy_from_slice(&u32::MAX.to_be_bytes());
            bytes
        }
        let local_directory = directory(&[(7, 0)]);
        let resident_directory = directory(&[(7, 0), (9, 8)]);
        let local_payload = [0, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11];
        let resident_payload = [
            0, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
            0xff,
        ];
        let make = |directory, payload| Bank {
            sections: [&[], &[], directory, payload],
            ..Default::default()
        };
        let mut local = make(&local_directory, &local_payload);
        let resident = make(&resident_directory, &resident_payload);
        assert!(local.sample(9).is_err());
        local.inherit_samples(&resident);
        assert_eq!(local.sample(7).unwrap().pcm, vec![1; 14]);
        let inherited = local.sample(9).unwrap();
        assert_eq!((inherited.key, inherited.rate), (60, 32000));
        assert_eq!(inherited.pcm, vec![-1; 14]);
        assert!(local.sample(10).is_err());
    }

    #[test]
    #[ignore = "requires locally extracted GQSEAF sound banks; no audio device"]
    fn event_cue_425_uses_the_resident_common_sample() {
        let root = sources();
        let common_bytes = std::fs::read(root.join("se.snd")).unwrap();
        let instrument_bytes = std::fs::read(root.join("inst.snd")).unwrap();
        let event_bytes = std::fs::read(root.join("se_ev00.snd")).unwrap();
        let common = Bank::parse(&common_bytes).unwrap();
        let instruments = Bank::parse(&instrument_bytes).unwrap();
        let mut event = Bank::parse(&event_bytes).unwrap();
        event.inherit_tables(&common);
        event.inherit_tables(&instruments);
        event.inherit_samples(&instruments);
        let sound = event.sound(425).unwrap();
        let layers = crate::cook::instrument::resolve(
            &event,
            Page {
                object: sound.object,
                priority: 64,
                max_voices: 255,
            },
            sound.key,
            sound.volume,
            sound.pan,
        )
        .unwrap();
        let roots = || layers.iter().map(|layer| layer.macro_id);
        let error = crate::cook::compile::programs(&event, roots(), &sustains())
            .err()
            .unwrap();
        assert!(format!("{error:#}").contains("sample 135 is missing"));

        event.inherit_samples(&common);
        let resources = crate::cook::compile::programs(&event, roots(), &sustains()).unwrap();
        let actual = &resources.samples[&135];
        let expected = common.sample(135).unwrap();
        assert_eq!(event.sample_format(135).unwrap(), 0);
        for mode in [0, 1, 2, 255] {
            let operation = crate::cook::decode::command(
                &event,
                mode << 24 | 135 << 8 | 0x10,
                u32::MAX,
                &sustains(),
            )
            .unwrap();
            assert!(matches!(
                operation,
                crate::data::Command::StartSample { sample: 135 }
            ));
        }
        assert_eq!((actual.key, actual.rate), (expected.key, expected.rate));
        assert_eq!(
            (actual.loop_start, actual.loop_length),
            (expected.loop_start, expected.loop_length)
        );
        assert_eq!(actual.pcm, expected.pcm);
        assert_eq!(actual.loop_pcm, expected.loop_pcm);
        assert!(actual.pcm.iter().any(|&sample| sample != 0));
    }

    #[test]
    fn music_pages_and_sixteen_channel_setup_are_bounded() {
        let mut project = vec![0; 150];
        project[..4].copy_from_slice(&u32::MAX.to_be_bytes());
        for (at, value) in [(28, 40u32), (32, 52), (36, 64)] {
            project[at..at + 4].copy_from_slice(&value.to_be_bytes());
        }
        project[40..52].copy_from_slice(&[0, 7, 10, 8, 31, 0, 255, 255, 0, 0, 255, 0]);
        project[52..64].copy_from_slice(&[0, 8, 20, 4, 0, 0, 255, 255, 0, 0, 255, 0]);
        project[64..66].copy_from_slice(&1u16.to_be_bytes());
        for channel in project[68..148].as_chunks_mut::<5>().0 {
            channel.copy_from_slice(&[31, 127, 64, 25, 0]);
        }
        project[148..150].copy_from_slice(&u16::MAX.to_be_bytes());
        let bank = Bank::from_sections([&project, &[], &[], &[]]).unwrap();
        let setup = bank.music_setup(0, 1).unwrap();
        assert_eq!(setup.page(0, 31).unwrap().object, 7);
        assert_eq!(setup.page(9, 0).unwrap().object, 8);
        assert!(setup.page(0, 0).is_none());
        assert!(
            setup
                .channels
                .iter()
                .all(|c| (c.program, c.volume, c.pan, c.reverb, c.chorus) == (31, 127, 64, 25, 0))
        );
        assert!(bank.music_setup(0, 2).is_err());
        assert!(bank.music_setup(1, 1).is_err());
        drop(bank);
        project[69] = 128;
        let bank = Bank::from_sections([&project, &[], &[], &[]]).unwrap();
        assert!(bank.music_setup(0, 1).is_err());
    }

    #[test]
    fn layered_instruments_transform_controls_and_reject_cycles() {
        let mut layers = vec![0, 0, 0, 2];
        layers.extend([0, 1, 0, 127, 192, 64, 0, 10, 127, 0, 0, 0]);
        layers.extend([0, 2, 0, 127, 127, 127, 255, 236, 0, 0, 0, 0]);
        let first_keymap = [0x40, 1, 2, 64, 0, 5, 0, 0].repeat(128);
        let second_keymap = [0, 1, 253, 64, 255, 246, 0, 0].repeat(128);
        let cyclic_keymap = [0x40, 0, 0, 64, 0, 0, 0, 0].repeat(128);
        let mut bank = Bank::default();
        bank.insert(ObjectKind::Macro, 1, &[0; 8]);
        bank.insert(ObjectKind::Macro, 2, &[0; 8]);
        bank.insert(ObjectKind::Layer, 0x8000, &layers);
        let voices = bank.voices(0x8000, 100, 100).unwrap();
        let layers: Vec<_> = voices
            .iter()
            .map(|v| (v.macro_id, v.key, v.velocity, v.pan, v.priority))
            .collect();
        assert_eq!(layers, [(1, 0, 50, 127, 110), (2, 127, 100, 0, 90)]);
        bank.insert(ObjectKind::Keymap, 0x4000, &first_keymap);
        bank.insert(ObjectKind::Keymap, 0x4001, &second_keymap);
        let voices = bank.voices(0x4000, 100, 100).unwrap();
        let keys: Vec<_> = voices
            .iter()
            .map(|v| (v.macro_id, v.key, v.priority))
            .collect();
        assert_eq!(keys, [(1, 59, 95)]);
        bank.insert(ObjectKind::Keymap, 0x4001, &cyclic_keymap);
        assert!(bank.voices(0x4000, 100, 100).is_err());
        let cycle = [0, 0, 0, 1, 128, 1, 0, 127, 0, 127, 0, 0, 64, 0, 0, 0];
        bank.insert(ObjectKind::Layer, 0x8001, &cycle);
        assert!(bank.voices(0x8001, 100, 100).is_err());
    }

    #[test]
    fn layered_instruments_saturate_priority_monotonically() {
        for (delta, expected) in [
            (i16::MIN, 0),
            (-201, 0),
            (-200, 0),
            (-1, 199),
            (0, 200),
            (1, 201),
            (55, 255),
            (56, 255),
            (i16::MAX, 255),
        ] {
            let mut keymap = [0, 1, 0, 64, 0, 0, 0, 0].repeat(128);
            keymap[60 * 8 + 4..60 * 8 + 6].copy_from_slice(&delta.to_be_bytes());
            let mut layer = [0, 0, 0, 1, 0, 1, 0, 127, 0, 127, 0, 0, 64, 0, 0, 0];
            layer[10..12].copy_from_slice(&delta.to_be_bytes());
            let mut bank = Bank::default();
            bank.insert(ObjectKind::Macro, 1, &[0; 8]);
            bank.insert(ObjectKind::Keymap, 0x4000, &keymap);
            bank.insert(ObjectKind::Layer, 0x8000, &layer);
            for object in [0x4000, 0x8000] {
                let voices = bank.voices(object, 200, 100).unwrap();
                assert_eq!(
                    voices[0].priority, expected,
                    "object {object:#x}, delta {delta}"
                );
            }
        }
    }

    #[test]
    fn layered_instruments_saturate_velocity_without_wrapping() {
        let layer = [0, 0, 0, 1, 0, 1, 0, 127, 0, 255, 0, 0, 64, 0, 0, 0];
        let nested = [0, 0, 0, 1, 128, 0, 0, 127, 0, 255, 0, 0, 64, 0, 0, 0];
        let mut bank = Bank::default();
        bank.insert(ObjectKind::Macro, 1, &[0; 8]);
        bank.insert(ObjectKind::Layer, 0x8000, &layer);
        bank.insert(ObjectKind::Layer, 0x8001, &nested);
        for (object, expected) in [
            (0x8000, [0, 2, 64, 127, 127, 127]),
            (0x8001, [0, 4, 127, 127, 127, 127]),
        ] {
            let velocities = [0, 1, 32, 64, 100, 127].map(|velocity| {
                let voices = bank.voices(object, 100, velocity).unwrap();
                assert_eq!(voices.len(), 1);
                voices[0].velocity
            });
            assert_eq!(velocities, expected);
        }
    }
}
