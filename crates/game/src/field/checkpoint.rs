use super::*;
use anyhow::Context;
use resonance_events::SavedProgress;

/// A normal field restart at the player's saved location, shared by player saves
/// and replay fixtures.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldCheckpoint {
    pub allow_incomplete_scripts: bool,
    pub field: resonance_content::field::document::Key,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub new_game_plus: bool,
    pub position: [f32; 3],
    pub heading: f32,
    /// Follow-camera settings, or None when field setup reconstructs a scripted view.
    pub camera: Option<resonance_events::camera::CameraSettings>,
    pub progress: SavedProgress,
    pub played_ticks: u64,
}
impl FieldSession {
    pub(super) fn endgame_checkpoint(&self) -> Result<FieldCheckpoint> {
        let mut progress = self.events.save_progress()?;
        ensure!(
            progress.party.new_game_plus.cleared,
            "endgame menu requires clear data"
        );
        // The setup script selects its New Game Plus branch with story counter 1.
        let data = self
            .events
            .resources()
            .session_data
            .as_ref()
            .context("New Game Plus requires session definitions")?;
        progress.write_global(data, 0x10, 1)?;
        Ok(FieldCheckpoint {
            allow_incomplete_scripts: self.allow_incomplete_scripts,
            field: data.initial.new_game_plus_field.clone(),
            new_game_plus: true,
            position: [0.; 3],
            heading: 0.,
            camera: None,
            progress,
            played_ticks: self.play_time.total(),
        })
    }
    pub fn checkpoint(&self) -> Result<FieldCheckpoint> {
        self.player_menu_checkpoint()
    }

    pub(super) fn player_menu_checkpoint(&self) -> Result<FieldCheckpoint> {
        ensure!(
            !self.events.battle_pending(),
            "checkpoint unavailable during battle"
        );
        ensure!(
            self.authored_entry.is_none(),
            "checkpoint unavailable before an authored entry event"
        );
        ensure!(
            self.active_skit.is_none() && self.events.world.skit_request.is_none(),
            "checkpoint unavailable during skit playback"
        );
        ensure!(
            !self.menu_is_open() && self.events.world.menu_request.is_none(),
            "checkpoint unavailable while a menu is open"
        );
        let world = &self.events.world;
        ensure!(
            world
                .actors
                .get(&world.controlled_actor)
                .is_none_or(|actor| { !self.player_movement.sliding(actor) }),
            "checkpoint unavailable while sliding"
        );
        ensure!(
            !world.menu_blocked(),
            "checkpoint unavailable while a field effect owns the menu"
        );
        ensure!(
            world.field_transition.is_none() && world.world_transition.is_none(),
            "checkpoint unavailable during a field transition"
        );
        ensure!(
            !world.blocked_by_movie(),
            "checkpoint unavailable during a movie"
        );
        ensure!(
            self.events.player_has_control(),
            "checkpoint unavailable during a scripted event"
        );
        ensure!(
            !self.events.control_handoff_pending(),
            "checkpoint unavailable during a control handoff"
        );
        ensure!(
            world.dialogue.values().all(|d| {
                !d.operation.is_pending()
                    || d.flags & resonance_events::dialogue::flags::NON_MODAL != 0
            }) && world.choices.values().all(|c| !c.operation.is_pending()),
            "checkpoint unavailable during dialogue or a choice"
        );
        ensure!(
            world
                .fade
                .as_ref()
                .is_none_or(|fade| world.tick >= fade.start_tick.saturating_add(fade.duration)),
            "checkpoint unavailable during a scene fade"
        );
        self.menu_checkpoint()
    }

