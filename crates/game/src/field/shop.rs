//! A shop owns a basket until confirmation; only checkout changes saved state.
use super::FieldInput;
use crate::{
    DirectionRepeat,
    menu::{DESCRIPTION_FADE_START, Resources, fade_description, items::Description},
};
use anyhow::{Context, Result, ensure};
use resonance_content::{field_audio::ServiceCue, menu_data::ShopTrade};
use resonance_events::input::Button;
use resonance_events::{Operation, party::Party};
use std::sync::Arc;

pub const VISIBLE_ITEMS: usize = 7;
pub(super) const SLIDE_STEP: u8 = 25;
pub(super) const OPENING_FADE: u8 = 231;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    Buy,
    Sell,
    Equip,
    Leave,
}
impl Choice {
    pub const ALL: [Self; 4] = [Self::Buy, Self::Sell, Self::Equip, Self::Leave];
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|v| *v == self).unwrap()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Focus {
    Root,
    Categories,
    Items,
    Characters,
    Equipment,
    Confirm { yes: bool },
    Empty,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Row {
    pub id: u16,
    pub quantity: u8,
}

#[derive(Clone, Copy)]
enum Exit {
    Field,
    Equip,
}

#[derive(Clone)]
pub struct Shop {
    pub resources: Arc<Resources>,
    pub id: resonance_content::menu_data::world_map::ShopKey,
    pub choice: Choice,
    pub focus: Focus,
    pub rows: Vec<Row>,
    pub row: usize,
    pub first: usize,
    pub category: usize,
    pub character: usize,
    pub fade: u8,
    pub scroll: i8,
    pub statistics: bool,
    pub description_previous: Description,
    pub description_opacity: u8,
    pub closed: bool,
    operation: Operation,
    closing: Option<Exit>,
    equipment_requested: bool,
    description_fade: u8,
    tick: u32,
    held: [bool; 6],
    repeat: [DirectionRepeat; 6],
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
    ) -> Result<Self> {
        let shop = resources
            .data
            .world_map
            .shops
            .get(&id)
            .context("shop is not prepared")?;
        shop.validate(&resources.data.items)?;
        resources.data.world_map.validate_shop_visits()?;
        resources.data.items_text()?;
        resources.data.shop_text(&id)?;
        ensure!(!party.formation.is_empty(), "shop requires a party");
        party.travel.visited_shops.insert(id.clone());
        party
            .travel
            .visited_shops
            .extend(shop.visits.iter().cloned());
        Ok(Self {
            resources,
            id,
            choice: Choice::Buy,
            focus: Focus::Root,
            rows: Vec::new(),
            row: 0,
            first: 0,
            category: 0,
            character: 0,
            fade: OPENING_FADE,
            scroll: 0,
            statistics: false,
            description_previous: Description::None,
            description_opacity: 255 - DESCRIPTION_FADE_START,
            closed: false,
            operation,
            closing: None,
            equipment_requested: false,
            description_fade: DESCRIPTION_FADE_START,
            tick: 0,
            held: [false; 6],
            repeat: Default::default(),
        })
    }

    pub fn selected_item(&self) -> Option<u16> {
        self.rows.get(self.row).map(|r| r.id)
    }
    pub fn description(&self) -> Description {
        match self.focus {
            Focus::Categories => Description::Category(self.category + 1),
            Focus::Items | Focus::Characters | Focus::Equipment => self
                .selected_item()
                .map_or(Description::None, Description::Item),
            _ => Description::None,
        }
    }
    pub fn trade(&self) -> ShopTrade {
        if self.choice == Choice::Buy {
            ShopTrade::Buy
        } else {
            ShopTrade::Sell
        }
    }
    pub fn unit_price(&self, id: u16, party: &Party) -> u32 {
        let personal = party.has_ex_effect(resonance_content::menu_data::ex_effect::SHOP_DISCOUNT);
        self.resources
            .data
            .item_ui(id)
            .expect("listed shop item")
            .shop_price(self.trade(), personal)
    }
    pub fn total(&self, party: &Party) -> u32 {
        self.rows
            .iter()
            .map(|r| {
                self.unit_price(r.id, party)
                    .saturating_mul(u32::from(r.quantity))
            })
            .fold(0, u32::saturating_add)
    }
    pub fn take_equipment_request(&mut self) -> bool {
        std::mem::take(&mut self.equipment_requested)
    }
    pub fn return_from_equipment(&mut self) {
        self.fade = OPENING_FADE;
        self.held = [false; 6];
    }

    fn rebuild(&mut self, party: &Party) {
        let data = &self.resources.data;
        let mut ids: Vec<u16> = if self.choice == Choice::Buy {
            data.world_map.shops[&self.id]
                .items()
                .iter()
                .map(|key| data.item_ui_handle(key).expect("prepared shop item"))
                .collect()
        } else {
            party
                .items
                .keys()
                .filter(|key| {
                    let item = &data.items[*key];
                    item.price != 0 && item.inventory_category() == Some(self.category + 1)
                })
                .map(|key| data.item_ui_handle(key).expect("prepared shop item"))
                .collect()
        };
        if self.choice == Choice::Sell {
            ids.sort_by_key(|&id| {
                let item = &*data.item_ui(id).expect("listed shop item");
                (
                    self.category == 0 && !item.field_usable,
                    item.category,
                    data.item_ui_text(id).ok().map(|text| text.name.as_str()),
                    item.sort_priority(),
                )
            });
        }
        self.rows = ids.into_iter().map(|id| Row { id, quantity: 0 }).collect();
        self.row = 0;
        self.first = 0;
        self.scroll = 0;
    }
    fn change_category(&mut self, previous: bool, party: &Party) {
        self.category = (self.category + if previous { 6 } else { 1 }) % 7;
        self.rebuild(party);
    }
    fn adjust_quantity(&mut self, party: &Party, delta: i8) -> bool {
        let Some(row) = self.rows.get(self.row) else {
            return false;
        };
        let quantity = row.quantity;
        let owned = party
            .items
            .get(
                self.resources
                    .data
                    .item_ui_key(row.id)
                    .expect("listed shop item"),
            )
            .copied()
            .unwrap_or(0);
        let maximum = if self.choice == Choice::Buy {
            let capacity = party
                .item_limit(
                    &self.resources.session.items[self
                        .resources
                        .data
                        .item_ui_key(row.id)
                        .expect("listed shop item")],
                )
                .saturating_sub(owned);
            let price = self.unit_price(row.id, party);
            let affordable = party
                .gald
                .saturating_sub(self.total(party))
                .checked_div(price)
                .map_or(u32::from(capacity), |n| n + u32::from(quantity));
            capacity.min(affordable.min(u32::from(u8::MAX)) as u8)
        } else {
            owned
        };
        let next = (i16::from(quantity) + i16::from(delta)).clamp(0, i16::from(maximum)) as u8;
        self.rows[self.row].quantity = next;
        next != quantity
    }

    fn checkout(&mut self, party: &mut Party) -> Result<()> {
        let total = self.total(party);
        ensure!(total != 0, "shop checkout has an empty basket");
        ensure!(
            self.choice != Choice::Buy || total <= party.gald,
            "shop basket exceeds available gald"
        );
        // Validate every line first so a rejected basket cannot partly modify a save.
        for row in &self.rows {
            let owned = party
                .items
                .get(
                    self.resources
                        .data
                        .item_ui_key(row.id)
                        .expect("listed shop item"),
                )
                .copied()
                .unwrap_or(0);
            ensure!(
                if self.choice == Choice::Buy {
                    u16::from(owned) + u16::from(row.quantity)
                        <= u16::from(
                            party.item_limit(
                                &self.resources.session.items[self
                                    .resources
                                    .data
                                    .item_ui_key(row.id)
                                    .expect("listed shop item")],
                            ),
                        )
                } else {
                    row.quantity <= owned
                },
                "shop basket exceeds item capacity or ownership"
            );
        }
        for row in &mut self.rows {
            if row.quantity != 0 {
                let delta = row.quantity as i8 * if self.choice == Choice::Buy { 1 } else { -1 };
                ensure!(
                    party
                        .change_item(
                            &self.resources.session,
                            self.resources
                                .data
                                .item_ui_key(row.id)
                                .context("listed shop item")?,
                            delta
                        )
                        .map_err(anyhow::Error::msg)?,
                    "shop item transfer failed"
                );
                row.quantity = 0;
            }
        }
        party.add_gald(if self.choice == Choice::Buy {
            -(total as i32)
        } else {
            i32::try_from(total).unwrap_or(i32::MAX)
        });
        party.spent_gald = party.spent_gald.min(999_999_999);
        if self.choice == Choice::Buy {
            self.focus = Focus::Root;
        } else {
            self.rebuild(party);
            self.focus = if self.rows.is_empty() {
                Focus::Categories
            } else {
                Focus::Items
            };
        }
        Ok(())
    }

    pub fn step(&mut self, input: FieldInput, party: &mut Party) -> Result<Option<ServiceCue>> {
        self.tick = self.tick.wrapping_add(1);
        if self.closed {
            return Ok(None);
        }
        if let Some(exit) = self.closing {
            self.fade = self.fade.saturating_add(SLIDE_STEP);
            if self.fade == 255 {
                self.closing = None;
                match exit {
                    Exit::Field => {
                        self.operation
                            .complete(Some(0))
                            .map_err(anyhow::Error::msg)?;
                        self.closed = true;
                    }
                    Exit::Equip => self.equipment_requested = true,
                }
            }
            return Ok(None);
        }
        self.fade = self.fade.saturating_sub(SLIDE_STEP);
        if self.fade != 0 {
            return Ok(None);
        }
        if self.description_fade == 0 {
            self.description_previous = self.description();
        }
        let navigation = input.navigation();
        let held = navigation.map(|(held, _)| held);
        let directions = std::array::from_fn(|i| {
            self.repeat[i].step(
                held[i],
                navigation[i].1 || (held[i] && !self.held[i]),
                self.tick,
            )
        });
        self.held = held;
        self.scroll = (self.scroll + self.scroll.signum()) % 5;
        let cue = if self.scroll == 0 {
            self.input(input, directions, party)?
        } else {
            None
        };
        if self.description() != Description::None {
            let changed = self.description_previous != self.description();
            self.description_opacity = fade_description(&mut self.description_fade, changed);
        }
        Ok(cue)
    }

    fn input(
        &mut self,
        input: FieldInput,
        [left, right, up, down, page_up, page_down]: [bool; 6],
        party: &mut Party,
    ) -> Result<Option<ServiceCue>> {
        use ServiceCue::{Cancel, Confirm, Error, Navigate, Page};
        if input.pressed(Button::Start) {
            self.statistics = !self.statistics;
            return Ok(Some(Navigate));
        }
        if input.pressed(Button::Cancel) {
            let cue = if self.focus == Focus::Empty {
                Confirm
            } else {
                Cancel
            };
            self.focus = match self.focus {
                Focus::Root => {
                    self.closing = Some(Exit::Field);
                    Focus::Root
                }
                Focus::Categories => Focus::Root,
                Focus::Items if self.choice == Choice::Buy => Focus::Root,
                Focus::Items | Focus::Empty => Focus::Categories,
                Focus::Characters | Focus::Confirm { .. } => Focus::Items,
                Focus::Equipment => Focus::Characters,
            };
            return Ok(Some(cue));
        }
        match self.focus {
            Focus::Root => {
                if input.pressed(Button::Accept) {
                    match self.choice {
                        Choice::Buy | Choice::Sell => {
                            self.rebuild(party);
                            self.focus = if self.choice == Choice::Buy {
                                Focus::Items
                            } else {
                                Focus::Categories
                            };
                        }
                        Choice::Equip => self.closing = Some(Exit::Equip),
                        Choice::Leave => self.closing = Some(Exit::Field),
                    }
                    return Ok(Some(if self.choice == Choice::Leave {
                        Cancel
                    } else {
                        Confirm
                    }));
                }
                let old = self.choice.index();
                self.choice = Choice::ALL
                    [(old as i32 + i32::from(right) - i32::from(left)).clamp(0, 3) as usize];
                return Ok((old != self.choice.index()).then_some(Navigate));
            }
            Focus::Categories => {
                if input.pressed(Button::Accept) || down {
                    self.focus = if self.rows.is_empty() {
                        Focus::Empty
                    } else {
                        Focus::Items
                    };
                    return Ok(Some(Navigate));
                }
                if left || right {
                    self.change_category(left, party);
                    return Ok(Some(Navigate));
                }
            }
            Focus::Empty => {
                if input.pressed(Button::Accept) {
                    self.focus = Focus::Categories;
                    return Ok(Some(Confirm));
                }
            }
            Focus::Confirm { yes } => {
                if input.pressed(Button::Accept) {
                    if yes {
                        self.checkout(party)?;
                    } else {
                        self.focus = Focus::Items;
                    }
                    return Ok(Some(Confirm));
                }
                if up || down {
                    self.focus = Focus::Confirm { yes: !yes };
                    return Ok(Some(Navigate));
                }
            }
            Focus::Characters => {
                if input.pressed(Button::Accept) {
                    self.focus = Focus::Equipment;
                    return Ok(Some(Confirm));
                }
                let old = self.character;
                let next = old as i32 + i32::from(down) - i32::from(up)
                    + 4 * (i32::from(right) - i32::from(left));
                if (0..party.formation.len() as i32).contains(&next) {
                    self.character = next as usize;
                }
                return Ok((old != self.character).then_some(Navigate));
            }
            Focus::Items | Focus::Equipment => {
                if input.pressed(Button::Accept) {
                    if self.focus == Focus::Equipment {
                        return Ok(self.adjust_quantity(party, 1).then_some(Navigate));
                    }
                    if self.total(party) == 0 {
                        self.adjust_quantity(party, 1);
                    }
                    if self.total(party) == 0 {
                        return Ok(Some(Error));
                    }
                    self.focus = Focus::Confirm { yes: true };
                    return Ok(Some(Confirm));
                }
                if input.pressed(Button::Menu) && self.focus == Focus::Items {
                    if self.rows.is_empty() {
                        return Ok(Some(Error));
                    }
                    self.focus = Focus::Characters;
                    return Ok(Some(Confirm));
                }
                if self.focus == Focus::Items {
                    if left || right {
                        return Ok(self
                            .adjust_quantity(party, if left { -1 } else { 1 })
                            .then_some(Navigate));
                    }
                    if input.pressed(Button::Ring) {
                        let changed = self.adjust_quantity(party, i8::MAX);
                        return Ok((changed || self.choice == Choice::Buy).then_some(Navigate));
                    }
                }
                if input.pressed(Button::PreviousPage) || input.pressed(Button::NextPage) {
                    if self.focus == Focus::Equipment {
                        self.character = (self.character
                            + if input.pressed(Button::PreviousPage) {
                                party.formation.len() - 1
                            } else {
                                1
                            })
                            % party.formation.len();
                    } else if self.choice == Choice::Sell {
                        self.change_category(input.pressed(Button::PreviousPage), party);
                    } else {
                        return Ok(None);
                    }
                    return Ok(Some(Navigate));
                }
                if self.rows.is_empty() {
                    return Ok(None);
                }
                let old = self.row;
                if self.focus == Focus::Items && (page_up || page_down) {
                    let delta = if page_down {
                        VISIBLE_ITEMS as isize
                    } else {
                        -(VISIBLE_ITEMS as isize)
                    };
                    crate::menu::move_list(
                        &mut self.row,
                        &mut self.first,
                        self.rows.len(),
                        VISIBLE_ITEMS,
                        delta,
                    );
                    return Ok((old != self.row).then_some(Page));
                }
                if up && old == 0 && self.choice == Choice::Sell && self.focus == Focus::Items {
                    self.focus = Focus::Categories;
                    return Ok(Some(Navigate));
                }
                let shift = isize::from(down) - isize::from(up);
                self.scroll = crate::menu::move_list(
                    &mut self.row,
                    &mut self.first,
                    self.rows.len(),
                    VISIBLE_ITEMS,
                    shift,
                );
                if self.row != old {
                    return Ok(Some(Navigate));
                }
            }
        }
        Ok(None)
    }
}
