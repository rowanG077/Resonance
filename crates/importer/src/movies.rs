//! Keep each original H4M once, with named mappings for every movie ID.
use crate::{dol, text};
use anyhow::{Context, Result, ensure};
use resonance_content::{movie, resources::NativeBindings};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Read, Seek},
    path::{Path, PathBuf},
};

#[test]
fn selected_movie_keeps_all_declared_bindings_without_reading_other_media() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let table = 0x801f9c80u32;
    let mut executable = vec![0; 0x100 + 19 * 4];
    for (ids, source) in [(&[0][..], "mov/op.h4m"), (&[1, 12][..], "mov/s01.h4m")] {
        let pointer = table + executable.len() as u32 - 0x100;
        for id in ids {
            let at = 0x100 + id * 4;
            executable[at..at + 4].copy_from_slice(&pointer.to_be_bytes());
        }
        executable.extend_from_slice(source.as_bytes());
        executable.push(0);
    }
    let length = executable.len() as u32 - 0x100;
    for (at, value) in [(0, 0x100), (0x48, table), (0x90, length)] {
        executable[at..at + 4].copy_from_slice(&value.to_be_bytes());
    }
    crate::output::write(&directory.path().join("disc1/sys/main.dol"), &executable)?;
    let movie = directory.path().join("disc1/files/MOV/op.h4m");
    crate::output::write(&movie, b"source selection does not decode movie bytes")?;
    let (bindings, sources) = catalogue(directory.path(), Some(0))?;
    assert_eq!(sources.keys().copied().collect::<Vec<_>>(), [0]);
    assert_eq!(sources[&0].0, movie);
    assert_eq!(bindings.iter().count(), 3);
    assert_eq!(bindings.target(0)?.as_str(), "movies/opening");
    assert_eq!(bindings.target(1)?.as_str(), "movies/story-introduction");
    assert_eq!(
        bindings.target(12)?.as_str(),
        "movies/story-introduction-unsubtitled"
    );
    assert!(catalogue(directory.path(), Some(12)).is_err());
    assert_eq!(
        fs::read(directory.path().join("disc1/sys/main.dol"))?,
        executable
    );
    Ok(())
}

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

type MovieSources = BTreeMap<u32, (PathBuf, String)>;

fn catalogue(
    root: &Path,
    selected: Option<u32>,
) -> Result<(NativeBindings<movie::Definition>, MovieSources)> {
    let mut found = MovieSources::new();
    let mut bindings = Vec::new();
    let exe = fs::read(root.join("disc1/sys/main.dol"))?;
    for (id, row) in dol::slice(&exe, 0x801f9c80, 19 * 4)?
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
    {
        let pointer = dol::u32(row, 0)?;
        if pointer == 0 {
            continue;
        }
        let source = text::string(&exe, pointer)?;
        let name = match movie_name(&source) {
            Ok(name) => name,
            Err(error) => {
                // Unshipped development entries have neither a maintained name nor media.
                ensure!(source_movie(root, &source)?.is_none(), "{error}");
                continue;
            }
        };
        let owner = if id == 12 {
            "story-introduction-unsubtitled"
        } else {
            name
        };
        bindings.push((id as u32, movie::Key::new(format!("movies/{owner}"))?));
        if selected.is_some_and(|wanted| wanted != id as u32) {
            continue;
        }
        let movie = source_movie(root, &source)?
            .with_context(|| format!("missing movie {source} on both discs"))?;
        found.insert(id as u32, (movie, source));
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
    Ok((NativeBindings::new(bindings)?, found))
}

pub fn cook(root: &Path, library: &Path, selected: Option<u32>) -> Result<()> {
    let (mappings, sources) = catalogue(root, selected)?;
    let output = library.join("movies");
    let mut converted = BTreeSet::new();
    let mut jobs = Vec::new();
    for (movie, source) in sources.values() {
        let name = movie_name(source)?;
        if converted.insert(name) {
            jobs.push((name, movie, source));
        }
    }
    let mut paths = sources
        .keys()
        .map(|&id| Ok(mappings.target(id)?.entry_path()))
        .collect::<Result<Vec<_>>>()?;
    paths.extend(
        jobs.iter()
            .map(|(name, _, _)| format!("movies/{name}/movie.h4m")),
    );
    let scopes = if selected.is_some() {
        paths
            .iter()
            .map(|path| crate::output::Scope::File(path))
            .collect()
    } else {
        vec![crate::output::Scope::Tree("movies")]
    };
    crate::output::clear_scopes(library, &[root], &scopes)?;
    crate::parallel::for_each(&jobs, |index, &(name, movie, source)| {
        eprintln!("  [{}/{} jobs] Movie: {name}", index + 1, jobs.len());
        fs::create_dir_all(output.join(name))?;
        copy_movie(movie, &output.join(name).join("movie.h4m"))
            .with_context(|| format!("import movie {source}"))
    })?;
    let subtitles = sources
        .contains_key(&1)
        .then(|| crate::dialogue_font::movie_subtitles(root))
        .transpose()?;
    let mut published = BTreeSet::new();
    for (id, key) in mappings.iter() {
        let Some((_, source)) = sources.get(&id) else {
            continue;
        };
        if published.insert(key.clone()) {
            crate::output::resource(
                library,
                key,
                &movie::Definition {
                    file: format!("movies/{}/movie.h4m", movie_name(source)?),
                    subtitles: if id == 1 { subtitles.clone() } else { None },
                },
            )?;
        }
    }
    crate::output::json(&library.join(movie::BINDINGS), &mappings)?;
    Ok(())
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
