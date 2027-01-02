//! Trace every written script cell, the published frame (including defaults),
//! and the last state of each child that returned during the tick. A screen's
//! private slots no longer have to be kept alive in a mock controller.
use resonance_content::menu_data::{
    ANTI_ALIASING_OPTION, GRAPHICS_BACKEND_OPTION, RESOLUTION_OPTION,
};
use resonance_game::menu::{Menu, Page, grade_shop, script::UiState, techniques::Recording};
use serde_json::{Value, json};

pub(super) fn snapshot(menu: &Menu, returned: &[UiState]) -> Value {
    let drafts = menu.drafts();
    let recording = match &drafts.arte_binding {
        Recording::Idle => json!("Idle"),
        Recording::Recorded => json!("Recorded"),
        Recording::Capturing {
            input,
            owner,
            target,
        } => json!([input, owner, target]),
        Recording::Conflict(old) => json!(old),
        Recording::Rejected(reason) => json!({"rejected": reason}),
    };
    let frame = menu.script_frame().map(|f| {
        json!([
            f.instance,
            f.managed,
            f.slot_page,
            f.default_keymap,
            f.ui.snapshot(),
            f.snapshot()
        ])
    });
    let selected =
        (menu.page() == Page::Character).then(|| crate::common::selected_main_page(menu).screen());
    let c = &menu.customize;
    // The archived stock trace predates lighting. Check its untouched default
    // independently so all original settings still match the same recording.
    let mut draft = json!(c.draft);
    assert_eq!(
        draft.as_object_mut().unwrap().remove("enhanced_lighting"),
        Some(Value::Bool(true))
    );
    let mut snapshot = json!({
        "page": [menu.page().screen(), menu.script_key(), selected, menu.entering_page().map(Page::screen)],
        "controller": [menu.tick, menu.character, menu.closed, menu.busy, format!("{:?}", menu.command())],
        "transition": [menu.foreground_fade(), menu.background_fade(), menu.main_animating()],
        "messages": [menu.notice, menu.popup_notice, item_notice(menu)],
        "state": menu.ui.snapshot(),
        "frame": frame,
        "returned": returned.iter().map(UiState::snapshot).collect::<Vec<_>>(),
        "drafts": [drafts.rename, drafts.strategy_name, drafts.cooked_meal, recording,
            drafts.key_capture, drafts.binding_error],
        "settings": [draft, c.active_backend, c.backend_override, c.binding_message,
            c.display_preview.map(|p| (p.previous, p.remaining_secs, p.revision)), graphics(menu)],
        "selection": selections(menu),
    });
    snapshot.sort_all_objects();
    snapshot
}

// Index and handle equality alone cannot detect changes to the chosen data.
fn selections(m: &Menu) -> Value {
    let entering = m.entering_page();
    let recipes = (entering == Some(Page::Cooking) || m.page() == Page::Cooking)
        .then(|| (m.cooking_recipes(), &m.party().cooking.recipe));
    let items = (entering == Some(Page::Items) || m.page() == Page::Items).then(|| {
        let category = m.ui.get("menu::items_state::category", 1);
        m.inventory_items(category as usize, false)
    });
    let skill = m.ui.get("menu::ex_state::view.prior.skill", 0);
    let skill = (skill != 0).then(|| m.ex_skill_key(skill).unwrap());
    let gems = (m.page() == Page::ExSkills).then(|| &m.member().active_training().ex_gems);
    let basket = m.ui.get("menu::grade_shop_state::basket", 0);
    let shop = &m.resources.as_ref().unwrap().session.rules.grade_shop;
    let benefits = (basket != 0).then(|| grade_shop::benefits(shop, basket).unwrap());
    let world = match &m.checkpoint {
        Some(resonance_game::Checkpoint::World(map)) => map.state().unwrap().world.index(),
        _ => 0,
    };
    json!([recipes, items, skill, gems, benefits, world])
}

fn graphics(m: &Menu) -> Value {
    let c = &m.customize;
    let read = |key| m.ui.get(&format!("menu::customize_state::{key}"), 0);
    let panel = read("panel") as usize;
    let index = || {
        c.graphics_index(panel, read("choice"), read("height"))
            .unwrap()
    };
    match panel {
        RESOLUTION_OPTION => json!(c.resolution_choices()[index()]),
        ANTI_ALIASING_OPTION => json!(c.anti_aliasing_choices()[index()]),
        GRAPHICS_BACKEND_OPTION => json!(c.backend_choices()[index()]),
        _ => Value::Null,
    }
}
fn item_notice(m: &Menu) -> Option<String> {
    let kind = m.ui.get("menu::items_state::notice", 0);
    if kind == 0 {
        return None;
    }
    let data = &m.resources.as_ref().unwrap().session.rules;
    let key = [
        "",
        "discarded",
        "transformed",
        "transform_empty",
        "transform_full",
        "holy_aura",
        "dark_aura",
    ][kind as usize];
    let label = data.label(key).unwrap();
    if matches!(kind, 1 | 2) {
        let item = m.ui.get("menu::items_state::notice_item", -1);
        Some(label.replace("%s", &data.item_ui_text(item as u16).unwrap().name))
    } else {
        Some(label.to_owned())
    }
}
