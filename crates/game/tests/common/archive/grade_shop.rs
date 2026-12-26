pub(super) fn snapshot(m: &resonance_game::menu::Menu) -> serde_json::Value {
    let basket = m.ui.get("menu::grade_shop_state::basket", 0);
    let selected = if basket == 0 {
        Default::default()
    } else {
        let shop = &m.resources.as_ref().unwrap().data.grade_shop;
        resonance_game::menu::grade_shop::benefits(shop, basket).unwrap()
    };
    let choice = m.ui.get("menu::grade_shop_state::choice", -1);
    serde_json::json!([
        m.ui.get("menu::grade_shop_state::row", 0),
        m.ui.get("menu::grade_shop_state::first", 0),
        selected,
        (choice >= 0).then_some(choice == 1),
    ])
}
