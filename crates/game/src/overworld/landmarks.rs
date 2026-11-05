//! World contact and scripted story visibility, evaluated from persistent progress.
use super::travel::is_airborne;
use super::{Position, World, travel::Mount};
use anyhow::Result;
use resonance_content::overworld::{
    FlightZone, Guidepost, Interaction, Landmarks, Marker,
    landmarks::{AirborneContact, Key, Located},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    f32::consts::TAU,
    sync::Arc,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Appearance {
    pub interaction: Interaction,
    pub marker: Marker,
}

pub struct Progress<'a> {
    pub memory: &'a symphonia_script::vm::Memory,
    pub items: &'a BTreeMap<resonance_content::items::Key, u8>,
    pub script_state: &'a symphonia_script::authored::ScriptState,
    pub visited: &'a BTreeSet<Key>,
    pub event_flags: &'a BTreeSet<u16>,
    pub formation: &'a [resonance_content::characters::Key],
    pub library: &'a resonance_content::library::Library,
}

impl<'a> Progress<'a> {
    pub(super) fn party_available(&self, location: &Located) -> bool {
        location
            .required_character
            .as_ref()
            .is_none_or(|character| self.formation.contains(character))
    }

    pub(super) fn saved(
        state: &'a resonance_events::PersistentState,
        party: &'a resonance_events::party::Party,
        library: &'a resonance_content::library::Library,
    ) -> Self {
        Self::new(
            &state.memory,
            party,
            &state.event_flags,
            &state.script_state,
            library,
        )
    }

