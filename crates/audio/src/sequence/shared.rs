//! Shared voice allocation, macro scheduling and randomness for music and sounds.
//!
//! The mixer prepares five 32-frame control passes in a 160-frame PCM block.
//! New cues enter the next unrendered block and cannot change queued PCM.
use super::{
    BusFrame, LiveControls,
    kernel::Kernel,
    stream::{Output, Stream},
};
#[cfg(test)]
use crate::data::Note;
use crate::{
    BLOCK_FRAMES, CONTROLS_PER_BLOCK,
    data::VoiceSource,
    music_voice::{HostRequest, MessageTarget},
    package::Loaded,
};
use anyhow::{Result, ensure};
use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicU64, Ordering},
};
mod allocation;
pub(crate) use allocation::Lease;

#[derive(Clone)]
pub(crate) struct Control(Arc<Mutex<ControlState>>);
pub(super) struct ControlState {
    state: u32,
    draws: u64,
    pub(super) pool: allocation::Pool,
    variables: [i32; 16],
}
impl Default for Control {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(ControlState {
            state: 1,
            draws: 0,
            pool: Default::default(),
            variables: [0; 16],
        })))
    }
}
impl Control {
    pub(super) fn state(&self) -> MutexGuard<'_, ControlState> {
        self.0.lock().expect("synthesizer control lock poisoned")
    }

    pub(crate) fn variable(&self, index: u8) -> i32 {
        self.state().variables[usize::from(index)]
    }

    pub(crate) fn set_variable(&self, index: u8, value: i32) {
        self.state().variables[usize::from(index)] = value;
    }
    pub(crate) fn next(&self) -> u16 {
        let mut state = self.state();
        state.state = state.state.wrapping_mul(0xa835_1d63);
        state.draws += 1;
        (state.state >> 6) as u16
    }
    pub(crate) fn below(&self, upper: u16) -> u16 {
        self.next() % upper
    }
}

impl ControlState {
    pub(super) fn publish(
        &mut self,
        active: &super::Active<'_>,
        priority: Option<u16>,
        started: bool,
    ) {
        let (authored, age) = active.voice.allocation_priority();
        self.pool.update(
            active.lease,
            (priority.unwrap_or(u16::from(authored)), age),
            started,
        );
    }
}

#[derive(Clone, Default)]
pub struct Synthesizer {
    state: Arc<Mutex<State>>,
    /// Number of published frames. Recordings and score streams read the same
    /// position without taking the scheduler lock on every sample.
    playhead: Arc<AtomicU64>,
}
#[derive(Default)]
struct State {
    random: Control,
    entries: Vec<Entry>,
    frame: u64,
    releases: Vec<crate::release::Release>,
    release_frame: BusFrame,
}
self_cell::self_cell!(
    struct Owned {
        owner: Arc<Loaded>,
        #[covariant]
        dependent: Kernel,
    }
);

struct Entry {
    state: Owned,
    output: Arc<Mutex<Output>>,
    inputs: [LiveControls; CONTROLS_PER_BLOCK],
    complete: bool,
}

impl Entry {
    fn kernel(&self) -> &Kernel<'_> {
        self.state.borrow_dependent()
    }
    fn update<R>(&mut self, f: impl FnOnce(&mut Kernel<'_>) -> R) -> R {
        self.state.with_dependent_mut(|_, kernel| f(kernel))
    }

    /// Controls are submitted for a whole transport block. Latch them once so
    /// allocation and rendering see the same priority in every control pass.
    fn begin_block(&mut self) {
        let mut output = self.output.lock().expect("shared stream lock poisoned");
        self.inputs = output.controls;
        let mut released = false;
        for (input, next) in self.inputs.iter_mut().zip(&mut output.controls) {
            input.release &= !released;
            released |= input.release;
            next.release = false;
        }
        let owned = Arc::strong_count(&self.output) > 1;
        self.complete = self.state.with_dependent_mut(|_, kernel| {
            if owned {
                kernel.pause(output.paused);
            } else {
                kernel.stop();
            }
            kernel.output_complete()
        });
    }

    fn publish(&mut self) {
        let mut output = self.output.lock().expect("shared stream lock poisoned");
        let length = self
            .state
            .with_dependent_mut(|_, kernel| kernel.finish_block(&mut output.block));
        output.length = if self.complete { 0 } else { length };
        output.started = true;
    }
}

