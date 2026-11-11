//! Audio delivery never waits for the presentation thread to drain video.
use crate::{
    AudioChunk, MovieDecoder, MovieEvent, Mpeg1, Track, VideoFrame, decoder, output::Resampler,
};
use anyhow::{Result, ensure};
use resonance_audio::playback::{Converter, Pcm, SOURCE_BLOCK};
use std::{
    collections::VecDeque,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

struct Shared {
    audio: Arc<Pcm>,
    cancelled: AtomicBool,
    error: OnceLock<String>,
}
impl Shared {
    fn feed(&self, decoder: Track<AudioChunk>, input_rate: u32, output_rate: u32) -> Result<()> {
        let mut resampler = (input_rate != output_rate)
            .then(|| Resampler::between(input_rate, output_rate))
            .transpose()?;
        let mut decoded = 0;
        let mut written = 0;
        let mut converted = Vec::new();
        let mut push = |samples: Vec<f32>| -> Result<()> {
            if samples.is_empty() {
                return Ok(());
            }
            while !self.audio.needs_data() {
                if self.cancelled.load(Ordering::Acquire) {
                    return Ok(());
                }
                thread::sleep(Duration::from_millis(1));
            }
            let frames = samples.len() as u64 / 2;
            self.audio.push(written, samples)?;
            written += frames;
            Ok(())
        };
        while !self.cancelled.load(Ordering::Acquire) {
            if let Some(chunk) = decoder.try_next()? {
                ensure!(chunk.start_frame == decoded, "discontinuous movie audio");
                decoded += chunk.samples.len() as u64 / 2;
                let Some(resampler) = &mut resampler else {
                    push(chunk.samples)?;
                    continue;
                };
                let (frames, remainder) = chunk.samples.as_chunks::<2>();
                ensure!(remainder.is_empty(), "incomplete movie stereo frame");
                for block in frames.chunks(SOURCE_BLOCK) {
                    resampler.convert(block, &mut converted)?;
                    // Upsampling a whole FLAC packet can exceed the PCM block limit.
                    if converted.len() >= 1024 {
                        push(std::mem::take(&mut converted).into_flattened())?;
                    }
                }
            } else if decoder.complete() {
                if let Some(mut resampler) = resampler {
                    resampler.finish(&mut converted)?;
                    push(converted.into_flattened())?;
                }
                self.audio.finish();
                break;
            } else {
                thread::sleep(Duration::from_millis(1));
            }
        }
        Ok(())
    }
}
pub struct MovieStream {
    shared: Arc<Shared>,
    video: VideoStream,
}
impl MovieStream {
    /// Deliver both prepared and newly decoded audio at the requested output rate.
    pub fn start(decoder: MovieDecoder, prepared: VecDeque<MovieEvent>, rate: u32) -> Result<Self> {
        ensure!(rate > 0, "invalid movie output rate");
        for event in prepared {
            match event {
                MovieEvent::Audio(chunk) => decoder.audio.queue().prepared.push_back(chunk),
                MovieEvent::Video(frame) => decoder.video.track.queue().prepared.push_back(frame),
                MovieEvent::End => anyhow::bail!("movie ended during preparation"),
            }
        }
        let shared = Arc::new(Shared {
            audio: Arc::new(Pcm::new(rate)),
            cancelled: AtomicBool::new(false),
            error: OnceLock::new(),
        });
        let state = shared.clone();
        thread::Builder::new()
            .name("resonance-movie-feed".into())
            .spawn(move || {
                if let Err(error) = state.feed(decoder.audio, decoder.format.sample_rate, rate) {
                    let _ = state.error.set(format!("{error:#}"));
                }
            })?;
        Ok(Self {
            shared,
            video: decoder.video,
        })
    }
    pub fn audio(&self) -> Arc<Pcm> {
        self.shared.audio.clone()
    }
    /// Return the newest due picture and keep up to `lookahead` future pictures.
    /// Use `None` to prebuffer and `Duration::MAX` to drain after audio ends.
    pub fn advance_video(
        &self,
        frames: &mut VecDeque<VideoFrame>,
        lookahead: usize,
        position: Option<Duration>,
    ) -> Result<Option<VideoFrame>> {
        self.video.advance_video(frames, lookahead, position)
    }
    pub fn try_video(&self) -> Result<Option<VideoFrame>> {
        self.video.track.try_next()
    }
    pub fn complete(&self) -> bool {
        self.shared.audio.finished() && self.video_complete()
    }
    pub fn video_complete(&self) -> bool {
        self.video.video_complete()
    }
    /// Offline consumers can outrun decoding after loading or GPU stalls. Wait
    /// before pulling PCM; live mixer and device callbacks must never call this.
    pub fn wait_for_audio(&self, frames: u64, timeout: Duration) -> Result<()> {
        let started = Instant::now();
        loop {
            self.check()?;
            if self.shared.audio.finished() || self.shared.audio.buffered() >= frames {
                return Ok(());
            }
            ensure!(
                started.elapsed() < timeout,
                "movie audio preparation timed out: {frames} frames requested, {} buffered",
                self.shared.audio.buffered()
            );
            thread::sleep(Duration::from_millis(1));
        }
    }
    pub fn check(&self) -> Result<()> {
        if let Some(error) = self.shared.error.get() {
            anyhow::bail!("movie feed failed: {error}");
        }
        Ok(())
    }
}
impl Drop for MovieStream {
    fn drop(&mut self) {
        self.shared.cancelled.store(true, Ordering::Release);
    }
}

/// A bounded decoder driven by the caller's clock. Credits supply their own
/// music, so they need only this part of ordinary movie playback.
pub struct VideoStream {
    pub(super) track: Track<VideoFrame>,
}

impl Mpeg1 {
    /// Credits use the music clock, independent of the background duration.
    pub fn stream(self) -> Result<VideoStream> {
        VideoStream::start(self, 2, None)
    }
}

impl VideoStream {
    pub(super) fn start(
        mut reader: Mpeg1,
        capacity: usize,
        audio_duration: Option<Duration>,
    ) -> Result<Self> {
        // Even late pictures may be references for the next frame. Decode
        // in order and let the consumer choose the newest due picture.
        let mut count = 0;
        let track = Track::decode("movie-video-decoder", capacity, move || {
            let frame = reader.next_frame()?;
            if frame.is_some() {
                count += 1;
            } else {
                ensure!(count != 0, "movie contains no video frames");
                if let Some(audio) = audio_duration {
                    let video = decoder::timestamp(reader.rate, count);
                    ensure!(
                        video.abs_diff(audio) < Duration::from_millis(100),
                        "movie audio and video durations disagree: {audio:?} audio, {video:?} video"
                    );
                }
            }
            Ok(frame)
        })?;
        Ok(Self { track })
    }

    pub fn advance_video(
        &self,
        frames: &mut VecDeque<VideoFrame>,
        lookahead: usize,
        position: Option<Duration>,
    ) -> Result<Option<VideoFrame>> {
        let mut latest = None;
        loop {
            if let Some(position) = position
                && frames
                    .front()
                    .is_some_and(|frame| frame.timestamp <= position)
            {
                latest = frames.pop_front();
                continue;
            }
            if frames.len() >= lookahead {
                break;
            }
            let Some(frame) = self.track.try_next()? else {
                break;
            };
            frames.push_back(frame);
        }
        Ok(latest)
    }

    pub fn video_complete(&self) -> bool {
        self.track.complete()
    }
}
