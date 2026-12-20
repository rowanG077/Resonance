//! World contact and scripted story visibility, evaluated from persistent progress.
use super::travel::is_airborne;
use super::{Position, World, travel::Mount};
use crate::prelude::*;
use resonance_content::overworld::{
    FlightZone, Guidepost, Interaction, Landmarks, Marker,
    landmarks::{AirborneContact, Key, Located},
};
use resonance_events::Story;
use std::f32::consts::TAU;
use symphonia_script::{authored::ScriptState, vm::Memory};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Appearance {
    pub interaction: Interaction,
    pub marker: Marker,
}

// Every borrowed rule input belongs in the invalidation check and the owned
// snapshot. Only the story-global window of memory is visible to world rules.
macro_rules! progress_inputs {
    ($($field:ident: $ty:ty,)+) => {
        #[derive(Clone, Copy)]
        pub struct Progress<'a> {
            pub memory: &'a Memory,
            pub library: &'a Library,
            $(pub $field: &'a $ty,)+
        }
        struct RefreshInputs {
            definitions: Arc<Landmarks>,
            rules: Arc<super::scripts::Rules>,
            globals: Vec<u8>,
            assets: Vec<symphonia_script::vm::AssetCell>,
            library: Library,
            $($field: <$ty as ToOwned>::Owned,)+
        }
        impl Locations {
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
                    $(&& std::borrow::Borrow::<$ty>::borrow(&last.$field) == p.$field)*
                    && last.assets.iter().eq(assets()?)
                {
                    return Ok(());
                }
                let inputs = RefreshInputs {
                    definitions: self.definitions.clone(),
                    rules: self.story_rules.clone(),
                    globals: globals.to_vec(),
                    assets: assets()?.cloned().collect(),
                    $($field: p.$field.to_owned(),)*
                    library: p.library.clone(),
                };
                // Give scripts a private appearance table. A read in the same
                // refresh sees earlier writes, and failed scripts publish nothing.
                let mut next = self.clone();
                next.reset(Some(p));
                self.story_rules.refresh(&mut next, p)?;
                self.appearances = next.appearances;
                self.last_refresh = Some(Arc::new(inputs));
                Ok(())
            }
        }
    };
}
progress_inputs! {
    items: BTreeMap<resonance_content::items::Key, u8>,
    script_state: ScriptState,
    visited: BTreeSet<Key>,
    event_flags: BTreeSet<u16>,
    formation: [resonance_content::characters::Key],
}

impl<'a> Progress<'a> {
    pub(super) fn party_available(&self, location: &Located) -> bool {
        location
            .required_character
            .as_ref()
            .is_none_or(|character| self.formation.contains(character))
    }

    pub(super) fn new(memory: &'a Memory, story: &'a Story, library: &'a Library) -> Result<Self> {
        let party = story
            .party
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("world party is missing"))?;
        Ok(Self {
            memory,
            library,
            items: &party.items,
            script_state: &story.script_state,
            visited: &party.travel.visited_locations,
            event_flags: &story.event_flags,
            formation: &party.formation,
        })
    }
}

