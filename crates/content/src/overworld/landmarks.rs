use super::{WORLD_DEPTH, WORLD_WIDTH, World};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, num::NonZeroU16};

pub use symphonia_constants::WorldInteraction as Interaction;

fn active_interaction() -> Interaction {
    Interaction::Active
}

fn is_active_interaction(value: &Interaction) -> bool {
    *value == Interaction::Active
}

#[derive(
    Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Marker {
    #[default]
    None,
    Model(super::document::ModelKey),
    FieldPoint,
    Unmodeled,
}

impl Marker {
    fn is_none(&self) -> bool {
        *self == Self::None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct ShipCameraClearance {
    /// Distances beyond the landmark's footprint where camera clearance applies.
    pub near_margin: f32,
    pub far_margin: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct FlightFloor {
    /// Extends the landmark footprint by this distance.
    pub margin: f32,
    pub height: f32,
    #[serde(default = "active_only", skip_serializing_if = "is_active_only")]
    pub active_only: bool,
}
fn active_only() -> bool {
    true
}
fn is_active_only(value: &bool) -> bool {
    *value
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Landmark {
    pub world: World,
    #[serde(default)]
    pub order: i32,
    pub position: [f32; 2],
    /// None follows terrain; Some(0) is an authored sea-level placement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f32>,
    pub radius: f32,
    #[serde(
        default = "active_interaction",
        skip_serializing_if = "is_active_interaction"
    )]
    pub interaction: Interaction,
    #[serde(default, skip_serializing_if = "Marker::is_none")]
    pub marker: Marker,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ship_camera_clearance: Option<ShipCameraClearance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flight_floor: Option<FlightFloor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub airborne: Option<AirborneContact>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portal_to: Option<World>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<LocationEvent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battle: Option<LocationBattle>,
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub map_listed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visit_alias: Option<Key>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shops: Vec<crate::menu_data::world_map::ShopKey>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shop_variants: Vec<ShopVariant>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub automatic: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entry_overrides: Vec<EntryOverride>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reward_item: Option<crate::items::Key>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_character: Option<crate::characters::Key>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guidepost: Option<Guidepost>,
}

pub type Key = crate::resources::Key<Landmark>;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AirborneContact {
    Always,
    Height { tolerance: f32 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum LocationEvent {
    Task {
        function: String,
    },
    /// Original world registry kind 1; never a resource identity.
    Native {
        selector: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct LocationBattle {
    pub formation: crate::battle_rules::FormationKey,
    pub arena: crate::battle_stage::document::Key,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reward: Option<crate::items::Key>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flags: Vec<u16>,
}

impl crate::resources::Resource for Landmark {
    const FAMILY: &'static str = "world_location";
    const ROOT: &'static str = "world/locations";
    const ENTRY: &'static str = "location.jsonc";

    fn validate(&self) -> Result<()> {
        ensure!(
            (0.0..WORLD_WIDTH).contains(&self.position[0])
                && (0.0..WORLD_DEPTH).contains(&self.position[1])
                && self.height.is_none_or(f32::is_finite)
                && self.radius.is_finite()
                && (0.0..3200.0).contains(&self.radius)
                && !self.name.is_empty(),
            "invalid world location geometry or name"
        );
        if let Some(floor) = self.flight_floor {
            ensure!(
                [floor.margin, floor.height]
                    .into_iter()
                    .all(|v| v.is_finite() && v > 0.),
                "invalid landmark flight floor"
            );
        }
        if let Some(clearance) = self.ship_camera_clearance {
            ensure!(
                [
                    clearance.near_margin,
                    clearance.far_margin,
                    clearance.height
                ]
                .into_iter()
                .all(|v| v.is_finite() && v > 0.)
                    && clearance.near_margin < clearance.far_margin,
                "invalid landmark ship camera clearance"
            );
        }
        if let Some(AirborneContact::Height { tolerance }) = self.airborne {
            ensure!(
                tolerance.is_finite() && tolerance > 0.,
                "invalid airborne contact height tolerance"
            );
        }
        if let Some(LocationEvent::Task { function }) = &self.event {
            ensure!(
                !function.is_empty() && function.contains("::"),
                "world task needs a qualified function name"
            );
        }
        if let Some(battle) = &self.battle {
            ensure!(
                battle.flags.iter().all(|flag| *flag < 4096),
                "invalid location battle flag"
            );
        }
        if let Some(post) = &self.guidepost {
            post.validate()?;
        }
        ensure!(
            self.entry_overrides.len() <= 8,
            "too many landmark entry overrides"
        );
        for entry in &self.entry_overrides {
            entry.validate()?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct ShopVariant {
    /// Word index in saved script_globals.
    pub global: usize,
    pub at_least: i32,
    pub shops: Vec<crate::menu_data::world_map::ShopKey>,
}

impl Landmark {
    pub fn entry_override(&self, direction: i16) -> Option<&EntryOverride> {
        self.entry_overrides.iter().find(|rule| {
            rule.direction
                .is_none_or(|expected| i16::from(expected) == direction)
        })
    }

    /// Position on the 384 × 288 world-map image, derived from travel coordinates.
    pub fn map_point(&self) -> [i16; 2] {
        self.position.map(|value| (value / 200.).trunc() as i16)
    }

    pub fn shops(&self, globals: &[i32]) -> &[crate::menu_data::world_map::ShopKey] {
        self.shop_variants
            .iter()
            .rev()
            .find(|v| globals.get(v.global).is_some_and(|&g| g >= v.at_least))
            .map_or(&self.shops, |v| &v.shops)
    }
}

/// Authored field-return placement. Directional perimeter geometry stays native.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct EntryOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<u8>,
    pub placement: EntryPlacement,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mount: Option<super::Mount>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_yaw: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum EntryPlacement {
    Fixed { position: [f32; 3] },
    LandmarkCenter { height: f32 },
    Perimeter { allow_disabled: bool },
}

impl EntryOverride {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.direction.is_none_or(|direction| direction < 8),
            "invalid entry direction"
        );
        ensure!(
            [self.heading, self.camera_yaw]
                .into_iter()
                .flatten()
                .all(|angle| angle.is_finite() && (0. ..std::f32::consts::TAU).contains(&angle)),
            "invalid entry angle"
        );
        match self.placement {
            EntryPlacement::Fixed { position } => {
                ensure!(
                    (0. ..WORLD_WIDTH).contains(&position[0])
                        && (0. ..WORLD_DEPTH).contains(&position[1])
                        && position[2].is_finite(),
                    "invalid fixed entry position"
                );
            }
            EntryPlacement::LandmarkCenter { height } => {
                ensure!(height.is_finite(), "invalid entry height")
            }
            EntryPlacement::Perimeter { .. } => {}
        }
        Ok(())
    }
}

/// A prepared location carries the identity selected by the shared namespace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct Located {
    pub key: Key,
    #[serde(flatten)]
    pub definition: Landmark,
}
impl std::ops::Deref for Located {
    type Target = Landmark;
    fn deref(&self) -> &Self::Target {
        &self.definition
    }
}
impl std::ops::DerefMut for Located {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.definition
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct Landmarks {
    pub worlds: [Vec<Located>; 2],
}
impl Landmarks {
    pub fn from_catalogue(catalogue: &crate::resources::Catalogue<Landmark>) -> Result<Self> {
        let mut worlds: [Vec<Located>; 2] = Default::default();
        for (key, definition) in catalogue.iter() {
            let world = definition.world.index();
            ensure!(world < 2, "unsupported location world for {key}");
            worlds[world].push(Located {
                key: key.clone(),
                definition: definition.clone(),
            });
        }
        for locations in &mut worlds {
            locations.sort_by(|a, b| (a.order, &a.key).cmp(&(b.order, &b.key)));
        }
        let result = Self { worlds };
        result.validate()?;
        Ok(result)
    }

    pub fn validate(&self) -> Result<()> {
        let mut keys = BTreeSet::new();
        for (world, locations) in self.worlds.iter().enumerate() {
            for location in locations {
                ensure!(
                    location.world.index() == world && keys.insert(&location.key),
                    "duplicate or misplaced world location {}",
                    location.key
                );
                crate::resources::Resource::validate(&location.definition)?;
                let mut directions = BTreeSet::new();
                for rule in &location.entry_overrides {
                    ensure!(
                        directions.insert(rule.direction)
                            && (rule.direction.is_some() || location.entry_overrides.len() == 1),
                        "ambiguous entry overrides for {}",
                        location.key
                    );
                }
            }
        }
        Ok(())
    }
}

/// A landmark's displayed region and the flags set when it is discovered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Guidepost {
    #[serde(rename = "region")]
    pub name: String,
    pub discovery_flag: NonZeroU16,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unlock_flags: Vec<NonZeroU16>,
}
impl Guidepost {
    pub fn flags(&self) -> impl Iterator<Item = u16> + '_ {
        std::iter::once(self.discovery_flag.get())
            .chain(self.unlock_flags.iter().map(|flag| flag.get()))
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.name.is_empty() && self.flags().all(|flag| flag < 4096),
            "invalid world guidepost"
        );
        Ok(())
    }
}

pub use symphonia_constants::PartyCharacterId as PartyCharacter;

#[cfg(test)]
mod tests;
