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
    let catalog = Catalog::stock_overlay(&[
        (
            "menus/hints/screen.jsonc",
            r#"{"module":"hints","entries":{"menus/battle":{"label":"Hints","order":5}}}"#,
        ),
        (
            "menus/locked/screen.jsonc",
            r#"{"module":"menu::equip","access":"equip","entries":{"menus/battle":{"label":"Field only","order":1}}}"#,
        ),
        (
            "scripts/hints.sym",
            r#"script menu;
            use game::ui;
            pub task run() {
                game::paint::text(game::text::resolve("Active"), 32.0, 32.0, 24.0, 24.0, 9);
                await ui::next_tick();
            }"#,
        ),
    ])?;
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
    let labels: Vec<_> = battle
        .frame()
        .unwrap()
        .commands
        .iter()
        .filter_map(|draw| match draw {
            Draw::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(labels, ["Field only", "Hints"]);
    let visit = |battle: &mut External, action| -> Result<_> {
        let (step, order) = battle.advance_battle(command::Input {
            shared_menu: Some(action),
            ..Default::default()
        })?;
        assert!(!step.closed);
        assert!(order.is_none());
        Ok(step.cue)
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
    let (_, order) = battle.advance_battle(Default::default())?;
    assert!(matches!(order, Some(command::MenuOrder::Strip { .. })));
    Ok(())
}
