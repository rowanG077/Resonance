//! Stock battle trace captured before unifying the command and editor runtimes.
//! Replay physical and shared inputs through the lifecycle, without injected orders.
use super::{test_support::*, *};
use crate::menu::script::test_controller;
use resonance_battle::item;

#[test]
fn stock_battle_menu_replay() -> Result<()> {
    use Event::{Cue, VoiceStreamsPaused};
    use MenuAction::{Cancel, Confirm, Details, Down, Right, Up};
    use Screen::*;
    #[derive(Debug, PartialEq)]
    enum Screen {
        Strip(i32),
        Tech(i32),
        Unison(i32),
        Strategy(i32),
        Equip(i32),
        User(i32),
        Inventory(i32),
        Target(usize),
        Closed,
    }

    let (lens, lens_id) = native_item_with_id(native_session(), 37)?;
    let mut f = fixture_with_effect(item::Effect::Scan, u8::MAX, |_, _| Ok(()))?;
    let mut tick = 0;
    let mut visit = |input: Input, expected: Screen, cues: &[Event]| -> Result<()> {
        tick += 1;
        let (frame, events) = f.command(input)?;
        let ui = || &f.live().command_script().unwrap().ui;
        let view = match f.lifecycle.commands().frame().map(|v| v.visible()) {
            None => Closed,
            Some(View::Strip) => Strip(ui().get("menu::battle_state::selected", 0)),
            Some(View::Editor(Page::Tech)) => Tech(f.ui_value("menu::tech_state::focus")),
            Some(View::Editor(Page::Unison)) => Unison(f.ui_value("menu::unison_state::slot")),
            Some(View::Editor(Page::Strategy)) => {
                Strategy(f.ui_value("menu::strategy_state::view.fade"))
            }
            Some(View::Editor(Page::Equip)) => Equip(f.ui_value("menu::equip_state::fade")),
            Some(View::Inventory(list, _)) => {
                assert_eq!(list.len(), 1);
                assert!(list[0].battle_supported);
                assert_eq!((list[0].id, list[0].count), (lens_id, 2));
                Inventory(ui().get("menu::items_state::page_fade", -1))
            }
            Some(View::User(..)) => User(ui().get("menu::battle_state::actor", 0)),
            Some(View::Enemy { target, .. }) => Target(target.index()),
            other => anyhow::bail!("unexpected view on tick {tick}: {other:?}"),
        };
        assert_eq!(
            (view, frame.clock.paused(), events.as_slice()),
            (expected, true, cues),
            "menu tick {tick}"
        );
        assert_eq!(f.live().party.items[&lens], 2);
        Ok(())
    };

    let idle = Input::default();
    let open = Input::open();
    let accept = Input::confirm();
    let next = Input::step(1);
    let previous = Input::step(-1);
    let pick_next = pick_next();
    let shared = Input::shared;

    visit(open, Strip(0), &[Cue(2), VoiceStreamsPaused(true)])?;
    visit(accept, Tech(8), &[Cue(2)])?;
    visit(shared(Up), Tech(0), &[Cue(1)])?;
    visit(shared(Details), Tech(0), &[Cue(1)])?;
    visit(shared(Cancel), Strip(0), &[Cue(3)])?;

    visit(next, Strip(1), &[Cue(1)])?;
    visit(accept, Unison(0), &[Cue(2)])?;
    visit(shared(Right), Unison(1), &[Cue(1)])?;
    visit(shared(Cancel), Strip(1), &[Cue(3)])?;

    visit(next, Strip(2), &[Cue(1)])?;
    visit(accept, Strategy(255), &[Cue(2)])?;
    visit(shared(Confirm), Strategy(230), &[Cue(2)])?;
    visit(shared(Confirm), Strategy(205), &[Cue(2)])?;
    visit(shared(Down), Strategy(180), &[Cue(1)])?;
    visit(shared(Confirm), Strategy(155), &[Cue(2)])?;
    visit(shared(Cancel), Strategy(130), &[Cue(3)])?;
    visit(shared(Cancel), Strategy(105), &[Cue(3)])?;
    for fade in [130, 155, 180, 205, 230] {
        visit(idle, Strategy(fade), &[])?;
    }
    visit(idle, Strip(2), &[])?;

    visit(next, Strip(3), &[Cue(1)])?;
    visit(accept, Equip(255), &[Cue(2)])?;
    visit(shared(Cancel), Equip(230), &[Cue(3)])?;
    visit(shared(Cancel), Equip(205), &[Cue(3)])?;
    visit(idle, Equip(230), &[])?;
    visit(idle, Strip(3), &[])?;

    visit(next, Strip(4), &[Cue(1)])?;
    visit(accept, User(0), &[Cue(2)])?;
    visit(pick_next, User(1), &[Cue(1)])?;
    visit(accept, Inventory(255), &[Cue(2)])?;
    for fade in [230, 205, 180, 155, 130, 105, 80, 55, 30, 5] {
        visit(idle, Inventory(fade), &[])?;
    }
    visit(shared(Confirm), Inventory(0), &[Cue(2)])?;
    for fade in [25, 50, 75, 100, 125, 150, 175, 200, 225, 250] {
        visit(idle, Inventory(fade), &[])?;
    }
    visit(idle, Target(2), &[])?;
    visit(next, Target(3), &[Cue(108)])?;
    visit(previous, Target(2), &[Cue(108)])?;
    visit(next, Target(3), &[Cue(108)])?;
    visit(accept, Closed, &[Cue(2), VoiceStreamsPaused(false)])?;

    assert_eq!(f.battle.actors()[0].control, Control::SemiAuto);
    assert_eq!(f.live().party.settings.battle_controls, [1, 0, 0, 0]);
    assert_eq!(f.live().party.members[0].strategy, [1, 0, 0]);
    assert_eq!(f.battle.companion_choices(f.leader()), Some([1, 0, 0]));
    let enemy = &f.live().setup.enemies[1];
    let monster = enemy.reward.monster.clone();
    let queued = item::Release {
        user: f.actor_id(1),
        target: enemy.actor,
        item: lens_id,
    };
    for _ in 0..20 {
        observe!(f.battle.pending_item() => Some(queued), f.live().party.items[&lens] => 2);
        let (frame, events) = f.command(idle)?;
        assert!(!frame.clock.paused() && events.is_empty());
    }
    assert_eq!(f.battle.pending_item(), None);
    assert_eq!(f.live().party.items[&lens], 1);
    assert!(f.live().party.monsters[&monster].scanned);
    assert_eq!(f.field.items[&lens], 2);
    Ok(())
}

