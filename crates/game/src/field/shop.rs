//! The vendor holds one basket. Only a validated checkout changes saved state.
use crate::menu::Resources;
use crate::prelude::*;
use resonance_content::{items, menu_data::ShopTrade};
use symphonia_constants::InventoryTab;

#[derive(Clone, Debug, serde::Serialize)]
pub struct Row {
    pub id: items::Key,
    pub quantity: u8,
}

/// Keep the same sorted offering that the controller previewed this tick.
#[derive(Clone)]
pub(crate) enum Order {
    Browse(ShopTrade, Vec<items::Key>),
    Quantity(usize, u8),
    Checkout(Vec<items::Key>),
    Equipment,
}

#[derive(Clone)]
pub struct Shop {
    pub id: resonance_content::menu_data::world_map::ShopKey,
    pub rows: Vec<Row>,
    stock: Arc<[items::Key]>,
    trade: ShopTrade,
    pub(super) equipment_requested: bool,
}

fn empty_basket(ids: impl IntoIterator<Item = items::Key>) -> Vec<Row> {
    ids.into_iter().map(|id| Row { id, quantity: 0 }).collect()
}

impl Shop {
    pub(super) fn new(
        id: resonance_content::menu_data::world_map::ShopKey,
        resources: &Resources,
        party: &Party,
    ) -> Result<Self> {
        let rules = &resources.session.rules;
        let shop = rules
            .world_map
            .shops
            .get(&id)
            .context("shop is not prepared")?;
        shop.validate(&rules.items)?;
        rules.world_map.validate_shop_visits()?;
        (!party.formation.is_empty()).require("shop requires a party")?;
        let stock = shop.items();
        Ok(Self {
            id,
            rows: empty_basket(stock.iter().cloned()),
            stock: stock.into(),
            trade: ShopTrade::Buy,
            equipment_requested: false,
        })
    }

    pub fn trade(&self) -> ShopTrade {
        self.trade
    }

    pub fn unit_price(&self, resources: &Resources, key: &items::Key, party: &Party) -> u32 {
        let personal = party.has_ex_effect(resonance_content::menu_data::ExEffect::ShopDiscount);
        resources.session.rules.items[key].shop_price(self.trade, personal)
    }
    pub fn total(&self, resources: &Resources, party: &Party) -> u32 {
        self.rows
            .iter()
            .filter(|r| r.quantity != 0)
            .map(|r| {
                self.unit_price(resources, &r.id, party)
                    .saturating_mul(u32::from(r.quantity))
            })
            .fold(0, u32::saturating_add)
    }
    /// The script can preview the next basket before the vendor settles a
    /// sale. Newly acquired stacks count, exhausted stacks no longer do.
    pub(crate) fn offering(
        &self,
        resources: &Resources,
        party: &Party,
        trade: ShopTrade,
        category: usize,
        after_sale: bool,
    ) -> Result<Vec<items::Key>> {
        if trade == ShopTrade::Buy {
            return Ok(self.stock.to_vec());
        }
        (category < InventoryTab::Food.index()).require("invalid shop category")?;
        let data = &resources.session.rules;
        let exhausted = self
            .rows
            .iter()
            .filter(|row| {
                after_sale && row.quantity != 0 && party.items.get(&row.id) == Some(&row.quantity)
            })
            .map(|row| &row.id)
            .collect::<BTreeSet<_>>();
        let mut ids = party
            .items
            .keys()
            .filter(|key| {
                let item = &data.items[*key];
                item.price != 0
                    && item.inventory_category() == Some(category + 1)
                    && !exhausted.contains(*key)
            })
            .cloned()
            .collect::<Vec<_>>();
        ids.sort_by_key(|key| {
            let item = &data.items[key];
            (
                category == 0 && !item.field_usable,
                item.category,
                data.item_text(key).ok().map(|text| text.name.as_str()),
                data.item_priority(key),
            )
        });
        Ok(ids)
    }

    fn capacity(&self, resources: &Resources, party: &Party, id: &items::Key) -> u8 {
        let owned = party.items.get(id).copied().unwrap_or(0);
        if self.trade == ShopTrade::Sell {
            return owned;
        }
        if party.wears_doll(id) {
            return 0;
        }
        party
            .item_limit(&resources.session.rules.items[id])
            .saturating_sub(owned)
    }

    pub(crate) fn quantity_limit(&self, resources: &Resources, party: &Party, row: &Row) -> u8 {
        let capacity = self.capacity(resources, party, &row.id);
        if self.trade == ShopTrade::Sell {
            return capacity;
        }
        let affordable = party
            .gald
            .saturating_sub(self.total(resources, party))
            .checked_div(self.unit_price(resources, &row.id, party))
            .map_or(u32::from(capacity), |n| {
                n.saturating_add(u32::from(row.quantity))
            });
        affordable.min(capacity.into()) as u8
    }

    pub fn basket_empty(&self) -> bool {
        self.rows.iter().all(|row| row.quantity == 0)
    }

    fn checkout(&mut self, resources: &Resources, party: &mut Party) -> Result<()> {
        (!self.basket_empty()).require("shop checkout has an empty basket")?;
        let total = self.total(resources, party);
        (self.trade != ShopTrade::Buy || total <= party.gald)
            .require("shop basket exceeds available gald")?;
        // Validate every line first so a rejected basket cannot partly modify a save.
        for row in &self.rows {
            (row.quantity <= self.capacity(resources, party, &row.id))
                .require("shop basket exceeds item capacity or ownership")?;
        }
        for row in &mut self.rows {
            if row.quantity != 0 {
                let delta =
                    i32::from(row.quantity) * if self.trade == ShopTrade::Buy { 1 } else { -1 };
                party
                    .change_item(&resources.session, &row.id, delta)
                    .map_err(anyhow::Error::msg)?
                    .require("shop item transfer failed")?;
                row.quantity = 0;
            }
        }
        party.add_gald(if self.trade == ShopTrade::Buy {
            -(total as i32)
        } else {
            i32::try_from(total).unwrap_or(i32::MAX)
        });
        party.spent_gald = party.spent_gald.min(999_999_999);
        Ok(())
    }

    pub(super) fn commit(
        &mut self,
        resources: &Resources,
        order: Order,
        party: &mut Party,
    ) -> Result<()> {
        match order {
            Order::Browse(trade, ids) => {
                self.rows = empty_basket(ids);
                self.trade = trade;
            }
            Order::Quantity(index, amount) => {
                let row = self.rows.get(index).context("missing shop item")?;
                (amount <= self.quantity_limit(resources, party, row))
                    .require("quantity exceeds shop limit")?;
                self.rows[index].quantity = amount;
            }
            Order::Checkout(remaining) => {
                self.checkout(resources, party)?;
                if self.trade == ShopTrade::Sell {
                    self.rows = empty_basket(remaining);
                }
            }
            Order::Equipment => self.equipment_requested = true,
        }
        Ok(())
    }
}
