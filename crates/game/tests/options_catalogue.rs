#[path = "common/action.rs"]
mod action;
mod common;
use action::Action::{self, *};
use anyhow::Result;
use resonance_content::{
    menu_data::{CUSTOMIZE_OPTIONS, CustomizeSettings},
    options::{self, Document},
};
use resonance_game::menu::Menu;

fn press(menu: &mut Menu, action: Action) -> Option<i16> {
    let cue = menu.step(action.input());
    for _ in 0..40 {
        menu.step(Default::default());
    }
    cue
}
#[test]
#[ignore = "requires current options; metadata-only mods"]
fn named_option_defaults_and_confirmations_reach_the_menu() -> Result<()> {
    let mut doc: Document = common::cooked(options::PATH);
    doc.defaults.window = "gold".into();
    doc.defaults.background = "speckled".into();
    doc.defaults.difficulty = "hard".into();
    doc.defaults
        .controls
        .insert("a".into(), "techniques".into());
    doc.defaults.controls.insert("b".into(), "attack".into());
    doc.themes.get_mut("gold").unwrap().menu = [2, 4, 6, 8];
    doc.options.get_mut("combined_battles").unwrap().description = "Nearby enemies join.".into();
    doc.confirmations
        .insert("forget_artes".into(), "Forget both kinds?".into());
    let defaults = doc.validated_defaults()?;
    let settings = CustomizeSettings {
        learn_elemental_artes: true,
        learn_both_arte_paths: true,
        ..Default::default()
    };
    let mut menu = Menu::title_customize(settings.clone(), doc)?;
    let files = common::gameplay(&common::library(), true)?;
    menu.install_scripts(resonance_game::menu::script::Catalog::prepare(&files)?.into())?;
    press(&mut menu, Idle);
    assert_eq!(
        menu.customize.draft, settings,
        "opening must not replace user preferences"
    );
    menu.ui
        .set_instance("menu::customize_state::row", CUSTOMIZE_OPTIONS as i32);
    menu.ui.set_instance("menu::customize_state::defaults", 1);
    press(&mut menu, Accept);
    assert_eq!(menu.customize.draft.window, 2);
    assert_eq!(menu.customize.draft.background, 3);
    assert_eq!(menu.customize.draft.battle_rank, 1);
    assert_eq!(menu.customize.draft.keymap, defaults.keymap);
    assert_eq!(
        menu.customize.draft.keymap.bindings[0],
        settings.keymap.bindings[1]
    );
    assert_eq!(menu.customize.draft.colors.menu, [2, 4, 6, 8]);
    assert_eq!(
        menu.customize_data()?
            .document
            .option_description(resonance_content::menu_data::COMBINED_BATTLES_OPTION),
        "Nearby enemies join."
    );
    press(&mut menu, Cancel);
    assert_eq!(menu.ui.get("menu::customize_state::panel", 0), -1);
    assert_eq!(menu.ui.get("menu::customize_state::yes", 1), 0);
    assert_eq!(
        menu.customize_data()?
            .document
            .confirmation(menu.customize.forget_confirmation_key().unwrap())?,
        "Forget both kinds?"
    );
    press(&mut menu, Cancel);
    assert!(
        menu.customize.draft.learn_elemental_artes && menu.customize.draft.learn_both_arte_paths
    );
    Ok(())
}
