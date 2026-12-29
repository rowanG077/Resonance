use super::*;

impl Menu {
    fn collection_entries(&self, category: usize) -> impl Iterator<Item = (usize, bool)> {
        let party = self.party();
        let data = &self.resources.as_ref().unwrap().data;
        data.items
            .iter()
            .enumerate()
            .filter(move |(_, (_, item))| item.inventory_category() == Some(category))
            .map(move |(id, (key, _))| (id, party.found_items.contains(key)))
    }

    // Book tabs omit the inventory's Recent tab. Counting discoveries doesn't
    // need the localized name lookup and sorting required for indexed access.
    pub(super) fn collection_counts(&self, tab: usize) -> (usize, usize) {
        self.collection_entries(tab + 1)
            .fold((0, 0), |(count, total), (_, found)| {
                (count + usize::from(found), total + 1)
            })
    }

    /// Discovered items in inventory order and all discoverable items on the tab.
    pub fn collection_items(&self, tab: usize) -> (Vec<u16>, usize) {
        let category = tab.saturating_add(1);
        let mut items = Vec::new();
        let mut total = 0;
        for (id, found) in self.collection_entries(category) {
            total += 1;
            if found {
                items.push(menu_data::ui_handle(id).expect("admitted item table"));
            }
        }
        self.sort_items(&mut items, category);
        (items, total)
    }
}
