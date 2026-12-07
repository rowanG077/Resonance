//! Gameplay queries and the validated New Game Plus transaction.
use super::*;
use crate::menu::grade_shop::benefits;
use resonance_content::grade::UNITS_PER_GRADE;

menu_reads! {
    grade_shop::quote(basket) => |h| {
        h.page(Page::GradeShop)?;
        let shop = &h.data()?.grade_shop;
        // A one-way exclusion can still leave a conflicting proposal.
        let cost = benefits(shop, basket).and_then(|selected| shop.cost(&selected));
    } -> Quote {
        count = shop.options.len() as i32,
        available = (h.party()?.grade_hundredths / UNITS_PER_GRADE) as i32,
        cost = cost.map_or(-1, |n| (n / UNITS_PER_GRADE) as i32),
    };
    grade_shop::option(row: usize) => |h, t| {
        h.page(Page::GradeShop)?;
        let options = &h.data()?.grade_shop.options;
        let item = options.get(row).ok_or("unknown Grade Shop benefit")?;
        let mut excludes = 0;
        for (i, other) in options.iter().enumerate() {
            if item.excludes.contains(&other.benefit) {
                excludes |= 1_i32.checked_shl(i as u32).ok_or("too many Grade Shop benefits")?;
            }
        }
    } -> Option {
        name: TEXT = t.insert(&item.name)?,
        description: TEXT = t.insert(&item.description)?,
        price = item.price as i32, excludes,
    };
}

menu_api! {
    grade_shop::purchase(basket) -> Bool => |h| {
        h.require_page(h.menu.page() == Page::GradeShop)?;
        h.updating()?;
        reject!(h.menu.closed || h.menu.checkpoint.is_none(), "Grade Shop needs an active checkpoint");
        // Only the New Game Plus service can debit Grade and grant benefits.
        let menu = h.stage_party()?;
        let Some(resources) = &menu.resources else { return scalar(false) };
        let shop = &resources.session.rules.grade_shop;
        let Ok(selected) = benefits(shop, basket) else { return scalar(false) };
        let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
        reject!(party.buy_new_game_plus(shop, selected).is_err());
        menu.party_changed = true;
        menu.closed = true;
        true
    };
}
