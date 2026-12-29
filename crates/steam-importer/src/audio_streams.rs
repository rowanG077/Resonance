//! Executable bank selections become named FLAC music, speech and effects.
mod adx;
use crate::{audio_effects, awb, battle_voices, pe, source::Source};
use adx::Adx;
use anyhow::{Context, Result, ensure};
use resonance_content::{
    field_audio::{document, speech},
    media::Binding,
    music,
    resources::NativeBindings,
    sound,
};
use resonance_importer::{authoring, output, parallel};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    ops::Range,
    path::Path,
    sync::Mutex,
};
use symphonia_constants::MusicId;

pub(crate) const RAW: &str = "P12E/Data/TOS_Server/Rawdata/WIN";

pub(crate) const JAPANESE: &str = "localization/japanese/";

pub(crate) type SoundBindings = BTreeMap<u32, sound::Key>;

/// Give each take a public name before deduplication or silence detection.
/// Ordinary voices publish themselves as loose files, so only shared effects
/// and silent voices need a collection entry.
#[derive(Default)]
pub(crate) struct Recordings(BTreeMap<String, BTreeMap<String, Binding>>);

fn recording(key: &sound::Key) -> (&str, &str) {
    key.as_str().rsplit_once('/').expect("sound has a parent")
}

fn name(key: &sound::Key) -> String {
    let (bank, member) = recording(key);
    format!("{bank}#{member}")
}

impl Recordings {
    pub(crate) fn insert(&mut self, key: &sound::Key, entry: Binding) -> Result<String> {
        self.insert_take("", key, entry)?;
        Ok(name(key))
    }

    fn insert_take(&mut self, prefix: &str, key: &sound::Key, entry: Binding) -> Result<()> {
        let (bank, member) = recording(key);
        let members = self.0.entry(format!("{prefix}{bank}")).or_default();
        ensure!(
            members.insert(member.into(), entry).is_none(),
            "duplicate recording {key}"
        );
        Ok(())
    }

    pub(crate) fn clock(
        &mut self,
        prefix: &str,
        key: &sound::Key,
        silence: Option<speech::Clock>,
    ) -> Result<()> {
        if let Some(clock) = silence {
            self.insert_take(
                prefix,
                key,
                Binding {
                    source: String::new().into(),
                    selector: resonance_content::media::Selector::Silence(clock),
                },
            )?;
        }
        Ok(())
    }

    pub(crate) fn write(self, library: &Path) -> Result<()> {
        for (bank, members) in self.0 {
            resonance_importer::media::write(library, &bank, &members)?;
        }
        Ok(())
    }
}

pub(crate) fn speech_key(bank: &str, id: u16) -> Result<sound::Key> {
    sound::Key::new(format!("audio/sounds/speech/{bank}/line-{id:04}"))
}

/// A bank has one kind of recording. Only file reads share a cursor, so the
/// workers can decode and publish in parallel, returning keys in bank order.
fn record_bank<K: Send>(
    input: &mut fs::File,
    entries: &[awb::Entry],
    record: impl Fn(u16, &[u8]) -> Result<K> + Sync,
) -> Result<Vec<(u16, K)>> {
    let input = Mutex::new(input);
    parallel::map(entries, |_, entry| {
        let bytes = entry.read(*input.lock().unwrap())?;
        let key =
            record(entry.id, &bytes).with_context(|| format!("decode recording {}", entry.id))?;
        Ok((entry.id, key))
    })
}

