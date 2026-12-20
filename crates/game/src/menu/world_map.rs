//! Read-only directory shared by the world map controller and painter.
use super::Menu;
use resonance_content::{
    items,
    menu_data::world_map::ShopKey,
    overworld::{Landmark, landmarks},
};

impl Menu {
    pub(super) fn landmarks(
        &self,
        world: usize,
    ) -> impl Iterator<Item = (&landmarks::Key, &Landmark)> {
        let travel = &self.party().travel;
        let data = self.data();
        let locations = data.world_map.locations.iter().filter(|&(id, location)| {
            location.world.index() == world
                && location.map_listed
                && travel.visited_locations.contains(id)
        });
        super::ordered(locations, |(key, place)| (place.order, *key))
    }

    pub fn map_locations(&self, world: usize) -> Vec<(landmarks::Key, &Landmark)> {
        self.landmarks(world)
            .map(|(id, place)| (id.clone(), place))
            .collect()
    }

    /// The directory lists shop names before discovery, but never their wares.
    pub fn map_stock(&self, id: &ShopKey) -> Vec<items::Key> {
        if !self.party().travel.visited_shops.contains(id) {
            return Vec::new();
        }
        self.resources
            .as_ref()
            .and_then(|resources| resources.session.rules.world_map.shops.get(id).ok())
            .map_or_else(Vec::new, |shop| shop.items())
    }
}
