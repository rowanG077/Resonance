//! Read-only access to the Collector's Book by tab and sorted item index.
use super::*;
use std::collections::BTreeMap;
use symphonia_constants::InventoryTab;

const CATEGORY: Type = record!("game::collection::Category", count, total);
const ITEM: Type = record!("game::collection::Item", id, recent: Bool);
pub(super) type Cache = BTreeMap<usize, Vec<u16>>;

fn category(menu: &Menu, tab: i32) -> Result<usize, String> {
    if menu.resources.is_none() || menu.checkpoint.is_none() {
        return Err("collection requires party and item data".into());
    }
    if tab as usize >= InventoryTab::ALL.len() - 1 {
        return Err("invalid collection tab".into());
    }
    Ok(tab as usize)
}

menu_reads! {
    collection::category(category) -> CATEGORY => |h, a| {
        let menu = h.page(Page::Collection)?;
        let (count, total) = menu.collection_counts(category(menu, a[0])?);
        Ok(NativeResult::Values(vec![count as i32, total as i32]))
    };
    collection::item(category, row) -> ITEM => |h, a| {
        let (menu, cache) = h.cached(Page::Collection)?;
        let tab = category(menu, a[0])?;
        let items = cache.collection.entry(tab).or_insert_with(|| menu.collection_items(tab).0);
        let id = *items.get(a[1] as usize).ok_or("invalid collection index")?;
        let data = &menu.resources.as_ref().unwrap().data;
        let item = data.item_ui_key(id).ok_or("invalid collection item")?;
        let recent = menu.party().recent_items.contains(item);
        Ok(NativeResult::Values(vec![id.into(), recent.into()]))
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu_fixture::{fixture, item};

    #[test]
    fn a_replacement_cannot_read_past_the_discovered_items() -> anyhow::Result<()> {
        let (session, mut data, mut party) = fixture();
        data.items[&item(1)].category = symphonia_constants::ItemCategory::Gel;
        party.found_items.insert(item(1));
        let mut menu = field_menu(Page::Collection, (session, data, party), None);
        menu.install_scripts(Arc::new(test_controller(
            "collection",
            "collection::item(c.category, c.row)",
            "collection::item(c.category, count)",
        )?))?;
        let error = menu.prime_page().unwrap_err();
        assert!(format!("{error:#}").contains("invalid collection index"));
        Ok(())
    }
}
