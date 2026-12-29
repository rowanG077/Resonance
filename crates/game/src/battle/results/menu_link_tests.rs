//! A linked screen owns its VM while the admitting pad and combat stay suspended.
use super::{
    item_tests::native_item,
    menu_trace_tests::fixture_with_effect,
    tech_connections_tests::fixture_technique,
    test_support::{PreparedFixture, command_visit, native_session},
    *,
};
use crate::{
    battle::command::{Command, Input, View},
    menu::{
        MenuAction::*,
        Page,
        script::{Catalog, Draw},
    },
};
use resonance_battle::{ControllerPort, TechniqueTarget, item::Effect};

fn fixture(catalog: Catalog, enabled: u8) -> Result<PreparedFixture> {
    let mut f = fixture_with_effect(Effect::Scan, enabled, |setup, actions| {
        setup
            .techniques
            .push(fixture_technique(actions, 2, TechniqueTarget::Enemy)?);
        Ok(())
    })?;
    f.candidate.party.members[0]
        .techniques
        .insert(crate::menu_fixture::arte(2));
    f.candidate
        .party
        .items
        .insert(native_item(native_session(), 2)?, 1);
    f.candidate.set_menu_scripts(Arc::new(catalog));
    command_visit(&mut f, Input::open())?;
    f.press(Down)?;
    f.press(Confirm)?;
    Ok(f)
}

#[test]
fn character_manager_combines_three_battle_services_on_one_strip_link() -> Result<()> {
    use resonance_content::font::{BitmapFont, Glyph};
    macro_rules! manager {
        ($path:literal) => {
            (
                $path,
                include_str!(concat!("../../../../../mods/character-manager/", $path)),
            )
        };
    }
    let definitions = resonance_script_content::definitions();
    let mut catalog = Catalog::stock_overlay(&[
        ("scripts/std/effects.sym", &definitions["std/effects.sym"]),
        manager!("menus/character-manager/screen.jsonc"),
        manager!("scripts/character_manager/manager.sym"),
        manager!("localization/english/scripts/character_manager/manager.messages"),
    ])?;
    let glyph = Glyph {
        rect: [0, 0, 8, 16],
        advance: 8,
    };
    catalog.font = Some(Arc::new(BitmapFont {
        texture: "ui/font.ktx2".into(),
        width: 16,
        height: 16,
        line_height: 16,
        glyphs: (' '..='~').map(|c| (c, glyph.clone())).collect(),
    }));
    let mut f = fixture(catalog, u8::MAX)?;
    // The second controller cannot dismiss the first controller's overlay.
    let mut cancel = Input::shared(Cancel);
    cancel.controller = ControllerPort::Two;
    command_visit(&mut f, cancel)?;
    assert!(f.candidate.editor_frame().is_some());

    let weapon = native_item(native_session(), 2)?;
    let arte = crate::menu_fixture::arte(2);
    let actor = f.candidate.setup.actors[0].0;
    let action = f
        .battle
        .prepared_technique(actor, f.candidate.technique_handle(&arte)?)
        .context("missing prepared technique")?
        .action;
    let before = f.battle.actors()[actor.index()].equipment.clone();
    f.press(Confirm)?;
    f.press(Confirm)?;
    assert_eq!(
        f.candidate.menu_party().members[0].equipped(0),
        Some(&weapon)
    );
    let frame = f.candidate.command_script().unwrap();
    assert!(!frame.themed());
    assert!(
        frame
            .commands
            .iter()
            .any(|draw| matches!(draw, Draw::Text { text, .. } if text == "Draft"))
    );
    for action in [Right, Confirm, Right, Confirm, Down, Confirm] {
        f.press(action)?;
    }
    assert!(!f.battle.technique_enabled(actor, action));
    let saved = f.candidate.persistent_party();
    assert_eq!(saved.members[0].strategy, [1, 0, 0]);
    assert!(saved.members[0].disabled_techniques.contains(&arte));
    assert_eq!(saved.members[0].equipped(0), None);
    assert_eq!(saved.items[&weapon], 1);
    assert_eq!(f.battle.actors()[actor.index()].equipment, before);

    // A draw failure releases the same strip, dropping only the loadout.
    let mut lifecycle = f.lifecycle.fork_for_prediction(&mut Default::default());
    let mut candidate = f.candidate.clone();
    let mut battle = f.battle.clone();
    lifecycle.recover_command_page(&mut battle, &mut candidate)?;
    assert!(candidate.editor_frame().is_none());
    assert!(candidate.menu_party.is_none());
    assert_eq!(candidate.persistent_party().members[0].equipped(0), None);
    assert_eq!(candidate.persistent_party().items[&weapon], 1);
    assert_eq!(battle.actors()[actor.index()].equipment, before);
    assert!(!battle.technique_enabled(actor, action));
    assert_eq!(battle.companion_choices(actor), Some([1, 0, 0]));

    f.press(Cancel)?;
    assert_eq!(f.view(), View::Strip);
    assert!(f.candidate.editor_frame().is_none());
    assert!(f.candidate.command_script().unwrap().themed());
    let saved = f.candidate.persistent_party();
    assert_eq!(saved.members[0].equipped(0), Some(&weapon));
    assert_eq!(
        f.battle.actors()[actor.index()].equipment.weapon.as_ref(),
        Some(&weapon)
    );
    assert!(!saved.items.contains_key(&weapon));
    assert!(saved.members[0].disabled_techniques.contains(&arte));
    assert_eq!(f.battle.companion_choices(actor), Some([1, 0, 0]));
    Ok(())
}

