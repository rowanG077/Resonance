//! Script-requested menus suspend their caller until the game service closes.
use std::sync::Arc;
use symphonia_script::authored::ScreenRequest;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Shop(resonance_content::menu_data::world_map::ShopKey),
    Crafting(resonance_content::menu_data::crafting::VendorKey),
    Blackjack,
    Slots,
    Main,
    /// An authored field task awaits the result returned by this screen.
    Script {
        key: resonance_content::menu_screen::Key,
        /// Prediction forks can share the immutable request payload.
        input: Option<Arc<ScreenRequest>>,
    },
    GradeShop,
    ClearSave,
}

#[derive(Debug, Clone)]
pub struct Request {
    pub target: Target,
    pub operation: crate::Operation,
}
