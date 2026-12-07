use super::*;
use anyhow::Context;
use resonance_content::requirements;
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
        let mut progress = self.live.events.save_progress()?;
        ensure!(
            progress.party.new_game_plus.cleared,
            "endgame menu requires clear data"
        );
        // The setup script selects its New Game Plus branch with story counter 1.
        let data = self
            .live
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
            played_ticks: self.live.play_time.total(),
        })
    }
    pub fn checkpoint(&self) -> Result<FieldCheckpoint> {
        use resonance_events::dialogue::flags::NON_MODAL;
        let world = &self.live.events.world;
        let player = super::player(world);
        // Evaluate in priority order, reporting the first service that owns control.
        macro_rules! blocked {
            ($($condition:expr => $reason:literal;)+) => {
                $(ensure!(!($condition), concat!("checkpoint unavailable ", $reason));)+
            }
        }
        blocked! {
            self.live.events.battle_pending() => "during battle";
            self.authored_entry.is_some() => "before an authored entry event";
            self.live.active_skit.is_some() || world.skit_request.is_some() => "during skit playback";
            self.menu_is_open() || world.menu_request.is_some() => "while a menu is open";
            player.is_some_and(|a| self.player_movement.sliding(a)) => "while sliding";
            world.menu_blocked() => "while a field effect owns the menu";
            transitioning(world) => "during a field transition";
            world.blocked_by_movie() => "during a movie";
            !self.live.events.player_has_control() => "during a scripted event";
            self.live.events.control_handoff_pending() => "during a control handoff";
            world.dialogue.values().any(|d| d.operation.is_pending() && d.flags & NON_MODAL == 0)
                || crate::choice::pending_slot(world).is_some() => "during dialogue or a choice";
            fading(world) => "during a scene fade";
        }
        self.menu_checkpoint()
    }

    /// Script-opened menus can edit party progress while an event owns the field.
    /// The player menu applies its additional restrictions above.
    pub(super) fn menu_checkpoint(&self) -> Result<FieldCheckpoint> {
        let world = &self.live.events.world;
        let actor = player(world).context("controlled actor is missing")?;
        requirements!("controlled actor has no valid field position" =>
            actor.visible, actor.position.iter().all(|v| v.is_finite()), actor.heading.is_finite()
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
            progress: self.live.events.save_progress()?,
            played_ticks: self.live.play_time.total(),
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
            progress: SavedProgress::new(crate::menu_fixture::fixture().1),
            played_ticks: 0,
        }
    }

    pub fn starts_new_game_plus(&self) -> bool {
        self.new_game_plus && self.progress.party.new_game_plus.cleared
    }
    fn valid_pose(&self) -> bool {
        self.position.iter().all(|v| v.is_finite())
            && self.heading.is_finite()
            && (0.0..360.0).contains(&self.heading)
    }

    pub(crate) fn validate_location(&self) -> Result<()> {
        requirements!("invalid saved field location" =>
            !self.new_game_plus || self.progress.party.new_game_plus.cleared,
            self.valid_pose()
        );
        if let Some(camera) = &self.camera {
            camera.validate().map_err(anyhow::Error::msg)?;
        }
        Ok(())
    }
    /// Check the saved pose after setup restores platforms and placed blocks.
    pub fn validate_ground(&self, field: &FieldSession) -> Result<()> {
        if !self.starts_new_game_plus() {
            let ground = field.walkmesh.with_world_actors(&field.events.world);
            ensure!(
                ground.resolve_motion(self.position).is_some(),
                "saved player position is outside the field ground"
            );
        }
        Ok(())
    }

    pub fn entry(
        self,
        assets: &FieldAssets,
        data: &resonance_content::session::SessionData,
        available_fields: resonance_content::field::document::Catalogue,
    ) -> Result<FieldEntry> {
        self.validate_location()?;
        requirements!("saved field differs from prepared field" => self.field == assets.key);
        let kind = if self.starts_new_game_plus() {
            EntryKind::Arrival
        } else {
            EntryKind::Restore
        };
        self.instantiate(data, available_fields, kind)
    }

    /// Scripted arrivals can start above the floor, without save-only
    /// progression and scene checks.
    pub fn arrival(
        self,
        data: &resonance_content::session::SessionData,
        available_fields: resonance_content::field::document::Catalogue,
    ) -> Result<FieldEntry> {
        ensure!(self.valid_pose(), "invalid scene entry location");
        self.instantiate(data, available_fields, EntryKind::Arrival)
    }

    fn instantiate(
        self,
        data: &resonance_content::session::SessionData,
        available_fields: resonance_content::field::document::Catalogue,
        kind: EntryKind,
    ) -> Result<FieldEntry> {
        Ok(FieldEntry {
            allow_incomplete_scripts: self.allow_incomplete_scripts,
            kind,
            play_time: crate::clock::PlayTime::resume(self.played_ticks),
            persistent: self.progress.into_state(data)?,
            available_fields,
            position: self.position,
            heading: self.heading,
            camera: self.camera.map(super::CameraEntry::Restore),
            ..Default::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::FieldCheckpoint;
    use resonance_events::{
        GameplayRandom,
        camera::{CameraRig, FieldCamera},
    };

    #[test]
    fn checkpoint_roundtrip_requires_playtime_and_gameplay_random() {
        let mut camera = CameraRig::default();
        *camera.current_mut() = FieldCamera::following(1);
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
