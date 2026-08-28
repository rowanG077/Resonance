//! Named Steam movies with the original MPEG-1 video and separate FLAC tracks.
use crate::{audio_streams, dialogue, pe, source::Source};
use anyhow::{Context, Result, ensure};
use resonance_content::{font::BitmapFont, movie, resources::NativeBindings};
use resonance_importer::output;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{BufRead, BufReader, Write},
    path::Path,
};

/// Only the story selectors have subtitles. Their gallery counterparts
/// share the same recordings and play without captions.
const CAPTIONED: [u32; 2] = [1, 8];

pub(crate) fn localized(
    source: &Source,
    english: &Path,
    stage: &Path,
    font: &BitmapFont,
) -> Result<()> {
    for id in CAPTIONED {
        let key: movie::Key =
            resonance_importer::authoring::native_key(english, movie::BINDINGS, id)?;
        let mut movie: movie::Definition =
            resonance_importer::authoring::read_json(english, &key.entry_path())?;
        movie.subtitles = Some(dialogue::subtitles(source, font, id)?);
        output::resource(stage, &key, &movie)?;
    }
    Ok(())
}

pub(crate) fn cook(source: &Source, library: &Path, font: &BitmapFont) -> Result<()> {
    let image = source.executable.as_ref();
    let directory = source.root.join(audio_streams::RAW).join("MOVIE");
    let mut recordings = BTreeSet::new();
    let mut published = BTreeSet::new();
    let mut mappings = BTreeMap::new();
    for (id, row) in image
        .slice(0x8b4780, 26 * 4)?
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
    {
        let path = image.text(pe::word(row, 0)?)?;
        let filename = path
            .strip_prefix("/MOVIE/")
            .context("movie outside native directory")?;
        crate::source::validate_name(filename)?;
        let input = directory.join(filename);
        if !input.try_exists()? && name(filename).is_err() {
            continue;
        }
        let id = id as u32;
        let name = name(filename)?;
        let owner = match id {
            16 => "story-introduction-unsubtitled",
            23 => "great-seed-awakening-unsubtitled",
            _ => name,
        };
        let key = movie::Key::new(format!("movies/{owner}"))?;
        if published.insert(key.clone()) {
            let file = format!("movies/{name}/movie.m1v");
            let audio = format!("movies/{name}/audio.flac");
            if recordings.insert(name) {
                eprintln!("  Movie: {name} ({filename})");
                extract(&input, library, &file, &audio)
                    .with_context(|| format!("extract {filename}"))?;
            }
            let subtitles = CAPTIONED
                .contains(&id)
                .then(|| dialogue::subtitles(source, font, id))
                .transpose()?;
            output::resource(
                library,
                &key,
                &movie::Definition {
                    file,
                    audio,
                    subtitles,
                },
            )?;
        }
        mappings.insert(id, key);
    }
    ensure!(!mappings.is_empty(), "no installed movies found");
    output::json(
        &library.join(movie::BINDINGS),
        &NativeBindings::new(mappings)?,
    )
}

fn name(source: &str) -> Result<&'static str> {
    Ok(match source {
        "TOS_GC_OP_720P.USM" => "opening",
        "TOS_PS2_OP_720P.USM" => "opening-alternate",
        "TOS_GC_S01_720P.USM" => "story-introduction",
        "TOS_GC_S03_720P.USM" => "tower-of-salvation-appears",
        "TOS_GC_AS01_720P.USM" => "mutated-tree-appears",
        "TOS_GC_S07_720P.USM" => "mana-cannon-appears",
        "TOS_GC_S08_720P.USM" => "mana-cannon-firing",
        "TOS_GC_S09_720P.USM" => "tower-of-salvation-collapse",
        "TOS_GC_AS02_720P.USM" => "worlds-reunited",
        "TOS_GC_AS03_720P.USM" => "great-seed-awakening",
        "TOS_GC_S10_720P.USM" => "derris-kharlan-revealed",
        "TOS_PS2_AS01_720P.USM" => "colette-angel-transformation",
        "TOS_PS2_AS02_720P.USM" => "rheairds-first-flight",
        other => anyhow::bail!("unnamed movie {other}"),
    })
}

#[derive(Default)]
struct Tracks {
    audio: Vec<u8>,
    japanese: Vec<u8>,
    pictures: u64,
}

