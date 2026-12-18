//! GameCube voice archives directly into named FLACs and silence clocks.
//! Skit voices are authored as silence, so their headers suffice for timing.
mod skit;

use crate::{dol, output, text};
use anyhow::{Context, Result, ensure};
use resonance_content::field_audio::{
    document::SPEECH,
    speech::{Clock, Source},
};
use resonance_content::{resources::NativeBindings, sound};
use serde::Deserialize;
type Mappings = BTreeMap<u32, sound::Key>;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

const DIRECTORY: u32 = 0x802a30a0;
const ARCHIVES: [(&str, &str); 3] = [
    ("cv/cht_common.afs", "cht_common.afs"),
    ("cv/cht_disc_1.afs", "cht_disc_1.afs"),
    ("cv/cht_disc_2.afs", "cht_disc_2.afs"),
];
const WORLD_SPEAKERS: [&str; 9] = [
    "lloyd", "sheena", "raine", "sheena", "sheena", "genis", "sheena", "lloyd", "genis",
];

#[derive(Deserialize)]
struct Scene {
    name: String,
    #[serde(default)]
    fields: Vec<u32>,
    #[serde(default)]
    speakers: BTreeMap<String, String>,
    #[serde(default)]
    silent: BTreeMap<String, String>,
    #[serde(default)]
    aliases: BTreeMap<String, String>,
}

struct Member {
    name: String,
    offset: u64,
    size: usize,
}

fn afs_index(file: &mut fs::File) -> Result<Vec<Member>> {
    let length = file.metadata()?.len();
    file.seek(SeekFrom::Start(0))?;
    let mut header = [0; 8];
    file.read_exact(&mut header)?;
    ensure!(&header[..4] == b"AFS\0", "invalid speech AFS header");
    let count = u32::from_le_bytes(header[4..8].try_into()?) as usize;
    ensure!((1..=65536).contains(&count), "invalid speech AFS count");
    let mut table = vec![0; count * 8 + 8];
    file.read_exact(&mut table)?;
    let word = |at: usize| -> Result<usize> {
        Ok(u32::from_le_bytes(table[at..at + 4].try_into()?) as usize)
    };
    let names_at = word(count * 8)?;
    let names_size = word(count * 8 + 4)?;
    ensure!(
        names_at >= 16 + count * 8
            && names_size >= count * 48
            && (names_at as u64) + (names_size as u64) <= length,
        "invalid speech AFS names"
    );
    file.seek(SeekFrom::Start(names_at as u64))?;
    let mut names = vec![0; count * 48];
    file.read_exact(&mut names)?;
    let mut members = Vec::with_capacity(count);
    for member in 0..count {
        let offset = word(member * 8)?;
        let size = word(member * 8 + 4)?;
        ensure!(
            offset >= 16 + count * 8 && size >= 20 && (offset as u64) + (size as u64) <= length,
            "invalid speech AFS member {member}"
        );
        let name = &names[member * 48..member * 48 + 32];
        let end = name
            .iter()
            .position(|&byte| byte == 0)
            .context("unterminated speech name")?;
        let name = std::str::from_utf8(&name[..end])?.to_owned();
        members.push(Member {
            name,
            offset: offset as u64,
            size,
        });
    }
    Ok(members)
}

