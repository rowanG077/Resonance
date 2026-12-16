use resonance_content::{
    library::{DESCRIPTOR, GAME, Library, Mod, Source, VERSION},
    movie,
};
use resonance_media::{MovieDecoder, MovieEvent, MovieStream};
use std::{
    collections::VecDeque,
    fs,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

struct Root(PathBuf);
impl Root {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = Self(std::env::temp_dir().join(format!(
            "named-movie-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        )));
        fs::create_dir_all(&root.0).unwrap();
        root
    }
    fn write(&self, path: &str, bytes: &[u8]) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const MOTION: &[u8] = include_bytes!("data/motion.mkv");
const ALTERNATE: &[u8] = include_bytes!("data/alternate.mkv");
const SHORT: &[u8] = include_bytes!("data/short.mkv");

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
                let rgb = [value + count as u8, 17, 201];
                for pixel in frame.rgba.as_chunks::<4>().0 {
                    assert_eq!(pixel[3], 255);
                    assert!(
                        pixel.iter().zip(rgb).all(|(&a, b)| a.abs_diff(b) <= 3),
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
    let root = Root::new();
    root.write(
        DESCRIPTOR,
        &serde_json::to_vec(&serde_json::json!({
            "version": VERSION,
            "game": GAME
        }))
        .unwrap(),
    );
    let key = movie::Key::new("movies/opening").unwrap();
    let definition = movie::Definition {
        file: "movies/opening/movie.mkv".into(),
        subtitles: None,
    };
    root.write(&key.entry_path(), &serde_json::to_vec(&definition).unwrap());
    root.write(
        movie::BINDINGS,
        &serde_json::to_vec(&serde_json::json!({"0":key,"7":key})).unwrap(),
    );
    let video = root.0.join(&definition.file);
    fs::write(&video, MOTION).unwrap();
    let library = Library::open(&root.0, &[]).unwrap();
    let binding = library
        .document::<resonance_content::resources::NativeBindings<movie::Definition>>(
            movie::BINDINGS,
        )
        .unwrap();
    let opening = binding.target(0).unwrap();
    let alias = binding.target(7).unwrap();
    assert_eq!(opening, alias);
    let selected = movie::capture(&mut library.snapshot(), opening).unwrap();
    // Replace the pathname after admission and before either worker starts.
    // Both workers must still decode the selected file, without reopening it.
    fs::rename(&video, video.with_extension("previous")).unwrap();
    fs::write(&video, ALTERNATE).unwrap();
    let decoder = MovieDecoder::from_source(selected, 0).unwrap();
    assert_eq!(decoder.format().width, 16);
    assert_eq!(decoder.format().sample_rate, 32000);
    assert_eq!(decoder.format().audio_frames, None);
    check(decoder, 48, 23, 0);
    let decoder = MovieDecoder::load(&mut library.snapshot(), alias).unwrap();
    assert_eq!(decoder.format().width, 32);
    assert_eq!(decoder.format().sample_rate, 48000);
    check(decoder, 2, 71, 0);
    check(MovieDecoder::open(&video, 1).unwrap(), 2, 71, 1);

    let files = [
        DESCRIPTOR,
        &key.entry_path(),
        movie::BINDINGS,
        &definition.file,
    ]
    .into_iter()
    .map(|path| (path.to_owned(), fs::read(root.0.join(path)).unwrap().into()))
    .collect();
    let memory = Library::from_sources(Source::memory("movie", files).unwrap(), &[]).unwrap();
    check(
        MovieDecoder::load(&mut memory.snapshot(), opening).unwrap(),
        2,
        71,
        0,
    );

    let modified = Root::new();
    modified.write(
        movie::BINDINGS,
        &serde_json::to_vec(&serde_json::json!({"0":key,"7":key})).unwrap(),
    );
    modified.write(&key.entry_path(), &serde_json::to_vec(&definition).unwrap());
    modified.write(&definition.file, b"");
    modified.write(&definition.file, SHORT);
    let modded = Library::open(
        &root.0,
        &[Mod {
            name: "alternate".into(),
            root: modified.0.clone(),
        }],
    )
    .unwrap();
    let mut snapshot = modded.snapshot();
    let selected = movie::capture(&mut snapshot, opening).unwrap();
    assert!(
        snapshot
            .overrides()
            .iter()
            .any(|o| o.path == key.entry_path())
    );
    assert!(
        snapshot
            .overrides()
            .iter()
            .any(|o| o.path == definition.file)
    );
    // This also guards against workers accidentally using the unmodified base.
    fs::rename(
        modified.0.join(&definition.file),
        modified.0.join("selected.mkv"),
    )
    .unwrap();
    check(MovieDecoder::from_source(selected, 0).unwrap(), 1, 199, 0);
    check(
        MovieDecoder::load(&mut library.snapshot(), opening).unwrap(),
        2,
        71,
        0,
    );
    let error = MovieDecoder::open(&video, 2).err().unwrap();
    assert!(format!("{error:#}").contains("movie has no audio track 2"));
    root.write(
        &key.entry_path(),
        &serde_json::to_vec(&movie::Definition {
            file: "movies/missing.mkv".into(),
            subtitles: None,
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
    let reopened = Library::open(&root.0, &[]).unwrap();
    assert!(MovieDecoder::load(&mut reopened.snapshot(), opening).is_err());
}

#[test]
fn rejects_mismatched_durations_and_truncated_soundtracks() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("mismatched.mkv");
    // Move the final JPEG packet forward by 220 ms relative to its cluster.
    let mut delayed = MOTION.to_vec();
    let pts = delayed.windows(2).rposition(|w| w == [0xff, 0xd8]).unwrap() - 3;
    let offset = u16::from_be_bytes(delayed[pts..pts + 2].try_into().unwrap());
    delayed[pts..pts + 2].copy_from_slice(&(offset + 220).to_be_bytes());

    // Declare one extra sample frame in the FLAC stream info.
    let mut truncated = MOTION.to_vec();
    let at = truncated.windows(4).position(|w| w == b"fLaC").unwrap() + 18;
    let packed = u64::from_be_bytes(truncated[at..at + 8].try_into().unwrap());
    truncated[at..at + 8].copy_from_slice(&(packed | 61441).to_be_bytes());
    for (bytes, expected) in [
        (delayed, "audio and video durations disagree"),
        (truncated, "movie audio ended early"),
    ] {
        fs::write(&path, bytes).unwrap();
        let decoder = MovieDecoder::open(&path, 0).unwrap();
        let started = Instant::now();
        loop {
            assert!(started.elapsed() < Duration::from_secs(5));
            match decoder.try_next() {
                Err(error) => {
                    assert!(error.to_string().contains(expected), "{error}");
                    break;
                }
                Ok(Some(MovieEvent::End)) => panic!("accepted mismatched durations"),
                Ok(None) => thread::sleep(Duration::from_millis(1)),
                _ => {}
            }
        }
    }
}

#[test]
fn full_video_queues_do_not_block_audio_or_discard_future_frames() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("movie.mkv");
    fs::write(&path, MOTION).unwrap();
    let expected = pcm(48, 32000, 23);
    let decoder = MovieDecoder::open(&path, 0).unwrap();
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