#[test]
fn awaited_editor_replies_on_close_but_restarts_the_strip_on_interruption() -> Result<()> {
    let strip = r#"script menu;
        use game::ui;
        use game::ui::Action;
        use game::battle;
        use game::battle::MenuPage;
        use menu::editor::Request;
        use menu::editor::Result;
        use menu::screens::Tech;
        use menu::screens::Unison;
        asset Help: ui::Screen = "menus/help";
        visit starts: i32 = 0;
        instance reply: i32 = -2;
        pub task run() {
            starts += 1;
            while true {
                await ui::next_tick();
                let action = ui::action();
                if battle::sample().page == MenuPage::TechTarget {
                    if ui::link(0).enabled { ui::activate(0); continue; }
                    if action == Action::Details { let answer = await ui::push(Help); }
                    battle::submit(battle::Order::Target(battle::enemy(0), false, action == Action::Cancel));
                } else if action == Action::Confirm || action == Action::Right || action == Action::Left {
                    let mut member = 1;
                    if action != Action::Confirm { member = 2; }
                    let mut editor = Tech;
                    if action == Action::Left { editor = Unison; }
                    let result = await ui::push(editor, Request::Member(member));
                    match result {
                        Result::Closed(slot) => { reply = slot; },
                        Result::Unavailable => { reply = -1; },
                    }
                }
            }
        }"#;
    let tech = include_str!("../../../../../scripts/menu/tech.sym").replace(
        "script menu;",
        r#"script menu; asset Help: game::ui::Screen = "menus/help";"#,
    );
    let tech = tech.replace(
        "update(ui::action());",
        r#"if ui::action() == Action::Alternate {
            let answer = await ui::push(Help);
        } else if ui::action() == Action::Details {
            game::paint::frame(0.0, 0.0, -1.0, 32.0, false, false, game::paint::WindowStyle::Normal);
        } else if ui::action() == Action::Confirm {
            ui::cue(tech::cast(0, tech::arte(0, 0).id, -1));
        } else { update(ui::action()); }"#,
    );
    let catalog = Catalog::stock_overlay(&[
        ("scripts/menu/battle.sym", strip),
        ("scripts/menu/tech.sym", &tech),
        (
            "menus/help/screen.jsonc",
            r#"{"module":"help","entries":{"menus/battle":{"label":"Help","order":1}}}"#,
        ),
        (
            "scripts/help.sym",
            "script menu; pub task run() { await game::ui::next_tick(); }",
        ),
    ])?;
    let mut f = fixture(catalog.clone(), u8::MAX)?;
    assert_eq!(f.view(), View::Editor(Page::Tech));
    assert_eq!(f.candidate.editor_character(), Some(1));
    f.press(Alternate)?;
    assert_eq!(
        f.candidate.editor().unwrap().script_key().unwrap().as_str(),
        "menus/help"
    );
    f.press(Cancel)?;
    f.press(Alternate)?; // Resume Tech after the suspended push.
    let check = |f: &PreparedFixture, starts, reply| {
        assert!(f.candidate.editor_frame().is_none() && f.candidate.menu_party.is_none());
        let frame = f.candidate.command_script().unwrap();
        assert_eq!(frame.value("menu::battle::starts"), Some(starts));
        assert_eq!(frame.ui.get("menu::battle::reply", -2), reply);
    };
    f.press(Cancel)?;
    f.press(Alternate)?;
    check(&f, 1, 1);
    // The third member is in the formation but has no actor in this encounter.
    let reserve = super::test_support::native_key(native_session(), 3)?;
    f.candidate.party.formation.push(reserve);
    for action in [Right, Left] {
        f.press(action)?;
        f.press(Alternate)?;
        check(&f, 1, -1);
    }

    // Interrupted calls must discard the waiting VM and its previous reply.
    f.press(Confirm)?;
    f.press(Confirm)?;
    assert!(matches!(f.view(), View::TechTarget { target: Some(_) }));
    check(&f, 2, -2);
    f.press(Cancel)?;
    assert_eq!(f.view(), View::Strip);
    f.press(Confirm)?;
    let error = f.press(Details).unwrap_err();
    assert!(
        format!("{error:#}").contains("menu dimensions"),
        "{error:#}"
    );
    check(&f, 3, -2);
    f.press(Confirm)?;
    f.lifecycle
        .recover_command_page(&mut f.battle, &mut f.candidate)?;
    check(&f, 4, -2);
    f.press(Confirm)?;
    f.press(Confirm)?;
    assert!(matches!(f.view(), View::TechTarget { .. }));
    let error = f.press(Details).unwrap_err();
    assert!(format!("{error:#}").contains("battle strip"), "{error:#}");
    assert!(f.candidate.editor().is_none());

    let mut locked = fixture(catalog, !Command::Tech.mask())?;
    locked.press(Alternate)?;
    check(&locked, 1, -1);
    Ok(())
}

