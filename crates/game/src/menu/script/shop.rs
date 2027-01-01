//! Queries inspect the live vendor. A trade is committed only after the
//! controller yields and the service validates the request against the party.
use super::*;
use crate::field::shop::{Order, Shop};
use resonance_content::menu_data::ShopTrade;
use resonance_events::party::Party;
use service::{Request, number};

impl<'a> Vendor<'a> {
    fn shop(self) -> Reply<(&'a Shop, &'a crate::menu::Resources, &'a Party)> {
        let shop = self.activity.shop().ok_or("not in a shop")?;
        Ok((shop, &self.activity.resources, self.party))
    }
}

impl Host<'_> {
    fn shop_order(&mut self, order: Order) -> Reply {
        self.writable()?;
        self.vendor()?.shop()?;
        reject!(
            matches!(self.effects.order, Request::Shop(_)),
            "only one shop order per update"
        );
        self.effects.order = Request::Shop(order);
        Ok(DONE)
    }

    fn shop_offering(&mut self, browse: Option<ShopTrade>, category: i32) -> Reply {
        let (shop, resources, party) = self.vendor()?.shop()?;
        let trade = browse.unwrap_or(shop.trade());
        let ids = shop
            .offering(resources, party, trade, category as usize, browse.is_none())
            .script()?;
        let first = items::optional_id(&resources.session.rules, ids.first())?;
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
    shop::line(row: usize) => |(shop, resources, party) = vendor().shop()| {
        let row = shop.rows.get(row).ok_or("invalid shop row")?;
        let id = resources.session.rules.item_ui_handle(&row.id).script()?;
    } -> Line {
        item = id,
        limit = shop.quantity_limit(resources, party, row),
        quantity = row.quantity,
        price = shop.unit_price(resources, &row.id, party) as i32,
    };
    shop::basket() => |(shop, resources, party) = vendor().shop()| {
    } -> Basket {
        selling: Bool = shop.trade() == ShopTrade::Sell,
        empty: Bool = shop.basket_empty(),
        members = number(party.formation.len())?,
        total = shop.total(resources, party) as i32,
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
