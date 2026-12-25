//! Gameplay queries and the validated New Game Plus transaction.
use super::*;
use crate::menu::grade_shop::benefits;
use resonance_content::grade::UNITS_PER_GRADE;

const QUOTE: Type = record!("game::grade_shop::Quote", count, available, cost);
const OPTION: Type = record! {
    "game::grade_shop::Option", name: TEXT, description: TEXT, price, excludes,
};

menu_reads! {
    grade_shop::quote(basket) -> QUOTE => |h, a| {
        h.page(Page::GradeShop)?;
        let shop = &h.data()?.grade_shop;
        // A one-way exclusion can still leave a conflicting proposal.
        let cost = benefits(shop, a[0]).and_then(|selected| shop.cost(&selected));
        Ok(NativeResult::Values(vec![
            shop.options.len() as i32,
            (h.party()?.grade_hundredths / UNITS_PER_GRADE) as i32,
            cost.map_or(-1, |n| (n / UNITS_PER_GRADE) as i32),
        ]))
    };
    grade_shop::option(row) -> OPTION => |h, a, t| {
        h.page(Page::GradeShop)?;
        let options = &h.data()?.grade_shop.options;
        let item = options.get(a[0] as usize).ok_or("unknown Grade Shop benefit")?;
        let mut excludes = 0;
        for (i, other) in options.iter().enumerate() {
            if item.excludes.contains(&other.benefit) {
                excludes |= 1_i32.checked_shl(i as u32).ok_or("too many Grade Shop benefits")?;
            }
        }
        Ok(NativeResult::Values(vec![
            t.insert(&item.name)?, t.insert(&item.description)?, item.price as i32, excludes,
        ]))
    };
}

menu_api! {
    grade_shop::purchase(basket) -> Bool => |h, args| {
        h.require_page(h.menu.page() == Page::GradeShop)?;
        h.require_update()?;
        if h.menu.closed || h.menu.checkpoint.is_none() {
            return Err("Grade Shop needs an active checkpoint".into());
        }
        h.stage_party()?;
        scalar(h.menu.buy_grade_selection(args[0]))
    };
}
