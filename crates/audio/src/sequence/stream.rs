//! Owned, resumable score rendering. There are no worker threads or channels.
use super::{BusFrame, LiveControls, shared::Synthesizer};
use crate::{BLOCK_FRAMES, CONTROLS_PER_BLOCK, package::Loaded};
use anyhow::{Context, Result, ensure};
use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicU64, Ordering},
};

pub(super) struct Output {
    pub(super) controls: [LiveControls; CONTROLS_PER_BLOCK],
    pub(super) block: super::Block,
    pub(super) length: usize,
    /// Every output reads the same frame clock. Publishing a frame does not
    /// require the mixer to lock every output again after publishing its block.
    pub(super) playhead: Arc<AtomicU64>,
    pub(super) last_read: Option<u64>,
    pub(super) started: bool,
    pub(super) paused: bool,
    pub(super) sequence: bool,
}

impl Output {
    pub(super) fn position(&self) -> (u64, usize) {
        let frame = self.playhead.load(Ordering::Acquire).saturating_sub(1);
        (frame, (frame % BLOCK_FRAMES as u64) as usize)
    }
}

pub struct Stream {
    pub(super) output: Arc<Mutex<Output>>,
    /// Standalone playback owns its clock; live playback uses the mixer's clock.
    pub(super) clock: Option<Synthesizer>,
}
impl Stream {
    pub fn new(loaded: Arc<Loaded>, looping: bool) -> Result<Self> {
        Self::standalone(loaded, looping, false)
    }
    pub(super) fn recorded(loaded: Arc<Loaded>, looping: bool) -> Result<Self> {
        Self::standalone(loaded, looping, true)
    }
    fn standalone(loaded: Arc<Loaded>, looping: bool, record: bool) -> Result<Self> {
        let clock = Synthesizer::default();
        let mut stream = clock.start(loaded, looping, record)?;
        stream.clock = Some(clock);
        Ok(stream)
    }

    fn output(&self) -> MutexGuard<'_, Output> {
        self.output.lock().expect("shared stream lock poisoned")
    }
    pub(super) fn take_preview(&self) -> super::Preview {
        self.clock
            .as_ref()
            .unwrap()
            .inspect(self, |kernel| kernel.result.take())
            .unwrap()
    }
    pub(super) fn last_loop_frame(&self) -> Option<u64> {
        self.clock
            .as_ref()
            .unwrap()
            .inspect(self, |kernel| kernel.last_loop_frame)
    }
    pub fn in_synthesizer(loaded: Arc<Loaded>, looping: bool, synth: &Synthesizer) -> Result<Self> {
        synth.start(loaded, looping, false)
    }
    /// Pause musical time and retire held notes on the next mixer block.
    /// Resuming preserves the event cursor, controllers, tempo and shared RNG.
    pub fn pause(&mut self, paused: bool) -> Result<()> {
        let mut output = self.output();
        ensure!(output.sequence, "only a sequence can be paused");
        output.paused = paused;
        Ok(())
    }
    pub fn set_shared_controls(&self, controls: [LiveControls; CONTROLS_PER_BLOCK]) -> Result<()> {
        validate_controls(controls)?;
        self.output().controls = controls;
        Ok(())
    }
    pub fn shared_frame(&self) -> Option<BusFrame> {
        let mut output = self.output();
        let (frame, cursor) = output.position();
        let data = if !output.started {
            [[0; 2]; 3]
        } else if cursor < output.length {
            output.block[cursor]
        } else {
            return None;
        };
        output.last_read = Some(frame);
        Some(data)
    }
    pub fn started(&self) -> bool {
        self.output().started
    }
    /// End of PCM already queued on the mixer's frame clock.
    pub fn submitted_until(&self) -> u64 {
        let output = self.output();
        if output.started {
            let (frame, cursor) = output.position();
            frame - cursor as u64 + output.length as u64
        } else {
            0
        }
    }
    pub fn shared_control_boundary(&self) -> bool {
        let output = self.output();
        output.started && output.position().1 == 0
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
        let clock = self
            .clock
            .as_ref()
            .context("shared cues must use the synthesizer frame clock")?;
        self.set_shared_controls(controls)?;
        let mut remaining = output.as_mut_slice();
        let mut length = 0;
        while !remaining.is_empty() {
            let span = clock.submit(remaining.len())?;
            let (dest, rest) = remaining.split_at_mut(span.len());
            let mut current = self.output();
            if current.length > 0 {
                dest.copy_from_slice(&current.block[span]);
                current.last_read = Some(clock.frame() - 1);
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