fn read_member(file: &mut fs::File, member: &Member) -> Result<Vec<u8>> {
    ensure!(
        member.size <= 128 * 1024 * 1024,
        "speech member is too large"
    );
    file.seek(SeekFrom::Start(member.offset))?;
    let mut bytes = vec![0; member.size];
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn archive_bases(exe: &[u8]) -> Result<BTreeMap<String, u32>> {
    let mut found = BTreeMap::new();
    for row in dol::slice(exe, DIRECTORY, 18 * 12)?.as_chunks::<12>().0 {
        let pointer = dol::u32(row, 0)?;
        if pointer == 0 {
            break;
        }
        let source = text::string(exe, pointer)?.to_ascii_lowercase();
        if ARCHIVES.iter().any(|(name, _)| *name == source) {
            let base = dol::u32(row, 4)?;
            ensure!(base & 0xffff == 0, "unaligned skit voice base");
            ensure!(
                found.insert(source, base).is_none(),
                "duplicate skit voice archive"
            );
        }
    }
    ensure!(found.len() == ARCHIVES.len(), "missing skit voice archive");
    Ok(found)
}

/// Return only the skit entries for the single shared speech mapping. The
/// caller merges these with event, battle and world speech before publication.
pub fn skit_mappings(root: &Path, library: &Path, selected: Option<u32>) -> Result<Mappings> {
    let exe = fs::read(root.join("disc1/sys/main.dol"))?;
    let bases = archive_bases(&exe)?;
    // AFS group numbers and DOL skit IDs are independent. This index lets a
    // focused import read just the package that supplies its subtitle speakers.
    let groups = serde_json::from_str(include_str!("skit-voice-groups.json"))?;
    let packages = crate::skit_assets::package_paths(root, &exe)?;
    let mut mappings = BTreeMap::new();
    for (source, filename) in ARCHIVES {
        let base = bases[source];
        if selected.is_some_and(|id| id & 0xffff0000 != base) {
            continue;
        }
        let path = root.join("disc1/files/CV").join(filename);
        let mut file = fs::File::open(&path)
            .with_context(|| format!("missing GameCube skit archive {filename}"))?;
        let members = afs_index(&mut file)?;
        for (id, entry, name) in skit::archive_lines(&members, base, selected, &groups, &packages)?
        {
            file.seek(SeekFrom::Start(entry.offset))?;
            let mut stream = [0; 20];
            file.read_exact(&mut stream)?;
            ensure!(
                stream[..2] == [0x80, 0] && matches!(stream[4], 0x10 | 0x11),
                "unsupported skit AHX voice {id}"
            );
            let silence = Clock {
                channels: u16::from(stream[7]),
                sample_rate: u32::from_be_bytes(stream[8..12].try_into()?),
                frames: u32::from_be_bytes(stream[12..16].try_into()?),
            };
            silence.validate()?;
            let key = sound::Key::new(format!("audio/sounds/speech/{name}"))?;
            output::resource(
                library,
                &key,
                &sound::Definition::Voice {
                    source: Source::Silence { silence },
                    sample_rate: None,
                },
            )?;
            ensure!(
                mappings.insert(id, key).is_none(),
                "duplicate skit voice {id}"
            );
        }
    }
    if let Some(id) = selected {
        ensure!(mappings.contains_key(&id), "skit voice {id} was not found");
    }
    Ok(mappings)
}

fn event_member(source: &str) -> Result<(u32, String)> {
    let stem = source
        .strip_suffix(".ahx")
        .context("event member is not an AHX stream")?;
    let mut parts = stem.split('_');
    let (Some("sce"), Some(scene), Some(line), Some(take), None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        anyhow::bail!("unrecognized event member {source}");
    };
    ensure!(
        line.len() == 3 && line.bytes().all(|b| b.is_ascii_digit()),
        "invalid event line {source}"
    );
    Ok((scene.parse()?, format!("{line}-{take}")))
}

type FieldSpeakers = BTreeMap<u32, BTreeSet<String>>;

fn field_speakers(root: &Path, exe: &[u8], field: u32) -> Result<FieldSpeakers> {
    use crate::field_core;
    use symphonia_script::{
        NativeCall,
        message::Token,
        scenario::{Analysis, calls},
    };
    ensure!(
        (field as usize) < field_core::FIELD_COUNT,
        "invalid event speech field {field}"
    );
    let row = dol::slice(exe, field_core::PHASES + 24 * field, 24)?;
    let archive = field_core::native_archive(root, exe, row, field as usize)?
        .with_context(|| format!("missing native event speech field {field}"))?;
    let code = field_core::optional_section(&archive, 6)?.context("missing field scenario")?;
    let scenario = Analysis::decode(code)?;
    let messages = scenario.messages()?;
    let mut speakers = FieldSpeakers::new();
    for args in calls::decoded_arguments(&scenario, NativeCall::ConfigureDialogue)?.into_values() {
        let (Some(title), Some(body)) = (args[6], args[7]) else {
            continue;
        };
        let (Some(title), Some(body)) = (messages.get(title as usize), messages.get(body as usize))
        else {
            continue;
        };
        let speaker = match &title.tokens[..] {
            [
                Token::Control {
                    opcode: 1,
                    expression,
                },
            ] => expression
                .constant()
                .and_then(|id| u8::try_from(id).ok())
                .and_then(|id| symphonia_constants::CharacterId::try_from(id).ok())
                .and_then(|id| id.resource_name())
                .map(str::to_owned),
            [Token::Text { text }] => Some(
                text.split(|c: char| !c.is_ascii_alphanumeric())
                    .filter(|part| !part.is_empty())
                    .map(str::to_ascii_lowercase)
                    .collect::<Vec<_>>()
                    .join("-"),
            ),
            _ => None,
        };
        let Some(speaker) = speaker.filter(|name| !name.is_empty()) else {
            continue;
        };
        for token in &body.tokens {
            if let Token::Control {
                opcode: 9,
                expression,
            } = token
                && let Some(id) = expression.constant().and_then(|id| u32::try_from(id).ok())
            {
                speakers.entry(id).or_default().insert(speaker.clone());
            }
        }
    }
    Ok(speakers)
}

struct EventSpeakers<'a> {
    root: &'a Path,
    exe: &'a [u8],
    fields: BTreeMap<u32, FieldSpeakers>,
}

