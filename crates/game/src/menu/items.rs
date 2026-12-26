use super::*;
use resonance_content::menu_data::{ItemAttention, ItemView};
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

impl Menu {
    pub fn inventory_rows(&self, category: usize, transforming: bool) -> Vec<ItemRow> {
        let party = self.party();
        let data = &self.resources.as_ref().unwrap().data;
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
        let data = &self.resources.as_ref().unwrap().data;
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
        let mut items = party
            .items
            .keys()
            .filter(|key| {
                let item = &data.items[*key];
                if transforming {
                    item.transforms_to.is_some()
                } else {
                    item.inventory_category() == Some(category)
                }
            })
            .map(handle)
            .collect::<Vec<_>>();
        if transforming {
            items.sort_by_key(|&id| {
                let item = data.item_ui(id).expect("item UI handle");
                (
                    item.category,
                    data.item_ui_text(id).ok().map(|text| text.name.as_str()),
                    item.sort_priority(),
                )
            });
        } else {
            self.sort_items(&mut items, category);
        }
        items
    }

    pub(super) fn sort_items(&self, items: &mut [u16], category: usize) {
        if category == 0 {
            return;
        }
        let data = &self.resources.as_ref().unwrap().data;
        let has_figurines = !self.party().figurines.is_empty();
        items.sort_by_key(|&id| {
            let item = &data.item_ui(id).expect("item UI handle");
            let priority = match InventoryTab::ALL.get(category) {
                Some(InventoryTab::Items) => !item.field_usable,
                Some(InventoryTab::KeyItems) => {
                    !(item.view == Some(ItemView::NameEditor)
                        || match item.view {
                            Some(ItemView::FigurineBook) => has_figurines,
                            Some(_) => true,
                            None => false,
                        })
                }
                _ => false,
            };
            (
                priority,
                if category == InventoryTab::KeyItems.index() {
                    ItemCategory::Unclassified
                } else {
                    item.category
                },
                data.item_ui_text(id).ok().map(|text| text.name.as_str()),
                item.sort_priority(),
            )
        });
    }

    // Resolve the target against the current formation, independently of any
    // menu cursor. The party owns inventory consumption and equipment limits.
    pub(super) fn apply_item(
        &mut self,
        id: u16,
        index: usize,
    ) -> Result<Option<ServiceCue>, String> {
        let resources = self.resources.as_ref().unwrap();
        let party = &mut self.checkpoint.as_mut().unwrap().progress_mut().party;
        let target =
            party.member_index(party.formation.get(index).ok_or("invalid item target")?)?;
        let key = resources
            .data
            .item_ui_key(id)
            .ok_or("unknown inventory item")?;
        let definition = &resources.data.items[key];
        if definition.view.is_some() || !party.items.contains_key(key) {
            return Ok(None);
        }
        if definition.field_use.is_some() {
            return party.use_item(&resources.session, &resources.data, key, target);
        }
        let Some(kind) = resources
            .session
            .items
            .get(key)
            .ok_or("missing item rules")?
            .equipment_kind
        else {
            return Ok(None);
        };
        let member = &party.members[target];
        if member.knocked_out() {
            return Ok(None);
        }
        let slot = member.preferred_equipment_slot(kind);
        let equipped = member.equipped(slot) == Some(key);
        party
            .equip_slot(&resources.session, target, slot, Some(key))
            .map(|changed| (changed || equipped).then_some(ServiceCue::Confirm))
            .map_err(|error| error.to_string())
    }

    pub(super) fn discard_item(&mut self, id: u16) -> Result<Option<ServiceCue>, String> {
        let resources = self.resources.as_ref().unwrap();
        let key = resources
            .data
            .item_ui_key(id)
            .ok_or("unknown inventory item")?;
        let party = &mut self.checkpoint.as_mut().unwrap().progress_mut().party;
        if resources.data.items[key].price == 0 || !party.items.contains_key(key) {
            return Ok(None);
        }
        party
            .change_item(&resources.session, key, -1)
            .map(|changed| changed.then_some(ServiceCue::Confirm))
    }

    pub(super) fn transform_item(
        &mut self,
        bottle: u16,
        id: u16,
    ) -> Result<Option<ServiceCue>, String> {
        let resources = self.resources.as_ref().unwrap();
        let party = &mut self.checkpoint.as_mut().unwrap().progress_mut().party;
        party
            .transform_item(
                &resources.session,
                &resources.data,
                resources.data.item_ui_key(bottle).ok_or("unknown bottle")?,
                resources.data.item_ui_key(id).ok_or("unknown ingredient")?,
            )
            .map(|changed| changed.then_some(ServiceCue::Confirm))
    }
}
