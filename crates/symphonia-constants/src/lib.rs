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

// Keep numeric lookup, script publication and associated resources on the
// declaration. Both indexed catalogues and sparse enums use this expansion.
macro_rules! ids {
    (@resource) => { None };
    (@resource $value:expr) => { Some($value) };

    // Script arguments are i32 and asset selectors are u32. Only add
    // lossless widenings, and validate before narrowing values in reverse.
    (@wide $name:ident: u8) => { ids!(@widen $name: u8 => i32, u32); };
    (@wide $name:ident: u16) => { ids!(@widen $name: u16 => i32, u32); };
    (@wide $name:ident: i16) => { ids!(@widen $name: i16 => i32); };
    (@wide $name:ident: $repr:ident) => {};
    (@widen $name:ident: $repr:ident => $($wide:ident),+) => {
        $(
            impl From<$name> for $wide {
                fn from(id: $name) -> Self { Self::from(id.raw()) }
            }
            impl TryFrom<$wide> for $name {
                type Error = $crate::UnknownId;
                fn try_from(value: $wide) -> Result<Self, $crate::UnknownId> {
                    let raw = $repr::try_from(value)
                        .map_err(|_| $crate::UnknownId(stringify!($name), value as u32))?;
                    Self::try_from(raw)
                }
            }
        )+
    };

    (
        $(#[doc = $notes:literal])*
        $(#[cfg_attr($($cfg:tt)*)])?
        $(#[index_base($base:literal)])?
        $(#[index_lookup($lookup:literal)])?
        pub enum $name:ident: $repr:ident {
            $($(#[doc = $doc:literal])* $variant:ident = $value:expr $(=> $resource:expr)?),+ $(,)?
        }
    ) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
        $(#[doc = $notes])*
        $(#[cfg_attr($($cfg)*)])?
        #[repr($repr)]
        pub enum $name {
            $($(#[doc = $doc])* $variant = $value),+
        }

        impl $name {
            pub const ALL: [Self; [$(stringify!($variant)),+].len()] = [$(Self::$variant),+];
            $(pub const fn index(self) -> usize { self as usize - $base })?
            $(pub fn from_index(index: usize) -> Result<Self, $crate::UnknownId> {
                Self::ALL.get(index).copied().ok_or($crate::UnknownId($lookup, index as u32))
            })?
            pub const fn raw(self) -> $repr { self as $repr }
            pub const fn name(self) -> &'static str {
                match self { $(Self::$variant => stringify!($variant)),+ }
            }
            pub const fn resource_name(self) -> Option<&'static str> {
                match self { $(Self::$variant => ids!(@resource $($resource)?)),+ }
            }
        }
        impl $crate::KnownId for $name {
            const ALL: &'static [Self] = &Self::ALL;
            const TYPE_NAME: &'static str = stringify!($name);
            const DOCUMENTATION: &'static str = concat!($($notes, "\n",)*);
            fn value(self) -> u32 { self as u32 }
            fn script_value(self) -> i64 { self as i64 }
            fn name(self) -> &'static str { self.name() }
            fn documentation(self) -> &'static str {
                match self { $(Self::$variant => concat!($($doc, "\n",)*)),+ }
            }
            fn resource_name(self) -> Option<&'static str> { self.resource_name() }
        }
        ids!(@wide $name: $repr);
        impl From<$name> for $repr {
            fn from(id: $name) -> Self { id.raw() }
        }
        impl TryFrom<$repr> for $name {
            type Error = $crate::UnknownId;
            fn try_from(value: $repr) -> Result<Self, $crate::UnknownId> {
                match value {
                    $(v if v == Self::$variant.raw() => Ok(Self::$variant),)+
                    _ => Err($crate::UnknownId(stringify!($name), value as u32)),
                }
            }
        }
        impl std::str::FromStr for $name {
            type Err = $crate::UnknownName;
            fn from_str(value: &str) -> Result<Self, Self::Err> {
                match value {
                    $(stringify!($variant) => Ok(Self::$variant),)+
                    _ => Err($crate::UnknownName(stringify!($name), value.into())),
                }
            }
        }
        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.name())
            }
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