impl EventSpeakers<'_> {
    fn lookup(&mut self, scene: &Scene, ids: &[u32]) -> Result<String> {
        use std::collections::btree_map::Entry;
        let mut names = BTreeSet::new();
        for &field in &scene.fields {
            let speakers = match self.fields.entry(field) {
                Entry::Occupied(slot) => slot.into_mut(),
                Entry::Vacant(slot) => slot.insert(field_speakers(self.root, self.exe, field)?),
            };
            for id in ids {
                if let Some(candidates) = speakers.get(id) {
                    names.extend(candidates.iter().cloned());
                }
            }
        }
        ensure!(names.len() == 1, "no unique dialogue speaker: {names:?}");
        Ok(names.pop_first().unwrap())
    }
}

fn event_names(
    speakers: &mut EventSpeakers<'_>,
    scenes: &BTreeMap<u32, Scene>,
    members: &[Member],
    base: u32,
    selected: Option<u32>,
) -> Result<BTreeMap<u32, String>> {
    let mut groups = BTreeMap::<u32, BTreeMap<String, Vec<u32>>>::new();
    for (i, member) in members.iter().enumerate() {
        let (scene, line) = event_member(&member.name)?;
        groups
            .entry(scene)
            .or_default()
            .entry(line)
            .or_default()
            .push(base | u32::try_from(i)?);
    }
    let mut names = BTreeMap::new();
    for (scene_id, lines) in groups {
        if selected.is_some_and(|id| !lines.values().flatten().any(|value| *value == id)) {
            continue;
        }
        let scene = scenes
            .get(&scene_id)
            .with_context(|| format!("event {scene_id} has no maintained name"))?;
        // Additional takes sort after their line even when physically stored at the end
        // of the AFS. Silent lines have their own numbering within the same scene.
        let mut spoken = 0;
        let mut silent = 0;
        for (line, ids) in lines {
            let original = line[..3].parse::<usize>()?;
            let world = scene_id == 48 && (1..=WORLD_SPEAKERS.len()).contains(&original);
            let quiet = scene.silent.get(&line);
            let ordinal = if quiet.is_some() {
                &mut silent
            } else {
                &mut spoken
            };
            if !world {
                *ordinal += 1;
            }
            if selected.is_some_and(|id| !ids.contains(&id)) {
                continue;
            }
            let name = if world {
                format!("world/{original:02}-{}", WORLD_SPEAKERS[original - 1])
            } else if let Some(alias) = scene.aliases.get(&line) {
                format!("events/{}/{alias}", scene.name)
            } else {
                let speaker = if let Some(name) = quiet.or_else(|| scene.speakers.get(&line)) {
                    name.clone()
                } else {
                    speakers
                        .lookup(scene, &ids)
                        .with_context(|| format!("event {scene_id} line {line}"))?
                };
                format!("events/{}/{speaker}-{ordinal:03}", scene.name)
            };
            for id in ids {
                names.insert(id, name.clone());
            }
        }
    }
    Ok(names)
}

