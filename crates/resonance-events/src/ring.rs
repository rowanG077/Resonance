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

impl SorcerersRing {
    const MODES: &[(Self, Mode, u8)] = &[
        (Self::Disabled, Mode::Disabled, 0),
        (Self::Fire, Mode::Fire, 0),
        (Self::Fire, Mode::FireAlternate, 0),
        (Self::Shrink, Mode::Shrink, 0),
        (Self::Mana, Mode::Mana, 0),
        (
            Self::ElectricOrb(ElectricOrbKind::Sylvarant),
            Mode::SylvarantElectricOrb,
            0,
        ),
        (Self::Radar, Mode::Radar, 0),
        (Self::Water, Mode::Water, 0),
        (Self::Wind, Mode::Wind, 0),
        (Self::LongRangeFire, Mode::LongRangeFire, 0),
        (Self::Sunlight, Mode::Sunlight, 0),
        (
            Self::ElectricOrb(ElectricOrbKind::Tethealla),
            Mode::TetheAllaElectricOrb,
            0,
        ),
        (Self::Bomb, Mode::Bomb, 0),
        (
            Self::Lightning(LightningColor::Blue),
            Mode::Lightning,
            LightningColor::Blue.raw(),
        ),
        (
            Self::Lightning(LightningColor::Yellow),
            Mode::Lightning,
            LightningColor::Yellow.raw(),
        ),
        (
            Self::Lightning(LightningColor::Red),
            Mode::Lightning,
            LightningColor::Red.raw(),
        ),
        (Self::Ice, Mode::Ice, 0),
        (Self::Earthquake, Mode::Earthquake, 0),
        (Self::Darkness, Mode::Darkness, 0),
        (Self::Sound, Mode::Sound, 0),
        (
            Self::AnimalCall(CallColor::Pink),
            Mode::AnimalCall,
            CallColor::Pink.raw(),
        ),
        (
            Self::AnimalCall(CallColor::White),
            Mode::AnimalCall,
            CallColor::White.raw(),
        ),
        (
            Self::AnimalCall(CallColor::Blue),
            Mode::AnimalCall,
            CallColor::Blue.raw(),
        ),
        (
            Self::Bubble(BubblePhase::Release),
            Mode::Bubble,
            BubblePhase::Release.raw(),
        ),
        (
            Self::Bubble(BubblePhase::Float),
            Mode::Bubble,
            BubblePhase::Float.raw(),
        ),
    ];
}
impl TryFrom<[u8; 2]> for SorcerersRing {
    type Error = String;
    fn try_from(input: [u8; 2]) -> Result<Self, String> {
        Self::MODES
            .iter()
            .find(|(_, mode, variant)| mode.raw() == i32::from(input[0]) && *variant == input[1])
            .map(|(ring, _, _)| *ring)
            .ok_or_else(|| {
                format!(
                    "invalid Sorcerer's Ring mode/variant {}/{}",
                    input[0], input[1]
                )
            })
    }
}
impl From<SorcerersRing> for [u8; 2] {
    fn from(ring: SorcerersRing) -> Self {
        let &(_, mode, variant) = SorcerersRing::MODES
            .iter()
            .find(|(kind, _, _)| *kind == ring)
            .unwrap();
        [mode.raw() as u8, variant]
    }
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
