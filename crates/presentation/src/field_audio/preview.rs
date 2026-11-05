//! Standalone skit playback owns one field decoder per uninterrupted run.
use super::{Cache, Control};
use crate::audio_output::{self, Sink};
use anyhow::{Context, Result};
use bevy::prelude::{App, Resource};
use resonance_audio::playback::Decodable;
use resonance_events::AudioCommand;

pub(crate) fn install(app: &mut App, silent: bool) -> Result<()> {
    let mixer = if silent {
        None
    } else {
        Some(audio_output::install_preview(app)?)
    };
    app.insert_resource(Player {
        mixer,
        session: None,
    });
    Ok(())
}

#[derive(Resource)]
pub(crate) struct Player {
    mixer: Option<resonance_audio::playback::Control>,
    session: Option<(Control, Sink)>,
}

impl Player {
    /// Dropping the sink stops even a paused decoder on seek or reload.
    pub(crate) fn stop(&mut self) {
        self.session = None;
    }

    pub(crate) fn update(
        &mut self,
        prepared: &mut crate::new_game::PreparedSkit,
        commands: &mut Vec<AudioCommand>,
        paused: bool,
    ) -> Result<()> {
        let Some(mixer) = &self.mixer else {
            // Skit speech timing is driven by the simulation's sample clock.
            commands.clear();
            return Ok(());
        };
        let assets = &mut prepared.audio;
        let missing = assets.missing_commands(commands);
        if !missing.is_empty() {
            let mut snapshot = prepared
                .files
                .library()
                .context("missing preview library")?
                .snapshot();
            Cache::default().augment(assets, missing, &mut snapshot, &|| false)?;
            if let Some((control, _)) = &mut self.session {
                control.enter_scene(assets.clone(), false)?;
            }
        }
        if self.session.is_none() && !commands.is_empty() {
            let (source, control) = assets.clone().session();
            let handle = mixer.play(paused, move || Ok(Box::new(source.decoder())))?;
            self.session = Some((control, Sink(handle)));
        }
        if let Some((control, sink)) = &self.session {
            control.check()?;
            control.acknowledge_frames(sink.0.audible_frames());
            if paused {
                sink.pause();
            } else {
                sink.play();
            }
            for command in commands.drain(..) {
                control.send(command)?;
            }
        }
        Ok(())
    }
}