fn decode_ahx(bytes: &[u8]) -> Result<(Clock, Vec<i16>)> {
    let mut decoder = ahx_rs::SliceDecoder::new(bytes)?;
    let metadata = decoder.metadata();
    let clock = Clock {
        frames: metadata.samples(),
        sample_rate: metadata.sample_rate(),
        channels: metadata.channels(),
    };
    clock.validate()?;
    let mut samples = Vec::with_capacity(clock.frames as usize);
    while let Some(block) = decoder.next_block()? {
        samples.extend_from_slice(block);
    }
    ensure!(
        samples.len() == clock.frames as usize,
        "AHX frame count changed"
    );
    Ok((clock, samples))
}

fn decode_adx(bytes: &[u8]) -> Result<(Clock, Vec<i16>)> {
    ensure!(
        bytes.len() >= 20 && dol::u16(bytes, 0)? == 0x8000,
        "invalid ADX header"
    );
    let start = usize::from(dol::u16(bytes, 2)?) + 4;
    let clock = Clock {
        channels: u16::from(bytes[7]),
        sample_rate: dol::u32(bytes, 8)?,
        frames: dol::u32(bytes, 12)?,
    };
    clock.validate()?;
    let cutoff = dol::u16(bytes, 16)?;
    let version = dol::u16(bytes, 18)?;
    ensure!(
        (2..=4).contains(&bytes[4])
            && bytes[5..7] == [18, 4]
            && matches!(version, 0x0300 | 0x0400 | 0x0500)
            && u32::from(cutoff) < clock.sample_rate / 2,
        "unsupported ADX profile"
    );
    let minimum = if version == 0x0400 { 0x20 } else { 0x14 };
    ensure!(
        start >= minimum + 6 && bytes.get(start - 6..start) == Some(b"(c)CRI"),
        "invalid ADX data offset"
    );
    let channels = usize::from(clock.channels);
    let blocks = (clock.frames as usize).div_ceil(32);
    let data = bytes.get(start..).context("truncated ADX header")?;
    ensure!(data.len() >= blocks * channels * 18, "truncated ADX audio");
    let z = (std::f32::consts::TAU * f32::from(cutoff) / clock.sample_rate as f32).cos();
    let a = std::f32::consts::SQRT_2 - z;
    let b = std::f32::consts::SQRT_2 - 1.;
    let c = (a - ((a + b) * (a - b)).sqrt()) / b;
    let coefficients = [(c * 8192.) as i16 as i32, (c * c * -4096.) as i16 as i32];
    let mut history = [[0i32; 2]; 2];
    if version == 0x0400 {
        for (channel, values) in history.iter_mut().take(channels).enumerate() {
            for (index, value) in values.iter_mut().enumerate() {
                *value = i32::from(dol::u16(bytes, 0x18 + channel * 4 + index * 2)? as i16);
            }
        }
    }
    let mut samples = Vec::with_capacity(clock.frames as usize * channels);
    for block in 0..blocks {
        let count = (clock.frames as usize - block * 32).min(32);
        let mut pcm = [0i16; 64];
        for channel in 0..channels {
            let at = (block * channels + channel) * 18;
            let frame = &data[at..at + 18];
            let header = dol::u16(frame, 0)?;
            let (scale, [c1, c2]) = match bytes[4] {
                2 => {
                    const FILTERS: [[i32; 2]; 4] =
                        [[0, 0], [0x0f00, 0], [0x1cc0, -0x0d00], [0x1880, -0x0dc0]];
                    let filter = *FILTERS
                        .get(usize::from(header >> 13))
                        .context("invalid ADX predictor")?;
                    (i32::from(header & 0x1fff) + 1, filter)
                }
                4 => {
                    ensure!(header <= 12, "invalid ADX scale");
                    (1 << (12 - header), coefficients)
                }
                _ => {
                    ensure!(header < 0x8000, "early ADX end marker");
                    (i32::from(header) + 1, coefficients)
                }
            };
            let [mut h1, mut h2] = history[channel];
            for index in 0..count {
                let nibble = (frame[2 + index / 2] >> (4 * (1 - index % 2))) & 15;
                let sample = i32::from((nibble << 4) as i8) >> 4;
                let prediction = (c1 * h1 + c2 * h2) >> 12;
                let sample =
                    (sample * scale + prediction).clamp(i32::from(i16::MIN), i32::from(i16::MAX));
                pcm[index * channels + channel] = sample as i16;
                h2 = h1;
                h1 = sample;
            }
            history[channel] = [h1, h2];
        }
        samples.extend_from_slice(&pcm[..count * channels]);
    }
    Ok((clock, samples))
}

