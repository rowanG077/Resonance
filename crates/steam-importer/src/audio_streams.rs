//! Executable bank selections become named FLAC music, speech and effects.
mod adx;
use crate::{audio_effects, awb, battle_voices, pe, source::Source};
use adx::Adx;
use anyhow::{Context, Result, ensure};
use resonance_content::{
    field_audio::{document, speech},
    localization::{self, Language},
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

pub(crate) type SoundBindings = BTreeMap<u32, sound::Key>;

pub(crate) fn speech_key(language: &str, bank: &str, id: u16) -> Result<sound::Key> {
    sound::Key::new(format!(
        "audio/sounds/speech/{language}/{bank}/line-{id:04}"
    ))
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

pub(crate) fn cook(source: &Source, library: &Path) -> Result<(SoundBindings, [SoundBindings; 2])> {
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
    let mut voices = [SoundBindings::new(), SoundBindings::new()];
    let mut battle_counts = [None; 2];
    let mut songs = BTreeMap::new();
    let mut effects = BTreeMap::new();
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
            let tracks = record_bank(&mut input, &entries, |id, bytes| {
                ensure!(id < 256, "stream effect ID exceeds selector");
                let key = sound::Key::new(format!(
                    "audio/sounds/effects/streams/{owner}/stream-{id:04}"
                ))?;
                audio_effects::recording(library, &key, bytes)?;
                Ok(key)
            })
            .with_context(|| format!("decode {name}"))?;
            for (id, key) in tracks {
                let cue = audio_effects::id(0x8000 | id)?;
                ensure!(
                    effects.insert(u32::from(cue), key).is_none(),
                    "duplicate streamed effect"
                );
            }
            continue;
        }
        let speech = speech_bases.get(&resource).copied();
        let base = speech.map(|(base, _)| base);
        ensure!(
            base.is_some() || resource == 130,
            "unbound speech bank {resource}"
        );
        for (language, directory) in ["english", "japanese"].into_iter().enumerate() {
            let path = if language == 1 {
                raw.join("VOICE_JP").join(name)
            } else {
                raw.join(name)
            };
            let (mut input, entries) = open(&path)?;
            if matches!(resource, 120 | 130) {
                ensure!(
                    entries
                        .iter()
                        .enumerate()
                        .all(|(id, entry)| usize::from(entry.id) == id),
                    "unordered battle stream IDs"
                );
                if resource == 120 {
                    battle_counts[language] = Some(entries.len());
                }
            }
            // Legacy BTLVOICE rows only extend the primary BTLSTR table.
            let start = if resource == 130 {
                let count =
                    battle_counts[language].context("legacy voices precede battle streams")?;
                ensure!(
                    entries.len() > count,
                    "legacy voices do not extend battle streams"
                );
                count
            } else {
                0
            };
            let muted = language == 0 && matches!(speech, Some((_, true)));
            let tracks = record_bank(&mut input, &entries, |id, bytes| {
                let key = speech_key(directory, &owner, id)?;
                voice(library, &key, bytes, muted)?;
                Ok(key)
            })
            .with_context(|| format!("decode {directory}/{name}"))?;
            let bindings = &mut voices[language];
            for (id, key) in tracks {
                if let Some(base) = base {
                    ensure!(
                        bindings.insert(base | u32::from(id), key.clone()).is_none(),
                        "duplicate speech ID"
                    );
                }
                if matches!(resource, 120 | 130) && usize::from(id) >= start {
                    let alias = battle_voices::stream_id(id)?;
                    ensure!(
                        bindings.insert(u32::from(alias), key).is_none(),
                        "duplicate battle voice ID"
                    );
                }
            }
        }
    }
    // The executable also declares tos_ending.adx (42156), absent from BGM.AWB.
    // Its owner is the ending media pass; do not map it to another recording.
    if !music_ids.is_empty() {
        eprintln!("  Music declarations without bank recordings: {music_ids:?}");
    }
    output::json(&library.join(document::MUSIC), &NativeBindings::new(songs)?)?;
    for mapping in &mut voices {
        battle_voices::bind_shared_streams(image, mapping)?;
    }
    Ok((effects, voices))
}

