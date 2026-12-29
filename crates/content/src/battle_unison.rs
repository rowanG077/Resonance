//! Ordered combination recipes and their presentation timing.
use serde::{Deserialize, Serialize};

mod execution;
mod host;
pub use execution::{
    Callback, Execution, Feedback, Origin, PairVoice, Role, RolePlacement, RoleSource,
    TemporaryWeapons,
};
pub use host::{Host, Prelude};

pub const PATH: &str = "battle/unison.jsonc";
pub use crate::battle_rules::Unison as Catalogue;
pub use crate::battle_rules::unison::{Combination, Placement};

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Opener {
    pub duration: u16,
    pub recovery: u16,
    pub events: Vec<(u16, crate::battle_normal::Event)>,
}