pub(crate) fn extract(input: &Path, library: &Path, video: &str, audio: &str) -> Result<()> {
    let destination = library.join(video);
    ensure!(
        fs::symlink_metadata(input)?.is_file(),
        "expected regular movie file {}",
        input.display()
    );
    fs::create_dir_all(
        destination
            .parent()
            .context("movie has no output directory")?,
    )?;
    let source = BufReader::new(fs::File::open(input)?);
    let tracks = split(source, fs::File::create_new(destination)?)?;
    audio_streams::soundtrack(&tracks.audio, &library.join(audio), tracks.pictures)?;
    if !tracks.japanese.is_empty() {
        let localized = library.join("localization/japanese").join(audio);
        audio_streams::soundtrack(&tracks.japanese, &localized, tracks.pictures)?;
    }
    Ok(())
}

/// Each Steam @SFV data packet holds one MPEG-1 picture. Write the packets
/// unchanged in coding order, retaining only the smaller ADX tracks in memory.
fn split(mut input: impl BufRead, mut video: impl Write) -> Result<Tracks> {
    ensure!(
        input.fill_buf()?.starts_with(b"CRID"),
        "expected USM directory"
    );
    let mut tracks = Tracks::default();
    let mut packet = Vec::new();
    let mut video_end = false;
    while !input.fill_buf()?.is_empty() {
        let mut header = [0; 32];
        input.read_exact(&mut header)?;
        // USM lengths and offsets exclude the eight-byte chunk prefix.
        let size = u32::from_be_bytes(header[4..8].try_into()?) as usize;
        let start = usize::from(u16::from_be_bytes(header[8..10].try_into()?));
        let padding = usize::from(u16::from_be_bytes(header[10..12].try_into()?));
        ensure!(
            start >= 24 && start + padding <= size && size <= 16 * 1024 * 1024,
            "invalid USM chunk"
        );
        packet.resize(size - 24, 0);
        input.read_exact(&mut packet)?;
        let payload = &packet[start - 24..size - 24 - padding];
        match (&header[..4], header[15]) {
            (b"@SFV", 0) => {
                if tracks.pictures == 0 {
                    // MPEG-1 sequence header, 1280×720 at 30000/1001 Hz.
                    ensure!(
                        payload.starts_with(&[0, 0, 1, 0xb3, 0x50, 0x02, 0xd0, 0x14]),
                        "unexpected Steam movie format"
                    );
                }
                video.write_all(payload)?;
                tracks.pictures += 1;
            }
            (b"@SFV", 2) if payload.starts_with(b"#CONTENTS END") => video_end = true,
            (b"@SFA", 0) => {
                // The two bilingual USM directories list 0 as *_en and 1 as *_jp.
                let track = match header[12] {
                    0 => &mut tracks.audio,
                    1 => &mut tracks.japanese,
                    channel => anyhow::bail!("unknown USM soundtrack {channel}"),
                };
                ensure!(
                    track.len() + payload.len() <= 64 * 1024 * 1024,
                    "oversized USM soundtrack"
                );
                track.extend_from_slice(payload);
            }
            _ => {}
        }
    }
    ensure!(
        video_end && tracks.pictures != 0 && !tracks.audio.is_empty(),
        "incomplete USM movie"
    );
    Ok(tracks)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(kind: &[u8; 4], mode: u8, payload: &[u8]) -> Vec<u8> {
        let mut bytes = vec![0; 32];
        bytes[..4].copy_from_slice(kind);
        bytes[4..8].copy_from_slice(&(24u32 + payload.len() as u32).to_be_bytes());
        bytes[9] = 24;
        bytes[15] = mode;
        bytes.extend(payload);
        bytes
    }

    #[test]
    fn separates_interleaved_movie_tracks_and_skips_metadata() -> Result<()> {
        let first = [0, 0, 1, 0xb3, 0x50, 0x02, 0xd0, 0x14];
        let mut japanese = chunk(b"@SFA", 0, b"jp");
        japanese[12] = 1;
        let bytes = [
            chunk(b"CRID", 1, b"directory"),
            chunk(b"@SFA", 1, b"header"),
            chunk(b"@SFA", 0, b"first"),
            chunk(b"@SFV", 0, &first),
            japanese,
            chunk(b"@SFA", 0, b"second"),
            chunk(b"@SFV", 0, b"video"),
            chunk(b"@SFV", 2, b"#CONTENTS END "),
        ]
        .concat();
        let mut video = Vec::new();
        let tracks = split(bytes.as_slice(), &mut video)?;
        assert_eq!(tracks.audio, b"firstsecond");
        assert_eq!(tracks.japanese, b"jp");
        assert_eq!(tracks.pictures, 2);
        assert_eq!(video, [first.as_slice(), b"video"].concat());
        assert!(split(&bytes[..bytes.len() - 1], std::io::sink()).is_err());
        Ok(())
    }
}