pub(crate) fn write_adx_flac(bytes: &[u8], path: &Path) -> Result<()> {
    let (clock, samples) = decode_adx(bytes)?;
    crate::output::flac(path, clock.channels, clock.sample_rate, &[&samples])
}

fn publish_voice(
    bytes: &[u8],
    name: String,
    library: &Path,
    owners: &mut BTreeMap<String, Source>,
) -> Result<sound::Key> {
    let key = sound::Key::new(format!("audio/sounds/speech/{name}"))?;
    let relative = format!("{}/voice.flac", key.as_str());
    let target = library.join(&relative);
    let (clock, samples) = match bytes.get(4) {
        Some(0x10 | 0x11) => decode_ahx(bytes)?,
        Some(2..=4) => decode_adx(bytes)?,
        _ => anyhow::bail!("unsupported native speech encoding"),
    };
    let source = if samples.iter().all(|&sample| sample == 0) {
        Source::Silence { silence: clock }
    } else {
        Source::Wave(relative)
    };
    source.validate()?;
    if let Some(previous) = owners.get(&name) {
        ensure!(
            *previous == source,
            "voice owner {name} has conflicting definitions"
        );
        if matches!(&source, Source::Wave(_)) {
            let bytes = fs::read(&target)?;
            let existing = resonance_content::flac::Reader::from_bytes(&bytes)?;
            ensure!(
                existing.format().sample_rate == clock.sample_rate
                    && existing.format().channels == clock.channels
                    && existing.decode(samples.len())? == samples,
                "voice owner {name} has different audio"
            );
        }
    } else {
        if matches!(&source, Source::Wave(_)) {
            output::flac(&target, clock.channels, clock.sample_rate, &[&samples])
                .with_context(|| format!("write speech recording {}", target.display()))?;
        }
        owners.insert(name, source.clone());
    }
    output::resource(
        library,
        &key,
        &sound::Definition::Voice {
            source,
            sample_rate: None,
        },
    )?;
    Ok(key)
}

