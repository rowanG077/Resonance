//! Selected world scenes have their own clock and retire their caller.
use super::session::Arrival;
use super::travel::is_airborne;
use anyhow::{Context, Result, ensure};
use resonance_content::{
    CameraKey,
    overworld::{
        Cinematic, CinematicAudio, CinematicDialogue, MovementParameters,
        document::cinematics::{CompletionEffect, Key},
    },
};
use resonance_events::{
    AudioCommand, EventRuntime, NamedAudioCommand, PersistentState, SceneDestination, WorldTarget,
};
use std::sync::Arc;

#[cfg(test)]
mod tests;

#[derive(Clone)]
pub struct Playback {
    pub key: Key,
    pub original: Option<u16>,
    completed: bool,
    pub definition: Arc<Cinematic>,
    pub following: SceneDestination,
    ticks: u32,
    camera: CameraKey,
}
impl Playback {
    pub fn new(
        key: Key,
        original: Option<u16>,
        definition: Arc<Cinematic>,
        following: SceneDestination,
    ) -> Result<Self> {
        if let Some(state) = &definition.return_state {
            state.validate_shape()?;
            ensure!(
                state.world == definition.world,
                "cinematic return state belongs to another world"
            );
        }
        definition.camera.validate()?;
        let camera = definition.camera.sample(0.)?;
        definition.presentation.validate(&definition.actors)?;
        Ok(Self {
            key,
            original,
            completed: false,
            definition,
            following,
            ticks: 0,
            camera,
        })
    }
    pub fn ticks(&self) -> u32 {
        self.ticks.min(self.duration())
    }
    pub fn seconds(&self) -> f32 {
        self.ticks() as f32 / 60.
    }
    pub fn camera(&self) -> CameraKey {
        self.camera.clone()
    }
    fn duration(&self) -> u32 {
        (self.definition.camera.duration_frames() * 2.).ceil() as u32
    }
    pub fn fade(&self) -> (f32, bool) {
        let fade = &self.definition.presentation.fade;
        let (alpha, white) = fade.sample(self.ticks, self.duration());
        (f32::from(alpha) / 255., white)
    }
    pub fn dialogue(&self) -> Option<(&CinematicDialogue, f32)> {
        let line = self
            .definition
            .dialogue
            .iter()
            .rev()
            .find(|line| self.ticks >= line.tick)?;
        let elapsed = self.ticks - line.tick;
        if elapsed + 1 >= u32::from(line.duration) {
            return None;
        }
        let remaining = u32::from(line.duration) - elapsed;
        let alpha = if remaining < 16 {
            remaining * 16
        } else {
            ((elapsed + 1) * 16).min(255)
        };
        Some((line, alpha as f32 / 255.))
    }
    pub fn initial_audio(&self) -> Vec<AudioCommand> {
        self.definition
            .presentation
            .initial_audio
            .iter()
            .map(audio_command)
            .collect()
    }
    pub fn step(&mut self, audio: &mut Vec<AudioCommand>) -> Result<bool> {
        if self.completed {
            return Ok(true);
        }
        self.ticks += 1;
        let tick = self.ticks;
        let scene = &self.definition;
        let presentation = &scene.presentation;
        self.camera = scene.camera.sample(tick as f32 * 0.5)?;
        let duration = self.duration();
        let complete = tick >= duration + presentation.fade.end_ticks();
        if tick <= duration {
            // Ordered streams retain duplicate cues, including the end stop.
            let cues = |before| {
                presentation
                    .audio
                    .iter()
                    .filter(move |e| e.tick == tick && e.before_dialogue == before)
                    .map(|e| audio_command(&e.action))
            };
            audio.extend(cues(true));
            for line in scene.dialogue.iter().filter(|l| l.tick == tick) {
                audio.push(AudioCommand::Named(NamedAudioCommand::Voice {
                    sound: line.voice.clone(),
                    sample_rate: None,
                    completion: None,
                }));
            }
            audio.extend(cues(false));
        }
        if tick == duration {
            audio.extend(presentation.end_audio.iter().map(audio_command));
        }
        Ok(complete)
    }
}

fn audio_command(action: &CinematicAudio) -> AudioCommand {
    match action {
        CinematicAudio::Sound {
            sound,
            pan,
            volume,
            slot,
            repeat,
        } => AudioCommand::Named(NamedAudioCommand::Sound {
            sound: sound.clone(),
            pan: *pan,
            volume: *volume,
            slot: *slot,
            repeat: *repeat,
        }),
        CinematicAudio::Volume { slot, volume } => AudioCommand::SoundVolume {
            slot: u16::from(*slot),
            volume: *volume,
        },
        CinematicAudio::Stop { slot } => AudioCommand::StopSound(u16::from(*slot)),
    }
}