fn pick_next() -> Input {
    Input {
        picker_directions: 2,
        ..Default::default()
    }
}

fn open_items(effect: item::Effect, from: &str, to: &str) -> Result<Scenario> {
    let mut f = fixture_with_effect(effect, u8::MAX, |_, _| Ok(()))?;
    let catalog = test_controller("battle_controls", from, to)?;
    f.lifecycle.live_mut().set_menu_scripts(Arc::new(catalog));
    f.open_command(command::Command::Items)?;
    Ok(f)
}

fn choose_item(f: &mut Scenario) -> Result<()> {
    assert!(matches!(f.view(), View::Inventory(..)));
    f.idle(10)?;
    let mut input = Input::shared(MenuAction::Confirm);
    input.controller = ControllerPort::Two;
    assert_eq!(f.command(input)?.1, [Event::Cue(2)]);
    f.idle(11)
}

#[test]
fn the_same_item_row_can_require_an_ally_or_queue_immediately() -> Result<()> {
    use item::Effect;
    let item = native_item_id(native_session(), 37)?;
    let idle = Input::default();
    let accept = Input::confirm();
    for effect in [
        Effect::Recover {
            hp: 20,
            tp: 0,
            party: false,
        },
        Effect::Hourglass,
    ] {
        let mut f = open_items(effect, "", "")?;
        let user = f.leader();
        f.command(accept)?;
        choose_item(&mut f)?;
        let target = if matches!(effect, Effect::Recover { party: false, .. }) {
            assert!(matches!(f.view(), View::Ally(..)));
            assert!(f.battle.pending_item().is_none());
            let mut back = idle;
            back.cancel_y = edge();
            f.command(back)?;
            choose_item(&mut f)?;
            f.command(pick_next())?;
            f.command(accept)?;
            f.actor_id(1)
        } else {
            user
        };
        observe!("committed item choice";
            f.battle.pending_item() => Some(item::Release { user, target, item });
            f.lifecycle.commands().frame().is_none();
            f.lifecycle.take_menu_failure().is_none();
        );
    }
    Ok(())
}

#[test]
fn script_can_choose_inventory_before_user_and_still_needs_live_stock() -> Result<()> {
    use Event::{Cue, VoiceStreamsPaused};
    let mut f = open_items(
        item::Effect::Scan,
        "fn first_picker() -> Request {\n    return Request::User;",
        "fn first_picker() -> Request {\n    return Request::Inventory;",
    )?;
    let (lens, item) = native_item_with_id(native_session(), 37)?;
    let accept = Input::confirm();
    choose_item(&mut f)?;
    assert!(matches!(f.view(), View::User(..)));
    assert!(f.battle.pending_item().is_none());
    f.command(pick_next())?;
    assert_eq!(f.command(accept)?.1, [Cue(2)]);
    assert!(matches!(f.view(), View::Enemy { .. }));
    assert_eq!(f.command(Input::step(1))?.1, [Cue(108)]);
    let user = f.actor_id(1);
    let target = f.live().setup.enemies[1].actor;
    assert_eq!(
        f.view(),
        View::Enemy {
            target,
            draft: command::Draft { user, item }
        }
    );

    // A validated draft cannot reserve an item after its stack disappears.
    f.lifecycle.live_mut().party.items.remove(&lens);
    observe!(f.command(accept)?.1 => [Cue(4)], f.battle.pending_item().is_none());
    f.lifecycle.live_mut().party.items.insert(lens.clone(), 2);
    observe!("restored Lens stack";
        f.command(accept)?.1 => [Cue(2), VoiceStreamsPaused(false)];
        f.battle.pending_item() => Some(item::Release { user, target, item });
        f.live().party.items[&lens] => 2;
    );
    f.idle(20)?;
    observe!(f.live().party.items[&lens] => 1, f.battle.item_cooldown() > 0);
    f.command(Input::open())?;
    assert_eq!(f.command(accept)?.1, [Cue(4)]);
    assert_eq!(f.view(), View::Strip);
    assert!(f.battle.pending_item().is_none());
    assert!(f.lifecycle.take_menu_failure().is_none());
    Ok(())
}

#[test]
fn requesting_a_target_without_an_item_cannot_queue_or_leave_the_picker() -> Result<()> {
    let mut f = open_items(
        item::Effect::Scan,
        "request = after_picker(Request::User);",
        "request = Request::Target;",
    )?;
    let (_, cues) = f.command(Input::confirm())?;
    assert_eq!(cues, [Event::Cue(4)]);
    assert!(matches!(f.view(), View::User(..)));
    assert!(f.battle.pending_item().is_none());
    f.command(Input::cancel())?;
    assert_eq!(f.view(), View::Strip);
    Ok(())
}