pub(crate) fn cook(
    source: &Source,
    library: &Path,
) -> Result<(audio_effects::Effects, SoundBindings)> {
    let image = source.executable.as_ref();
    let mut speech_bases = BTreeMap::new();
    let muted = muted_slots(image)?;
    let directory = image.slice(0x8adc78, 18 * 12)?;
    ensure!(
        directory[17 * 12..] == [0; 12],
        "missing speech directory terminator"
    );
    for (slot, row) in directory[..17 * 12].as_chunks::<12>().0.iter().enumerate() {
        let base = pe::word(row, 4)?;
        ensure!(base != 0 && base & 0xffff == 0, "invalid speech group");
        ensure!(
            speech_bases
                .insert(u32::from(pe::half(row, 8)?), (base, muted.contains(&slot)))
                .is_none(),
            "duplicate speech bank"
        );
    }
    let songs = image.slice(0x8ad188, 115 * 8)?;
    ensure!(
        pe::half(songs, 114 * 8)? == 0xffff,
        "missing music directory terminator"
    );
    let mut music_ids = BTreeSet::new();
    for row in songs[..114 * 8].as_chunks::<8>().0 {
        let id = pe::half(row, 0)?;
        match pe::half(row, 2)? {
            0 => {}
            4 => {
                music_ids.insert(id);
            }
            mode => anyhow::bail!("unsupported music mode {mode}"),
        }
    }
    let mut voices = SoundBindings::new();
    let mut recordings = Recordings::default();
    let mut battle_count = None;
    let mut songs = BTreeMap::new();
    let mut effects = audio_effects::Effects::default();
    let mut resources = BTreeSet::new();
    let raw = source.root.join(RAW);
    for row in image.slice(0x8acf98, 20 * 8)?.as_chunks::<8>().0 {
        let name = image.text(pe::word(row, 0)?)?;
        crate::source::validate_name(name)?;
        let resource = pe::word(row, 4)?;
        ensure!(resources.insert(resource), "duplicate stream bank");
        let owner = name
            .strip_suffix(".AWB")
            .context("invalid stream bank")?
            .to_ascii_lowercase()
            .replace('_', "-");
        let open = |path: &Path| -> Result<_> {
            let mut input =
                fs::File::open(path).with_context(|| format!("open {}", path.display()))?;
            let entries = awb::index(&mut input)?;
            eprintln!(
                "  Audio bank: {} ({} recordings)",
                path.display(),
                entries.len()
            );
            Ok((input, entries))
        };
        // BGM and streamed effects have a single language-independent bank.
        if resource == 200 {
            let (mut input, entries) = open(&raw.join(name))?;
            let tracks = record_bank(&mut input, &entries, |id, bytes| {
                let key = match MusicId::try_from(id) {
                    Ok(song) => authoring::source_key(song)?,
                    Err(_) => music::Key::new(format!("audio/music/unmapped/song-{id:04}"))?,
                };
                music(library, &key, bytes)?;
                Ok(key)
            })
            .with_context(|| format!("decode {name}"))?;
            for (id, key) in tracks {
                if music_ids.remove(&id) {
                    songs.insert(u32::from(id), key);
                }
            }
            continue;
        }
        if resource == 121 {
            let (mut input, entries) = open(&raw.join(name))?;
            for entry in entries {
                effects
                    .stream(library, &owner, entry.id, &entry.read(&mut input)?)
                    .with_context(|| format!("decode {name}:{}", entry.id))?;
            }
            continue;
        }
        let speech = speech_bases.get(&resource).copied();
        let base = speech.map(|(base, _)| base);
        ensure!(
            base.is_some() || resource == 130,
            "unbound speech bank {resource}"
        );
        let (mut original, entries) = open(&raw.join(name))?;
        let (mut dub, japanese) = open(&raw.join("VOICE_JP").join(name))?;
        ensure!(
            entries
                .iter()
                .map(|e| e.id)
                .eq(japanese.iter().map(|e| e.id)),
            "different speech rows for {name}"
        );
        if matches!(resource, 120 | 130) {
            ensure!(
                entries
                    .iter()
                    .enumerate()
                    .all(|(id, entry)| usize::from(entry.id) == id),
                "unordered battle stream IDs"
            );
            if resource == 120 {
                battle_count = Some(entries.len());
            }
        }
        // Legacy BTLVOICE rows only extend the primary BTLSTR table.
        let start = if resource == 130 {
            let count = battle_count.context("legacy voices precede battle streams")?;
            ensure!(
                entries.len() > count,
                "legacy voices do not extend battle streams"
            );
            count
        } else {
            0
        };
        for (prefix, input, rows) in [
            ("", &mut original, &entries),
            (JAPANESE, &mut dub, &japanese),
        ] {
            let muted = prefix.is_empty() && matches!(speech, Some((_, true)));
            let tracks = record_bank(input, rows, |id, bytes| {
                let key = speech_key(&owner, id)?;
                let silence = voice(library, prefix, &key, Some(bytes), muted)?;
                Ok((key, silence))
            })
            .with_context(|| format!("decode {prefix}{name}"))?;
            for (_, (key, silence)) in tracks {
                recordings.clock(prefix, &key, silence)?;
            }
        }
        for entry in entries {
            let id = entry.id;
            let key = speech_key(&owner, id)?;
            if let Some(base) = base {
                ensure!(
                    voices.insert(base | u32::from(id), key.clone()).is_none(),
                    "duplicate speech ID"
                );
            }
            if matches!(resource, 120 | 130) && usize::from(id) >= start {
                let alias = battle_voices::stream_id(id)?;
                ensure!(
                    voices.insert(u32::from(alias), key).is_none(),
                    "duplicate battle voice ID"
                );
            }
        }
    }
    // The executable also declares tos_ending.adx (42156), absent from BGM.AWB.
    // Its owner is the ending media pass; do not map it to another recording.
    if !music_ids.is_empty() {
        eprintln!("  Music declarations without bank recordings: {music_ids:?}");
    }
    output::json(&library.join(document::MUSIC), &NativeBindings::new(songs)?)?;
    battle_voices::bind_shared_streams(image, &mut voices)?;
    correct_speech(library, &voices, &mut recordings)?;
    recordings.write(library)?;
    Ok((effects, voices))
}

