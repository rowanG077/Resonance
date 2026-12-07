//! Exercise the production field mixer without an audio device or discarded requests.
use super::{Assets, Control, Frames, RATE};
use anyhow::{Context as ContextExt, Result, ensure};
use resonance_audio::playback::Decodable;
use resonance_game::{
    clock::{UPDATE_RATE_DENOMINATOR, UPDATE_RATE_NUMERATOR},
    field::FieldSession,
};
use std::sync::Arc;

impl Frames {
    pub(super) fn pcm(&mut self) -> Result<[f32; 2]> {
        let samples = self.frame()?.with_context(|| {
            format!(
                "field audio validation stopped early at frame {}",
                self.frame
            )
        })?;
        ensure!(
            samples.iter().all(|s| s.is_finite()),
            "nonfinite field audio output at frame {}",
            self.frame
        );
        Ok(samples)
    }

    /// Render each stereo frame through the production mixer, including silent tails.
    pub(super) fn render_until(&mut self, end: u64) -> Result<f32> {
        let mut peak = 0_f32;
        while self.frame < end {
            for sample in self.pcm()? {
                peak = peak.max(sample.abs());
            }
        }
        Ok(peak)
    }

    pub(super) fn render_update(&mut self, control: &Control, updates: u64) -> Result<f32> {
        let end = updates * u64::from(RATE) * UPDATE_RATE_DENOMINATOR / UPDATE_RATE_NUMERATOR;
        let peak = self.render_until(end)?;
        control.acknowledge_frames(self.frame);
        control.check()?;
        Ok(peak)
    }
}

pub(crate) struct Playback {
    pub(super) control: Control,
    pub(super) frames: Frames,
    updates: u64,
    peak: f32,
    pub(crate) commands: Vec<(u32, u64, resonance_events::AudioCommand)>,
}
impl Playback {
    pub(crate) fn new(assets: impl Into<Arc<Assets>>, field: &mut FieldSession) -> Self {
        field.voice_feedback = true;
        Self::with_assets(assets.into())
    }

    fn with_assets(assets: Arc<Assets>) -> Self {
        let (source, control) = assets.session();
        Self {
            control,
            frames: source.decoder(),
            updates: 0,
            peak: 0.,
            commands: Vec::new(),
        }
    }

    #[cfg(test)]
    pub(crate) fn assets(&self) -> Arc<Assets> {
        self.control.assets.clone()
    }

    #[cfg(test)]
    pub(crate) fn enter(&mut self, assets: Arc<Assets>, field: &mut FieldSession) -> Result<()> {
        self.control.leave_field()?;
        self.control.enter_field(assets)?;
        field.voice_feedback = true;
        Ok(())
    }

    pub(crate) fn step(&mut self, field: &mut FieldSession) -> Result<()> {
        if let Some(party) = &field.events.world.party {
            let preferences = &party.settings.preferences;
            self.control.stereo(preferences.stereo)?;
            self.control.levels(party.field_audio_levels())?;
        }
        self.control
            .movie(field.events.world.movie.as_ref().is_some_and(|movie| {
                movie.operation.is_pending() && movie.operation.progress().ready
            }))?;
        let tick = field.events.tick();
        for command in field.events.world.audio_commands.drain(..) {
            self.commands
                .push((tick, self.frames.frame, command.clone()));
            self.control.send(command)?;
        }
        self.advance()
    }

    pub(super) fn advance(&mut self) -> Result<()> {
        self.updates += 1;
        self.peak = self
            .peak
            .max(self.frames.render_update(&self.control, self.updates)?);
        Ok(())
    }

    fn drain(&mut self, end: u64) -> Result<()> {
        self.peak = self.peak.max(self.frames.render_until(end)?);
        Ok(())
    }

