//! The vendor holds one basket. Only a validated checkout changes saved state.
use super::{FieldInput, service};
use crate::menu::{
    Resources,
    script::{External, ServiceView, UiState},
};
use anyhow::{Context, Result, ensure};
use resonance_content::{field_audio::ServiceCue, items, menu_data::ShopTrade};
use resonance_events::{Operation, party::Party};
use std::{collections::BTreeSet, sync::Arc};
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
    pub resources: Arc<Resources>,
    pub scripts: Option<External>,
    pub id: resonance_content::menu_data::world_map::ShopKey,
    pub rows: Vec<Row>,
    pub closed: bool,
    pub(crate) scaling_unlocked: bool,
    stock: Arc<[items::Key]>,
    trade: ShopTrade,
    operation: Operation,
    equipment_requested: bool,
    clock: service::Clock,
}

fn empty_basket(ids: impl IntoIterator<Item = items::Key>) -> Vec<Row> {
    ids.into_iter().map(|id| Row { id, quantity: 0 }).collect()
}

impl Shop {
    pub(crate) fn fork_for_prediction(&self, fork: &mut resonance_events::OperationFork) -> Self {
        let mut next = self.clone();
        next.operation = fork.fork(&self.operation);
        next
    }
    pub fn open(
        id: resonance_content::menu_data::world_map::ShopKey,
        resources: Arc<Resources>,
        party: &mut Party,
        operation: Operation,
        ui: UiState,
        scaling_unlocked: bool,
    ) -> Result<Self> {
        let shop = resources
            .data
            .world_map
            .shops
            .get(&id)
            .context("shop is not prepared")?;
        shop.validate(&resources.data.items)?;
        resources.data.world_map.validate_shop_visits()?;
        ensure!(!party.formation.is_empty(), "shop requires a party");
        let stock = shop.items();
        let mut service = Self {
            resources: resources.clone(),
            scripts: None,
            rows: empty_basket(stock.iter().cloned()),
            stock: stock.into(),
            trade: ShopTrade::Buy,
            id,
            closed: false,
            scaling_unlocked,
            operation,
            equipment_requested: false,
            clock: Default::default(),
        };
        service.scripts = Some(
            External::open_service(
                &resources,
                "menus/shop",
                ServiceView::Shop(&service, party),
                ui,
            )
            .inspect_err(|_| service.operation.cancel())?,
        );
        party.travel.visited_shops.insert(service.id.clone());
        party
            .travel
            .visited_shops
            .extend(shop.visits.iter().cloned());
        Ok(service)
    }

    pub fn trade(&self) -> ShopTrade {
        self.trade
    }

    pub fn unit_price(&self, key: &items::Key, party: &Party) -> u32 {
        let personal = party.has_ex_effect(resonance_content::menu_data::ex_effect::SHOP_DISCOUNT);
        self.resources.data.items[key].shop_price(self.trade, personal)
    }
    pub fn total(&self, party: &Party) -> u32 {
        self.rows
            .iter()
            .filter(|r| r.quantity != 0)
            .map(|r| {
                self.unit_price(&r.id, party)
                    .saturating_mul(u32::from(r.quantity))
            })
            .fold(0, u32::saturating_add)
    }
    pub fn take_equipment_request(&mut self) -> bool {
        std::mem::take(&mut self.equipment_requested)
    }
    pub fn return_from_equipment(&mut self, ui: &UiState) {
        if let Some(script) = &mut self.scripts {
            script.ui_mut().merge_retained(ui);
        }
        self.clock.release();
    }