fn correct_speech(
    library: &Path,
    voices: &SoundBindings,
    recordings: &mut Recordings,
) -> Result<()> {
    use symphonia_constants::VoiceArchiveReference::*;
    let ossa = EventScenes021Through030.raw();
    let thoda = EventScenes031Through040.raw();
    let triet = EventScenes071Through083.raw();

    // Give each corrected cue its own recording. A mod replacing the
    // borrowed take must not also change a different conversation.
    let key = |id| {
        voices
            .get(&id)
            .with_context(|| format!("missing speech selector {id}"))
    };
    let mut replace = |prefix: &str, id, bytes: &[u8]| -> Result<()> {
        let target = key(id)?;
        let (bank, member) = recording(target);
        if let Some(clocks) = recordings.0.get_mut(&format!("{prefix}{bank}")) {
            clocks.remove(member);
        }
        output::write(&library.join(format!("{prefix}media/{target}.flac")), bytes)
    };
    replace(JAPANESE, ossa + 132, &ossa_reply(library)?)?;
    // In Luin only the first English introduction is silent. Sheena's two
    // silent Japanese lines in Triet have matching takes at Thoda Geyser.
    for (prefix, target, take) in [
        ("", thoda + 480, thoda + 481),
        (JAPANESE, triet + 636, thoda + 192),
        (JAPANESE, triet + 637, thoda + 200),
    ] {
        let bytes = output::read(&library.join(format!("{prefix}media/{}.flac", key(take)?)))?;
        replace(prefix, target, &bytes)?;
    }
    Ok(())
}