    pub(crate) fn finish(&mut self) -> Result<()> {
        // Consume queued commands and reach the next score block so newly
        // admitted cues execute before their owners retire.
        let block = self.frames.stream_block.len() as u64;
        self.drain(self.frames.frame.next_multiple_of(block) + 1)?;
        if self.frames.battle.is_some() {
            self.frames
                .battle_command(0, super::battle::Command::End(false))?;
        }
        self.frames.music = None;
        self.frames.sounds.clear();

        // A synthesized source has no declared PCM duration; scene retirement
        // stops that source, then drains the same submitted block/release tail.
        let voice_frames = match &self.frames.voice {
            Some(voice) => match voice.remaining_frames() {
                Some(frames) => frames,
                None => {
                    self.frames.stop_voice()?;
                    0
                }
            },
            None => 0,
        };
        // Dropping a score drains its submitted block and native release.
        let score_frames = block + u64::from(resonance_audio::RELEASE_FRAMES);
        self.drain(self.frames.frame + voice_frames.max(score_frames))?;
        ensure!(
            self.frames.voice.is_none(),
            "field voice exceeded its declared duration"
        );
        while !self.frames.studio.is_silent() {
            self.drain(self.frames.frame + 1)?;
        }
        self.control.acknowledge_frames(self.frames.frame);
        self.control.check()
    }

    pub(crate) fn report(&self) -> serde_json::Value {
        let commands: Vec<_> = self.commands.iter().map(|(tick, frame, command)|
            serde_json::json!({"tick":tick,"frame":frame,"command":format!("{command:?}")})).collect();
        serde_json::json!({"commands":commands,"rendered_frames":self.frames.frame,
            "sample_rate":RATE,"peak":self.peak,"audio_device_opened":false})
    }

    pub(crate) fn voice_position(&self) -> Option<u64> {
        self.frames.voice.as_ref().map(|voice| voice.frame)
    }

    #[cfg(test)]
    pub(crate) fn control(&self) -> Control {
        self.control.clone()
    }

    #[cfg(test)]
    pub(crate) fn next_output_frame(&mut self) -> Option<[f32; 2]> {
        self.frames.next()
    }

    #[cfg(test)]
    pub(crate) fn battle_state(&self) -> Result<(bool, Option<resonance_content::music::Key>)> {
        self.control.acknowledge_frames(self.frames.frame);
        self.control.check()?;
        Ok((
            self.frames.battle.is_some(),
            self.frames.music.as_ref().map(|music| music.key.clone()),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::*;
    use super::*;
    use resonance_content::diagnostics::Diagnostics;
    use resonance_events::AudioCommand;
    use std::sync::atomic::Ordering;

    resonance_content::scenarios! {
        setup { let mut assets = Assets::silent(Diagnostics::new(true)); }
        finish_consumes_queued_long_voice_and_retires_music_and_effects {
            assets.voice_gains.fill(1.);
            let length = RATE as usize * 12;
            assets.add_voice(7, recorded_voice(vec![12000; length], 1));
            assets.add_music(0, test_music(), None);
            assets.add_sound(1, test_score());
            let mut playback = Playback::with_assets(Arc::new(assets));
            // Admit at a non-block boundary so queued playback must reach the mixer.
            playback.drain(1)?;
            let (voice, complete) = tracked_voice(7);
            for command in [play(0), test_sound(1, Some(0)), voice] {
                playback.control.send(command)?;
            }
            playback.finish()?;
            assert!(complete.load(Ordering::Acquire));
            assert!(playback.frames.voice.is_none());
            assert!(playback.frames.music.is_none() && playback.frames.sounds.is_empty());
            assert!(playback.frames.frame >= length as u64);
            assert!(playback.frames.frame < length as u64 + u64::from(RATE));
            assert!(playback.peak > 0.);
        }

        finish_renders_delayed_reverb_after_sources_are_gone {
            assets.reverbs = [[0.7, 1., 0.05, 0.6, 0.1]; 2];
            let mut playback = Playback::with_assets(Arc::new(assets));
            playback
                .frames
                .synth
                .release([[0; 2], [100000, -100000], [0; 2]], 0);
            assert!(playback.frames.sounds.is_empty() && playback.frames.voice.is_none());
            playback.finish()?;
            assert!(
                playback.peak > 0.,
                "queued auxiliary return was never rendered"
            );
            assert!(playback.frames.studio.is_silent());
            assert_eq!(playback.frames.frame()?.unwrap(), [0.; 2]);
        }
    }

    #[test]
    fn finish_checks_commands_even_without_an_active_source() -> Result<()> {
        let mut playback = Playback::with_assets(Arc::new(Assets::silent(Diagnostics::new(true))));
        playback.control.send(AudioCommand::voice(99))?;
        assert!(playback.finish().is_err());
        Ok(())
    }
}
