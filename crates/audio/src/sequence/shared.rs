//! Shared voice allocation, macro scheduling and randomness for music and sounds.
//!
//! The mixer prepares five 32-frame control passes in a 160-frame PCM block.
//! New cues enter the next unrendered block and cannot change queued PCM.
use super::{
    BusFrame, LiveControls,
    kernel::Kernel,
    stream::{Output, Stream},
};
use crate::{
    BLOCK_FRAMES, CONTROLS_PER_BLOCK,
    data::{Note, VoiceSource},
    music_voice::{HostRequest, MessageTarget, Voice},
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
struct ControlState {
    state: u32,
    draws: u64,
    pool: allocation::Pool,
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
    fn state(&self) -> MutexGuard<'_, ControlState> {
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
    pub(super) fn allocate(
        &self,
        source: VoiceSource,
        note: Note,
        priority: Option<u16>,
    ) -> Option<Lease> {
        self.state().pool.allocate(
            source,
            priority.unwrap_or(u16::from(note.priority)),
            note.max_voices,
        )
    }
    pub(super) fn free(&self, lease: Lease) {
        self.state().pool.free(lease);
    }
    pub(super) fn child(&self, parent: Lease, note: Note, priority: Option<u16>) -> Option<Lease> {
        self.state().pool.child(
            parent,
            priority.unwrap_or(u16::from(note.priority)),
            note.max_voices,
        )
    }
    pub(super) fn owns(&self, lease: Lease) -> bool {
        self.state().pool.owns(lease)
    }
    pub(super) fn handle(&self, lease: Lease) -> u32 {
        self.state().pool.handle(lease)
    }
    fn resolve(&self, handle: u32) -> Option<Lease> {
        self.state().pool.resolve(handle)
    }
    pub(super) fn update(
        &self,
        lease: Lease,
        voice: &crate::music_voice::Voice<'_>,
        initialized: bool,
        priority: Option<u16>,
    ) {
        let (authored, age) = voice.allocation_priority();
        self.state().pool.update(
            lease,
            (priority.unwrap_or(u16::from(authored)), age),
            initialized,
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
    messages_sent: usize,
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
                entry.messages_sent = 0;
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

    /// Snapshot recipients in creation order. Delivery may retire another
    /// recipient, so every operation checks the original slot generation.
    fn select(&self, matches: impl Fn(Lease, &Voice<'_>) -> bool) -> Vec<(usize, Lease)> {
        let mut selected = Vec::new();
        for (index, entry) in self.entries.iter().enumerate() {
            for (lease, voice) in entry.kernel().active() {
                if matches(lease, voice) {
                    selected.push((index, lease));
                }
            }
        }
        selected
    }

    fn run_macros(&mut self, errors: &mut Vec<anyhow::Error>) {
        self.sync_slots();
        let ready = self.select(|_, v| v.commands_ready());
        // Children and delivered messages become runnable in the next quantum.
        let mut messages = Vec::new();
        for (index, slot) in ready {
            let result = (|| -> Result<()> {
                let mut fuel = crate::music_voice::INSTRUCTION_BUDGET;
                while let Some(request) =
                    self.entries[index].update(|kernel| kernel.run_macro(slot, &mut fuel))?
                {
                    match request {
                        HostRequest::Group { group, kill } => {
                            self.apply_group(index, slot, group, kill, errors);
                        }
                        HostRequest::Message { target, value } => {
                            ensure!(
                                self.entries[index].messages_sent < super::MESSAGE_BUDGET,
                                "audio message-delivery budget exceeded"
                            );
                            self.entries[index].messages_sent += 1;
                            messages.push((index, target, value));
                        }
                        HostRequest::Spawn { note, instruction } => {
                            self.entries[index]
                                .update(|kernel| kernel.spawn_child(slot, note, instruction))?;
                            // Allocation may retire another ready voice, including
                            // one belonging to another entry.
                            self.sync_slots();
                        }
                    }
                }
                Ok(())
            })();
            if let Err(error) = result {
                messages.retain(|(sender, _, _)| *sender != index);
                self.fail(index, error, errors);
            }
        }
        let mut full_mailboxes = Vec::new();
        for (_, target, value) in messages {
            self.send_message(target, value, &mut full_mailboxes, errors);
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

    fn send_message(
        &mut self,
        target: MessageTarget,
        value: i32,
        full_mailboxes: &mut Vec<Lease>,
        errors: &mut Vec<anyhow::Error>,
    ) {
        let targets = match target {
            MessageTarget::Handle(handle) => {
                let Some(recipient) = self.random.resolve(handle) else {
                    return;
                };
                self.select(|lease, _| lease == recipient)
            }
            MessageTarget::Macro(program) => {
                self.select(|_, voice| voice.original_macro == program)
            }
        };
        for (index, lease) in targets {
            if full_mailboxes.contains(&lease) {
                continue;
            }
            if let Err(error) =
                self.entries[index].update(|kernel| kernel.send_message(lease, value))
            {
                full_mailboxes.push(lease);
                errors.push(error.context(format!(
                    "audio message recipient at source frame {}",
                    self.frame
                )));
            }
        }
    }

    fn apply_group(
        &mut self,
        caller: usize,
        slot: Lease,
        group: u8,
        kill: bool,
        errors: &mut Vec<anyhow::Error>,
    ) {
        for (index, other) in self.select(|_, voice| voice.exclusive_group == group) {
            if (index, other) == (caller, slot) {
                continue;
            }
            if let Err(error) = self.entries[index].update(|kernel| kernel.apply_group(other, kill))
            {
                self.fail(index, error, errors);
            }
        }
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
        self.control.owns(self.lease)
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
        self.control.free(self.lease);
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
            messages_sent: 0,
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
            .and_then(|entry| entry.update(|kernel| kernel.take_preview()))
    }

    pub(super) fn last_loop_frame(&self, stream: &Stream) -> Option<u64> {
        self.state()
            .entries
            .iter()
            .find(|entry| Arc::ptr_eq(&entry.output, &stream.output))
            .and_then(|entry| entry.kernel().last_loop_frame())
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
