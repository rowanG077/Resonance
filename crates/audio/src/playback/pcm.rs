//! Bounded decoded lookahead, distinct from the short committed device ring.
use anyhow::{Result, ensure};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{
            AtomicBool, AtomicU64,
            Ordering::{Acquire, Release},
        },
    },
};
pub struct Pcm {
    chunks: Mutex<VecDeque<Vec<f32>>>,
    decoded: AtomicU64,
    consumed: AtomicU64,
    finished: AtomicBool,
    underruns: AtomicU64,
    rate: super::SampleRate,
}
impl Default for Pcm {
    fn default() -> Self {
        Self::new(super::SOURCE_RATE)
    }
}
impl Pcm {
    pub fn new(rate: u32) -> Self {
        Self {
            chunks: Mutex::new(VecDeque::with_capacity(64)),
            decoded: AtomicU64::new(0),
            consumed: AtomicU64::new(0),
            finished: AtomicBool::new(false),
            underruns: AtomicU64::new(0),
            rate: super::SampleRate::new(rate).expect("nonzero PCM sample rate"),
        }
    }
    pub fn buffered(&self) -> u64 {
        self.decoded
            .load(Acquire)
            .saturating_sub(self.consumed.load(Acquire))
    }
    pub fn needs_data(&self) -> bool {
        self.buffered() < u64::from(self.rate.get()) / 2
    }
    pub fn push(&self, start: u64, samples: Vec<f32>) -> Result<()> {
        ensure!(
            start == self.decoded.load(Acquire),
            "discontinuous decoded audio"
        );
        ensure!(
            samples.len().is_multiple_of(2) && !samples.is_empty() && samples.len() <= 131_072,
            "invalid decoded PCM block"
        );
        ensure!(self.needs_data(), "decoded audio lookahead exceeded");
        let frames = samples.len() as u64 / 2;
        let mut chunks = self.chunks.lock().expect("PCM queue poisoned");
        chunks.push_back(samples);
        self.decoded.fetch_add(frames, Release);
        Ok(())
    }
    pub fn finish(&self) {
        self.finished.store(true, Release);
    }
    pub fn finished(&self) -> bool {
        self.finished.load(Acquire)
    }
    pub fn underruns(&self) -> u64 {
        self.underruns.load(Acquire)
    }
    pub fn source(self: &Arc<Self>, mono: bool, gain: f32) -> PcmSource {
        PcmSource {
            buffer: self.clone(),
            chunk: Vec::new().into_iter(),
            mono,
            gain,
            buffering: false,
        }
    }
}
pub struct PcmSource {
    buffer: Arc<Pcm>,
    chunk: std::vec::IntoIter<f32>,
    mono: bool,
    gain: f32,
    buffering: bool,
}
impl Iterator for PcmSource {
    type Item = [f32; 2];
    fn next(&mut self) -> Option<Self::Item> {
        // Refill the lookahead before resuming, so repeated mixer polls or
        // tiny producer chunks do not turn a single stall into rapid gaps.
        // EOF releases a short final tail without requiring a full buffer.
        if self.buffering && self.buffer.needs_data() && !self.buffer.finished() {
            return None;
        }
        if self.chunk.len() == 0 {
            let mut chunks = self.buffer.chunks.lock().expect("PCM queue poisoned");
            let Some(chunk) = chunks.pop_front() else {
                let pending = !self.buffer.finished();
                if pending && !self.buffering {
                    self.buffer.underruns.fetch_add(1, Release);
                }
                self.buffering = pending;
                return None;
            };
            self.chunk = chunk.into_iter();
        }
        self.buffering = false;
        let left = self.chunk.next()?;
        let right = self.chunk.next().expect("incomplete decoded stereo frame");
        let [left, right] = if self.mono {
            [(left + right) * 0.5; 2]
        } else {
            [left, right]
        };
        self.buffer.consumed.fetch_add(1, Release);
        Some([left * self.gain, right * self.gain])
    }
}
impl super::Source for PcmSource {
    fn sample_rate(&self) -> super::SampleRate {
        self.buffer.rate
    }
    fn is_pending(&self) -> bool {
        self.buffering
    }
}
