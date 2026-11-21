//! Known game identities, shared by Rust and cooked script definitions.
//!
//! These enums describe known values; asset mappings and script service boundaries
//! still accept raw IDs, including IDs added by mods. Resource names are initial
//! publication names, independent of localized captions and editable mappings.

extern crate self as symphonia_constants;

/// Common metadata for generating definitions without a second list of values.
pub trait KnownId: Copy + 'static {
    const ALL: &'static [Self];
    const TYPE_NAME: &'static str;
    /// Reviewed notes published with the script enum, independent of its values.
    const DOCUMENTATION: &'static str = "";
    fn value(self) -> u32;
    /// Signed script identity; selector enums also contain negative sentinels.
    fn script_value(self) -> i64;
    fn name(self) -> &'static str;
    /// Reviewed notes published beside this member in cooked definitions.
    fn documentation(self) -> &'static str;
    fn resource_name(self) -> Option<&'static str>;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown {0} {1}")]
pub struct UnknownId(pub &'static str, pub u32);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown {0} {1:?}")]
pub struct UnknownName(pub &'static str, pub String);

macro_rules! ids {
    ($(#[$attribute:meta])* pub enum $name:ident: $repr:ident {
        $($(#[doc = $documentation:literal])* $variant:ident = $value:expr $(=> $resource:expr)?),* $(,)?
    }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, asset_schema_derive::KnownId)]
        #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
        $(#[$attribute])*
        #[repr($repr)]
        pub enum $name {
            $($(#[doc = $documentation])* $(#[resource($resource)])? $variant = $value),*
        }
    };
}

mod arenas;
mod battle_actions;
mod battle_audio;
mod battle_effects;
mod battle_scenes;
mod characters;
mod debug_flags;
mod effects;
mod ex_skills;
mod field_equipment;
mod field_system;
mod fields;
mod figurines;
mod formations;
mod items;
mod monsters;
mod music;
mod recipes;
mod resources;
mod scenario;
mod scene_flags;
mod script;
mod skits;
mod story;
mod techniques;
mod titles;
mod treasure;
mod world;
pub use arenas::*;
pub use battle_actions::*;
pub use battle_audio::*;
pub use battle_effects::*;
pub use battle_scenes::*;
pub use characters::*;
pub use debug_flags::*;
pub use effects::*;
pub use ex_skills::*;
pub use field_equipment::*;
pub use field_system::*;
pub use fields::*;
pub use figurines::*;
pub use formations::*;
pub use items::*;
pub use monsters::*;
pub use music::*;
pub use recipes::*;
pub use resources::*;
pub use scenario::*;
pub use scene_flags::*;
pub use script::*;
pub use skits::*;
pub use story::*;
pub use techniques::*;
pub use titles::*;
pub use treasure::*;
pub use world::*;

/// Semantic aliases used by model behaviors. Other node names come from the model.
pub const MODEL_NODES: &[(&str, &str)] = &[
    ("SwordDancerTail", "Bone_sippo01"),
    ("SwordDancerLeftWing", "Bone_hane01_L"),
    ("SwordDancerRightWing", "Bone_hane01_R"),
    ("FugitiveWings", "kk06_Hane"),
    ("YggdrasillRightHandAttachment", "kk00"),
];

#[cfg(test)]
mod tests;