    /// The script can preview the next basket before the vendor settles a
    /// sale. Newly acquired stacks count, exhausted stacks no longer do.
    pub(crate) fn offering(
        &self,
        party: &Party,
        trade: ShopTrade,
        category: usize,
        after_sale: bool,
    ) -> Result<Vec<items::Key>> {
        if trade == ShopTrade::Buy {
            return Ok(self.stock.to_vec());
        }
        ensure!(
            category < InventoryTab::Food.index(),
            "invalid shop category"
        );
        let data = &self.resources.data;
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
                item.sort_priority(),
            )
        });
        Ok(ids)
    }

    fn capacity(&self, party: &Party, id: &items::Key) -> u8 {
        let owned = party.items.get(id).copied().unwrap_or(0);
        if self.trade == ShopTrade::Sell {
            return owned;
        }
        // Party::change_item also excludes dolls currently being worn.
        if party
            .members
            .iter()
            .any(|m| m.narikiri_doll.as_ref() == Some(id))
        {
            return 0;
        }
        party
            .item_limit(&self.resources.session.items[id])
            .saturating_sub(owned)
    }

    pub(crate) fn quantity_limit(&self, party: &Party, row: &Row) -> u8 {
        let capacity = self.capacity(party, &row.id);
        if self.trade == ShopTrade::Sell {
            return capacity;
        }
        let affordable = party
            .gald
            .saturating_sub(self.total(party))
            .checked_div(self.unit_price(&row.id, party))
            .map_or(u32::from(capacity), |n| {
                n.saturating_add(u32::from(row.quantity))
            });
        affordable.min(capacity.into()) as u8
    }

    pub fn basket_empty(&self) -> bool {
        self.rows.iter().all(|row| row.quantity == 0)
    }

    fn checkout(&mut self, party: &mut Party) -> Result<()> {
        ensure!(!self.basket_empty(), "shop checkout has an empty basket");
        let total = self.total(party);
        ensure!(
            self.trade != ShopTrade::Buy || total <= party.gald,
            "shop basket exceeds available gald"
        );
        // Validate every line first so a rejected basket cannot partly modify a save.
        for row in &self.rows {
            ensure!(
                row.quantity <= self.capacity(party, &row.id),
                "shop basket exceeds item capacity or ownership"
            );
        }
        for row in &mut self.rows {
            if row.quantity != 0 {
                let delta =
                    i32::from(row.quantity) * if self.trade == ShopTrade::Buy { 1 } else { -1 };
                ensure!(
                    party
                        .change_item(&self.resources.session, &row.id, delta)
                        .map_err(anyhow::Error::msg)?,
                    "shop item transfer failed"
                );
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

    pub fn step(&mut self, input: FieldInput, party: &mut Party) -> Result<Option<ServiceCue>> {
        let mut scripts = self.scripts.take();
        let tick = service::step(
            &mut scripts,
            input,
            &self.operation,
            ServiceView::Shop(self, party),
            self.closed,
        );
        self.scripts = scripts;
        let tick = tick.inspect_err(|_| self.operation.cancel())?;
        self.closed = tick.closed;
        self.clock
            .advance(input, !matches!(tick.request, service::Request::Idle));
        if let service::Request::Shop(order) = tick.request {
            self.commit(order, party)
                .inspect_err(|_| self.operation.cancel())?;
        }
        Ok(tick.cue)
    }

    pub(crate) fn directions(&self, input: FieldInput) -> [bool; 6] {
        self.clock.directions(input)
    }

    fn commit(&mut self, order: Order, party: &mut Party) -> Result<()> {
        match order {
            Order::Browse(trade, ids) => {
                self.rows = empty_basket(ids);
                self.trade = trade;
            }
            Order::Quantity(index, amount) => {
                let row = self.rows.get(index).context("missing shop item")?;
                ensure!(
                    amount <= self.quantity_limit(party, row),
                    "quantity exceeds shop limit"
                );
                self.rows[index].quantity = amount;
            }
            Order::Checkout(remaining) => {
                self.checkout(party)?;
                if self.trade == ShopTrade::Sell {
                    self.rows = empty_basket(remaining);
                }
            }
            Order::Equipment => self.equipment_requested = true,
        }
        Ok(())
    }
}
