use super::*;
use resonance_content::menu_data::WorldMapData;

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Travel {
    /// Last world position and mount survive fields, battles and save/load.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overworld: Option<resonance_content::overworld::TravelState>,
    /// Field ability mode and variant; ordinary world entry resets the ring.
    pub sorcerers_ring: crate::ring::SorcerersRing,
    pub ring_timer: u32,
    /// Native field clock: advances only while scenario input is unpaused.
    pub field_ticks: u32,
    /// Scenario clock also advances while player input is suspended.
    pub scenario_ticks: u32,
    /// Scenario countdown; continues while mapped input is disabled.
    pub field_countdown: u32,
    /// Story and minigame scripts may suppress automatic skit announcements.
    pub skit_prompts_disabled: bool,
    /// Formation captured by a script, independent of later party changes.
    pub saved_formation: Vec<resonance_content::characters::Key>,
    pub current_location: Option<resonance_content::overworld::landmarks::Key>,
    pub visited_locations: BTreeSet<resonance_content::overworld::landmarks::Key>,
    pub visited_shops: BTreeSet<resonance_content::menu_data::world_map::ShopKey>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub opened_treasures: BTreeSet<u16>,
    /// Scenario flags and named chests share a namespace separate from native slots.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub named_flags: BTreeSet<String>,
}

impl Travel {
    pub(crate) fn step(&mut self, input_enabled: bool) {
        let advance = |tick: u32| tick.saturating_add(1).min(u32::MAX - 15);
        self.scenario_ticks = advance(self.scenario_ticks);
        self.field_countdown = self.field_countdown.saturating_sub(1);
        if input_enabled {
            self.field_ticks = advance(self.field_ticks);
            self.ring_timer = self.ring_timer.saturating_sub(1);
        }
    }

    pub fn enter_field(
        &mut self,
        data: &WorldMapData,
        field: &resonance_content::field::document::Key,
    ) {
        if let Some(location) = data.field_locations.get(field) {
            self.current_location = Some(location.clone());
            self.visited_locations.insert(
                data.locations[location]
                    .visit_alias
                    .as_ref()
                    .unwrap_or(location)
                    .clone(),
            );
        }
    }

    pub fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.opened_treasures.iter().all(|id| *id < 1024),
            "invalid treasure flag"
        );
        if let Some(state) = &self.overworld {
            state.validate_shape()?;
        }
        anyhow::ensure!(
            self.saved_formation.len() <= MAX_FORMATION_SIZE
                && self.saved_formation.iter().collect::<BTreeSet<_>>().len()
                    == self.saved_formation.len(),
            "invalid saved formation"
        );
        Ok(())
    }
}
