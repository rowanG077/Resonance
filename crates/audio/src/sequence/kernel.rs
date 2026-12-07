//! Resumable score state. Only the caller owns scheduling and threads.
use super::*;
use crate::{
    data::{Event, Note, ScoreOrigin, Tempo},
    music_voice::Controls,
    package::Loaded,
};

#[cfg(test)]
mod tests;

pub(super) struct Kernel<'a> {
    loaded: &'a Loaded,
    /// Quanta write directly into the next transport block. Keep the published
    /// block separate so a failed entry can release its last audible frame.
    block: Block,
    looping: bool,
    frame: u64,
    ended: bool,
    paused: bool,
    controls: [Controls; 16],
    /// External pan offset in fourteen-bit controller units.
    pan_offset: i16,
    priority: Option<u16>,
    events: &'a [Event],
    tempos: &'a [Tempo],
    bpm: u32,
    clock: MusicalClock,
    loop_offset: u128,
    pub(super) last_loop_frame: Option<u64>,
    pub(super) voices: Vec<Active<'a>>,
    pub(super) result: Option<Preview>,
    random: shared::Control,
}
impl<'a> Kernel<'a> {
    pub(super) fn new(
        loaded: &'a Loaded,
        looping: bool,
        random: shared::Control,
        record: bool,
    ) -> Result<Self> {
        let song = loaded.score();
        ensure!(
            !looping || song.origin == ScoreOrigin::Sequence,
            "sound effects cannot loop a score; their macros control repetition"
        );
        Ok(Self {
            loaded,
            block: silent_block(),
            looping,
            frame: 0,
            ended: false,
            paused: false,
            controls: song.controls,
            pan_offset: 0,
            priority: None,
            events: &song.first_events,
            tempos: &song.tempos,
            bpm: song.initial_bpm_1024,
            clock: MusicalClock::default(),
            loop_offset: 0,
            last_loop_frame: None,
            voices: Vec::with_capacity(song.origin.voice_budget()),
            result: record.then(Preview::default),
            random,
        })
    }

    /// Pausing removes active notes while preserving the score cursor.
    pub(super) fn pause(&mut self, paused: bool) {
        if paused && !self.paused {
            self.sync_slots();
            for active in self.voices.iter_mut().filter(|v| v.live()) {
                active.voice.kill();
            }
            self.retire_finished(self.frame);
            self.voices.retain(Active::audible);
        }
        self.paused = paused;
    }
    pub(super) fn stop(&mut self) {
        self.pause(true);
        self.paused = false;
        self.looping = false;
        self.events = &[];
    }
    /// A failed entry cannot resume; free only its allocations and pending work.
    pub(super) fn abort(&mut self) {
        self.voices.clear();
        self.events = &[];
        self.looping = false;
        self.paused = false;
        self.ended = true;
    }
    pub(super) fn output_complete(&self) -> bool {
        !self.paused && !self.looping && self.events.is_empty() && self.voices.is_empty()
    }
    pub(super) fn sync_slots(&mut self) {
        {
            let state = self.random.state();
            for active in &mut self.voices {
                if state.stolen(active) {
                    active.voice.kill();
                }
            }
        }
        self.retire_finished(self.frame);
    }

    pub(super) fn run_macro(
        &mut self,
        id: usize,
        fuel: &mut usize,
    ) -> Result<Option<crate::music_voice::HostRequest>> {
        // An earlier command may already have retired a voice in this quantum's snapshot.
        let Some(active) = self.voices.get_mut(id).filter(|v| v.live()) else {
            return Ok(None);
        };
        let controls = active
            .sound_controls
            .as_mut()
            .unwrap_or(&mut self.controls[active.channel]);
        let request = active.voice.prepare_commands(controls, fuel)?;
        self.random.state().publish(active, self.priority, true);
        self.retire_finished(self.frame);
        Ok(request)
    }

    pub(super) fn spawn_child(&mut self, id: usize, note: Note, instruction: u16) -> Result<()> {
        let active = &mut self.voices[id];
        let priority = self.priority.unwrap_or(u16::from(note.priority));
        let Some(slot) = active.slot.as_ref().and_then(|s| {
            self.random
                .reserve(shared::Origin::Child(s.lease), priority, note.max_voices)
        }) else {
            return Ok(());
        };
        active.voice.last_child = slot.lease.handle;
        let voice = active.voice.child(note, instruction, self.frame)?;
        let (channel, end_tick) = (active.channel, active.end_tick);
        let sound_controls = active.sound_controls.map(|controls| controls.child());
        self.register_voice(voice, slot, channel, end_tick, sound_controls);
        Ok(())
    }

    fn register_voice(
        &mut self,
        mut voice: Voice<'a>,
        slot: shared::Reservation,
        channel: usize,
        end_tick: Option<u128>,
        sound_controls: Option<Controls>,
    ) {
        voice.handle = slot.lease.handle;
        let lifetime = if let Some(result) = &mut self.result {
            let index = result.voice_lifetimes.len();
            result.voice_lifetimes.push(VoiceLifetime {
                slot: slot.lease.slot,
                start_frame: self.frame as u32,
                end_frame: None,
                macro_id: voice.note.macro_id,
                key: voice.note.key,
            });
            index
        } else {
            0
        };
        self.voices.push(Active {
            voice,
            sound_controls,
            channel,
            end_tick,
            slot: Some(slot),
            lifetime,
        });
    }

    fn retire_finished(&mut self, frame: u64) {
        for active in self
            .voices
            .iter_mut()
            .filter(|voice| voice.live() && voice.voice.is_done())
        {
            active.slot = None;
            if let Some(result) = &mut self.result {
                result.voice_lifetimes[active.lifetime].end_frame = Some(frame as u32);
            }
        }
    }

