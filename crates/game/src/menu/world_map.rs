//! Read-only directory shared by the world map controller and painter.
use super::Menu;
use resonance_content::{
    items,
    menu_data::world_map::ShopKey,
    overworld::{Landmark, landmarks},
};

impl Menu {
    pub fn map_locations(&self, world: usize) -> Vec<(landmarks::Key, &Landmark)> {
        let travel = &self.party().travel;
        let data = &self.resources.as_ref().unwrap().data;
        let mut locations: Vec<_> = data
            .world_map
            .locations
            .iter()
            .filter(|&(id, location)| {
                location.world.index() == world
                    && location.map_listed
                    && travel.visited_locations.contains(id)
            })
            .map(|(id, location)| (id.clone(), location))
            .collect();
        locations.sort_by(|(a_key, a), (b_key, b)| (a.order, a_key).cmp(&(b.order, b_key)));
        locations
    }

    /// The directory lists shop names before discovery, but never their wares.
    pub fn map_stock(&self, id: &ShopKey) -> Vec<items::Key> {
        if !self.party().travel.visited_shops.contains(id) {
            return Vec::new();
        }
        self.resources
            .as_ref()
            .and_then(|resources| resources.data.world_map.shops.get(id))
            .map_or_else(Vec::new, |shop| shop.items())
    }
}
