//! Queries inspect the live vendor. A trade is committed only after the
//! controller yields and the service validates the request against the party.
use super::*;
use crate::field::shop::{Order, Shop};
use resonance_content::menu_data::ShopTrade;
use resonance_events::party::Party;
use service::{Request, number};

impl<'a> ServiceView<'a> {
    fn shop(self) -> Result<(&'a Shop, &'a Party), String> {
        match self {
            Self::Shop(s, p) => Ok((s, p)),
            _ => Err("not in a shop".into()),
        }
    }
}

impl Host<'_> {
    fn shop_order(&mut self, order: Order) -> Reply {
        self.require_writable()?;
        self.service_view()?.shop()?;
        if matches!(self.menu.scripts.field_request, Request::Shop(_)) {
            return Err("only one shop order per update".into());
        }
        self.menu.scripts.field_request = Request::Shop(order);
        Ok(DONE)
    }

    fn shop_offering(&mut self, browse: Option<ShopTrade>, category: i32) -> Reply {
        let (shop, party) = self.service_view()?.shop()?;
        let ids = shop
            .offering(
                party,
                browse.unwrap_or(shop.trade()),
                category as usize,
                browse.is_none(),
            )
            .script()?;
        let first = items::optional_id(&shop.resources.data, ids.first())?;
        self.shop_order(match browse {
            Some(trade) => Order::Browse(trade, ids),
            None => Order::Checkout(ids),
        })?;
        scalar(first)
    }
}

// Keep the full u32 bit pattern of modded prices and totals for
// std::format::unsigned_decimal. Affordability is already reflected in limit.
menu_reads! {
    shop::line(row: usize) => |h| {
        let (shop, party) = h.service_view()?.shop()?;
        let row = shop.rows.get(row).ok_or("invalid shop row")?;
        let id = shop.resources.data.item_ui_handle(&row.id).script()?;
    } -> Line {
        item = id,
        limit = shop.quantity_limit(party, row),
        quantity = row.quantity,
        price = shop.unit_price(&row.id, party) as i32,
    };
    shop::basket() => |h| {
        let (shop, party) = h.service_view()?.shop()?;
    } -> Basket {
        selling: Bool = shop.trade() == ShopTrade::Sell,
        empty: Bool = shop.basket_empty(),
        members = number(party.formation.len())?,
        total = shop.total(party) as i32,
        gald = number(party.gald)?,
    };
}

menu_api! {
    shop::browse(sell: Bool, category) -> I32 => |h| {
        let trade = if sell { ShopTrade::Sell } else { ShopTrade::Buy };
        h.shop_offering(Some(trade), category)
    };
    shop::set_quantity(row: usize, quantity) => |h| {
        let amount = u8::try_from(quantity).map_err(|_| "invalid shop quantity")?;
        h.shop_order(Order::Quantity(row, amount))
    };
    shop::checkout(category) -> I32 => |h| { h.shop_offering(None, category) };
    shop::equipment() => |h| { h.shop_order(Order::Equipment) };
}