pub(super) fn center(landmark: &Located, height: f32) -> Result<Position> {
    let [x, z] = landmark.position;
    Position::from_map([x, z, height])
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contact {
    pub key: Key,
    pub direction: u8,
    pub blocked: bool,
}

#[derive(Clone)]
pub struct Locations {
    last_refresh: Option<Arc<RefreshInputs>>,
    pub(super) definitions: Arc<Landmarks>,
    pub(super) guideposts: Arc<[Key]>,
    indices: Arc<BTreeMap<Key, (usize, usize)>>,
    // Runtime contact scans follow content order without a key lookup per location.
    // Predictions share the immutable table until a rule input changes.
    appearances: Arc<[Vec<Appearance>; 2]>,
    pub(super) story_rules: Arc<super::scripts::Rules>,
}
impl Locations {
    pub(super) fn new(
        definitions: Arc<Landmarks>,
        story_rules: Arc<super::scripts::Rules>,
        progress: Option<&Progress<'_>>,
    ) -> Result<Self> {
        definitions.validate()?;
        let mut indices = BTreeMap::new();
        let mut guideposts = Vec::new();
        for entries in &definitions.worlds {
            for (index, location) in entries.iter().enumerate() {
                indices.insert(location.key.clone(), (location.world.index(), index));
                if location.guidepost.is_some() {
                    guideposts.push(location.key.clone());
                }
            }
        }
        let mut map = Self {
            last_refresh: None,
            definitions,
            guideposts: guideposts.into(),
            indices: Arc::new(indices),
            appearances: Default::default(),
            story_rules,
        };
        match progress {
            Some(progress) => map.refresh(progress)?,
            None => map.reset(None),
        }
        Ok(map)
    }
    fn reset(&mut self, progress: Option<&Progress<'_>>) {
        self.appearances = Arc::new(self.definitions.worlds.each_ref().map(|world| {
            world
                .iter()
                .map(|l| {
                    // A keyed pickup starts disabled once visited or unavailable.
                    let unavailable = l.reward_item.is_some()
                        && progress
                            .is_some_and(|p| p.visited.contains(&l.key) || !p.party_available(l));
                    Appearance {
                        interaction: if unavailable {
                            Interaction::Disabled
                        } else {
                            l.interaction
                        },
                        marker: l.marker.clone(),
                    }
                })
                .collect()
        }));
    }
    fn entries(&self, world: World) -> impl Iterator<Item = (&Located, &Appearance)> {
        self.definitions.worlds[world.index()]
            .iter()
            .zip(&self.appearances[world.index()])
    }
    pub(super) fn edit(&mut self, key: &Key) -> Option<&mut Appearance> {
        let &(world, index) = self.indices.get(key)?;
        Arc::make_mut(&mut self.appearances)[world].get_mut(index)
    }
    pub(super) fn portal(&self, world: World) -> Option<&Located> {
        self.definitions.worlds[world.index()]
            .iter()
            .find(|l| l.portal_to.is_some())
    }
    // Both arrival clearance and walking use the catalogue marker, even when
    // the script has changed the displayed model.
    fn entrances(
        &self,
        world: World,
        mount: Mount,
    ) -> impl Iterator<Item = (&Located, &Appearance)> {
        self.entries(world).filter(move |(l, a)| {
            a.interaction != Interaction::Disabled
                && (mount != Mount::Noishe || l.marker != Marker::FieldPoint)
        })
    }
    pub fn definition(&self, key: &Key) -> Option<&Located> {
        let &(world, index) = self.indices.get(key)?;
        self.definitions.worlds.get(world)?.get(index)
    }
    pub fn appearance(&self, key: &Key) -> Option<Appearance> {
        let &(world, index) = self.indices.get(key)?;
        self.appearances[world].get(index).cloned()
    }
    pub fn visible(&self, world: World) -> impl Iterator<Item = (&Located, Appearance)> {
        self.entries(world).filter_map(|(l, a)| {
            (a.marker != Marker::None
                && (a.marker != Marker::FieldPoint || a.interaction != Interaction::Disabled))
                .then(|| (l, a.clone()))
        })
    }
    /// Landmarks keep enemies outside their footprint even after their entrance
    /// or discovery is disabled. Removing the marker removes the obstacle.
    pub(super) fn enemy_blocked(&self, world: World, position: Position) -> bool {
        self.entries(world).any(|(l, a)| {
            a.marker != Marker::None
                && center(l, 0.).is_ok_and(|p| p.distance_to(position) <= l.radius + 50.)
        })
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
        self.entrances(world, mount)
            .filter_map(|(landmark, _)| {
                let clearance = landmark.ship_camera_clearance?;
                let center = center(landmark, 0.).expect("validated landmark");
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
        let mut raise = |[x, z]: [f32; 2], radius: f32, height: f32| -> Result<()> {
            if Position::from_map([x, z, 0.])?.distance_to(position) <= radius {
                floor = floor.max(height);
            }
            Ok(())
        };
        for (l, a) in self.entries(world) {
            if let Some(rule) = l.flight_floor
                && (!rule.active_only || a.interaction != Interaction::Disabled)
            {
                raise(l.position, l.radius + rule.margin, rule.height)?;
            }
        }
        for zone in zones {
            raise(zone.position, zone.radius, zone.height)?;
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
        for (landmark, _) in self.entrances(world, mount) {
            let center = center(landmark, position.map()[2])?;
            let [dx, dz] = center.displacement_to(position);
            if dx.hypot(dz) <= landmark.radius + 50. {
                let [x, z] = super::collision::radial(landmark.radius + 60., dx.atan2(-dz));
                position = center.translated([x, -z, 0.])?;
            }
        }
        Ok(position)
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
        self.entrances(world, mount)
            .find_map(|(landmark, appearance)| {
                if is_airborne(mount) {
                    match landmark.airborne {
                        Some(AirborneContact::Always) => {}
                        Some(AirborneContact::Height { tolerance })
                            if (landmark.height.unwrap_or(0.) - altitude).abs() < tolerance => {}
                        _ => return None,
                    }
                }
                let center = center(landmark, 0.).expect("validated landmark");
                let [dx, dz] = position.displacement_to(center);
                if dx.hypot(dz) > 50. + landmark.radius {
                    return None;
                }
                // Measure displacement from the landmark to the player.
                let angle = (-dx).atan2(dz);
                let sector = ((TAU + angle) * 16. / TAU) as u32 & 15;
                // Round pairs of sectors to the clockwise octant starting at east.
                let direction = ((10 - sector.div_ceil(2)) % 8) as u8;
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
