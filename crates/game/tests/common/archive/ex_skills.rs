use resonance_game::menu::{Menu, Page};
use serde_json::{Value, json};

pub(super) fn snapshot(m: &Menu) -> Value {
    // Character selection used to reset the board before its first layout.
    let (entering, state) = super::page_state(m, Page::ExSkills);
    let focus = state("menu::ex_state::view.focus", 1);
    let blend = state("menu::ex_state::view.blend", 255);
    let read = |key| state(key, 0);
    let old_gem = read("menu::ex_state::view.prior.gem");
    let old_skill = read("menu::ex_state::view.prior.skill");
    json!({
        "page_fade": if entering { 255 } else { read("menu::ex_state::view.fade") },
        "page_closing": read("menu::ex_state::view.closing") != 0,
        "focus": match focus {
            0 => json!("Character"),
            1 => json!("Gems"),
            2 => json!("Skills"),
            3 => json!("GemList"),
            4 => json!("SkillList"),
            5 => json!({"Confirm": {
                "yes": read("menu::ex_state::view.yes") != 0,
                "replacing": m.member().active_gems()[read("menu::ex_state::view.slot") as usize] != 0,
            }}),
            6 => json!("Compounds"),
            _ => panic!("unknown EX focus {focus}"),
        },
        "slot": read("menu::ex_state::view.slot"),
        "skill": read("menu::ex_state::view.skill"),
        "gem": read("menu::ex_state::view.gem"),
        "compound": read("menu::ex_state::view.compound"),
        "first": read("menu::ex_state::view.first"),
        "scroll": read("menu::ex_state::view.scroll"),
        "preview_opacity": read("menu::ex_state::view.preview"),
        "preview_closing": (read("menu::ex_state::view.preview_closing") != 0).then_some(if focus == 3 { "Gems" } else { "Skills" }),
        "preview_previous_opacity": read("menu::ex_state::view.previous"),
        "popup_opacity": read("menu::ex_state::view.popup"),
        "description_previous": if old_gem != 0 {
            json!({"Gem": old_gem})
        } else if old_skill != 0 {
            json!({"Skill": m.ex_skill_key(old_skill).unwrap()})
        } else {
            json!("None")
        },
        "description_fade": 255 - blend,
        "description_opacity": blend,
    })
}