/// Lloyd, Genis and Raine open three windows on the same update. Only Raine's
/// final selector reaches the shared voice channel. English already supplies
/// the group reply there. Keep each Japanese take as a separate editable sound.
fn ossa_reply(library: &Path) -> Result<Vec<u8>> {
    let decode = |id| -> Result<_> {
        let key = speech_key("sce-021-030", id)?;
        let bytes = output::read(&library.join(JAPANESE).join(format!("media/{key}.flac")))?;
        if id == 132 {
            output::write(
                &library.join("media/audio/sounds/speech/sce-021-030/ossa-trail-raine.flac"),
                &bytes,
            )?;
        }
        let reader = resonance_audio::flac::Reader::from_bytes(&bytes)?;
        let clock = reader.format();
        Ok((
            clock,
            reader.decode(clock.frames as usize * usize::from(clock.channels))?,
        ))
    };
    let (clock, raine) = decode(132)?;
    let mut mix: Vec<_> = raine.into_iter().map(i32::from).collect();
    for id in [130, 129] {
        let (other, samples) = decode(id)?;
        ensure!(
            other.channels == clock.channels && other.sample_rate == clock.sample_rate,
            "incompatible Japanese Ossa Trail voice {id}"
        );
        mix.resize(mix.len().max(samples.len()), 0);
        for (sum, sample) in mix.iter_mut().zip(samples) {
            *sum += i32::from(sample);
        }
    }
    // Apply one gain to the full reply only if the sum would clip.
    let peak = mix.iter().fold(i32::from(i16::MAX), |p, s| p.max(s.abs()));
    let gain = f64::from(i16::MAX) / f64::from(peak);
    let samples: Vec<_> = mix
        .into_iter()
        .map(|s| (f64::from(s) * gain).round() as i16)
        .collect();
    resonance_asset_writer::flac::encode(clock.channels, clock.sample_rate, &samples, None)
}

/// The native English setting mutes the three skit banks. Preserve their exact
/// clocks in the existing silence representation. Japanese keeps its recordings.
fn muted_slots(image: &pe::Image) -> Result<std::ops::RangeInclusive<usize>> {
    let branch = image.slice(0x5710b9, 30)?;
    ensure!(
        branch[..2] == [0x83, 0xc6]
            && branch[3..6] == [0x66, 0x83, 0xfe]
            && branch[7..]
                == [
                    0x77, 0x24, 0xa1, 0x68, 0x3f, 0xad, 0, 0x80, 0xb8, 0x74, 2, 0, 0, 0, 0x75, 7,
                    0xb9, 0x40, 0xfc, 0xff, 0xff, 0xeb, 0x35
                ],
        "changed skit voice mute branch"
    );
    let first = usize::try_from(-i32::from(branch[2] as i8))?;
    let last = first + usize::from(branch[6]);
    ensure!(first > 0 && last < 17, "invalid muted speech bank range");
    Ok(first..=last)
}

pub(crate) fn music(library: &Path, key: &music::Key, bytes: &[u8]) -> Result<()> {
    let file = authoring::music_recording(key);
    let (flac, _) = wave(bytes, false)?;
    output::write(&library.join(&file), &flac)?;
    output::resource(library, key, &music::Definition { file, reverb: None })
}

fn publish_voice(library: &Path, key: &sound::Key) -> Result<()> {
    output::resource(
        library,
        key,
        &sound::Definition::Voice {
            source: speech::Source::Wave(name(key)),
            sample_rate: None,
        },
    )
}

pub(crate) fn voice(
    library: &Path,
    prefix: &str,
    key: &sound::Key,
    bytes: Option<&[u8]>,
    muted: bool,
) -> Result<Option<speech::Clock>> {
    if prefix.is_empty() {
        publish_voice(library, key)?;
    }
    // Empty actor slots have no ADX header from which to read a duration.
    let Some(bytes) = bytes else {
        return Ok(Some(speech::Clock {
            frames: 1,
            sample_rate: 48_000,
            channels: 1,
        }));
    };
    let adx = Adx::parse(bytes)?;
    let clock = adx.clock;
    if muted {
        return Ok(Some(clock));
    }
    let repeat = adx.repeat()?;
    let pcm = adx.decode()?;
    if repeat.is_none() && pcm.iter().all(|&sample| sample == 0) {
        return Ok(Some(clock));
    }
    let path = format!("{prefix}media/{key}.flac");
    let flac =
        resonance_asset_writer::flac::encode(clock.channels, clock.sample_rate, &pcm, repeat)?;
    output::write(&library.join(&path), &flac)?;
    Ok(None)
}

