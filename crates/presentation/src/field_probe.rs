//! Field images and sequences use the ordinary application and native scenarios.
use crate::{CheckpointReplay, RunOptions, SaveOptions, saves};
use anyhow::{Context as ContextExt, Result, ensure};
use resonance_content::menu_data::CustomizeSettings;
use resonance_content::requirements;
use resonance_events::input::Button;
use resonance_game::field::{FieldInput, FieldSession};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// A prepared player save is optional; without one the scenario starts at title.
/// Fresh games may choose initial preferences before field preparation.
/// Saved games retain their own preferences; all movement uses ordinary input.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FieldCapture {
    pub checkpoint: Option<PathBuf>,
    pub initial_preferences: Option<CustomizeSettings>,
    pub scenario: CheckpointReplay,
}

impl FieldCapture {
    fn validate(&self) -> Result<saves::Recording<'_>> {
        let scenario = self.scenario.prepare(false)?;
        requirements!("initial preferences require a fresh New Game" =>
            self.checkpoint.is_none() || self.initial_preferences.is_none()
        );
        if let Some(preferences) = &self.initial_preferences {
            preferences.validate()?;
        }
        Ok(scenario)
    }

    fn run(&self, root: &Path, destination: saves::Destination<'_>) -> Result<()> {
        let scenario = self.validate()?;
        let (saves::Destination::Image(output) | saves::Destination::Recording(output)) =
            destination;
        let saves = SaveOptions {
            directory: Some(output.with_extension("slots")),
            load: self.checkpoint.clone(),
        };
        let (mut app, _) = crate::build_app_with_display(
            RunOptions::scenario(root, saves, Some(output.into())),
            crate::Resolution::default(),
        )?;
        if let Some(preferences) = &self.initial_preferences {
            app.insert_resource(crate::new_game::InitialPreferences(preferences.clone()));
        }
        scenario.run(app, destination)
    }
}

/// Render one scenario capture through the production held GPU readback.
pub fn capture_field(root: &Path, output: &Path, spec: &FieldCapture) -> Result<()> {
    spec.run(root, saves::Destination::Image(output))
}

/// Record the named scenario images and the real native audio between them.
pub fn capture_field_sequence(root: &Path, output: &Path, spec: &FieldCapture) -> Result<()> {
    spec.run(root, saves::Destination::Recording(output))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maintained_field_captures_use_native_scenarios() {
        for json in [
            include_str!("../examples/scenarios/setup-capture.json"),
            include_str!("../examples/scenarios/classroom-capture.json"),
            include_str!("../examples/scenarios/classroom-dialogue-capture.json"),
        ] {
            let spec: FieldCapture = serde_json::from_str(json).unwrap();
            spec.validate().unwrap();
        }
    }

    #[test]
    fn initial_preferences_belong_only_to_fresh_games() {
        let mut spec: FieldCapture = serde_json::from_str(include_str!(
            "../examples/scenarios/classroom-dialogue-capture.json"
        ))
        .unwrap();
        assert!(spec.initial_preferences.is_none());
        spec.validate().unwrap();
        spec.initial_preferences = Some(CustomizeSettings::default());
        spec.validate().unwrap();
        spec.initial_preferences.as_mut().unwrap().window = 3;
        assert!(spec.validate().is_err());
        spec.initial_preferences.as_mut().unwrap().window = 2;
        spec.checkpoint = Some("player-save.json".into());
        assert!(spec.validate().is_err());
        spec.initial_preferences = None;
        spec.validate().unwrap();
    }
}

/// Isolate an authored pose or dialogue at a documented observer position.
/// Samples select existing cooked clips; no observed bones or pixels are loaded.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ClassroomProbe {
    pub position: [f32; 3],
    pub heading: f32,
    /// Let the normal follow camera settle at the registered observer position
    /// before opening a conversation. Does not inject camera or actor poses.
    #[serde(default)]
    pub approach_settle_ticks: u32,
    pub settle_ticks: u32,
    pub interaction_actor: Option<i32>,
    /// Start an existing confirmed scene trigger after positioning the observer.
    #[serde(default)]
    pub trigger: Option<u32>,
    /// Appearance applied after the real interaction reaches its captured state.
    #[serde(default)]
    pub preferences: Option<resonance_content::menu_data::CustomizeSettings>,
    #[serde(default)]
    pub animation_samples: BTreeMap<i32, f32>,
}

impl ClassroomProbe {
    pub(super) fn apply(&self, session: &mut FieldSession) -> Result<()> {
        requirements! {
            "probe requires field control" => session.events.world.input_enabled;
            "invalid probe position or duration" =>
                self.position
                    .iter()
                    .chain([&self.heading])
                    .all(|v| v.is_finite()),
                self.settle_ticks <= 3600, self.approach_settle_ticks <= 3600;
        }
        let player = session.events.world.controlled_actor;
        let actor = session
            .events
            .world
            .actors
            .get_mut(&player)
            .context("probe player")?;
        actor.position = self.position;
        actor.face(self.heading);
        actor.motion = None;
        session.events.world.resample_field_model(player);
        for _ in 0..self.approach_settle_ticks {
            session.step(FieldInput::default())?;
            session.events.world.audio_commands.clear();
        }
        if let Some(target) = self.interaction_actor {
            requirements!("probe interaction target differs" =>
                session.interaction_target() == Some(target)
            );
            session.step(resonance_game::field::tap(Button::Accept))?;
        }
        if let Some(trigger) = self.trigger {
            ensure!(
                session.events.trigger(trigger, true)?,
                "probe trigger did not start"
            );
        }
        for _ in 0..self.settle_ticks {
            session.step(FieldInput::default())?;
            session.events.world.audio_commands.clear();
        }
        let tick = session.events.tick();
        for (&id, &sample) in &self.animation_samples {
            let animation = session
                .events
                .world
                .actors
                .get_mut(&id)
                .with_context(|| format!("probe actor {id}"))?
                .animation
                .as_mut()
                .with_context(|| format!("probe actor {id} animation"))?;
            requirements!("probe animation sample exceeds authored clip for actor {id}" =>
                sample.is_finite(), (0. ..=animation.duration_ticks as f32).contains(&sample)
            );
            animation.start_frame = sample;
            // This diagnostic explicitly chooses the already-evaluated pose;
            // it does not perform another native animation binding.
            animation.start_tick = tick.saturating_sub(animation.blend_ticks);
            animation.phase_tick = tick;
            session.events.world.resample_field_model(id);
        }
        Ok(())
    }
}
