use resonance_content::{library::Library, movie};
mod common;
use std::{
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

fn cooked_library() -> Library {
    let root = std::env::var_os("RESONANCE_COOKED_TEST_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../local/steam-assets")
        });
    Library::open(&root, &[]).unwrap()
}

#[test]
#[ignore = "requires a locally cooked story movie, never opens an audio device"]
fn cancellation_after_admission_releases_active_decoders() {
    let library = cooked_library();
    let key = library.native_key::<movie::Definition>(1).unwrap();
    // Exercise immediate cancellation and cancellation at different decode positions.
    for delay in [0, 1, 2, 4, 8, 16] {
        for _ in 0..8 {
            let decoder = common::load(&library, &key).unwrap();
            thread::sleep(Duration::from_millis(delay));
            let started = Instant::now();
            drop(decoder);
            assert!(started.elapsed() < Duration::from_secs(5));
        }
    }
}

#[test]
#[ignore = "requires the cooked Steam opening and story introduction, run optimized"]
fn decodes_steam_movies_on_the_original_picture_clock() {
    let library = cooked_library();
    for (selector, pictures) in [(0, 3630), (1, 1918)] {
        let key = library.native_key::<movie::Definition>(selector).unwrap();
        let decoder = common::load(&library, &key).unwrap();
        let times = decoder.video_timestamps().unwrap();
        assert_eq!(times.len(), pictures);
        assert_eq!(
            times[pictures - 1],
            Duration::from_secs_f64((pictures - 1) as f64 * 1001.0 / 30_000.0)
        );
        let mut video = 0;
        let audio = common::inspect(
            &decoder,
            Duration::from_secs(120),
            |frame| {
                assert_eq!(frame.index as usize, video);
                assert_eq!(frame.timestamp, times[video]);
                assert_eq!((frame.width, frame.height), (1280, 720));
                video += 1;
            },
            |_| {},
        )
        .unwrap();
        assert_eq!(video, pictures);
        assert_eq!(audio, (pictures as u64 * 1001 * 48000 + 15000) / 30000);
    }
}
