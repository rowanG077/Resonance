//! Borrow a service only for the current tick. The VM never retains a party,
//! pending basket or live table, including across child screen suspensions.
use super::*;
pub(super) use crate::field::service::Request;
use crate::{
    casino::{Casino, Game},
    field::{crafting, shop},
};
use resonance_events::{input::Button, party::Party};

#[derive(Clone, Copy)]
pub enum ServiceView<'a> {
    Shop(&'a shop::Shop, &'a Party),
    Crafting(&'a crafting::Crafting, &'a Party),
    Casino(&'a Casino),
}

const KIND: Type = variants! {
    "game::service::Kind",
    Shop = 0, Crafting = 1, Blackjack = 2, Slots = 3,
};

const SUMMARY: Type = record!("game::service::Summary", kind: KIND, count, name: TEXT);

const DIRECTIONS: Type = record! {
    "game::service::Directions",
    left: Bool, right: Bool, up: Bool, down: Bool, page_up: Bool, page_down: Bool,
    skit: Bool,
};

pub(super) fn number(value: impl TryInto<i32>) -> Result<i32, String> {
    value
        .try_into()
        .map_err(|_| "service value exceeds i32".into())
}

impl<'a> Host<'a> {
    pub(super) fn service_view(&self) -> Result<ServiceView<'a>, String> {
        self.service.ok_or_else(|| "no active field service".into())
    }
}

menu_reads! {
    service::summary() -> SUMMARY => |h, _, t| {
        let (kind, count, name) = match h.service_view()? {
            ServiceView::Shop(s, _) => {
                let name = s.resources.data.shop_text(&s.id).map_err(|e| e.to_string())?;
                (0, s.rows.len(), t.insert(name)?)
            }
            ServiceView::Crafting(c, _) => {
                let vendor = c.resources.data.crafting.vendors.get(&c.vendor)
                    .ok_or("crafting vendor is not prepared")?;
                (1, c.recipes().len(), t.insert(&vendor.name)?)
            }
            ServiceView::Casino(c) => match c.game {
                Game::Blackjack(_) => (2, 0, -1),
                Game::Slots(_) => (3, 0, -1),
            },
        };
        Ok(NativeResult::Values(vec![kind, number(count)?, name]))
    };
}

menu_api! {
    service::directions() -> DIRECTIONS => |h, _| {
        let service = h.service_view()?;
        let directions = match service {
            ServiceView::Shop(s, _) => s.directions(h.input),
            ServiceView::Crafting(c, _) => c.directions(h.input),
            ServiceView::Casino(c) => c.directions(h.input),
        };
        // A vendor consumes its repeat sample when the task yields,
        // even if there is no trade to commit. Tables have their own orders.
        if h.pass != Pass::Layout && !matches!(service, ServiceView::Casino(_))
            && matches!(h.menu.scripts.field_request, Request::Idle)
        {
            h.menu.scripts.field_request = Request::Sampled;
        }
        let mut keys = directions.map(i32::from).to_vec();
        keys.push(h.input.pressed(Button::Skit).into());
        Ok(NativeResult::Values(keys))
    };
}