impl State {
    fn render_block(&mut self, errors: &mut Vec<anyhow::Error>) {
        self.entries.retain(|entry| {
            Arc::strong_count(&entry.output) > 1 || !entry.kernel().output_complete()
        });
        for entry in &mut self.entries {
            entry.begin_block();
        }
        for quantum in 0..CONTROLS_PER_BLOCK {
            // Publish all priority changes before admitting any notes.
            for entry in &mut self.entries {
                let priority = entry.inputs[quantum].priority;
                entry.update(|kernel| kernel.set_priority(priority));
            }
            for index in 0..self.entries.len() {
                let entry = &mut self.entries[index];
                let controls = entry.inputs[quantum];
                if let Err(error) = entry.update(|kernel| kernel.prepare_controls(controls)) {
                    self.fail(index, error, errors);
                }
            }
            self.run_macros(errors);
            for index in 0..self.entries.len() {
                if let Err(error) = self.entries[index].update(|kernel| kernel.next_quantum()) {
                    self.fail(index, error, errors);
                }
            }
        }
        for entry in &mut self.entries {
            entry.publish();
        }
    }

    fn sync_slots(&mut self) {
        for entry in &mut self.entries {
            entry.update(|kernel| kernel.sync_slots());
        }
    }

    /// Snapshot positions in creation order. Within a pass an entry can only
    /// append voices or mark them retired. No position can change hands until
    /// block publication, even when a newly spawned child reuses a stolen slot.
    fn select(&self, matches: impl Fn(&super::Active<'_>) -> bool) -> Vec<(usize, usize)> {
        let mut selected = Vec::new();
        for (index, entry) in self.entries.iter().enumerate() {
            for (id, active) in entry.kernel().voices.iter().enumerate() {
                if !active.retired && matches(active) {
                    selected.push((index, id));
                }
            }
        }
        selected
    }

    fn run_macros(&mut self, errors: &mut Vec<anyhow::Error>) {
        self.sync_slots();
        // Children and delivered messages become runnable in the next quantum.
        let mut messages = Vec::new();
        // Each entry's voices are consecutive. Roll back only its messages on error.
        let mut sender = None;
        let mut first = 0;
        for (index, id) in self.select(|v| v.voice.commands_ready()) {
            if sender != Some(index) {
                sender = Some(index);
                first = messages.len();
            }
            let result = (|| -> Result<()> {
                let mut fuel = crate::music_voice::INSTRUCTION_BUDGET;
                while let Some(request) =
                    self.entries[index].update(|k| k.run_macro(id, &mut fuel))?
                {
                    match request {
                        HostRequest::Group { group, kill } => {
                            for (recipient, other) in
                                self.select(|v| v.voice.exclusive_group == group)
                            {
                                if (recipient, other) != (index, id)
                                    && let Err(error) = self.entries[recipient]
                                        .update(|k| k.apply_group(other, kill))
                                {
                                    self.fail(recipient, error, errors);
                                }
                            }
                        }
                        HostRequest::Message { target, value } => {
                            ensure!(
                                messages.len() - first < super::MESSAGE_BUDGET,
                                "audio message-delivery budget exceeded"
                            );
                            messages.push((target, value));
                        }
                        HostRequest::Spawn { note, instruction } => {
                            self.entries[index].update(|k| k.spawn_child(id, note, instruction))?;
                            // Allocation can retire another entry's ready voice.
                            self.sync_slots();
                        }
                    }
                }
                Ok(())
            })();
            if let Err(error) = result {
                messages.truncate(first);
                self.fail(index, error, errors);
            }
        }
        let mut full = Vec::new();
        for (target, value) in messages {
            let recipients = match target {
                MessageTarget::Handle(handle) => {
                    let Some(lease) = self.random.state().pool.resolve(handle) else {
                        continue;
                    };
                    self.select(|v| v.lease == lease)
                }
                MessageTarget::Macro(program) => self.select(|v| v.voice.note.macro_id == program),
            };
            for (index, id) in recipients {
                if !full.contains(&(index, id))
                    && let Err(error) =
                        self.entries[index].update(|k| k.voices[id].voice.send_message(value))
                {
                    full.push((index, id));
                    errors.push(error.context(format!(
                        "audio message recipient at source frame {}",
                        self.frame
                    )));
                }
            }
        }
    }

    fn fail(&mut self, index: usize, error: anyhow::Error, errors: &mut Vec<anyhow::Error>) {
        let entry = &mut self.entries[index];
        entry.update(|kernel| kernel.abort());
        let mut output = entry.output.lock().expect("shared stream lock poisoned");
        let (_, cursor) = output.position();
        if output.started && cursor < output.length {
            self.releases
                .push(crate::release::Release::new(output.block[cursor], 0));
        }
        output.length = 0;
        output.started = true;
        errors.push(error.context(format!(
            "audio {:?} entry at source frame {}",
            entry.state.borrow_owner().score().origin,
            self.frame
        )));
    }
}

/// Ordinary FLAC effects occupy the same bounded effect slots as programs.
/// They do not have native macros, messages or an independent random source.
pub(crate) struct EffectVoice {
    control: Control,
    lease: Lease,
}
impl EffectVoice {
    pub(crate) fn chance(&self, percent: u8) -> bool {
        self.control.below(100) < u16::from(percent)
    }
    pub(crate) fn active(&self) -> bool {
        self.control.state().pool.owns(self.lease)
    }
    pub(crate) fn priority(&self, priority: u16) {
        self.control
            .state()
            .pool
            .update(self.lease, (priority, 0), false);
    }
    pub(crate) fn rendered(&self) {
        self.control.state().pool.initialize(self.lease);
    }
}
impl Drop for EffectVoice {
    fn drop(&mut self) {
        self.control.state().pool.free(self.lease);
    }
}

impl Synthesizer {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("synthesizer lock poisoned")
    }

