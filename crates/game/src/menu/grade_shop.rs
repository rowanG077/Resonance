use super::Menu;
use anyhow::{Result, ensure};
use resonance_content::grade::{Benefit, Shop};
use std::collections::BTreeSet;

/// A script basket uses one bit per catalogue option, in authored order.
/// Only nonnegative baskets with declared option bits are valid.
pub fn benefits(shop: &Shop, basket: i32) -> Result<BTreeSet<Benefit>> {
    ensure!(
        shop.options.len() < i32::BITS as usize && basket >> shop.options.len() == 0,
        "invalid Grade Shop basket"
    );
    Ok(shop
        .options
        .iter()
        .enumerate()
        .filter(|(index, _)| basket & (1 << index) != 0)
        .map(|(_, purchase)| purchase.benefit)
        .collect())
}

impl Menu {
    /// Only the New Game Plus service can debit Grade and grant benefits.
    pub(super) fn buy_grade_selection(&mut self, basket: i32) -> bool {
        let (Some(resources), Some(checkpoint)) = (&self.resources, &mut self.checkpoint) else {
            return false;
        };
        let shop = &resources.data.grade_shop;
        let Ok(selected) = benefits(shop, basket) else {
            return false;
        };
        let party = &mut checkpoint.progress_mut().party;
        if party.buy_new_game_plus(shop, selected).is_err() {
            return false;
        }
        self.party_changed = true;
        self.closed = true;
        true
    }
}
