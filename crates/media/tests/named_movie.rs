use anyhow::Result;
use resonance_content::{
    library::{DESCRIPTOR, GAME, Library, Mod, Source, VERSION},
    movie,
    resources::NativeBindings,
};
use resonance_media::{MovieDecoder, MovieEvent, MovieStream, VideoFrame};
use std::{
    collections::VecDeque,
    fs,
    path::Path,
    thread,
    time::{Duration, Instant},
};

const MOTION: &[u8] = include_bytes!("data/motion.m1v");
const MOTION_AUDIO: &[u8] = include_bytes!("data/motion.flac");
const ALTERNATE: &[u8] = include_bytes!("data/alternate.m1v");
const ALTERNATE_AUDIO: &[u8] = include_bytes!("data/alternate.flac");
const SHORT: &[u8] = include_bytes!("data/short.m1v");
const SHORT_AUDIO: &[u8] = include_bytes!("data/short.flac");

fn write(root: &Path, path: &str, bytes: &[u8]) -> Result<()> {
    let file = root.join(path);
    fs::create_dir_all(file.parent().unwrap())?;
    fs::write(file, bytes)?;
    Ok(())
}

fn pcm(frames: u32, rate: u32, value: u8) -> Vec<i16> {
    (0..frames * rate / 25)
        .flat_map(|i| {
            let left = (i as i32 - 30000 + i32::from(value)) as i16;
            [left, -left]
        })
        .collect()
}

fn expect_frame(frame: &VideoFrame, index: u32) {
    assert_eq!(frame.index, index);
    assert_eq!(
        frame.timestamp,
        Duration::from_millis(u64::from(index) * 40)
    );
}

fn as_pcm(sample: f32) -> i16 {
    (sample * 32768.).round() as i16
}

fn check(decoder: MovieDecoder, frames: u32, value: u8, track: u8) -> Result<()> {
    let expected = pcm(frames, decoder.format().sample_rate, value + track);
    let times = decoder.video_timestamps()?;
    assert_eq!(times.len(), frames as usize);
    let mut count = 0;
    let mut actual = Vec::new();
    let start = Instant::now();
    loop {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "movie decoder stalled"
        );
        match decoder.try_next()? {
            Some(MovieEvent::Video(frame)) => {
                expect_frame(&frame, count);
                assert_eq!(frame.rgba.len(), (frame.width * frame.height * 4) as usize);
                assert_eq!(frame.timestamp, times[count as usize]);
                // Luma increases in display order, including reordered B pictures.
                // Fixed Cb/Cr of 144/112 also exercises clipping of the red channel.
                let luma = f32::from(value + count as u8 - 16) * 1.164;
                let rgb = [luma - 25.54, luma + 6.74, luma + 32.27].map(|v| v.round() as u8);
                for pixel in frame.rgba.as_chunks::<4>().0 {
                    assert_eq!(pixel[3], 255);
                    assert!(
                        pixel.iter().zip(rgb).all(|(&a, b)| a.abs_diff(b) <= 1),
                        "{pixel:?} vs {rgb:?}"
                    );
                }
                count += 1;
            }
            Some(MovieEvent::Audio(chunk)) => {
                assert_eq!(chunk.start_frame, actual.len() as u64 / 2);
                actual.extend(chunk.samples.into_iter().map(as_pcm));
            }
            Some(MovieEvent::End) => break,
            None => thread::sleep(Duration::from_millis(1)),
        }
    }
    assert_eq!(count, frames);
    assert_eq!(actual, expected);
    Ok(())
}

