use super::{Position, World};
use anyhow::Result;
use std::f32::consts::TAU;

pub use symphonia_constants::MountId as Mount;

/// World HUD display modes, in the original Start-button cycle order.
#[symphonia_script::asset(snake_case, Default, Copy, PartialEq, Eq)]
pub enum MapDisplay {
    #[default]
    Small,
    Full,
    Hidden,
}
impl MapDisplay {
    pub fn next(self) -> Self {
        match self {
            Self::Small => Self::Full,
            Self::Full => Self::Hidden,
            Self::Hidden => Self::Small,
        }
    }
    pub fn opacity(self) -> [u8; 2] {
        match self {
            Self::Small => [255, 0],
            Self::Full => [0, 255],
            Self::Hidden => [0, 0],
        }
    }
}

/// Stable travel data retained while a field, battle or save owns the session.
#[symphonia_script::asset(strict, PartialEq)]
pub struct TravelState {
    pub world: World,
    pub position: Position,
    /// Terrain heading and camera yaw in radians.
    pub heading: f32,
    pub camera_yaw: f32,
    pub alternate_perspective: bool,
    pub map_display: MapDisplay,
    pub mount: Mount,
    /// Flight display altitude, separate from the terrain underneath.
    pub altitude: f32,
}
impl TravelState {
    /// Neutral on-foot entry. The supplied height is the initial altitude.
    pub fn standing(world: World, position: Position) -> Self {
        Self {
            world,
            position,
            heading: 0.,
            camera_yaw: 0.,
            alternate_perspective: false,
            map_display: Default::default(),
            mount: Mount::Foot,
            altitude: position.map()[2],
        }
    }

    pub fn validate_shape(&self) -> Result<()> {
        requirements!("invalid saved world heading or altitude" =>
            [self.heading, self.camera_yaw]
                .into_iter()
                .all(|v| v.is_finite() && (0.0..TAU).contains(&v)),
            self.altitude.is_finite()
        );
        Ok(())
    }
}
