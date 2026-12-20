use super::{test_support::*, *};
use crate::menu::script::test_controller;
use resonance_battle::item::Effect;
use resonance_events::input::Button;

fn select_tech(from: &str, to: &str) -> Result<Scenario> {
    let mut f = fixture_with_effect(Effect::Scan, u8::MAX, |_, _| Ok(()))?;
    f.lifecycle
        .live_mut()
        .set_menu_scripts(Arc::new(test_controller("tech", from, to)?));
    f.open_command(Command::Tech)?;
    Ok(f)
}

fn assert_resumed(mut f: Scenario, failed: bool) -> Result<()> {
    let error = f.lifecycle.take_menu_failure();
    if failed {
        let error = error.context("missing editor failure")?;
        assert!(
            format!("{error:#}").contains("menu dimensions"),
            "{error:#}"
        );
    } else {
        assert!(error.is_none());
    }
    observe!("return to strip";
        f.view() => View::Strip;
        f.battle.phase() => BattlePhase::Combat;
        f.live().editor_frame().is_none();
        f.live().menu_party.is_none();
        f.party().settings.battle_controls => f.field.settings.battle_controls;
        f.battle.actors()[0].control => Control::Manual;
    );

    // Continue through the script, close the strip and resume live combat.
    f.command(Input::step(1))?;
    let strip = f.live().command_script().context("missing strip")?;
    assert_eq!(
        strip.value("menu::battle_state::selected"),
        Some(i32::from(Command::Unison.index()))
    );
    if !failed {
        assert_eq!(strip.value("menu::tech::visited"), Some(1));
    }
    f.command(Input::cancel())?;
    assert!(f.lifecycle.commands().frame().is_none());
    let before = f.battle.ledger().elapsed_ticks;
    f.command(Input::default())?;
    assert_eq!(f.battle.ledger().elapsed_ticks, before + 1);
    assert!(f.lifecycle.take_menu_failure().is_none());
    Ok(())
}

#[test]
fn editor_returning_before_its_first_yield_preserves_the_strip() -> Result<()> {
    let f = select_tech(
        &include_str!("../../../../../scripts/menu/tech.sym").replace("\r\n", "\n"),
        r#"script menu;
        use game::battle;
        use game::battle::MenuPage;
        use menu::editor::Request;
        use menu::editor::Result;
        visit visited: bool = false;
        pub task run(request: Request) -> Result {
            visited = battle::sample().page == MenuPage::Tech;
            return Result::Closed(0);
        }"#,
    )?;
    assert_resumed(f, false)
}

const INVALID_FRAME: &str =
    "game::paint::frame(0.0, 0.0, -1.0, 32.0, false, false, game::paint::WindowStyle::Normal);";

#[test]
fn opening_a_broken_editor_returns_to_the_live_command_strip() -> Result<()> {
    assert_resumed(select_tech("page::paint();", INVALID_FRAME)?, true)
}

#[test]
fn failed_editor_layout_discards_the_control_change_and_resumes_the_strip() -> Result<()> {
    let mut f = select_tech(
        "page::paint();",
        &format!("page::paint(); if tech::roster(0).mode == 1 {{ {INVALID_FRAME} }}"),
    )?;
    assert_eq!(f.view(), View::Editor(Page::Tech));
    for action in [MenuAction::Up, MenuAction::Details] {
        f.command(Input::shared(action))?;
    }
    assert_resumed(f, true)
}

#[test]
fn battle_editor_reads_holds_and_position_taps_alongside_the_resolved_action() -> Result<()> {
    let mut f = select_tech(
        "update(ui::action());",
        r#"if ui::button(Action::Menu).held && ui::button(Action::PreviousPosition).pressed {
                update(ui::action());
            }"#,
    )?;
    let mut input = Input::shared(MenuAction::Down);
    input.raw_menu.held_buttons = [Button::Menu].into();
    f.check_steps([(true, 1), (false, 1)], |f, pressed| {
        input.raw_menu.position_pressed[0] = pressed;
        f.command(input)?;
        Ok(f.ui_value("menu::tech_state::slot"))
    })
}
