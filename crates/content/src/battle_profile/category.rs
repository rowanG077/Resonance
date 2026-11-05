/// Actor category matched by species-specific weapon bonuses.
#[symphonia_script::asset(snake_case, Default, Copy, PartialEq, Eq)]
pub enum Species {
    #[default]
    Unknown,
    Plant,
    Undead,
    Beast,
    Magical,
    Machine,
    Human,
    Bird,
    Insect,
    Aquatic,
    Immaterial,
    Dragon,
    Angel,
}

/// Size affects formation spacing, Cyclone resistance and encounter framing.
#[symphonia_script::asset(snake_case, Default, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Size {
    Small,
    #[default]
    Medium,
    Large,
    Huge,
}

impl Size {
    /// Occupied radius in the recovery-position grid's 100-unit cells.
    pub fn positioning_radius(self) -> u8 {
        match self {
            Self::Small => 0,
            Self::Medium => 1,
            Self::Large => 2,
            Self::Huge => 3,
        }
    }
    pub fn wide_camera(self) -> bool {
        self == Self::Huge
    }
}

/// Vertical hit response, separate from the actor's visual size or body mass.
#[symphonia_script::asset(snake_case, Default, Copy, PartialEq, Eq)]
pub enum RecoilWeight {
    #[default]
    Normal,
    Light,
    Heavy,
    Grounded,
}
