use super::*;
use resonance_content::menu_data::{Item, ItemAttention, ItemView, MenuData};
use resonance_events::party::Party;
use symphonia_constants::{InventoryTab, ItemCategory, ServiceCue};

/// Inventory presentation data shared by field and battle menus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemRow {
    pub id: u16,
    pub count: u8,
    pub recent: bool,
    pub urgent: bool,
    pub battle_supported: bool,
}

/// The same item policy applies to saved field members and live battle actors.
pub(crate) struct ItemNeeds {
    pub hp: [i64; 2],
    pub tp: [i64; 2],
    pub knocked_out: bool,
    pub physical_ailment: bool,
    pub magical_ailment: bool,
}
impl ItemNeeds {
    pub fn urgent(&self, attention: Option<ItemAttention>) -> bool {
        let low = |[current, maximum]: [i64; 2]| maximum > 0 && current <= (maximum + 2) / 4;
        match attention {
            Some(ItemAttention::LowHp) => low(self.hp),
            Some(ItemAttention::LowTp) => low(self.tp),
            Some(ItemAttention::LowVitals) => low(self.hp) || low(self.tp),
            Some(ItemAttention::Knockout) => self.knocked_out,
            Some(ItemAttention::Ailment) => self.physical_ailment,
            Some(ItemAttention::AllAilments) => self.physical_ailment || self.magical_ailment,
            Some(ItemAttention::MagicalAilment) => self.magical_ailment,
            None => false,
        }
    }
}

// Inventory, collection and equipment share the same localized tie-breaks.
pub(super) fn sort<K: Ord>(
    data: &MenuData,
    items: &mut [u16],
    expected: &str,
    primary: impl Fn(&Item) -> K,
) {
    items.sort_by_key(|&id| {
        let item = data.item_ui(id).expect(expected);
        let name = data.item_ui_text(id).ok().map(|text| text.name.as_str());
        (primary(item), name, item.sort_priority())
    });
}

impl Menu {
    pub fn inventory_rows(&self, category: usize, transforming: bool) -> Vec<ItemRow> {
        let party = self.party();
        let data = self.data();
        let needs: Vec<_> = party
            .formation
            .iter()
            .map(|key| {
                let member = party.member(key).expect("validated formation member");
                let stats = member.stats(data);
                ItemNeeds {
                    hp: [i64::from(member.hp), i64::from(stats.hp)],
                    tp: [i64::from(member.tp), i64::from(stats.tp)],
                    knocked_out: member.knocked_out(),
                    physical_ailment: member.has_curable_ailment(),
                    magical_ailment: false,
                }
            })
            .collect();
        self.inventory_items(category, transforming)
            .into_iter()
            .map(|id| {
                let key = data.item_ui_key(id).expect("inventory UI handle");
                let item = &data.items[key];
                ItemRow {
                    id,
                    count: party.items[key],
                    recent: party.recent_items.contains(key),
                    urgent: item.field_usable
                        && needs.iter().any(|need| need.urgent(item.attention)),
                    battle_supported: false,
                }
            })
            .collect()
    }

    pub fn inventory_items(&self, category: usize, transforming: bool) -> Vec<u16> {
        let party = self.party();
        let data = self.data();
        let handle = |key| {
            data.item_ui_handle(key)
                .expect("validated inventory catalogue")
        };
        if category == InventoryTab::Recent.index() && !transforming {
            return party
                .recent_items
                .iter()
                .filter(|key| party.items.contains_key(*key))
                .map(handle)
                .collect();
        }
        let include = |key: &resonance_content::items::Key| {
            let item = &data.items[key];
            if transforming {
                item.transforms_to.is_some()
            } else {
                item.inventory_category() == Some(category)
            }
        };
        let mut items: Vec<_> = party
            .items
            .keys()
            .filter(|&key| include(key))
            .map(handle)
            .collect();
        // Transformations cross categories, so use the natural catalogue order.
        self.sort_inventory(&mut items, (!transforming).then_some(category));
        items
    }

    pub(super) fn sort_inventory(&self, items: &mut [u16], category: Option<usize>) {
        if category == Some(0) {
            return;
        }
        let tab = category.and_then(|i| InventoryTab::ALL.get(i));
        let data = self.data();
        let has_figurines = !self.party().figurines.is_empty();
        sort(data, items, "item UI handle", |item| match tab {
            Some(InventoryTab::Items) => (!item.field_usable, item.category),
            Some(InventoryTab::KeyItems) => {
                let usable = item
                    .view
                    .is_some_and(|v| v != ItemView::FigurineBook || has_figurines);
                (!usable, ItemCategory::Unclassified)
            }
            _ => (false, item.category),
        });
    }

    fn inventory_mut(&mut self) -> (&Resources, &mut Party) {
        let checkpoint = self.checkpoint.as_mut().unwrap();
        (
            self.resources.as_ref().unwrap(),
            &mut checkpoint.progress_mut().party,
        )
    }

    // Resolve the target against the current formation, independently of any
    // menu cursor. The party owns inventory consumption and equipment limits.
    pub(super) fn apply_item(
        &mut self,
        id: u16,
        index: usize,
    ) -> Result<Option<ServiceCue>, String> {
        let (Resources { data, session, .. }, party) = self.inventory_mut();
        let target =
            party.member_index(party.formation.get(index).ok_or("invalid item target")?)?;
        let key = data.item_ui_key(id).ok_or("unknown inventory item")?;
        let definition = &data.items[key];
        if definition.view.is_some() || !party.items.contains_key(key) {
            return Ok(None);
        }
        if definition.field_use.is_some() {
            return party.use_item(session, data, key, target);
        }
        let rule = session.items.get(key).ok_or("missing item rules")?;
        let Some(kind) = rule.equipment_kind else {
            return Ok(None);
        };
        let member = &party.members[target];
        if member.knocked_out() {
            return Ok(None);
        }
        let slot = member.preferred_equipment_slot(kind);
        let equipped = member.equipped(slot) == Some(key);
        party
            .equip_slot(session, target, slot, Some(key))
            .map(|changed| (changed || equipped).then_some(ServiceCue::Confirm))
            .map_err(|error| error.to_string())
    }

    pub(super) fn discard_item(&mut self, id: u16) -> Result<Option<ServiceCue>, String> {
        let (Resources { data, session, .. }, party) = self.inventory_mut();
        let key = data.item_ui_key(id).ok_or("unknown inventory item")?;
        if data.items[key].price == 0 || !party.items.contains_key(key) {
            return Ok(None);
        }
        party
            .change_item(session, key, -1)
            .map(|changed| changed.then_some(ServiceCue::Confirm))
    }

    pub(super) fn transform_item(
        &mut self,
        bottle: u16,
        id: u16,
    ) -> Result<Option<ServiceCue>, String> {
        let (Resources { data, session, .. }, party) = self.inventory_mut();
        let bottle = data.item_ui_key(bottle).ok_or("unknown bottle")?;
        let key = data.item_ui_key(id).ok_or("unknown ingredient")?;
        party
            .transform_item(session, data, bottle, key)
            .map(|changed| changed.then_some(ServiceCue::Confirm))
    }
}