#[test]
fn named_movie_replacements_mods_and_retained_handles_use_current_media() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let descriptor = serde_json::json!({"version": VERSION,"game": GAME});
    write(root, DESCRIPTOR, &serde_json::to_vec(&descriptor)?)?;
    let key = movie::Key::new("movies/opening")?;
    let definition = movie::Definition {
        file: "movies/opening/movie.m1v".into(),
        audio: "movies/opening/audio.flac".into(),
        subtitles: None,
    };
    let entry = key.entry_path();
    let doc = serde_json::to_vec(&definition)?;
    let names = serde_json::to_vec(&serde_json::json!({"0":key,"7":key}))?;
    let install = |root: &Path, video: &[u8], audio: &[u8]| {
        write(root, movie::BINDINGS, &names)?;
        write(root, &entry, &doc)?;
        write(root, &definition.file, video)?;
        write(root, &definition.audio, audio)
    };
    install(root, MOTION, MOTION_AUDIO)?;
    let library = Library::open(root, &[])?;
    let binding = library.document::<NativeBindings<movie::Definition>>(movie::BINDINGS)?;
    let opening = binding.target(0)?;
    let alias = binding.target(7)?;
    assert_eq!(opening, alias);
    let selected = movie::capture(&mut library.snapshot(), opening)?;
    // Replace both paths after admission and before either worker starts.
    // Both workers must still decode the selected files without reopening either one.
    for (name, data) in [
        (&definition.file, ALTERNATE),
        (&definition.audio, ALTERNATE_AUDIO),
    ] {
        let path = root.join(name);
        fs::rename(&path, path.with_extension("previous"))?;
        fs::write(path, data)?;
    }
    let decoder = MovieDecoder::from_source(selected.stream, selected.audio)?;
    let format = decoder.format();
    assert_eq!(
        (format.width, format.sample_rate, format.audio_frames),
        (16, 32000, 61440)
    );
    check(decoder, 48, 23, 0)?;
    let decoder = MovieDecoder::load(&mut library.snapshot(), alias)?;
    assert_eq!(
        (decoder.format().width, decoder.format().sample_rate),
        (32, 48000)
    );
    check(decoder, 2, 71, 0)?;
    let alternate = |lib: &Library, key: &movie::Key, track| {
        check(MovieDecoder::load(&mut lib.snapshot(), key)?, 2, 71, track)
    };
    let path = "localization/japanese/movies/opening/audio.flac";
    write(root, path, include_bytes!("data/japanese.flac"))?;
    let undubbed = Library::open_with_languages(root, &[], "english", "japanese")?;
    alternate(&undubbed, alias, 1)?;

    let mut files = std::collections::BTreeMap::new();
    for path in [
        DESCRIPTOR,
        &entry,
        movie::BINDINGS,
        &definition.file,
        &definition.audio,
    ] {
        files.insert(path.to_owned(), fs::read(root.join(path))?.into());
    }
    let memory = Library::from_sources(Source::memory("movie", files)?, &[])?;
    alternate(&memory, opening, 0)?;

    let layer = tempfile::tempdir()?;
    let modified = layer.path();
    install(modified, SHORT, SHORT_AUDIO)?;
    let patch = Mod {
        name: "alternate".into(),
        root: modified.to_owned(),
    };
    let modded = Library::open(root, &[patch])?;
    let mut snapshot = modded.snapshot();
    let selected = movie::capture(&mut snapshot, opening)?;
    for path in [&entry, &definition.file, &definition.audio] {
        assert!(snapshot.overrides().iter().any(|o| &o.path == path));
    }
    // This also guards against workers accidentally using the unmodified base.
    for (name, moved) in [
        (&definition.file, "selected.m1v"),
        (&definition.audio, "selected.flac"),
    ] {
        fs::rename(modified.join(name), modified.join(moved))?;
    }
    let decoder = MovieDecoder::from_source(selected.stream, selected.audio)?;
    check(decoder, 1, 199, 0)?;
    alternate(&library, opening, 0)?;
    let invalid = movie::Definition {
        audio: "movies/missing.flac".into(),
        ..definition
    };
    write(root, &entry, &serde_json::to_vec(&invalid)?)?;
    let retained = MovieDecoder::load(&mut library.snapshot(), opening)?;
    assert_eq!(retained.format().width, 32);
    let reopened = Library::open(root, &[])?;
    assert!(MovieDecoder::load(&mut reopened.snapshot(), opening).is_err());
    Ok(())
}

#[test]
fn rejects_mismatched_durations_and_truncated_soundtracks() -> Result<()> {
    let root = tempfile::tempdir()?;
    let video = root.path().join("movie.m1v");
    let audio = root.path().join("audio.flac");
    fs::write(&video, MOTION)?;
    // Declare one extra sample frame in the FLAC stream info.
    let mut truncated = MOTION_AUDIO.to_vec();
    truncated[25] += 1;
    for bytes in [SHORT_AUDIO, &truncated] {
        fs::write(&audio, bytes)?;
        let decoder = MovieDecoder::open(&video, &audio)?;
        let started = Instant::now();
        while let Ok(event) = decoder.try_next() {
            assert!(started.elapsed() < Duration::from_secs(5));
            match event {
                Some(MovieEvent::End) => panic!("accepted an inconsistent soundtrack"),
                None => thread::sleep(Duration::from_millis(1)),
                _ => {}
            }
        }
    }
    Ok(())
}

#[test]
fn full_video_queues_do_not_block_audio_or_discard_future_frames() -> Result<()> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/motion.m1v");
    let expected = pcm(48, 32000, 23);
    let decoder = MovieDecoder::open(&path, &path.with_extension("flac"))?;
    let stream = MovieStream::start(decoder, VecDeque::new(), 32000)?;
    let pcm = stream.audio();
    let mut source = pcm.source(false, 1.);
    let mut actual = Vec::new();
    // Play all audio without consuming video: the bounded video queue fills
    // and stops video decoding while FLAC keeps progressing.
    while actual.len() < expected.len() {
        let frames = 1024.min((expected.len() - actual.len()) / 2);
        stream.wait_for_audio(frames as u64, Duration::from_secs(5))?;
        for _ in 0..frames {
            actual.extend(source.next().unwrap().map(as_pcm));
        }
    }
    stream.wait_for_audio(1, Duration::from_secs(5))?;
    assert!(source.next().is_none());
    assert_eq!(pcm.underruns(), 0);
    assert_eq!(actual, expected);
    assert!(!stream.complete(), "video has not finished yet");

    // The consumer can resume from frame zero. Backpressure preserves the
    // decoded frames instead of dropping images that have not been displayed.
    let started = Instant::now();
    let mut video = 0;
    loop {
        stream.check()?;
        while let Some(frame) = stream.video.try_video()? {
            expect_frame(&frame, video);
            video += 1;
        }
        if stream.complete() && video == 48 {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(video, 48);
    Ok(())
}