    pub(super) fn new(
        memory: &'a symphonia_script::vm::Memory,
        party: &'a resonance_events::party::Party,
        event_flags: &'a BTreeSet<u16>,
        script_state: &'a symphonia_script::authored::ScriptState,
        library: &'a resonance_content::library::Library,
    ) -> Self {
        Self {
            memory,
            library,
            items: &party.items,
            script_state,
            visited: &party.travel.visited_locations,
            event_flags,
            formation: &party.formation,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contact {
    pub key: Key,
    pub direction: u8,
    pub blocked: bool,
}

// Landmark rules are pure for a given prepared world and progress. Compare
// every input a mod can read, including named state and resource-valued globals.
#[derive(Clone)]
struct RefreshInputs {
    definitions: Arc<Landmarks>,
    rules: Arc<super::scripts::Rules>,
    globals: Vec<u8>,
    assets: Vec<symphonia_script::vm::AssetCell>,
    items: BTreeMap<resonance_content::items::Key, u8>,
    script_state: symphonia_script::authored::ScriptState,
    visited: BTreeSet<Key>,
    event_flags: BTreeSet<u16>,
    formation: Vec<resonance_content::characters::Key>,
    library: resonance_content::library::Library,
}

#[derive(Clone)]
pub struct Locations {
    last_refresh: Option<Arc<RefreshInputs>>,
    pub(super) definitions: Arc<Landmarks>,
    pub(super) guideposts: Vec<Key>,
    indices: BTreeMap<Key, (usize, usize)>,
    pub(super) appearances: BTreeMap<Key, Appearance>,
    pub(super) story_rules: Arc<super::scripts::Rules>,
}
impl Locations {
    pub fn new(
        definitions: Arc<Landmarks>,
        story_rules: Arc<super::scripts::Rules>,
    ) -> Result<Self> {
        definitions.validate()?;
        let indices = definitions
            .worlds
            .iter()
            .enumerate()
            .flat_map(|(world, entries)| {
                entries
                    .iter()
                    .enumerate()
                    .map(move |(index, entry)| (entry.key.clone(), (world, index)))
            })
            .collect();
        let guideposts = definitions
            .worlds
            .iter()
            .flatten()
            .filter(|entry| entry.guidepost.is_some())
            .map(|entry| entry.key.clone())
            .collect();
        let appearances = Self::default_appearances(&definitions, None);
        Ok(Self {
            last_refresh: None,
            definitions,
            guideposts,
            indices,
            appearances,
            story_rules,
        })
    }
    pub(super) fn default_appearances(
        definitions: &Landmarks,
        progress: Option<&Progress<'_>>,
    ) -> BTreeMap<Key, Appearance> {
        definitions
            .worlds
            .iter()
            .flatten()
            .map(|l| {
                // Keyed pickups share discovery defaults. The world script may override them.
                let unavailable = l.reward_item.is_some()
                    && progress
                        .is_some_and(|p| p.visited.contains(&l.key) || !p.party_available(l));
                (
                    l.key.clone(),
                    Appearance {
                        interaction: if unavailable {
                            Interaction::Disabled
                        } else {
                            l.interaction
                        },
                        marker: l.marker.clone(),
                    },
                )
            })
            .collect()
    }
    pub fn definition(&self, key: &Key) -> Option<&Located> {
        let &(world, index) = self.indices.get(key)?;
        self.definitions.worlds.get(world)?.get(index)
    }
    pub fn appearance(&self, key: &Key) -> Option<Appearance> {
        self.appearances.get(key).cloned()
    }
    pub fn visible(&self, world: World) -> impl Iterator<Item = (&Located, Appearance)> {
        self.definitions.worlds[world.index()]
            .iter()
            .filter_map(|l| {
                let state = self.appearances[&l.key].clone();
                (state.marker != Marker::None
                    && (state.marker != Marker::FieldPoint
                        || state.interaction != Interaction::Disabled))
                    .then_some((l, state))
            })
    }
    /// Landmarks keep enemies outside their footprint even after their entrance
    /// or discovery is disabled. Removing the marker removes the obstacle.
    pub(super) fn enemy_obstacles(&self, world: World) -> impl Iterator<Item = &Located> {
        self.definitions.worlds[world.index()]
            .iter()
            .filter(|landmark| self.appearances[&landmark.key].marker != Marker::None)
    }
    pub(super) fn camera_angle_bound(
        &self,
        world: World,
        position: Position,
        mount: Mount,
    ) -> Option<f32> {
        if mount != Mount::Ship {
            return None;
        }
        self.definitions.worlds[world.index()]
            .iter()
            .filter_map(|landmark| {
                let clearance = landmark.ship_camera_clearance?;
                if self.appearances[&landmark.key].interaction == Interaction::Disabled {
                    return None;
                }
                let center = Position::from_map([landmark.position[0], landmark.position[1], 0.])
                    .expect("validated landmark");
                let distance = position.distance_to(center) - landmark.radius;
                if distance <= clearance.near_margin {
                    Some(super::camera::MINIMUM_ANGLE)
                } else if distance <= clearance.far_margin {
                    Some(std::f32::consts::PI - clearance.height.atan2(distance))
                } else {
                    None
                }
            })
            .reduce(f32::min)
    }
    pub fn reward(&self, key: &Key) -> Option<&resonance_content::items::Key> {
        self.definition(key)?.reward_item.as_ref()
    }
    pub(super) fn guidepost_key(&self, index: i32) -> Result<&Key, String> {
        self.guideposts
            .get(index as usize)
            .ok_or_else(|| "invalid guidepost index".into())
    }
    pub fn guidepost(&self, key: &Key) -> Option<&Guidepost> {
        self.definition(key)?.guidepost.as_ref()
    }

    pub(super) fn flight_floor(
        &self,
        world: World,
        position: Position,
        zones: &[FlightZone],
    ) -> Result<f32> {
        let mut floor = position.map()[2];
        let landmarks = self.definitions.worlds[world.index()]
            .iter()
            .filter_map(|landmark| {
                let rule = landmark.flight_floor?;
                if rule.active_only
                    && self.appearances[&landmark.key].interaction == Interaction::Disabled
                {
                    return None;
                }
                Some((
                    landmark.position,
                    landmark.radius + rule.margin,
                    rule.height,
                ))
            });
        for (center, radius, height) in landmarks.chain(
            zones
                .iter()
                .map(|zone| (zone.position, zone.radius, zone.height)),
        ) {
            if Position::from_map([center[0], center[1], 0.])?.distance_to(position) <= radius {
                floor = floor.max(height);
            }
        }
        Ok(floor)
    }

    /// Place a returning ground traveller outside active circular entrances,
    /// in catalogue order, with ten units of extra clearance.
    pub(super) fn push_out(
        &self,
        world: World,
        mut position: Position,
        mount: Mount,
    ) -> Result<Position> {
        if !matches!(mount, Mount::Foot | Mount::Noishe) {
            return Ok(position);
        }
        for landmark in &self.definitions.worlds[world.index()] {
            if self.appearances[&landmark.key].interaction == Interaction::Disabled
                || (mount == Mount::Noishe && landmark.marker == Marker::FieldPoint)
            {
                continue;
            }
            let center = Position::from_map([
                landmark.position[0],
                landmark.position[1],
                position.map()[2],
            ])?;
            let [dx, dz] = center.displacement_to(position);
            if dx.hypot(dz) <= landmark.radius + 50. {
                let angle = dx.atan2(-dz);
                let radius = landmark.radius + 60.;
                position = center.translated([
                    radius * super::collision::sine(angle),
                    -radius * super::collision::cosine(angle),
                    0.,
                ])?;
            }
        }
        Ok(position)
    }

    /// Evaluate the prepared script against the current progress, publishing
    /// appearances only after the entire refresh succeeds.
    pub fn refresh(&mut self, p: &Progress<'_>) -> Result<()> {
        use symphonia_script::scenario::STORY_GLOBALS;
        let globals = p.memory.scalar_bytes(STORY_GLOBALS)?;
        let assets = || p.memory.asset_cells(STORY_GLOBALS);
        if let Some(last) = &self.last_refresh
            && Arc::ptr_eq(&last.definitions, &self.definitions)
            && Arc::ptr_eq(&last.rules, &self.story_rules)
            && last.library.same_namespace(p.library)
            && last.globals == globals
            && &last.items == p.items
            && &last.script_state == p.script_state
            && &last.visited == p.visited
            && &last.event_flags == p.event_flags
            && last.formation == p.formation
            && last.assets.iter().eq(assets()?)
        {
            return Ok(());
        }
        let inputs = RefreshInputs {
            definitions: self.definitions.clone(),
            rules: self.story_rules.clone(),
            globals: globals.to_vec(),
            assets: assets()?.cloned().collect(),
            items: p.items.clone(),
            script_state: p.script_state.clone(),
            visited: p.visited.clone(),
            event_flags: p.event_flags.clone(),
            formation: p.formation.to_vec(),
            library: p.library.clone(),
        };
        self.appearances = self.story_rules.refresh(self, p)?;
        self.last_refresh = Some(Arc::new(inputs));
        Ok(())
    }

    /// Probes the proposed position before movement commits. Airborne contact
    /// is restricted to the towers and the height-sensitive flying dragon.
    pub fn contact(
        &self,
        world: World,
        position: Position,
        mount: Mount,
        altitude: f32,
    ) -> Option<Contact> {
        if mount == Mount::Ship {
            return None;
        }
        self.definitions.worlds[world.index()]
            .iter()
            .find_map(|landmark| {
                let appearance = &self.appearances[&landmark.key];
                if appearance.interaction == Interaction::Disabled {
                    return None;
                }
                if is_airborne(mount) {
                    match landmark.airborne {
                        Some(AirborneContact::Always) => {}
                        Some(AirborneContact::Height { tolerance })
                            if (landmark.height.unwrap_or(0.) - altitude).abs() < tolerance => {}
                        _ => return None,
                    }
                } else if mount != Mount::Foot && landmark.marker == Marker::FieldPoint {
                    return None;
                }
                let center = Position::from_map([landmark.position[0], landmark.position[1], 0.])
                    .expect("validated landmark");
                let [dx, dz] = position.displacement_to(center);
                if dx.hypot(dz) > 50. + landmark.radius {
                    return None;
                }
                // Measure displacement from the landmark to the player.
                let angle = (-dx).atan2(dz);
                let sector = ((TAU + angle) * 16. / TAU) as u32 & 15;
                let direction = match sector {
                    0 | 15 => 2,
                    1 | 2 => 1,
                    3 | 4 => 0,
                    5 | 6 => 7,
                    7 | 8 => 6,
                    9 | 10 => 5,
                    11 | 12 => 4,
                    _ => 3,
                };
                Some(Contact {
                    key: landmark.key.clone(),
                    direction,
                    blocked: appearance.interaction == Interaction::Blocked,
                })
            })
    }
}

#[cfg(test)]
pub(super) mod tests;
