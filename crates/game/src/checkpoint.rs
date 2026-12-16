//! Persistent scene state shared by menus and save loading.
use resonance_events::SavedProgress;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Checkpoint {
    Field(crate::field::FieldCheckpoint),
    World(crate::overworld::Checkpoint),
}

impl Checkpoint {
    /// Admit the scene metadata and restore persistent progress using current definitions.
    /// Media and walkable-ground checks still belong to selected scene preparation.
    pub fn validate(
        &self,
        data: &resonance_content::session::SessionData,
    ) -> anyhow::Result<resonance_events::PersistentState> {
        self.validate_location()?;
        self.progress().clone().into_state(data)
    }

    /// Check the saved coordinates independently of whether the current library
    /// still has this field or can place the player at the saved position.
    pub fn validate_location(&self) -> anyhow::Result<()> {
        match self {
            Self::Field(field) => field.validate_location(),
            Self::World(world) => world.state().map(drop),
        }
    }

    pub fn progress(&self) -> &SavedProgress {
        match self {
            Self::Field(c) => &c.progress,
            Self::World(c) => &c.progress,
        }
    }
    pub fn progress_mut(&mut self) -> &mut SavedProgress {
        match self {
            Self::Field(c) => &mut c.progress,
            Self::World(c) => &mut c.progress,
        }
    }
    pub fn into_progress(self) -> SavedProgress {
        match self {
            Self::Field(c) => c.progress,
            Self::World(c) => c.progress,
        }
    }
    pub fn played_ticks(&self) -> u64 {
        match self {
            Self::Field(c) => c.played_ticks,
            Self::World(c) => c.played_ticks,
        }
    }
    pub fn set_played_ticks(&mut self, ticks: u64) {
        match self {
            Self::Field(c) => c.played_ticks = ticks,
            Self::World(c) => c.played_ticks = ticks,
        }
    }
    pub fn location(&self) -> anyhow::Result<String> {
        Ok(match self {
            Self::Field(c) if c.starts_new_game_plus() => "Game cleared".into(),
            Self::Field(c) => format!("Field {}", c.field),
            Self::World(c) => match c.state()?.world {
                crate::overworld::World::Sylvarant => "Sylvarant".into(),
                crate::overworld::World::TetheAlla => "Tethe'alla".into(),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::FieldCheckpoint;
    #[test]
    fn field_and_world_save_shapes_preserve_resource_inventory_and_event_keys() -> anyhow::Result<()>
    {
        let mut field = FieldCheckpoint::fixture();
        field.progress.event_flags.insert(22);
        field.progress.event_records.insert(
            12,
            resonance_events::EventRecord {
                value: 1,
                extra: 0,
                tick: 50,
                level: None,
                recorded_at: None,
            },
        );
        let item = crate::menu_fixture::item(1);
        field.progress.party.items.insert(item.clone(), 1);
        field.progress.party.found_items.insert(item.clone());
        field.progress.party.recent_items = vec![item];
        let state = resonance_content::overworld::TravelState {
            world: resonance_content::overworld::World::Sylvarant,
            position: resonance_content::overworld::Position::from_map([9770., 23500., 0.])?,
            heading: 0.,
            camera_yaw: 0.,
            alternate_perspective: false,
            map_display: Default::default(),
            mount: resonance_content::overworld::Mount::Rheairds,
            altitude: 600.,
        };
        let mut progress = field.progress.clone();
        progress.party.travel.overworld = Some(state.clone());
        let world = crate::overworld::Checkpoint {
            progress,
            played_ticks: 0,
        };
        for checkpoint in [Checkpoint::Field(field), Checkpoint::World(world)] {
            let mut menu = crate::menu::Menu::new(crate::menu::Page::Main, Some(checkpoint), true);
            menu.checkpoint.as_mut().unwrap().progress_mut().party.gald = 123;
            menu.set_play_time(crate::clock::PlayTime::resume(250));
            let checkpoint = menu.checkpoint.unwrap();
            assert_eq!(checkpoint.progress().party.gald, 123);
            assert_eq!(checkpoint.played_ticks(), 250);
            let bytes = serde_json::to_vec(&checkpoint)?;
            let decoded: Checkpoint = serde_json::from_slice(&bytes)?;
            assert_eq!(
                serde_json::to_value(&checkpoint)?,
                serde_json::to_value(&decoded)?
            );
            if let Checkpoint::World(mut world) = decoded {
                assert!(serde_json::to_value(&world)?.get("state").is_none());
                assert_eq!(world.state()?, &state);
                world.progress.party.travel.overworld = None;
                assert!(world.state().is_err());
            }
        }
        Ok(())
    }
}
