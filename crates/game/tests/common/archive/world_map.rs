pub(super) fn snapshot(m: &resonance_game::menu::Menu) -> serde_json::Value {
    let world = match &m.checkpoint {
        Some(resonance_game::Checkpoint::World(map)) => map.state().unwrap().world.index() as i32,
        _ => 0,
    };
    let focus =
        ["locations", "shops", "items"][m.ui.get("menu::world_map_state::view.focus", 0) as usize];
    serde_json::json!({
        "page_fade": m.ui.get("menu::world_map_state::view.slide.fade", 0),
        "page_closing": m.ui.get("menu::world_map_state::view.slide.closing", 0) != 0,
        "shops_opacity": m.ui.get("menu::world_map_state::view.shops_opacity", 0),
        "items_opacity": m.ui.get("menu::world_map_state::view.items_opacity", 0),
        "location_scroll": m.ui.get("menu::world_map_state::view.locations.scroll", 0),
        "item_scroll": m.ui.get("menu::world_map_state::view.items.scroll", 0),
        "description_previous": m.ui.get("menu::world_map_state::view.description_previous", 0),
        "description_fade": m.ui.get("menu::world_map_state::view.description_fade", 0),
        "description_opacity": m.ui.get("menu::world_map_state::view.description_opacity", 0),
        "world": m.ui.get("menu::world_map_state::world", world),
        "focus": focus,
        "location": m.ui.get("menu::world_map_state::view.locations.row", 0),
        "first_location": m.ui.get("menu::world_map_state::view.locations.first", 0),
        "shop": m.ui.get("menu::world_map_state::view.shops.row", 0),
        "first_shop": m.ui.get("menu::world_map_state::view.shops.first", 0),
        "item": m.ui.get("menu::world_map_state::view.items.row", 0),
        "first_item": m.ui.get("menu::world_map_state::view.items.first", 0),
    })
}
