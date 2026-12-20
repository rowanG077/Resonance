use anyhow::{Context, Result};
use resonance_content::{library::Library, movie};
use resonance_media::{MovieStream, VideoFrame};
use std::time::{Duration, Instant};

pub fn load(library: &Library, key: &movie::Key) -> Result<MovieStream> {
    let source = movie::capture(&mut library.snapshot(), key)?;
    MovieStream::from_source(source.stream, source.audio, None)
        .with_context(|| format!("movie {key}"))
}

/// Drain both bounded workers independently through the same PCM source used
/// by playback. Never read past the queue or accept a partial final packet.
pub fn inspect(
    stream: &MovieStream,
    timeout: Duration,
    mut picture: impl FnMut(VideoFrame),
    mut sample: impl FnMut([f32; 2]),
) -> Result<u64> {
    let buffer = stream.audio();
    let mut source = buffer.source(false, 1.);
    let start = Instant::now();
    let mut frames = 0;
    loop {
        stream.check()?;
        assert!(start.elapsed() < timeout, "movie decoder stalled");
        while let Some(frame) = stream.video.try_video()? {
            picture(frame);
        }
        let count = buffer.buffered();
        for _ in 0..count {
            sample(source.next().unwrap());
        }
        frames += count;
        if stream.complete() && buffer.buffered() == 0 {
            assert!(source.next().is_none());
            assert_eq!(frames, stream.format.audio_frames);
            return Ok(frames);
        }
        if count == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
