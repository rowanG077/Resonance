use resonance_game::menu::{Menu, Page};
use serde_json::{Value, json};

pub(super) fn snapshot(m: &Menu) -> Value {
    // Main used to initialize the next page before its first display pass.
    let (entering, state) = super::page_state(m, Page::Cooking);
    let read = |key| state(key, 0);
    let recipe = if entering {
        m.cooking_recipes()
            .iter()
            .position(|key| Some(key) == m.party().cooking.recipe.as_ref())
            .unwrap_or_default() as i32
    } else {
        read("menu::cooking_state::view.row")
    };
    let previous = state("menu::cooking_state::view.previous", -1);
    let description = (previous >= 0).then(|| m.cooking_recipes()[previous as usize].clone());
    let popup = match read("menu::cooking_state::view.popup") {
        0 => Value::Null,
        kind => {
            let content = match kind {
                1 => json!({"Meal": m.drafts().cooked_meal}),
                2 => json!({"Notice": "full"}),
                3 => json!({"Notice": "missing"}),
                4 => json!({"Notice": "unknown"}),
                _ => panic!("invalid cooking popup {kind}"),
            };
            json!({
                "content": content,
                "active": read("menu::cooking_state::view.active") != 0,
                "opacity": read("menu::cooking_state::view.opacity"),
            })
        }
    };
    json!({
        "page_fade": if entering { 255 } else { read("menu::cooking_state::view.fade") },
        "page_closing": read("menu::cooking_state::view.closing") != 0,
        "focus": (["Header", "Cooks", "Recipes"][read("menu::cooking_state::view.focus") as usize]),
        "choose_recipe": m.ui.get("menu::cooking_state::choose_recipe", 0) != 0,
        "chef_slot": read("menu::cooking_state::view.slot"),
        "recipe": recipe,
        "first": read("menu::cooking_state::view.first"),
        "scroll": read("menu::cooking_state::view.scroll"),
        "description_previous": description,
        "description_fade": if entering { 240 } else { read("menu::cooking_state::view.caption") },
        "description_opacity": read("menu::cooking_state::view.caption"),
        "popup": popup,
    })
}
