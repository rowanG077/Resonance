//! Owned, resumable score rendering. There are no worker threads or channels.
use super::{BusFrame, LiveControls, shared::Synthesizer};
use crate::{BLOCK_FRAMES, CONTROLS_PER_BLOCK, package::Loaded};
use anyhow::{Result, ensure};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};

#[derive(Default)]
pub(super) struct Request {
    pub(super) controls: [LiveControls; CONTROLS_PER_BLOCK],
    pub(super) paused: bool,
}

/// A live handle only publishes controls and observes completion. PCM belongs
/// to the scheduler, including after this handle has been dropped.
pub(super) struct Track {
    pub(super) request: Mutex<Request>,
    pub(super) submitted: AtomicU64,
}

pub struct Stream {
    pub(super) track: Arc<Track>,
    pub(super) clock: Synthesizer,
    pub(super) standalone: bool,
    pub(super) sequence: bool,
}
impl Stream {
    pub fn new(loaded: Arc<Loaded>, looping: bool) -> Result<Self> {
        Self::standalone(loaded, looping, false)
    }
    pub(super) fn recorded(loaded: Arc<Loaded>, looping: bool) -> Result<Self> {
        Self::standalone(loaded, looping, true)
    }
    fn standalone(loaded: Arc<Loaded>, looping: bool, record: bool) -> Result<Self> {
        let mut stream = Synthesizer::default().start(loaded, looping, record)?;
        stream.standalone = true;
        Ok(stream)
    }

    pub(super) fn take_preview(&self) -> super::Preview {
        self.clock
            .inspect(self, |kernel| kernel.result.take())
            .unwrap()
    }
    pub(super) fn last_loop_frame(&self) -> Option<u64> {
        self.clock.inspect(self, |kernel| kernel.last_loop_frame)
    }
    pub fn in_synthesizer(loaded: Arc<Loaded>, looping: bool, synth: &Synthesizer) -> Result<Self> {
        synth.start(loaded, looping, false)
    }
    /// Pause musical time and retire held notes on the next mixer block.
    /// Resuming preserves the event cursor, controllers, tempo and shared RNG.
    pub fn pause(&mut self, paused: bool) -> Result<()> {
        ensure!(self.sequence, "only a sequence can be paused");
        self.track.request.lock().unwrap().paused = paused;
        Ok(())
    }
    pub fn set_shared_controls(&self, controls: [LiveControls; CONTROLS_PER_BLOCK]) -> Result<()> {
        validate_controls(controls)?;
        self.track.request.lock().unwrap().controls = controls;
        Ok(())
    }
    pub fn started(&self) -> bool {
        self.track.submitted.load(Ordering::Acquire) != u64::MAX
    }
    pub fn playing(&self) -> bool {
        self.track.submitted.load(Ordering::Acquire) >= self.clock.frame()
    }
    /// End of PCM already queued on the mixer's frame clock.
    pub fn submitted_until(&self) -> u64 {
        let end = self.track.submitted.load(Ordering::Acquire);
        if end == u64::MAX { 0 } else { end }
    }
    pub fn shared_control_boundary(&self) -> bool {
        self.started() && self.clock.frame() % BLOCK_FRAMES as u64 == 1
    }
    /// Probe an individual contribution without changing the mix.
    #[cfg(any(test, feature = "test-support"))]
    pub fn shared_frame(&self) -> Option<BusFrame> {
        if !self.started() {
            return Some([[0; 2]; 3]);
        }
        self.playing().then(|| {
            self.clock.inspect(self, |kernel| {
                kernel.block[(self.clock.frame() as usize - 1) % BLOCK_FRAMES]
            })
        })
    }
    pub fn block(&mut self, controls: LiveControls) -> Result<Option<Vec<BusFrame>>> {
        self.block_envelope([controls; CONTROLS_PER_BLOCK])
    }
    /// Offline convenience. Live mixing uses the caller-owned buffer in `render_block`.
    pub fn block_envelope(
        &mut self,
        controls: [LiveControls; CONTROLS_PER_BLOCK],
    ) -> Result<Option<Vec<BusFrame>>> {
        let mut block = [[[0; 2]; 3]; BLOCK_FRAMES];
        let len = self.render_block(controls, &mut block)?;
        Ok((len > 0).then(|| block[..len].to_vec()))
    }
    pub fn render_block(
        &mut self,
        controls: [LiveControls; CONTROLS_PER_BLOCK],
        output: &mut [BusFrame; BLOCK_FRAMES],
    ) -> Result<usize> {
        ensure!(
            self.standalone,
            "shared cues must use the synthesizer frame clock"
        );
        self.set_shared_controls(controls)?;
        let mut remaining = output.as_mut_slice();
        let mut length = 0;
        while !remaining.is_empty() {
            let (span, _) = self.clock.submit(remaining.len())?;
            let (dest, rest) = remaining.split_at_mut(span.len());
            if self.playing() {
                self.clock
                    .inspect(self, |kernel| dest.copy_from_slice(&kernel.block[span]));
                length += dest.len();
            } else {
                dest.fill([[0; 2]; 3]);
            }
            remaining = rest;
        }
        Ok(length)
    }
}

pub(crate) fn validate_controls(controls: [LiveControls; CONTROLS_PER_BLOCK]) -> Result<()> {
    ensure!(
        controls.iter().all(|c| crate::volume::normalized(c.volume)
            && crate::volume::normalized(c.source_volume)
            && c.sound_velocity.is_none_or(|v| v < 128)
            && c.pan.is_none_or(|p| p < 128)),
        "invalid stream controls"
    );
    Ok(())
}
