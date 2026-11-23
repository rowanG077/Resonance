//! Sorcerer's Ring abilities and scenario encodings; casting lives in the controller.
mod controller;
pub(crate) use controller::Controller;
use serde::{Deserialize, Serialize};
use symphonia_constants::{ItemId, SorcerersRingMode as Mode};

pub const ITEM: u16 = ItemId::SorcererSRing.raw();
pub(crate) const SCRIPT_ACTOR: i32 = 99_992;

pub(crate) const CALLBACK: u32 = u32::MAX;
/// Shared native registry entry: scan expiry or insufficient TP, by ability.
pub(crate) const SECONDARY_CALLBACK: u32 = (-9999_i32) as u32;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SorcerersRing {
    #[default]
    Disabled,
    Fire,
    Shrink,
    Mana,
    ElectricOrb(ElectricOrbKind),
    Radar,
    Water,
    Wind,
    LongRangeFire,
    Sunlight,
    Bomb,
    Lightning(LightningColor),
    Ice,
    Earthquake,
    Darkness,
    Sound,
    AnimalCall(CallColor),
    Bubble(BubblePhase),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ElectricOrbKind {
    Sylvarant,
    Tethealla,
}

pub use symphonia_constants::{
    RingBubblePhase as BubblePhase, RingCallColor as CallColor,
    RingLightningColor as LightningColor,
};

// Only three modes carry a variant byte. The two orb modes have different
// native IDs, and both fire IDs save back as the primary fire mode.
macro_rules! ring_modes {
    ($($plain:ident),* ; $($mode:ident($variant:ident)),*) => {
        impl TryFrom<[u8; 2]> for SorcerersRing {
            type Error = String;
            fn try_from([id, variant]: [u8; 2]) -> Result<Self, String> {
                let invalid = || format!("invalid Sorcerer's Ring mode/variant {id}/{variant}");
                Ok(match (Mode::try_from(i32::from(id)).map_err(|_| invalid())?, variant) {
                    $((Mode::$plain, 0) => Self::$plain,)*
                    $((Mode::$mode, v) => Self::$mode($variant::try_from(v).map_err(|_| invalid())?),)*
                    (Mode::FireAlternate, 0) => Self::Fire,
                    (Mode::SylvarantElectricOrb, 0) => Self::ElectricOrb(ElectricOrbKind::Sylvarant),
                    (Mode::TetheAllaElectricOrb, 0) => Self::ElectricOrb(ElectricOrbKind::Tethealla),
                    _ => return Err(invalid()),
                })
            }
        }
        impl From<SorcerersRing> for [u8; 2] {
            fn from(ring: SorcerersRing) -> Self {
                use SorcerersRing::*;
                let (mode, variant) = match ring {
                    $($plain => (Mode::$plain, 0),)*
                    $($mode(v) => (Mode::$mode, v.raw()),)*
                    ElectricOrb(ElectricOrbKind::Sylvarant) => (Mode::SylvarantElectricOrb, 0),
                    ElectricOrb(ElectricOrbKind::Tethealla) => (Mode::TetheAllaElectricOrb, 0),
                };
                [mode.raw() as u8, variant]
            }
        }
    };
}
ring_modes! {
    Disabled, Fire, Shrink, Mana, Radar, Water, Wind, LongRangeFire,
    Sunlight, Bomb, Ice, Earthquake, Darkness, Sound;
    Lightning(LightningColor), AnimalCall(CallColor), Bubble(BubblePhase)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hit {
    Actor(i16),
    /// Area and transformation abilities identify the ring itself to the script.
    Pulse,
}

impl Hit {
    pub(crate) fn event_actor(self) -> i16 {
        // The scenario ring actor ID (99_992) is stored in an s16 event field.
        match self {
            Self::Actor(actor) => actor,
            Self::Pulse => SCRIPT_ACTOR as i16,
        }
    }
}

#[cfg(test)]
mod tests;
