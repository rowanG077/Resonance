//! Script-requested menus suspend their caller until the game service closes.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Shop(resonance_content::menu_data::world_map::ShopKey),
    Crafting(resonance_content::menu_data::crafting::VendorKey),
    Blackjack,
    Slots,
    Main,
    GradeShop,
    ClearSave,
}

#[derive(Debug, Clone)]
pub struct Request {
    pub target: Target,
    pub operation: crate::Operation,
}