/// Convert event dialogue and the nine named overworld lines. Returns the
/// entries for the shared speech mapping; FLACs are written to their final
/// human-readable owners. A selected ID cooks only one line for quick review.
pub fn cook_event_speech(root: &Path, library: &Path, selected: Option<u32>) -> Result<Mappings> {
    let exe = fs::read(root.join("disc1/sys/main.dol"))?;
    let scenes: BTreeMap<u32, Scene> = serde_json::from_str(include_str!("event-speech.json"))?;
    let mut mappings = BTreeMap::new();
    let mut owners = BTreeMap::<String, Source>::new();
    let mut speakers = EventSpeakers {
        root,
        exe: &exe,
        fields: BTreeMap::new(),
    };
    let mut archives = Vec::new();
    for row in dol::slice(&exe, DIRECTORY, 18 * 12)?.as_chunks::<12>().0 {
        let pointer = dol::u32(row, 0)?;
        if pointer == 0 {
            break;
        }
        let archive = text::string(&exe, pointer)?.to_ascii_lowercase();
        let Some(filename) = archive.strip_prefix("ev/") else {
            continue;
        };
        ensure!(
            filename.starts_with("sce_")
                && filename.ends_with(".afs")
                && !filename.contains(['/', '\\']),
            "unrecognized event archive {archive}"
        );
        let base = dol::u32(row, 4)?;
        ensure!(base & 0xffff == 0, "unaligned event voice base");
        if selected.is_some_and(|id| id & 0xffff0000 != base) {
            continue;
        }
        archives.push((base, filename.to_owned()));
    }
    let total = archives.len();
    for (job, (base, filename)) in archives.into_iter().enumerate() {
        let first = root.join("disc1/files/EV").join(&filename);
        let path = if first.is_file() {
            first
        } else {
            root.join("disc2/files/EV").join(&filename)
        };
        let mut file = fs::File::open(&path)
            .with_context(|| format!("missing GameCube event archive {filename}"))?;
        let members = afs_index(&mut file)?;
        let mut names = event_names(&mut speakers, &scenes, &members, base, selected)?;
        eprintln!(
            "  [{}/{} jobs] Event speech: {filename} ({} lines)",
            job + 1,
            total,
            members.len()
        );
        for (member, entry) in members.iter().enumerate() {
            if selected.is_none() && member % 100 == 0 {
                eprintln!(
                    "    [{}/{} lines] {filename}: {}",
                    member + 1,
                    members.len(),
                    entry.name
                );
            }
            let id = base | u32::try_from(member)?;
            if selected.is_some_and(|wanted| wanted != id) {
                continue;
            }
            let name = names.remove(&id).context("missing event voice name")?;
            let bytes = read_member(&mut file, entry)?;
            let source = publish_voice(&bytes, name, library, &mut owners)
                .with_context(|| format!("decode event voice {id} ({})", entry.name))?;
            ensure!(
                mappings.insert(id, source).is_none(),
                "duplicate event voice {id}"
            );
        }
    }
    if let Some(id) = selected {
        ensure!(mappings.contains_key(&id), "event voice {id} was not found");
    }
    Ok(mappings)
}

/// Both battle audio formats identify the actor group separately from the voice slot.
#[derive(Deserialize)]
pub(crate) struct BattleNames {
    enemy_groups: BTreeMap<u16, String>,
    lines: BTreeMap<u32, String>,
}

impl BattleNames {
    pub(crate) fn read() -> Result<Self> {
        Ok(serde_json::from_str(include_str!("battle-speech.json"))?)
    }

    pub(crate) fn line(&self, slot: u32, group: u16) -> Result<std::borrow::Cow<'_, str>> {
        if let Some(label) = self.lines.get(&slot) {
            return Ok(label.as_str().into());
        }
        let owner = u8::try_from(group)
            .ok()
            .and_then(|id| symphonia_constants::PartyCharacterId::try_from(id).ok())
            .and_then(symphonia_constants::PartyCharacterId::resource_name)
            .or_else(|| self.enemy_groups.get(&group).map(String::as_str))
            .with_context(|| {
                format!("battle voice {slot} has no actor group {group} or line label")
            })?;
        Ok(format!("{owner}/voice-{slot:04}").into())
    }
}

