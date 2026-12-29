//! Named normal-attack roles and directional combo choices.
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    Neutral,
    Rising,
    Thrust,
    Low,
    Finisher,
    AerialSlash,
    AerialThrust,
}

impl Role {
    pub const ALL: [Self; 7] = [
        Self::Neutral,
        Self::Rising,
        Self::Thrust,
        Self::Low,
        Self::Finisher,
        Self::AerialSlash,
        Self::AerialThrust,
    ];

    pub fn airborne(self) -> bool {
        matches!(self, Self::AerialSlash | Self::AerialThrust)
    }

    pub fn from_input(stick: [i8; 2], airborne: bool) -> Self {
        use crate::characters::Direction;
        match (airborne, Direction::from_input(stick)) {
            (true, Direction::Down) => Self::AerialThrust,
            (true, _) => Self::AerialSlash,
            (false, Direction::Neutral) => Self::Neutral,
            (false, Direction::Up) => Self::Rising,
            (false, Direction::Down) => Self::Thrust,
            (false, Direction::Side) => Self::Low,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Neutral => "neutral",
            Self::Rising => "rising",
            Self::Thrust => "thrust",
            Self::Low => "low",
            Self::Finisher => "finisher",
            Self::AerialSlash => "aerial-slash",
            Self::AerialThrust => "aerial-thrust",
        }
    }
}

#[derive(
    Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Choices {
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub directions: BTreeSet<Role>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<Role>,
}

impl Choices {
    pub fn mask(&self) -> u8 {
        self.directions
            .iter()
            .fold(0, |bits, role| bits | (1 << *role as u8))
    }
}

#[cfg(test)]
mod tests;
