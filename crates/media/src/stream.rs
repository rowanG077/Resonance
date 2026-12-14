//! Audio delivery never waits for the presentation thread to drain video.
use crate::{AudioChunk, MovieDecoder, MovieEvent, Track, VideoFrame, output::Resampler};
use anyhow::{Result, ensure};
use resonance_playback::{Converter, Pcm, SOURCE_BLOCK};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

struct Shared {
    audio: Arc<Pcm>,
    cancelled: AtomicBool,
    error: Mutex<Option<String>>,
}
impl Shared {
    fn feed(
        &self,
        mut prepared: VecDeque<AudioChunk>,
        decoder: Track<AudioChunk>,
        input_rate: u32,
        output_rate: u32,
    ) -> Result<()> {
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
            let chunk = match prepared.pop_front() {
                Some(chunk) => Some(chunk),
                None => decoder.try_next()?,
            };
            if let Some(chunk) = chunk {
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
    video: Track<VideoFrame>,
    prepared: Mutex<VecDeque<VideoFrame>>,
    position: Arc<AtomicU64>,
}
impl MovieStream {
    /// Deliver both prepared and newly decoded audio at the requested output rate.
    pub fn start(decoder: MovieDecoder, prepared: VecDeque<MovieEvent>, rate: u32) -> Result<Self> {
        ensure!(rate > 0, "invalid movie output rate");
        let mut audio = VecDeque::new();
        let mut video = VecDeque::new();
        for event in prepared {
            match event {
                MovieEvent::Audio(chunk) => audio.push_back(chunk),
                MovieEvent::Video(frame) => video.push_back(frame),
                MovieEvent::End => anyhow::bail!("movie ended during preparation"),
            }
        }
        let shared = Arc::new(Shared {
            audio: Arc::new(Pcm::new(rate)),
            cancelled: AtomicBool::new(false),
            error: Mutex::new(None),
        });
        let state = shared.clone();
        let MovieDecoder {
            audio: decoder_audio,
            video: decoder_video,
            format,
            position,
            ..
        } = decoder;
        thread::Builder::new()
            .name("resonance-movie-feed".into())
            .spawn(move || {
                if let Err(error) = state.feed(audio, decoder_audio, format.sample_rate, rate) {
                    *state.error.lock().expect("movie fault queue poisoned") =
                        Some(format!("{error:#}"));
                }
            })?;
        Ok(Self {
            shared,
            video: decoder_video,
            prepared: Mutex::new(video),
            position,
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
        if let Some(position) = position {
            // Let the JPEG decoder skip pictures superseded by another due picture.
            self.position.store(
                position.as_nanos().try_into().unwrap_or(u64::MAX),
                Ordering::Relaxed,
            );
        }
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
            let Some(frame) = self.try_video()? else {
                break;
            };
            frames.push_back(frame);
        }
        Ok(latest)
    }
    pub fn try_video(&self) -> Result<Option<VideoFrame>> {
        if let Some(frame) = self
            .prepared
            .lock()
            .expect("movie frames poisoned")
            .pop_front()
        {
            return Ok(Some(frame));
        }
        self.video.try_next()
    }
    pub fn complete(&self) -> bool {
        self.shared.audio.finished() && self.video.complete()
    }
    pub fn video_complete(&self) -> bool {
        self.video.complete()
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
        if let Some(error) = self
            .shared
            .error
            .lock()
            .expect("movie fault queue poisoned")
            .as_ref()
        {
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