    pub(crate) fn frame(&self) -> u64 {
        self.playhead.load(Ordering::Acquire)
    }

    pub(crate) fn effect_voice(&self, priority: u16) -> Option<EffectVoice> {
        let control = self.state().random.clone();
        let lease = control.state().pool.allocate(
            VoiceSource::SoundEffect { id: u16::MAX },
            priority,
            super::SOUND_EFFECT_VOICE_BUDGET as u8,
        )?;
        Some(EffectVoice { control, lease })
    }

    pub(super) fn start(&self, loaded: Arc<Loaded>, looping: bool) -> Result<Stream> {
        self.start_recorded(loaded, looping, false)
    }

    pub(super) fn start_recorded(
        &self,
        loaded: Arc<Loaded>,
        looping: bool,
        record: bool,
    ) -> Result<Stream> {
        let mut shared = self.state();
        let random = shared.random.clone();
        let state = Owned::try_new(loaded, |loaded| {
            Kernel::new(loaded, looping, random, record)
        })?;
        let output = Arc::new(Mutex::new(Output {
            controls: [LiveControls::default(); CONTROLS_PER_BLOCK],
            block: [[[0; 2]; 3]; BLOCK_FRAMES],
            length: 0,
            playhead: self.playhead.clone(),
            last_read: None,
            started: false,
            paused: false,
            sequence: state.borrow_owner().score().origin == crate::data::ScoreOrigin::Sequence,
        }));
        shared.entries.push(Entry {
            state,
            output: output.clone(),
            inputs: [LiveControls::default(); CONTROLS_PER_BLOCK],
            complete: false,
        });
        Ok(Stream {
            output,
            clock: None,
        })
    }

    pub(super) fn take_preview(&self, stream: &Stream) -> Option<super::Preview> {
        self.state()
            .entries
            .iter_mut()
            .find(|entry| Arc::ptr_eq(&entry.output, &stream.output))
            .and_then(|entry| entry.update(|kernel| kernel.result.take()))
    }

    pub(super) fn last_loop_frame(&self, stream: &Stream) -> Option<u64> {
        self.state()
            .entries
            .iter()
            .find(|entry| Arc::ptr_eq(&entry.output, &stream.output))
            .and_then(|entry| entry.kernel().last_loop_frame)
    }

    /// Set all players' controls before this call, then read their current frame.
    /// Call once for every source-rate frame, including silence between cues.
    pub fn advance(&self) -> Result<()> {
        let mut shared = self.state();
        let cursor = (shared.frame % BLOCK_FRAMES as u64) as usize;
        let mut errors = Vec::new();
        if cursor == 0 {
            shared.render_block(&mut errors);
        }
        let mut release_frame = [[0; 2]; 3];
        for release in &mut shared.releases {
            release.mix(&mut release_frame);
        }
        shared.releases.retain(crate::release::Release::active);
        shared.release_frame = release_frame;

        shared.frame += 1;
        self.playhead.store(shared.frame, Ordering::Release);
        ensure!(
            errors.is_empty(),
            "{}",
            errors
                .into_iter()
                .map(|error| format!("{error:#}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        Ok(())
    }

    /// Fade a stopped source after its already queued frames have played.
    pub fn release(&self, samples: BusFrame, queued_frames: u64) {
        self.state()
            .releases
            .push(crate::release::Release::new(samples, queued_frames));
    }

    /// Read after all players: deliver queued PCM exactly once, including a
    /// dropped or paused player's already submitted block and release tails.
    pub fn unread_frame(&self) -> BusFrame {
        let shared = self.state();
        let Some(frame) = shared.frame.checked_sub(1) else {
            return [[0; 2]; 3];
        };
        let mut buses = shared.release_frame;
        let cursor = (frame % BLOCK_FRAMES as u64) as usize;
        for entry in &shared.entries {
            let output = entry.output.lock().expect("shared stream lock poisoned");
            if output.last_read != Some(frame) && cursor < output.length {
                super::add_frame(&mut buses, output.block[cursor]);
            }
        }
        buses
    }

    /// Diagnostics for deterministic offline runs; never resets the stream.
    pub fn random_state(&self) -> (u32, u64) {
        let shared = self.state();
        let random = shared.random.state();
        (random.state, random.draws)
    }
}

#[cfg(test)]
mod tests;