fn link() -> Result<Catalog> {
    Catalog::stock_overlay(&[
        (
            "menus/tools/screen.jsonc",
            r#"{"module":"tools","entries":{"menus/battle":{"label":"Tools","order":1}}}"#,
        ),
        (
            "scripts/tools.sym",
            r#"script menu;
        use game::page;
        use game::ui;
        use game::ui::Action;
        use game::tech;
        use game::equip;
        use game::equip::Operation;
        use game::equip::Projection;
        use game::party;
        use menu::editor::Request;
        use menu::editor::Result;
        use menu::screens::Equip;
        instance denied: bool = false;
        instance projected: bool = false;
        pub task run() {
            while true {
                if page::begin() {
                    let action = ui::action();
                    if action == Action::Confirm {
                        ui::cue(tech::cast(0, tech::arte(0, 0).id, -1));
                    } else if action == Action::Menu {
                        tech::edit(0, tech::arte(0, 0).id, tech::Operation::Record(0));
                    } else if action == Action::Left {
                        let reply = await ui::push(Equip, Request::Member(1));
                        match reply {
                            Result::Unavailable => { denied = true; },
                            Result::Closed(slot) => { denied = false; },
                        }
                    } else if action == Action::Down {
                        let actor = party::Actor::BattleActor(0);
                        let before = party::equipment(actor);
                        let wear = Operation::Wear(equip::item(0, 0, false, 0).id);
                        let preview = equip::stats(0, Projection::Preview(0, wear));
                        if equip::apply(0, 0, wear) {
                            let live = party::equipment(actor);
                            projected = equip::wearer(equip::Target::Formation(0)).changed
                                && live.equipped[0] == before.equipped[0]
                                && live.stats.strength == before.stats.strength
                                && equip::stats(0, Projection::Draft).slash == preview.slash;
                        }
                    } else if action == Action::Right {
                        if equip::apply(0, 0, Operation::Wear(equip::item(0, 0, false, 0).id)) {
                            tech::control(0, 1);
                        }
                    }
                }
                await ui::next_tick();
            }
        }"#,
        ),
    ])
}

