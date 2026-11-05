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
    block: [BusFrame; BLOCK_FRAMES],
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
    last_loop_frame: Option<u64>,
    voices: Vec<Active<'a>>,
    result: Option<Preview>,
    random: shared::Control,
}
impl Drop for Kernel<'_> {
    fn drop(&mut self) {
        self.free_slots();
    }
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
            block: [[[0; 2]; 3]; BLOCK_FRAMES],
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
            voices: Vec::with_capacity(match song.origin {
                ScoreOrigin::Sequence => MUSIC_VOICE_BUDGET,
                ScoreOrigin::SoundEffect => SOUND_EFFECT_VOICE_BUDGET,
            }),
            result: record.then(Preview::default),
            random,
        })
    }
    pub(super) fn last_loop_frame(&self) -> Option<u64> {
        self.last_loop_frame
    }
    /// Pausing removes active notes while preserving the score cursor.
    pub(super) fn pause(&mut self, paused: bool) {
        if paused && !self.paused {
            self.sync_slots();
            for active in self.voices.iter_mut().filter(|v| !v.retired) {
                active.voice.kill();
            }
            self.retire_finished(self.frame);
            self.voices
                .retain(|active| !active.retired || active.voice.output_pending());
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
        self.free_slots();
        self.voices.clear();
        self.events = &[];
        self.looping = false;
        self.paused = false;
        self.ended = true;
    }
    fn free_slots(&self) {
        for active in self.voices.iter().filter(|voice| !voice.retired) {
            self.random.free(active.lease);
        }
    }
    pub(super) fn output_complete(&self) -> bool {
        !self.paused && !self.looping && self.events.is_empty() && self.voices.is_empty()
    }
    pub(super) fn sync_slots(&mut self) {
        let random = &self.random;
        for active in &mut self.voices {
            let lease = active.lease;
            if !active.retired && !random.owns(lease) {
                active.voice.kill();
            }
        }
        self.retire_finished(self.frame);
    }
    pub(super) fn active(&self) -> impl Iterator<Item = (shared::Lease, &Voice<'a>)> {
        self.voices
            .iter()
            .filter(|v| !v.retired)
            .map(|v| (v.lease, &v.voice))
    }

    pub(super) fn run_macro(
        &mut self,
        slot: shared::Lease,
        fuel: &mut usize,
    ) -> Result<Option<crate::music_voice::HostRequest>> {
        // An earlier command may already have retired a voice in this quantum's snapshot.
        let Some(active) = self
            .voices
            .iter_mut()
            .find(|v| !v.retired && v.lease == slot)
        else {
            return Ok(None);
        };
        let request = active.voice.prepare_commands(
            active
                .sound_controls
                .as_mut()
                .unwrap_or(&mut self.controls[active.channel]),
            fuel,
        )?;
        self.random.update(slot, &active.voice, true, self.priority);
        self.retire_finished(self.frame);
        Ok(request)
    }
    pub(super) fn spawn_child(
        &mut self,
        parent: shared::Lease,
        note: Note,
        instruction: u16,
    ) -> Result<()> {
        let random = &self.random;
        let Some(lease) = random.child(parent, note, self.priority) else {
            return Ok(());
        };
        let active = self
            .voices
            .iter_mut()
            .find(|v| !v.retired && v.lease == parent)
            .unwrap();
        active.voice.last_child = random.handle(lease);
        let mut voice = active.voice.child(note, instruction, self.frame)?;
        voice.handle = active.voice.last_child;
        let (channel, end_tick) = (active.channel, active.end_tick);
        let sound_controls = active.sound_controls.map(|controls| controls.child());
        self.register_voice(voice, lease, note, channel, end_tick, sound_controls);
        Ok(())
    }

    fn register_voice(
        &mut self,
        voice: Voice<'a>,
        lease: shared::Lease,
        note: Note,
        channel: usize,
        end_tick: Option<u128>,
        sound_controls: Option<Controls>,
    ) {
        let lifetime = if let Some(result) = &mut self.result {
            let index = result.voice_lifetimes.len();
            result.voice_lifetimes.push(VoiceLifetime {
                slot: lease.slot,
                start_frame: self.frame as u32,
                end_frame: None,
                macro_id: note.macro_id,
                key: note.key,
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
            lease,
            retired: false,
            lifetime,
        });
    }

    fn retire_finished(&mut self, frame: u64) {
        for active in self
            .voices
            .iter_mut()
            .filter(|voice| !voice.retired && voice.voice.is_done())
        {
            active.retired = true;
            self.random.free(active.lease);
            if let Some(result) = &mut self.result {
                result.voice_lifetimes[active.lifetime].end_frame = Some(frame as u32);
            }
        }
    }

    pub(super) fn send_message(&mut self, lease: shared::Lease, value: i32) -> Result<()> {
        if let Some(active) = self
            .voices
            .iter_mut()
            .find(|v| !v.retired && v.lease == lease)
        {
            active.voice.send_message(value)?;
        }
        Ok(())
    }
    pub(super) fn apply_group(&mut self, slot: shared::Lease, kill: bool) -> Result<()> {
        let Some(active) = self
            .voices
            .iter_mut()
            .find(|v| !v.retired && v.lease == slot)
        else {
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

    fn apply_tempos(&mut self) {
        let tick = self.clock.tick() - self.loop_offset;
        while let [tempo, rest @ ..] = self.tempos
            && u128::from(tempo.tick) <= tick
        {
            self.tempos = rest;
            self.bpm = tempo.bpm_1024;
        }
    }
    fn dispatch_events(&mut self, sound_velocity: Option<u8>) -> Result<()> {
        let tick = self.clock.tick() - self.loop_offset;
        while let [event, rest @ ..] = self.events
            && u128::from(event.tick) <= tick
        {
            self.events = rest;
            let channel = usize::from(event.channel);
            match &event.kind {
                EventKind::Volume { value } => self.controls[channel].set_coarse(7, *value),
                EventKind::Pan { value } => self.controls[channel].set_coarse(10, *value),
                EventKind::Expression { value } => self.controls[channel].set_coarse(11, *value),
                EventKind::Auxiliary { bus, value } => {
                    self.controls[channel].post[usize::from(*bus)] = *value
                }
                EventKind::PitchBend { value } => self.controls[channel].pitch_bend = *value,
                EventKind::Modulation { value } => self.controls[channel].paired[1] = *value,
                EventKind::Notes {
                    source,
                    voices: notes,
                    length,
                } => {
                    if let Some(result) = &mut self.result {
                        result.notes += 1;
                    }
                    let sound = source.origin() == ScoreOrigin::SoundEffect;
                    let end_tick = (!sound)
                        .then_some(self.loop_offset + u128::from(event.tick) + u128::from(*length));
                    for mut note in notes.iter().copied() {
                        if sound && let Some(velocity) = sound_velocity {
                            note.velocity =
                                (u16::from(note.velocity) * u16::from(velocity) / 127) as u8;
                        }
                        let mut voice = Voice::new_at(
                            self.loaded.resources(),
                            self.loaded.tables(),
                            note,
                            self.frame,
                            self.random.clone(),
                        )?;
                        let Some(lease) = self.random.allocate(*source, note, self.priority) else {
                            continue;
                        };
                        self.sync_slots();
                        voice.handle = self.random.handle(lease);
                        self.register_voice(
                            voice,
                            lease,
                            note,
                            channel,
                            end_tick,
                            sound.then_some(self.controls[channel]),
                        );
                    }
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
        for active in self.voices.iter().filter(|voice| !voice.retired) {
            self.random
                .update(active.lease, &active.voice, false, self.priority);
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
        self.apply_tempos();
        self.dispatch_events(input.sound_velocity)?;
        while self.looping && self.clock.tick() - self.loop_offset >= u128::from(end_tick) {
            self.last_loop_frame = Some(frame);
            self.loop_offset += u128::from(end_tick - loop_tick);
            self.events = loop_events;
            self.tempos = &song.tempos;
            self.bpm = song.initial_bpm_1024;
            self.apply_tempos();
            self.dispatch_events(input.sound_velocity)?;
            if let Some(result) = &mut self.result {
                result.loop_starts.push(frame as u32);
            }
        }
        for active in self.voices.iter_mut().filter(|v| !v.retired) {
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
                .max(self.voices.iter().filter(|v| !v.retired).count());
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
            for active in self
                .voices
                .iter_mut()
                .filter(|v| !v.retired || v.voice.output_pending())
            {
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
    pub(super) fn finish_block(&mut self, block: &mut [BusFrame; BLOCK_FRAMES]) -> usize {
        if self.ended {
            block.fill([[0; 2]; 3]);
            return 0;
        }
        *block = self.block;
        self.voices
            .retain(|active| !active.retired || active.voice.output_pending());
        // Completion follows the last queued sample or release tail.
        self.ended = self.output_complete();
        BLOCK_FRAMES
    }
    pub(super) fn take_preview(&mut self) -> Option<Preview> {
        self.result.take()
    }
}
