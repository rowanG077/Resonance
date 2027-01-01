//! Audio delivery never waits for the presentation thread to drain video.
use crate::{MovieStream, Mpeg1, VideoFrame, VideoStream, decoder, output::Resampler};
use anyhow::{Result, ensure};
use resonance_audio::flac::Reader;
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

pub(super) struct Soundtrack {
    pcm: Arc<Pcm>,
    cancelled: AtomicBool,
    error: OnceLock<String>,
}

impl Soundtrack {
    pub(super) fn start(reader: Reader<'static>, rate: u32) -> Result<Arc<Self>> {
        ensure!(rate > 0, "invalid movie output rate");
        let audio = Arc::new(Self {
            pcm: Arc::new(Pcm::new(rate)),
            cancelled: AtomicBool::new(false),
            error: OnceLock::new(),
        });
        let worker = audio.clone();
        thread::Builder::new()
            .name("movie-audio-decoder".into())
            .spawn(move || {
                if let Err(error) = worker.feed(reader, rate) {
                    let _ = worker.error.set(format!("{error:#}"));
                }
            })?;
        Ok(audio)
    }

    // Decode and convert on one worker. The mixer's bounded queue is also the
    // startup lookahead, so activation transfers neither packets nor clocks.
    fn feed(&self, mut reader: Reader<'_>, output_rate: u32) -> Result<()> {
        let input_rate = reader.format().sample_rate;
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
            while !self.pcm.needs_data() {
                if self.cancelled.load(Ordering::Acquire) {
                    return Ok(());
                }
                thread::sleep(Duration::from_millis(1));
            }
            let frames = samples.len() as u64 / 2;
            self.pcm.push(written, samples)?;
            written += frames;
            Ok(())
        };
        let mut pcm = Vec::new();
        while decoded < reader.format().frames {
            if self.cancelled.load(Ordering::Acquire) {
                return Ok(());
            }
            pcm.clear();
            let start = reader.append_block(decoded, &mut pcm)?;
            let (frames, remainder) = pcm.as_chunks::<2>();
            ensure!(
                start == decoded && remainder.is_empty(),
                "discontinuous movie audio"
            );
            decoded += frames.len() as u32;
            let sample = |value| f32::from(value) / 32768.;
            let Some(filter) = &mut resampler else {
                push(pcm.iter().copied().map(sample).collect())?;
                continue;
            };
            for block in frames.chunks(SOURCE_BLOCK) {
                let mut input = [[0.; 2]; SOURCE_BLOCK];
                for (out, frame) in input.iter_mut().zip(block) {
                    *out = frame.map(sample);
                }
                filter.convert(&input[..block.len()], &mut converted)?;
                // Upsampling a whole FLAC packet can exceed the PCM block limit.
                if converted.len() >= 1024 {
                    push(std::mem::take(&mut converted).into_flattened())?;
                }
            }
        }
        if let Some(mut filter) = resampler {
            filter.finish(&mut converted)?;
            push(converted.into_flattened())?;
        }
        self.pcm.finish();
        Ok(())
    }
}

impl MovieStream {
    pub fn audio(&self) -> Arc<Pcm> {
        self.audio.pcm.clone()
    }
    pub fn complete(&self) -> bool {
        self.audio.pcm.finished() && self.video.video_complete()
    }
    /// Offline consumers can outrun decoding after loading or GPU stalls. Wait
    /// before pulling PCM; live mixer and device callbacks must never call this.
    pub fn wait_for_audio(&self, frames: u64, timeout: Duration) -> Result<()> {
        let started = Instant::now();
        loop {
            self.check()?;
            if self.audio.pcm.finished() || self.audio.pcm.buffered() >= frames {
                return Ok(());
            }
            ensure!(
                started.elapsed() < timeout,
                "movie audio preparation timed out: {frames} frames requested, {} buffered",
                self.audio.pcm.buffered()
            );
            thread::sleep(Duration::from_millis(1));
        }
    }
    pub fn check(&self) -> Result<()> {
        if let Some(error) = self.audio.error.get() {
            anyhow::bail!("movie audio decode failed: {error}");
        }
        Ok(())
    }
}
impl Drop for MovieStream {
    fn drop(&mut self) {
        self.audio.cancelled.store(true, Ordering::Release);
        self.audio.pcm.finish();
    }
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
        Self::spawn(capacity, move |stop, sender| {
            while !stop.load(Ordering::Acquire) {
                let frame = reader.next_frame()?;
                if let Some(frame) = frame {
                    if sender.send(Ok(Some(frame))).is_err() {
                        break;
                    }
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
                    break;
                }
            }
            Ok(())
        })
    }

    /// Return the newest due picture and keep up to `lookahead` future pictures.
    /// Use `None` to prebuffer and `Duration::MAX` to drain after audio ends.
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
            let Some(frame) = self.try_video()? else {
                break;
            };
            frames.push_back(frame);
        }
        Ok(latest)
    }
}
