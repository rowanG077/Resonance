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
        h.require_update()?;
        if h.menu.closed || h.menu.checkpoint.is_none() {
            return Err("Grade Shop needs an active checkpoint".into());
        }
        h.stage_party()?;
        scalar(h.menu.buy_grade_selection(basket))
    };
}
