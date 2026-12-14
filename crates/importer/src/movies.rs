//! Keep each original H4M once, with named mappings for every movie ID.
use crate::{dol, text};
use anyhow::{Context, Result, ensure};
use resonance_content::library::{MOVIES, Mappings};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Read, Seek},
    path::{Path, PathBuf},
};

fn movie_name(source: &str) -> Result<&'static str> {
    Ok(match source.to_ascii_lowercase().as_str() {
        "mov/op.h4m" => "opening",
        "mov/s01.h4m" => "story-introduction",
        "mov/s03.h4m" => "tower-of-salvation-appears",
        "mov/as1.h4m" => "mutated-tree-appears",
        "mov/s07.h4m" => "mana-cannon-appears",
        "mov/s08.h4m" => "mana-cannon-firing",
        "mov/s09.h4m" => "tower-of-salvation-collapse",
        "mov/as2.h4m" => "worlds-reunited",
        "mov/as3.h4m" => "great-seed-awakening",
        "mov/s10.h4m" => "derris-kharlan-revealed",
        _ => anyhow::bail!("movie source {source} has no maintained name"),
    })
}

fn movie_file(extracted: &Path, source: &str) -> Result<PathBuf> {
    let name = source.to_ascii_lowercase();
    let file = name
        .strip_prefix("mov/")
        .context("movie outside MOV directory")?;
    ensure!(
        !file.contains('/') && !file.contains('\\') && file.ends_with(".h4m"),
        "invalid movie source {source}"
    );
    Ok(extracted.join("files/MOV").join(file))
}

fn source_movie(root: &Path, source: &str) -> Result<Option<PathBuf>> {
    let first = movie_file(&root.join("disc1"), source)?;
    if first.is_file() {
        return Ok(Some(first));
    }
    let second = movie_file(&root.join("disc2"), source)?;
    Ok(second.is_file().then_some(second))
}

fn catalogue(root: &Path, selected: Option<u32>) -> Result<BTreeMap<u32, (PathBuf, String)>> {
    let mut found = BTreeMap::<u32, (PathBuf, String)>::new();
    let exe = fs::read(root.join("disc1/sys/main.dol"))?;
    for (id, row) in dol::slice(&exe, 0x801f9c80, 19 * 4)?
        .chunks_exact(4)
        .enumerate()
    {
        if selected.is_some_and(|wanted| wanted != id as u32) {
            continue;
        }
        let pointer = dol::u32(row, 0)?;
        if pointer == 0 {
            continue;
        }
        let source = text::string(&exe, pointer)?;
        match source_movie(root, &source)? {
            Some(movie) => {
                found.insert(id as u32, (movie, source));
            }
            None if movie_name(&source).is_ok() => {
                anyhow::bail!("missing movie {source} on both discs");
            }
            None => {} // Unshipped development entries in the executable table.
        }
    }
    if let Some(id) = selected {
        ensure!(
            found.contains_key(&id),
            "movie {id} has no source in the supplied GameCube files"
        );
    }
    ensure!(!found.is_empty(), "no GameCube movies were found");
    if selected.is_none() {
        ensure!(found.len() == 13, "incomplete native movie catalogue");
    }
    Ok(found)
}

pub fn cook_movies(root: &Path, library: &Path, selected: Option<u32>) -> Result<()> {
    let sources = catalogue(root, selected)?;
    let output = library.join("movies");
    let mut mappings = BTreeMap::new();
    fs::create_dir_all(&output)?;

    let mut copied = BTreeSet::new();
    for (id, (movie, source)) in sources {
        let name = movie_name(&source)?;
        let filename = format!("{name}.h4m");
        if copied.insert(name) {
            copy_movie(&movie, &output.join(&filename))
                .with_context(|| format!("import movie {source}"))?;
        }
        mappings.insert(id, filename);
    }
    crate::output::json(&library.join(MOVIES), &Mappings::new(mappings)?)
}

fn copy_movie(movie: &Path, destination: &Path) -> Result<()> {
    let mut source = fs::File::open(movie)?;
    let mut header = [0; h4m::Header::SIZE];
    source.read_exact(&mut header)?;
    let header = h4m::Header::parse(&header)?;
    // Check the playback profile without decoding any packets.
    let video = header.video();
    let audio = header.audio_info(1)?;
    header.validate_video_limits(h4m::VideoLimits {
        max_pixels: 640 * 480,
        max_frame_bytes: 4 * 1024 * 1024,
    })?;
    audio.validate_limits(h4m::AudioLimits {
        max_packet_bytes: 1024 * 1024,
        max_frames_per_packet: 65_536,
    })?;
    let frames = header.video_frames();
    let micros = header.microseconds_per_frame();
    ensure!(
        video.width() <= 640
            && video.height() <= 480
            && video.sampling() == h4m::ChromaSampling::Yuv420
            && audio.sample_rate() <= 96_000
            && (1..=100_000).contains(&frames)
            && (10_000..=100_000).contains(&micros)
            && u64::from(frames) * u64::from(micros) <= 3_600_000_000,
        "unsupported H4M dimensions, audio or timing"
    );
    let expected = h4m::Header::SIZE as u64 + u64::from(header.body_size());
    ensure!(source.metadata()?.len() == expected, "incomplete H4M movie");
    source.rewind()?;
    let copied = io::copy(&mut source, &mut fs::File::create(destination)?)?;
    ensure!(copied == expected, "H4M movie size changed during import");
    Ok(())
}
