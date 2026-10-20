use resonance_content::{
    library::{DESCRIPTOR, GAME, Library, Mod, Source, VERSION},
    movie,
};
use resonance_media::{MovieDecoder, MovieEvent, MovieStream};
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

fn write(root: &Path, path: &str, bytes: &[u8]) {
    let file = root.join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, bytes).unwrap();
}

fn pcm(frames: u32, rate: u32, value: u8) -> Vec<i16> {
    (0..frames * rate / 25)
        .flat_map(|i| {
            let left = (i as i32 - 30000 + i32::from(value)) as i16;
            [left, -left]
        })
        .collect()
}

fn check(decoder: MovieDecoder, frames: u32, value: u8, track: u8) {
    let expected = pcm(frames, decoder.format().sample_rate, value + track);
    let times = decoder.video_timestamps().unwrap();
    assert_eq!(times.len(), frames as usize);
    let mut count = 0;
    let mut actual = Vec::new();
    let start = Instant::now();
    loop {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "movie decoder stalled"
        );
        match decoder.try_next().unwrap() {
            Some(MovieEvent::Video(frame)) => {
                assert_eq!(frame.index, count);
                assert_eq!(frame.rgba.len(), (frame.width * frame.height * 4) as usize);
                assert_eq!(frame.timestamp, times[count as usize]);
                assert_eq!(
                    frame.timestamp,
                    Duration::from_millis(u64::from(count) * 40)
                );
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
                actual.extend(
                    chunk
                        .samples
                        .into_iter()
                        .map(|s| (s * 32768.).round() as i16),
                );
            }
            Some(MovieEvent::End) => break,
            None => thread::sleep(Duration::from_millis(1)),
        }
    }
    assert_eq!(count, frames);
    assert_eq!(actual, expected);
}

#[test]
fn named_movie_replacements_mods_and_retained_handles_use_current_media() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        DESCRIPTOR,
        &serde_json::to_vec(&serde_json::json!({
            "version": VERSION,
            "game": GAME
        }))
        .unwrap(),
    );
    let key = movie::Key::new("movies/opening").unwrap();
    let definition = movie::Definition {
        file: "movies/opening/movie.m1v".into(),
        audio: "movies/opening/audio.flac".into(),
        subtitles: None,
    };
    write(
        root,
        &key.entry_path(),
        &serde_json::to_vec(&definition).unwrap(),
    );
    write(
        root,
        movie::BINDINGS,
        &serde_json::to_vec(&serde_json::json!({"0":key,"7":key})).unwrap(),
    );
    let video = root.join(&definition.file);
    let audio = root.join(&definition.audio);
    fs::write(&video, MOTION).unwrap();
    fs::write(&audio, MOTION_AUDIO).unwrap();
    let library = Library::open(root, &[]).unwrap();
    let binding = library
        .document::<resonance_content::resources::NativeBindings<movie::Definition>>(
            movie::BINDINGS,
        )
        .unwrap();
    let opening = binding.target(0).unwrap();
    let alias = binding.target(7).unwrap();
    assert_eq!(opening, alias);
    let selected = movie::capture(&mut library.snapshot(), opening).unwrap();
    // Replace both paths after admission and before either worker starts.
    // Both workers must still decode the selected files without reopening either one.
    fs::rename(&video, video.with_extension("previous")).unwrap();
    fs::write(&video, ALTERNATE).unwrap();
    fs::rename(&audio, audio.with_extension("previous")).unwrap();
    fs::write(&audio, ALTERNATE_AUDIO).unwrap();
    let decoder = MovieDecoder::from_source(selected.stream, selected.audio).unwrap();
    assert_eq!(decoder.format().width, 16);
    assert_eq!(decoder.format().sample_rate, 32000);
    assert_eq!(decoder.format().audio_frames, 61440);
    check(decoder, 48, 23, 0);
    let decoder = MovieDecoder::load(&mut library.snapshot(), alias).unwrap();
    assert_eq!(decoder.format().width, 32);
    assert_eq!(decoder.format().sample_rate, 48000);
    check(decoder, 2, 71, 0);
    write(
        root,
        "localization/japanese/movies/opening/audio.flac",
        include_bytes!("data/japanese.flac"),
    );
    let undubbed = Library::open_with_languages(root, &[], "english", "japanese").unwrap();
    check(
        MovieDecoder::load(&mut undubbed.snapshot(), alias).unwrap(),
        2,
        71,
        1,
    );

    let files = [
        DESCRIPTOR,
        &key.entry_path(),
        movie::BINDINGS,
        &definition.file,
        &definition.audio,
    ]
    .into_iter()
    .map(|path| (path.to_owned(), fs::read(root.join(path)).unwrap().into()))
    .collect();
    let memory = Library::from_sources(Source::memory("movie", files).unwrap(), &[]).unwrap();
    check(
        MovieDecoder::load(&mut memory.snapshot(), opening).unwrap(),
        2,
        71,
        0,
    );

    let layer = tempfile::tempdir().unwrap();
    let modified = layer.path();
    write(
        modified,
        movie::BINDINGS,
        &serde_json::to_vec(&serde_json::json!({"0":key,"7":key})).unwrap(),
    );
    write(
        modified,
        &key.entry_path(),
        &serde_json::to_vec(&definition).unwrap(),
    );
    write(modified, &definition.audio, SHORT_AUDIO);
    write(modified, &definition.file, SHORT);
    let modded = Library::open(
        root,
        &[Mod {
            name: "alternate".into(),
            root: modified.to_owned(),
        }],
    )
    .unwrap();
    let mut snapshot = modded.snapshot();
    let selected = movie::capture(&mut snapshot, opening).unwrap();
    for path in [&key.entry_path(), &definition.file, &definition.audio] {
        assert!(snapshot.overrides().iter().any(|o| &o.path == path));
    }
    // This also guards against workers accidentally using the unmodified base.
    fs::rename(
        modified.join(&definition.file),
        modified.join("selected.m1v"),
    )
    .unwrap();
    fs::rename(
        modified.join(&definition.audio),
        modified.join("selected.flac"),
    )
    .unwrap();
    check(
        MovieDecoder::from_source(selected.stream, selected.audio).unwrap(),
        1,
        199,
        0,
    );
    check(
        MovieDecoder::load(&mut library.snapshot(), opening).unwrap(),
        2,
        71,
        0,
    );
    write(
        root,
        &key.entry_path(),
        &serde_json::to_vec(&movie::Definition {
            audio: "movies/missing.flac".into(),
            ..definition
        })
        .unwrap(),
    );
    assert_eq!(
        MovieDecoder::load(&mut library.snapshot(), opening)
            .unwrap()
            .format()
            .width,
        32
    );
    let reopened = Library::open(root, &[]).unwrap();
    assert!(MovieDecoder::load(&mut reopened.snapshot(), opening).is_err());
}