/// Battle streams have both their short playback ID and their full voice ID.
/// Both map to one named recording (or one explicit silence clock).
pub fn cook_battle_speech(root: &Path, library: &Path, selected: Option<u32>) -> Result<Mappings> {
    let exe = fs::read(root.join("disc1/sys/main.dol"))?;
    let mut declaration = None;
    for row in dol::slice(&exe, DIRECTORY, 18 * 12)?.as_chunks::<12>().0 {
        let pointer = dol::u32(row, 0)?;
        if pointer == 0 {
            break;
        }
        if dol::u16(row, 8)? == 0x78 {
            ensure!(
                text::string(&exe, pointer)?.eq_ignore_ascii_case("BTL/BTLvoice.afs"),
                "battle voice archive has an unexpected source"
            );
            ensure!(
                declaration.replace(dol::u32(row, 4)?).is_none(),
                "duplicate battle voice archive"
            );
        }
    }
    let base = declaration.context("missing battle voice archive")?;
    ensure!(base & 0xffff == 0 && base != 0, "invalid battle voice base");
    if let Some(id) = selected {
        ensure!(
            id < 0x10000 || id & 0xffff0000 == base,
            "voice {id} is not a battle stream"
        );
    }
    let names = BattleNames::read()?;
    let mut file = fs::File::open(root.join("disc1/files/BTL/btlvoice.afs"))?;
    let members = afs_index(&mut file)?;
    ensure!(
        members.len() == 2134,
        "unexpected battle voice archive length"
    );
    let mut owners = BTreeMap::new();
    let mut mappings = BTreeMap::new();
    eprintln!("  [1/1 jobs] Battle speech ({} lines)", members.len());
    for (member, entry) in members.iter().enumerate() {
        if selected.is_none() && member % 100 == 0 {
            eprintln!(
                "    [{}/{} lines] Battle speech: {}",
                member + 1,
                members.len(),
                entry.name
            );
        }
        let short = u32::try_from(member)?;
        let full = base | short;
        if selected.is_some_and(|wanted| wanted != short && wanted != full) {
            continue;
        }
        let group = entry
            .name
            .strip_prefix("btl_")
            .and_then(|stem| stem.split_once('_'))
            .with_context(|| format!("invalid battle voice member {}", entry.name))?
            .0
            .parse::<u16>()?;
        let name = names.line(short, group)?;
        let name = format!("battle/{name}");
        let bytes = read_member(&mut file, entry)?;
        let source = publish_voice(&bytes, name, library, &mut owners)
            .with_context(|| format!("decode battle voice {short} ({})", entry.name))?;
        ensure!(
            mappings.insert(short, source.clone()).is_none(),
            "duplicate short battle voice {short}"
        );
        ensure!(
            mappings.insert(full, source).is_none(),
            "duplicate full battle voice {full}"
        );
    }
    if let Some(id) = selected {
        ensure!(
            mappings.contains_key(&id),
            "battle voice {id} was not found"
        );
    }
    Ok(mappings)
}

/// One publication point for the complete human-named speech library.
pub fn cook(root: &Path, library: &Path) -> Result<()> {
    let target = library.join(SPEECH);
    output::clear_scopes(
        library,
        &[root],
        &[output::Scope::Tree("audio/sounds/speech")],
    )?;
    let mut mappings = skit_mappings(root, library, None)?;
    for (id, source) in cook_event_speech(root, library, None)?
        .into_iter()
        .chain(cook_battle_speech(root, library, None)?)
    {
        ensure!(
            mappings.insert(id, source).is_none(),
            "duplicate speech ID {id}"
        );
    }
    output::json(
        &target,
        &NativeBindings::<sound::Definition>::new(mappings)?,
    )
}