    pub(super) fn apply_group(&mut self, id: usize, kill: bool) -> Result<()> {
        let Some(active) = self.voices.get_mut(id).filter(|v| v.live()) else {
            return Ok(());
        };
        if kill {
            active.voice.kill();
        } else {
            active.voice.key_off()?;
        }
        self.retire_finished(self.frame);
        Ok(())
    }

    fn dispatch_events(&mut self, sound_velocity: Option<u8>) -> Result<()> {
        let tick = self.clock.tick() - self.loop_offset;
        while let [tempo, rest @ ..] = self.tempos
            && u128::from(tempo.tick) <= tick
        {
            self.tempos = rest;
            self.bpm = tempo.bpm_1024;
        }
        while let [event, rest @ ..] = self.events
            && u128::from(event.tick) <= tick
        {
            self.events = rest;
            let channel = usize::from(event.channel);
            let controls = &mut self.controls[channel];
            let Some((source, voices, length)) = event.kind.apply(controls) else {
                continue;
            };
            if let Some(result) = &mut self.result {
                result.notes += 1;
            }
            let sound = source.origin() == ScoreOrigin::SoundEffect;
            let own_controls = sound.then_some(*controls);
            let end =
                (!sound).then_some(self.loop_offset + u128::from(event.tick) + u128::from(length));
            for mut note in voices.iter().copied() {
                if sound && let Some(velocity) = sound_velocity {
                    note.velocity = (u16::from(note.velocity) * u16::from(velocity) / 127) as u8;
                }
                let voice = Voice::new_at(
                    self.loaded.resources(),
                    self.loaded.tables(),
                    note,
                    self.frame,
                    self.random.clone(),
                )?;
                let priority = self.priority.unwrap_or(u16::from(note.priority));
                if let Some(slot) =
                    self.random
                        .reserve(shared::Origin::Source(source), priority, note.max_voices)
                {
                    self.sync_slots();
                    self.register_voice(voice, slot, channel, end, own_controls);
                }
            }
        }
        Ok(())
    }
    pub(super) fn set_priority(&mut self, priority: Option<u16>) {
        if self.priority == priority {
            return;
        }
        self.priority = priority;
        self.publish_priorities();
    }
    fn publish_priorities(&self) {
        let mut state = self.random.state();
        for active in &self.voices {
            state.publish(active, self.priority, false);
        }
    }
    pub(super) fn prepare_controls(&mut self, input: LiveControls) -> Result<()> {
        self.sync_slots();
        if self.ended || self.paused {
            return Ok(());
        }
        let frame = self.frame;
        let song = self.loaded.score();
        let loop_tick = song.loop_start_tick;
        let end_tick = song.end_tick;
        let loop_events = &song.loop_events;
        self.pan_offset = input.pan.map_or(0, |pan| {
            (i16::from(pan) - i16::from(crate::mix::CENTER_PAN)) << 7
        });
        let apply_mix = |controls: &mut Controls| {
            controls.group_volume = input.volume;
            controls.source_volume = input.source_volume;
            controls.mono = input.mono;
        };
        self.controls.iter_mut().for_each(apply_mix);
        self.dispatch_events(input.sound_velocity)?;
        while self.looping && self.clock.tick() - self.loop_offset >= u128::from(end_tick) {
            self.last_loop_frame = Some(frame);
            self.loop_offset += u128::from(end_tick - loop_tick);
            self.events = loop_events;
            self.tempos = &song.tempos;
            self.bpm = song.initial_bpm_1024;
            self.dispatch_events(input.sound_velocity)?;
            if let Some(result) = &mut self.result {
                result.loop_starts.push(frame as u32);
            }
        }
        for active in self.voices.iter_mut().filter(|v| v.live()) {
            if input.release {
                active.voice.release_effect()?;
                active.end_tick = None;
            } else if active.end_tick.is_some_and(|end| end <= self.clock.tick()) {
                active.voice.key_off()?;
                active.end_tick = None;
            }
        }
        if let Some(result) = &mut self.result {
            result.final_tick =
                u32::try_from(self.clock.tick() - self.loop_offset).unwrap_or(u32::MAX);
            result.maximum_voices = result
                .maximum_voices
                .max(self.voices.iter().filter(|v| v.live()).count());
        }
        for active in &mut self.voices {
            if let Some(controls) = &mut active.sound_controls {
                apply_mix(controls);
            }
            active.voice.set_tempo(self.bpm);
        }
        Ok(())
    }
    pub(super) fn next_quantum(&mut self) -> Result<()> {
        if self.ended {
            return Ok(());
        }
        for frame in self.frame..self.frame + CONTROL_FRAMES as u64 {
            self.frame = frame + 1;
            let output = &mut self.block[frame as usize % BLOCK_FRAMES];
            *output = [[0; 2]; 3];
            for active in self.voices.iter_mut().filter(|v| v.audible()) {
                let controls = active
                    .sound_controls
                    .as_ref()
                    .unwrap_or(&self.controls[active.channel]);
                active.voice.mix_frame(controls, self.pan_offset, output)?;
            }
            self.retire_finished(frame);
            if !self.paused {
                self.clock.advance(1, self.bpm);
            }
        }
        // Allocation resumes at the next control quantum. Publish the final ages
        // now; finished voices were already retired at their exact source frame.
        self.publish_priorities();
        Ok(())
    }
    pub(super) fn finish_block(&mut self, block: &mut Block) -> usize {
        if self.ended {
            block.fill([[0; 2]; 3]);
            return 0;
        }
        std::mem::swap(block, &mut self.block);
        self.voices.retain(Active::audible);
        // Completion follows the last queued sample or release tail.
        self.ended = self.output_complete();
        BLOCK_FRAMES
    }
}
