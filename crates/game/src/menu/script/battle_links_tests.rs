use super::{Catalog, Draw, External, Key};
use crate::{
    battle::command::{self, View},
    menu::MenuAction,
};
use anyhow::Result;
use resonance_battle::{ActorId, ControllerPort};
use std::sync::Arc;

#[test]
fn battle_links_open_custom_controllers_without_submitting_stock_orders() -> Result<()> {
    let catalog = Catalog::stock_overlay(&menu_pack! {
        manifest "hints" =>
            r#"{"module":"hints","entries":{"menus/battle":{"label":"Hints","order":5}}}"#;
        manifest "locked" =>
            r#"{"module":"menu::equip","access":"equip","entries":{"menus/battle":{"label":"Field only","order":1}}}"#;
        script "hints" => r#"script menu;
            use game::ui;
            pub task run() {
                game::paint::text(game::text::resolve("Active"), 32.0, 32.0, 24.0, 24.0, 9);
                await ui::next_tick();
            }"#;
    })?;
    let frame = command::Frame {
        actor: ActorId::from_index(0)?,
        enabled: u8::MAX,
        controller: ControllerPort::One,
        connected: [true; 4],
        view: View::Strip,
        escape_requested: false,
    };
    let mut battle = External::open_battle(Arc::new(catalog), &frame, Default::default())?;
    let root = battle.0.script_instance();
    assert_eq!(
        crate::menu_fixture::text(&battle.0),
        ["Field only", "Hints"]
    );
    let visit = |battle: &mut External, action| -> Result<_> {
        let step = battle.advance_battle(command::Input {
            shared_menu: Some(action),
            ..Default::default()
        })?;
        assert!(!step.closed);
        assert!(step.battle.is_none());
        Ok(step.raw_cue())
    };
    use MenuAction::*;
    visit(&mut battle, Down)?;
    assert_eq!(visit(&mut battle, Confirm)?, Some(4));
    assert_eq!(battle.0.script_instance(), root);
    visit(&mut battle, Down)?;
    assert_eq!(visit(&mut battle, Confirm)?, Some(2));
    assert_eq!(battle.0.script_key(), Some(&Key::new("menus/hints")?));
    assert!(
        matches!(&battle.frame().unwrap().commands[..], [Draw::Text {text, ..}] if text == "Active")
    );
    visit(&mut battle, Cancel)?;
    assert_eq!(battle.0.script_instance(), root);
    visit(&mut battle, Cancel)?;
    let order = battle.advance_battle(Default::default())?.battle;
    assert!(matches!(order, Some(command::MenuOrder::Strip { .. })));
    Ok(())
}