fn native_voice_archives(exe: &[u8]) -> Result<(BTreeMap<u32, String>, u32)> {
    let mut archives = BTreeMap::new();
    let mut battle_base = None;
    for row in dol::slice(exe, DIRECTORY, 18 * 12)?.as_chunks::<12>().0 {
        let pointer = dol::u32(row, 0)?;
        if pointer == 0 {
            break;
        }
        let base = dol::u32(row, 4)?;
        let name = text::string(exe, pointer)?.to_ascii_lowercase();
        ensure!(base & 0xffff == 0, "unaligned native voice base");
        if dol::u16(row, 8)? == 0x78 {
            ensure!(
                battle_base.replace(base).is_none(),
                "duplicate battle voice archive"
            );
        }
        ensure!(
            archives.insert(base, name).is_none(),
            "duplicate native voice base {base}"
        );
    }
    Ok((
        archives,
        battle_base.context("missing native battle voice archive")?,
    ))
}

fn native_voice_file(root: &Path, name: &str) -> Result<PathBuf> {
    let (directory, filename) = name.split_once('/').context("invalid native voice path")?;
    ensure!(
        matches!(directory, "ev" | "cv" | "btl")
            && !filename.contains(['/', '\\'])
            && filename.ends_with(".afs"),
        "invalid native voice path {name}"
    );
    let directory = directory.to_ascii_uppercase();
    let first = root.join("disc1/files").join(&directory).join(filename);
    Ok(if first.is_file() {
        first
    } else {
        root.join("disc2/files").join(&directory).join(filename)
    })
}

/// Enumerate playable native voices without decoding or publishing any media.
/// Battle streams have both short and full IDs.
pub fn speech_ids(root: &Path) -> Result<BTreeSet<u32>> {
    let exe = fs::read(root.join("disc1/sys/main.dol"))?;
    let (archives, battle_base) = native_voice_archives(&exe)?;
    let mut ids = BTreeSet::new();
    for (base, name) in archives {
        let mut file = fs::File::open(native_voice_file(root, &name)?)?;
        for (member, entry) in afs_index(&mut file)?.iter().enumerate() {
            file.seek(SeekFrom::Start(entry.offset))?;
            let mut header = [0; 16];
            file.read_exact(&mut header)?;
            ensure!(header[..2] == [0x80, 0], "invalid native voice in {name}");
            if dol::u32(&header, 12)? == 0 {
                continue;
            }
            let member = u32::try_from(member)?;
            ids.insert(base | member);
            if base == battle_base {
                ids.insert(member);
            }
        }
    }
    Ok(ids)
}

/// Native 32 kHz AHX speech plays at the GameCube DAC's 32,028 Hz clock.
/// Return only IDs needing that override; ordinary voices use their FLAC rate.
pub fn speech_playback_rates(
    root: &Path,
    ids: impl IntoIterator<Item = u32>,
) -> Result<BTreeMap<u32, u32>> {
    let exe = fs::read(root.join("disc1/sys/main.dol"))?;
    let (archives, battle_base) = native_voice_archives(&exe)?;
    let mut selected = BTreeMap::<u32, Vec<(u32, usize)>>::new();
    for id in ids {
        let base = if id < 0x10000 {
            battle_base
        } else {
            id & 0xffff0000
        };
        ensure!(
            archives.contains_key(&base),
            "voice {id} has no native archive"
        );
        selected
            .entry(base)
            .or_default()
            .push((id, (id & 0xffff) as usize));
    }
    let mut rates = BTreeMap::new();
    for (base, ids) in selected {
        let name = &archives[&base];
        let mut file = fs::File::open(native_voice_file(root, name)?)
            .with_context(|| format!("missing native voice archive {name}"))?;
        let members = afs_index(&mut file)?;
        for (id, member) in ids {
            let entry = members
                .get(member)
                .with_context(|| format!("voice {id} is absent from {name}"))?;
            file.seek(SeekFrom::Start(entry.offset))?;
            let mut header = [0; 20];
            file.read_exact(&mut header)?;
            ensure!(header[..2] == [0x80, 0], "invalid native voice {id}");
            if matches!(header[4], 0x10 | 0x11) && dol::u32(&header, 8)? == 32_000 {
                rates.insert(id, 32_028);
            }
        }
    }
    Ok(rates)
}