/// Movie playback follows the audio clock. Pad short soundtracks (notably
/// the opening, by 325 ms) to the nearest sample of the last picture's end.
pub(crate) fn soundtrack(bytes: &[u8], path: &Path, pictures: u64) -> Result<()> {
    let adx = Adx::parse(bytes)?;
    let clock = adx.clock;
    ensure!(
        clock.channels == 2 && clock.sample_rate == 48_000,
        "expected 48 kHz stereo movie audio"
    );
    let frames = (pictures * 1001 * u64::from(clock.sample_rate) + 15_000) / 30_000;
    let mut pcm = adx.decode()?;
    pcm.resize(usize::try_from(frames * 2)?, 0);
    let flac = resonance_asset_writer::flac::encode(clock.channels, clock.sample_rate, &pcm, None)?;
    output::write(path, &flac)
}

/// The shared decoder preserves the authored clock. FLAC loop tags use the
/// same sample frame offsets and exclusive end as the native ADX recording.
pub(crate) fn wave(bytes: &[u8], bank_loop: bool) -> Result<(Vec<u8>, Option<Range<u32>>)> {
    let adx = Adx::parse(bytes)?;
    let clock = adx.clock;
    let repeat = adx.repeat()?.or(bank_loop.then_some(0..clock.frames));
    let pcm = adx.decode()?;
    let flac = resonance_asset_writer::flac::encode(
        clock.channels,
        clock.sample_rate,
        &pcm,
        repeat.clone(),
    )?;
    Ok((flac, repeat))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loops_use_sample_frames_and_survive_the_shared_flac_writer() -> Result<()> {
        for (version, at) in [(0x0300u16, 0x14), (0x0400, 0x20)] {
            let mut bytes = vec![0; 0x40 + 18];
            bytes[..8].copy_from_slice(&[0x80, 0, 0, 0x3c, 2, 18, 4, 1]);
            bytes[8..12].copy_from_slice(&32000u32.to_be_bytes());
            bytes[12..16].copy_from_slice(&3u32.to_be_bytes());
            bytes[18..20].copy_from_slice(&version.to_be_bytes());
            bytes[at + 4..at + 8].copy_from_slice(&1u32.to_be_bytes());
            bytes[at + 8..at + 12].copy_from_slice(&1u32.to_be_bytes());
            bytes[at + 16..at + 20].copy_from_slice(&3u32.to_be_bytes());
            bytes[0x3a..0x40].copy_from_slice(b"(c)CRI");
            bytes[0x42..0x44].copy_from_slice(&[0x12, 0x30]);
            let output = tempfile::tempdir()?;
            let path = output.path().join("loop.flac");
            let (flac, repeat) = wave(&bytes, true)?;
            assert_eq!(repeat, Some(1..3));
            fs::write(&path, flac)?;
            let music = resonance_audio::recording::Prepared::new(fs::File::open(&path)?)?;
            assert_eq!(
                (music.frames(), music.sample_rate(), music.repeat()),
                (3, 32000, Some(1..3))
            );
            let mut player = music.start(32000)?;
            let expected = [1., 2., 3., 2., 3.];
            for sample in expected {
                let frame = player.next_frame()?.unwrap();
                assert!(frame.iter().all(|value| {
                    (value - sample * std::f32::consts::FRAC_1_SQRT_2).abs() < 0.00001
                }));
            }
            bytes[at + 16..at + 20].copy_from_slice(&4u32.to_be_bytes());
            assert!(Adx::parse(&bytes)?.repeat().is_err());
            bytes[at + 4..at + 8].fill(0);
            let path = output.path().join("whole.flac");
            let (flac, repeat) = wave(&bytes, true)?;
            assert_eq!(repeat, Some(0..3));
            fs::write(&path, flac)?;
            let whole = resonance_audio::recording::Prepared::new(fs::File::open(path)?)?;
            assert_eq!(whole.repeat(), Some(0..3));
        }
        Ok(())
    }
}