#[test]
fn rejects_mismatched_durations_and_truncated_soundtracks() {
    let root = tempfile::tempdir().unwrap();
    let video = root.path().join("movie.m1v");
    let audio = root.path().join("audio.flac");
    fs::write(&video, MOTION).unwrap();
    // Declare one extra sample frame in the FLAC stream info.
    let mut truncated = MOTION_AUDIO.to_vec();
    truncated[25] += 1;
    for bytes in [SHORT_AUDIO, &truncated] {
        fs::write(&audio, bytes).unwrap();
        let decoder = MovieDecoder::open(&video, &audio).unwrap();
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
}

#[test]
fn full_video_queues_do_not_block_audio_or_discard_future_frames() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/motion.m1v");
    let expected = pcm(48, 32000, 23);
    let decoder = MovieDecoder::open(&path, &path.with_extension("flac")).unwrap();
    let stream = MovieStream::start(decoder, VecDeque::new(), 32000).unwrap();
    let pcm = stream.audio();
    let mut source = pcm.source(false, 1.);
    let mut actual = Vec::new();
    // Play all audio without consuming video: the bounded video queue fills
    // and stops video decoding while FLAC keeps progressing.
    while actual.len() < expected.len() {
        let frames = 1024.min((expected.len() - actual.len()) / 2);
        stream
            .wait_for_audio(frames as u64, Duration::from_secs(5))
            .unwrap();
        for _ in 0..frames * 2 {
            actual.push((source.next().unwrap() * 32768.).round() as i16);
        }
    }
    stream.wait_for_audio(1, Duration::from_secs(5)).unwrap();
    assert!(source.next().is_none());
    assert_eq!(pcm.underruns(), 0);
    assert_eq!(actual, expected);
    assert!(!stream.complete(), "video has not finished yet");

    // The consumer can resume from frame zero. Backpressure preserves the
    // decoded frames instead of dropping images that have not been displayed.
    let started = Instant::now();
    let mut video = 0;
    loop {
        stream.check().unwrap();
        while let Some(frame) = stream.try_video().unwrap() {
            assert_eq!(frame.index, video);
            assert_eq!(
                frame.timestamp,
                Duration::from_millis(u64::from(video) * 40)
            );
            video += 1;
        }
        if stream.complete() && video == 48 {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(video, 48);
}
