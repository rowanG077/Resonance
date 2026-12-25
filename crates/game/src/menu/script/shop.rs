//! Queries inspect the live vendor. A trade is committed only after the
//! controller yields and the service validates the request against the party.
use super::*;
use crate::field::shop::{Order, Shop};
use resonance_content::menu_data::ShopTrade;
use resonance_events::party::Party;
use service::{Request, number};

const LINE: Type = record!("game::shop::Line", item, limit, quantity, price);
const BASKET: Type =
    record!("game::shop::Basket", selling: Bool, empty: Bool, members, total, gald);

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
            .map_err(|e| e.to_string())?;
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
    shop::line(row) -> LINE => |h, a| {
        let (shop, party) = h.service_view()?.shop()?;
        let row = shop.rows.get(a[0] as usize).ok_or("invalid shop row")?;
        let id = shop.resources.data.item_ui_handle(&row.id).map_err(|e| e.to_string())?;
        Ok(NativeResult::Values(vec![
            id.into(), shop.quantity_limit(party, row).into(), row.quantity.into(),
            shop.unit_price(&row.id, party) as i32,
        ]))
    };
    shop::basket() -> BASKET => |h, _| {
        let (shop, party) = h.service_view()?.shop()?;
        Ok(NativeResult::Values(vec![
            (shop.trade() == ShopTrade::Sell).into(), shop.basket_empty().into(),
            number(party.formation.len())?, shop.total(party) as i32, number(party.gald)?,
        ]))
    };
}

menu_api! {
    shop::browse(sell: Bool, category) -> I32 => |h, a| {
        let trade = if a[0] != 0 { ShopTrade::Sell } else { ShopTrade::Buy };
        h.shop_offering(Some(trade), a[1])
    };
    shop::set_quantity(row, quantity) => |h, a| {
        let amount = u8::try_from(a[1]).map_err(|_| "invalid shop quantity")?;
        h.shop_order(Order::Quantity(a[0] as usize, amount))
    };
    shop::checkout(category) -> I32 => |h, a| h.shop_offering(None, a[0]);
    shop::equipment() => |h, _| h.shop_order(Order::Equipment);
}
