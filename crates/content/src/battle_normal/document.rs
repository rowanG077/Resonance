//! Named normal-attack roles and directional combo choices.
use std::collections::BTreeSet;

asset_choices! {
    mapped name -> &'static str;
    #[derive(PartialOrd, Ord)]
    #[serde(rename_all = "kebab-case")]
    pub enum Role {
        Neutral => "neutral",
        Rising => "rising",
        Thrust => "thrust",
        Low => "low",
        Finisher => "finisher",
        AerialSlash => "aerial-slash",
        AerialThrust => "aerial-thrust",
    }
}

impl Role {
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
}

#[symphonia_script::asset(sparse, strict, Default, PartialEq, Eq)]
pub struct Choices {
    pub directions: BTreeSet<Role>,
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
