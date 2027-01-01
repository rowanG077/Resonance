use crate::prelude::*;
use resonance_content::grade::{Benefit, Shop};

/// A script basket uses one bit per catalogue option, in authored order.
/// Only nonnegative baskets with declared option bits are valid.
pub fn benefits(shop: &Shop, basket: i32) -> Result<BTreeSet<Benefit>> {
    (shop.options.len() < i32::BITS as usize && basket >> shop.options.len() == 0)
        .require("invalid Grade Shop basket")?;
    Ok(shop
        .options
        .iter()
        .enumerate()
        .filter(|(index, _)| basket & (1 << index) != 0)
        .map(|(_, purchase)| purchase.benefit)
        .collect())
}