pub(crate) fn publish_voices(library: &Path, mut voices: [SoundBindings; 2]) -> Result<()> {
    correct_speech(library, &mut voices)?;
    for (language, mapping) in ["english", "japanese"].into_iter().zip(voices) {
        let bindings = NativeBindings::new(mapping)?;
        let path = format!("audio/speech/{language}/bindings.jsonc");
        output::json(&library.join(path), &bindings)?;
        if language == "english" {
            output::json(&library.join(document::SPEECH), &bindings)?;
        }
    }
    Ok(())
}

fn correct_speech(library: &Path, voices: &mut [SoundBindings; 2]) -> Result<()> {
    use symphonia_constants::VoiceArchiveReference::*;
    let [english, japanese] = voices;
    let ossa = EventScenes021Through030.raw();
    let thoda = EventScenes031Through040.raw();
    let triet = EventScenes071Through083.raw();
    japanese.insert(ossa + 132, ossa_reply(library)?);

    // Sheena's silent Triet Ruins reply and vow have matching takes at Thoda Geyser.
    for (line, take) in [(636, 192), (637, 200)] {
        let sound = japanese
            .get(&(thoda + take))
            .context("missing Thoda voice")?;
        japanese.insert(triet + line, sound.clone());
    }

    // In Luin only the first English introduction is silent. Keep both
    // catalogue entries so each still selects its own Japanese recording.
    let first = english
        .get(&(thoda + 480))
        .context("missing Luin introduction")?;
    let second = english
        .get(&(thoda + 481))
        .context("missing Luin alternate take")?;
    let path = localization::path(Language::English, &first.entry_path());
    output::json(
        &library.join(path),
        &serde_json::json!({"/source": format!("{second}/voice.flac")}),
    )
}

/// Lloyd, Genis and Raine open three windows on the same update. Only Raine's
/// final selector reaches the shared voice channel. English already supplies
/// the group reply there. Keep each Japanese take as a separate editable sound.
fn ossa_reply(library: &Path) -> Result<sound::Key> {
    let decode = |id| -> Result<_> {
        let key = speech_key("japanese", "sce-021-030", id)?;
        let bytes = output::read(&library.join(format!("{key}/voice.flac")))?;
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
    let key = sound::Key::new("audio/sounds/speech/japanese/sce-021-030/ossa-trail-reply")?;
    let path = format!("{key}/voice.flac");
    let flac =
        resonance_asset_writer::flac::encode(clock.channels, clock.sample_rate, &samples, None)?;
    output::write(&library.join(&path), &flac)?;
    publish_voice(library, &key, speech::Source::Wave(path))?;
    Ok(key)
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
    let file = format!("{key}/music.flac");
    wave(bytes, &library.join(&file))?;
    output::resource(library, key, &music::Definition { file, reverb: None })
}

pub(crate) fn voice(library: &Path, key: &sound::Key, bytes: &[u8], muted: bool) -> Result<()> {
    let source = if muted {
        speech::Source::Silence {
            silence: Adx::parse(bytes)?.clock,
        }
    } else {
        let path = format!("{key}/voice.flac");
        wave(bytes, &library.join(&path))?;
        speech::Source::Wave(path)
    };
    publish_voice(library, key, source)
}

pub(crate) fn publish_voice(
    library: &Path,
    key: &sound::Key,
    source: speech::Source,
) -> Result<()> {
    output::resource(
        library,
        key,
        &sound::Definition::Voice {
            source,
            sample_rate: None,
        },
    )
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
pub(crate) fn wave(bytes: &[u8], path: &Path) -> Result<Option<Range<u32>>> {
    wave_with_bank_loop(bytes, path, false)
}

pub(crate) fn wave_with_bank_loop(
    bytes: &[u8],
    path: &Path,
    bank_loop: bool,
) -> Result<Option<Range<u32>>> {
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
    output::write(path, &flac)?;
    Ok(repeat)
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
            assert_eq!(wave_with_bank_loop(&bytes, &path, true)?, Some(1..3));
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
            assert_eq!(wave_with_bank_loop(&bytes, &path, true)?, Some(0..3));
            let whole = resonance_audio::recording::Prepared::new(fs::File::open(path)?)?;
            assert_eq!(whole.repeat(), Some(0..3));
        }
        Ok(())
    }
}
