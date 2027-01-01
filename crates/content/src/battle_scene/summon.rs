//! Summon schedules use tick zero for arrival and tick one for the first active update.
use crate::sound;
use serde::Deserialize;

/// The same timeline is used before and after encounter binding. Entry audio
/// may be unavailable even when the remaining schedule has audible cues.
#[symphonia_script::asset(sparse(voices, sounds), strict, PartialEq)]
#[serde(bound(
    deserialize = "E: Deserialize<'de>, P: Deserialize<'de>, S: Deserialize<'de>, EntrySound: Deserialize<'de>"
))]
pub struct SummonSpell<E = u16, P = u16, S = sound::Key, EntrySound = sound::Key> {
    pub title: String,
    pub entry_effect: E,
    pub entry_sound: EntrySound,
    pub origin: SummonOrigin,
    pub focus_distance: f32,
    pub focus_ticks: u16,
    pub focus_world: bool,
    pub effects: Vec<SummonEmission<E>>,
    pub contacts: Vec<SummonStrike<P>>,
    pub voices: Vec<(u16, S)>,
    pub sounds: Vec<(u16, S)>,
    pub blessing: SummonBlessing<E>,
    /// First and last tick on which a party member can enter the blessing.
    pub blessing_ticks: [u16; 2],
    pub blessing_radius: f32,
    pub blessing_flash: [u8; 3],
}

#[symphonia_script::asset(strict, Copy, PartialEq, symphonia_script::TryMap)]
pub struct SummonEmission<E = u16> {
    pub tick: u16,
    /// Artwork in the active scene bank.
    pub member: E,
    pub point: SummonPoint,
    pub heading: SummonHeading,
}

#[symphonia_script::asset(omit_none, strict, Copy, PartialEq)]
pub struct SummonStrike<P = u16> {
    pub tick: u16,
    pub projectile: P,
    pub hit_variant: Option<u8>,
    pub point: SummonPoint,
    pub heading: SummonHeading,
}

#[symphonia_script::asset(kind, strict, Copy, PartialEq)]
pub enum SummonOrigin {
    World,
    TargetGround {
        height: f32,
        nudge: f32,
        direction_threshold: f32,
    },
    TargetDirection {
        height: f32,
        distance: f32,
    },
}

#[symphonia_script::asset(snake_case, Copy, PartialEq)]
pub enum SummonPoint {
    World,
    /// Local offset rotated by the heading captured on arrival.
    Arrival([f32; 3]),
}

#[symphonia_script::asset(snake_case, Copy, PartialEq)]
pub enum SummonHeading {
    Captured(f32),
    Caster,
}

#[symphonia_script::asset(snake_case, Copy, PartialEq, symphonia_script::TryMap)]
pub enum SummonBlessing<E = u16> {
    Attack(u8),
    Defense(u8),
    Accuracy(u8),
    Magic(u8),
    AttackDefense { attack: u8, defense: u8 },
    Speed,
    PhysicalProtection,
    MagicalProtection,
    Heal { percent: u8, effect: E },
}