fn stage_effects(
    effects: &[CompletionEffect],
    persistent: &mut PersistentState,
    movement: &MovementParameters,
) -> Result<()> {
    for effect in effects {
        match effect {
            CompletionEffect::SetGlobal { index, value } => {
                EventRuntime::validate_global_in(&persistent.memory, *index)?;
                persistent
                    .memory
                    .write(index * 4, symphonia_script::Width::S32, *value)?;
            }
            CompletionEffect::SetReturnMount { mount } => {
                let state = persistent
                    .party
                    .as_mut()
                    .context("cinematic party missing")?
                    .travel
                    .overworld
                    .as_mut()
                    .context("cinematic mount effect has no return position")?;
                state.mount = *mount;
                state.altitude = state.position.map()[2]
                    + if is_airborne(*mount) {
                        movement.flight_clearance
                    } else {
                        0.
                    };
                state.validate_shape()?;
            }
        }
    }
    Ok(())
}

impl super::Session {
    pub(super) fn play_cinematic(
        prepared: &super::Prepared,
        key: &Key,
        original: Option<u16>,
        following: &SceneDestination,
        mut persistent: PersistentState,
        play_time: crate::clock::PlayTime,
    ) -> Result<Self> {
        let definition = prepared
            .visuals
            .cinematics
            .get(key)
            .context("world cinematic is not prepared")?;
        let party = persistent
            .party
            .as_mut()
            .context("cinematic party missing")?;
        if matches!(following, SceneDestination::ResumeWorld) && party.travel.overworld.is_none() {
            party.travel.overworld = definition.return_state.clone();
        }
        // Simulate the finite completion closure against private data before activation.
        // No scene VM or gameplay service runs during this validation.
        let mut staged = PersistentState {
            party: persistent.party.clone(),
            event_flags: persistent.event_flags.clone(),
            script_state: persistent.script_state.clone(),
            ..Default::default()
        };
        staged
            .memory
            .copy_from(&persistent.memory, EventRuntime::PERSISTENT_MEMORY)?;
        let mut seen = std::collections::BTreeSet::new();
        let mut next = Some(key.clone());
        while let Some(key) = next {
            ensure!(seen.insert(key.clone()), "cyclic cinematic continuation");
            let source = prepared.menu.files.resource(&key)?;
            stage_effects(
                &source.completion.effects,
                &mut staged,
                &prepared.definition.movement,
            )?;
            next = source.completion.next.clone();
        }
        prepared.validate_destination(following, &staged)?;
        let assets = prepared.assets(definition.world, &persistent)?;
        let playback = Playback::new(
            key.clone(),
            original,
            Arc::new(definition.clone()),
            following.clone(),
        )?;
        // This is the native cinematic's physical presentation anchor, never a return destination.
        let state = super::travel::State::standing(
            assets.world,
            super::Position::from_map([38400., 28800., 0.])?,
        );
        let mut session =
            Self::construct(assets, state, persistent, play_time, Arrival::Cinematic)?;
        session.events.world.input_enabled = false;
        session.events.world.audio_commands = playback.initial_audio();
        session.cinematic = Some(playback);
        Ok(session)
    }
    pub(super) fn step_cinematic(&mut self) -> Result<()> {
        let playback = self.cinematic.as_mut().unwrap();
        if playback.completed {
            return Ok(());
        }
        self.live.events.world.tick += 1;
        if !playback.step(&mut self.live.events.world.audio_commands)? {
            return Ok(());
        }
        let completion = &playback.definition.completion;
        let following = playback.following.clone();
        let mut staged = self.live.events.persistent_state()?;
        stage_effects(&completion.effects, &mut staged, &self.assets.movement)?;
        // Reserve and publish first; a failed reservation leaves every completion effect untouched.
        let world = &mut self.live.events.world;
        let resources = &self.assets.resources;
        if let Some(key) = &completion.next {
            let target = WorldTarget::Cinematic {
                key: key.clone(),
                original: None,
                following,
            };
            world.request_world_target(target, resources).map(|_| ())
        } else {
            world.request_destination(following, resources)
        }
        .map_err(anyhow::Error::msg)?;
        for effect in &completion.effects {
            if let CompletionEffect::SetGlobal { index, value } = effect {
                // A cinematic's suspended VM cannot write between validation and commit.
                self.live
                    .events
                    .set_global(*index, *value)
                    .expect("validated cinematic global write");
            }
        }
        self.live
            .events
            .world
            .party
            .as_mut()
            .unwrap()
            .travel
            .overworld = staged.party.unwrap().travel.overworld;
        playback.completed = true;
        Ok(())
    }
}