#[test]
fn linked_screen_reads_committed_battle_gear_and_projected_draft() -> Result<()> {
    let mut f = fixture(link()?, u8::MAX)?;
    f.press(Down)?;
    let frame = f.candidate.editor_frame().unwrap();
    assert_eq!(frame.instance_value("tools::projected"), Some(1));
    Ok(())
}

#[test]
fn linked_screen_cannot_open_another_battle_editor() -> Result<()> {
    let mut f = fixture(link()?, u8::MAX)?;
    let child = f.candidate.linked_menu().unwrap().script_instance();
    f.press(Left)?;
    f.press(Alternate)?;
    assert_eq!(f.candidate.linked_menu().unwrap().script_instance(), child);
    let frame = f.candidate.editor_frame().unwrap();
    assert_eq!(frame.instance_value("tools::denied"), Some(1));
    Ok(())
}

#[test]
fn linked_tech_cast_returns_to_the_command_target_picker() -> Result<()> {
    let mut f = fixture(link()?, Command::Tech.mask())?;
    let actor = f.candidate.setup.actors[0].0;
    f.press(Menu)?;
    // Holding the opener through the next poll must not cancel the recording.
    let opener = resonance_content::input::PhysicalInput::Key("Tab".into());
    assert!(f.candidate.capture_arte_binding(&[opener].into()));
    f.candidate.capture_keys(&["F11"]);
    assert!(!f.candidate.capturing_arte_binding());
    assert_eq!(
        f.candidate.persistent_party().members[0]
            .recorded_bindings()
            .count(),
        1
    );
    f.press(Confirm)?;
    assert!(matches!(f.view(), View::TechTarget { target: Some(_) }));
    assert!(f.candidate.editor_frame().is_none());
    assert_eq!(f.battle.pending_technique(actor), None);
    command_visit(&mut f, Input::cancel())?;
    assert_eq!(f.view(), View::Strip);
    assert_eq!(f.battle.pending_technique(actor), None);
    // ui::activate expects no reply, so the strip retained its focused link.
    f.press(Confirm)?;
    assert!(f.candidate.editor_frame().is_some());
    Ok(())
}

#[test]
fn strip_link_cannot_bypass_equipment_lock_or_combine_transactions() -> Result<()> {
    let catalog = link()?;
    for (enabled, message) in [
        (Command::Tech.mask(), "service unavailable"),
        (u8::MAX, "only one battle transaction"),
    ] {
        let mut f = fixture(catalog.clone(), enabled)?;
        assert!(f.candidate.editor_frame().is_some());
        let before = serde_json::to_value(f.candidate.persistent_party())?;
        let error = f.press(Right).unwrap_err();
        assert!(format!("{error:#}").contains(message), "{error:#}");
        assert_eq!(f.view(), View::Strip);
        assert!(f.candidate.editor_frame().is_none());
        assert!(f.candidate.menu_party.is_none());
        assert_eq!(
            serde_json::to_value(f.candidate.persistent_party())?,
            before
        );
        assert_eq!(f.battle.actors()[0].control, Control::Manual);
        f.press(Cancel)?;
        assert!(f.candidate.command_script().unwrap().themed());
    }
    Ok(())
}