    /// Script-opened menus can edit party progress while an event owns the field.
    /// The player menu applies its additional restrictions above.
    pub(super) fn menu_checkpoint(&self) -> Result<FieldCheckpoint> {
        let world = &self.events.world;
        let actor = world
            .actors
            .get(&world.controlled_actor)
            .context("controlled actor is missing")?;
        ensure!(
            actor.visible
                && actor.position.iter().all(|v| v.is_finite())
                && actor.heading.is_finite(),
            "controlled actor has no valid field position"
        );
        Ok(FieldCheckpoint {
            allow_incomplete_scripts: self.allow_incomplete_scripts,
            field: self.field.clone(),
            new_game_plus: false,
            position: actor.position,
            heading: actor.heading.rem_euclid(360.),
            // Scripted views are rebuilt by field setup when loading. Keep the
            // entry settings for ordinary cameras that depend on the entrance.
            camera: world
                .field_camera
                .as_ref()
                .context("field camera is missing")?
                .settings(world.controlled_actor)
                .ok(),
            progress: self.events.save_progress()?,
            played_ticks: self.play_time.total(),
        })
    }
}
impl FieldCheckpoint {
    #[cfg(test)]
    pub(crate) fn fixture() -> Self {
        Self {
            allow_incomplete_scripts: false,
            field: resonance_content::field::document::Key::new("fields/test").unwrap(),
            new_game_plus: false,
            position: [0.; 3],
            heading: 0.,
            camera: None,
            progress: SavedProgress::new(crate::menu_fixture::fixture().2),
            played_ticks: 0,
        }
    }

    pub fn starts_new_game_plus(&self) -> bool {
        self.new_game_plus && self.progress.party.new_game_plus.cleared
    }
    pub(crate) fn validate_location(&self) -> Result<()> {
        ensure!(
            (!self.new_game_plus || self.progress.party.new_game_plus.cleared)
                && self.position.iter().all(|v| v.is_finite())
                && self.heading.is_finite()
                && (0.0..360.0).contains(&self.heading),
            "invalid saved field location"
        );
        if let Some(camera) = &self.camera {
            camera.validate().map_err(anyhow::Error::msg)?;
        }
        Ok(())
    }
    /// Saved positions use the static field floor available before scripts run.
    pub fn validate_ground(
        &self,
        ground: &[resonance_content::field::CollisionGroup],
    ) -> Result<()> {
        if !self.starts_new_game_plus() {
            let ground = navigation::WalkMesh::new(ground)?;
            ensure!(
                ground
                    .height(self.position, 32.)
                    .is_some_and(|height| (height - self.position[2]).abs() <= 32.),
                "saved player position is outside the field ground"
            );
        }
        Ok(())
    }

    pub fn entry(
        self,
        assets: &FieldAssets,
        data: Arc<resonance_content::session::SessionData>,
        available_fields: resonance_content::field::document::Catalogue,
    ) -> Result<FieldEntry> {
        self.validate_location()?;
        ensure!(
            self.field == assets.key,
            "saved field differs from prepared field"
        );
        self.validate_ground(&assets.ground)?;
        Ok(FieldEntry {
            effect_palette: Default::default(),
            rising_light_destination: None,
            services: None,
            attachments: Default::default(),
            allow_incomplete_scripts: self.allow_incomplete_scripts,
            kind: if self.starts_new_game_plus() {
                super::EntryKind::Arrival
            } else {
                super::EntryKind::Restore
            },
            play_time: crate::clock::PlayTime::resume(self.played_ticks),
            persistent: self.progress.into_state(&data)?,
            data: Some(data),
            menu_data: None,
            menu_files: Default::default(),
            skits: None,
            text: Default::default(),
            available_fields,
            available_movies: Default::default(),
            position: self.position,
            heading: self.heading,
            idle_animation: None,
            camera: self.camera.map(super::CameraEntry::Restore),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::FieldCheckpoint;
    use resonance_events::{
        GameplayRandom,
        camera::{CameraRig, EntryCamera},
    };

    #[test]
    fn checkpoint_roundtrip_requires_playtime_and_gameplay_random() {
        let mut camera = CameraRig::default();
        *camera.current_mut() = EntryCamera::following(1).camera;
        let mut checkpoint = FieldCheckpoint::fixture();
        checkpoint.camera = Some(camera.settings(1).unwrap());
        checkpoint.played_ticks = 1234;
        checkpoint.progress.gameplay_random = GameplayRandom::new(42);
        let encoded = serde_json::to_value(&checkpoint).unwrap();
        let restored: FieldCheckpoint = serde_json::from_value(encoded.clone()).unwrap();
        assert_eq!(serde_json::to_value(restored).unwrap(), encoded);
        assert_eq!(checkpoint.played_ticks, 1234);
        for (parent, field) in [("", "played_ticks"), ("/progress", "gameplay_random")] {
            let mut missing = encoded.clone();
            missing
                .pointer_mut(parent)
                .unwrap()
                .as_object_mut()
                .unwrap()
                .remove(field);
            assert!(
                serde_json::from_value::<FieldCheckpoint>(missing).is_err(),
                "{field}"
            );
        }
    }
}
