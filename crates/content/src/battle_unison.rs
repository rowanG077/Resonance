//! Ordered combination recipes and their presentation timing.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

mod execution;
mod host;
pub use execution::{
    Callback, Execution, Feedback, Origin, PairVoice, Role, RolePlacement, TemporaryWeapons,
};
pub use host::{Host, Prelude};

pub const PATH: &str = "battle/unison.jsonc";
pub use crate::battle_rules::Unison as Catalogue;
pub use crate::battle_rules::unison::{Combination, Placement};

#[derive(Debug, Clone, Serialize)]
pub struct NativeCatalogue {
    pub host: Host,
    /// Characters 1 through 9; an absent sound is an authored silent request.
    pub voices: [Option<crate::battle_voice::Sound>; 9],
    /// Indexed by party character ID minus one.
    pub openers: Vec<NativeOpener>,
    /// Selection priority follows the authored row order.
    pub combinations: Vec<NativeCombination>,
    /// Keyed by nonzero catalogue technique ID.
    /// Placement values do not establish whether an arte is usable in Unison.
    pub placements: std::collections::BTreeMap<u16, NativePlacement>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NativeOpener {
    pub track: Opener,
    pub contact_ticks: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Opener {
    pub duration: u16,
    pub recovery: u16,
    pub events: Vec<(u16, crate::battle_normal::Event)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativePlacement {
    pub native_id: u16,
    pub altitude: u32,
    /// Planar placement contribution, not the complete actor-to-target distance.
    pub distance: u16,
    /// Authored execution interval; zero remains a value, not an eligibility gate.
    pub duration: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NativeCombination {
    /// Stable row identity; distinct rows can select the same native action.
    pub id: u8,
    pub name: String,
    pub native_id: u16,
    pub participants: u8,
    /// Native arte IDs. An empty list provides no selectable recipe.
    pub recipes: Vec<Vec<u16>>,
    pub duration: u16,
    pub camera_pitch: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution: Option<Execution>,
}

impl NativeCatalogue {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.combinations.is_empty()
                && self.combinations.len() <= usize::from(u8::MAX)
                && !self.placements.is_empty()
                && !self.placements.contains_key(&0)
                && self.openers.len() == 9,
            "invalid Unison catalogue count"
        );
        self.host.validate()?;
        for opener in &self.openers {
            ensure!(
                opener.track.duration > 0 && opener.contact_ticks > 0,
                "empty Unison opener"
            );
        }
        for (index, row) in self.combinations.iter().enumerate() {
            if let Some(execution) = &row.execution {
                ensure!(
                    row.participants == 2,
                    "authored Unison requires exactly two participants"
                );
                execution.validate()?;
            }
            ensure!(
                usize::from(row.id) == index + 1
                    && !row.name.is_empty()
                    && row.native_id != 0
                    && (2..=4).contains(&row.participants)
                    && row.duration > 0
                    && row.camera_pitch.is_finite()
                    && row.recipes.iter().all(|recipe| {
                        recipe.len() == usize::from(row.participants) && !recipe.contains(&0)
                    }),
                "invalid Unison combination {}",
                row.id
            );
        }
        Ok(())
    }
}
