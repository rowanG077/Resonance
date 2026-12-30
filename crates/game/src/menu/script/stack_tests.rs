//! Exercise complete menu ticks, including the stock coroutine and the first
//! frame a newly opened child publishes before the next physical input sample.
use super::{
    FieldInput, Key, Menu, Page, ServiceCue,
    catalog::Caller,
    catalog::tests::{library, prepare},
    press,
};
use anyhow::Result;
use resonance_events::input::Button;
use std::sync::Arc;

fn state_menu(declarations: &str, body: &str) -> Result<Menu> {
    let source = format!(
        "script menu; use game::ui; use game::ui::Action; {declarations} pub task run() {{ {body} }}"
    );
    let files = library(&[
        ("menus/main/screen.jsonc", r#"{"module":"main"}"#),
        ("scripts/main.sym", &source),
    ])?;
    let mut menu = Menu::new(Page::Main, None, false);
    menu.install_scripts(Arc::new(prepare(&files)?))?;
    Ok(menu)
}

#[track_caller]
fn active(menu: &Menu, key: &str) {
    assert!(!menu.closed, "{:?}", menu.notice);
    assert_eq!(menu.script_key().map(Key::as_str), Some(key));
}

fn choose_load(menu: &mut Menu) {
    for _ in 0..8 {
        menu.step(Default::default());
    }
    assert_eq!(menu.step(press(Button::Down)), Some(1));
    assert_eq!(menu.step(press(Button::Accept)), Some(2));
    for _ in 0..32 {
        if menu.closed || menu.command().is_some() {
            break;
        }
        menu.step(Default::default());
    }
}

#[test]
fn challenger_picker_returns_pack_index_and_reserve_slot_after_filtering() -> Result<()> {
    use crate::menu_fixture::{character, fixture, item, library_with};
    use resonance_content::library::{Library, Source};
    use resonance_events::input::Button::{Accept, Down};
    use std::{collections::BTreeMap, path::Path};

    let (base, _) = library_with(|_| Ok(()))?;
    let mods = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods");
    let picker = Source::directory(&mods.join("trans-dimensional-challengers"))?;
    let mut files: BTreeMap<_, _> = resonance_script_content::menu_files()
        .map(|(path, src)| (path, Arc::from(src.as_bytes())))
        .collect();
    let scripts = resonance_script_content::files();
    for path in ["std/story.sym", "field/treasure_types.sym"] {
        files.insert(
            format!("scripts/{path}"),
            Arc::from(scripts[path].as_bytes()),
        );
    }
    let opponent = |name: &str, id: u16, minimum: u32| {
        let roster = format!(
            r#"--- a/scripts/challengers/roster.sym
+++ b/scripts/challengers/roster.sym
@@ -10,1 +10,4 @@
+pub asset {name}: items::Item = "items/test-{id:03}";
+message {name}_label = "{name}";
+message {name}_again = "{name} rematch";
 pub struct Visitor {{
@@ -21,1 +24,6 @@
+    if row == index {{
+        return Some(Visitor {{ reward: {name}, flag: "test/{name}", minimum: {minimum},
+            title: {name}_label, rematch: {name}_again }});
+    }}
+    row += 1;
     return None;
"#
        );
        let desk = format!(
            r#"--- a/scripts/challengers/desk.sym
+++ b/scripts/challengers/desk.sym
@@ -16,1 +16,4 @@
+asset {name}Foe: battle::Formation = "battle/formations/test-{id}";
+asset {name}Arena: battle::Arena = "battle/arenas/test";
+asset {name}Theme: audio::Music = "audio/music/test";
 struct Encounter {{
@@ -23,1 +26,4 @@
+    if doll == roster::{name} {{
+        return Some(Encounter {{ formation: {name}Foe, arena: {name}Arena, music: {name}Theme }});
+    }}
     return None;
"#
        );
        let patches = [("roster", roster), ("desk", desk)].map(|(module, source)| {
            (
                format!("scripts/challengers/{module}.sym.patch"),
                Arc::from(source.into_bytes()),
            )
        });
        Source::memory(name, patches.into())
    };
    let layers = [
        ("menus".into(), Source::memory("menus", files)?),
        ("picker".into(), picker),
        ("locked".into(), opponent("Locked", 1, 100)?),
        ("open".into(), opponent("Open", 2, 0)?),
    ];
    let library = Library::from_sources(Source::directory(base.path())?, &layers)?;
    let catalog = Arc::new(prepare(&library)?);
    let key = Key::new("menus/challengers")?;
    let sources = resonance_content::preparation::scripts(&mut library.snapshot(), &|| false)?;
    let desk = crate::authored::compile_field("challengers::desk", &sources)?;
    catalog.check_event_links(&desk)?;
    let caller = desk.authored().unwrap();
    let request = super::ScreenRequest {
        interface: caller.screen_assets.values().next().unwrap().clone(),
        values: vec![0.into()],
    };

    let (mut session, data, mut party) = fixture();
    let items = &mut Arc::make_mut(&mut session).items;
    for id in [1, 2] {
        let doll = items.get_mut(&item(id)).unwrap();
        doll.equipment_kind = Some(resonance_content::session::NARIKIRI_KIND);
        doll.allowed_characters =
            resonance_content::items::Characters::Named(vec![character(2), character(7)]);
    }
    party.travel.named_flags.insert("test/Open".into());
    party.formation.swap(5, 6);
    let mut menu = super::field_menu(Page::Main, (session, data, party), Some(catalog));
    menu.open_root(key, Caller::Event, Some(&request))?;
    menu.prime()?;
    menu.step_with_caller(press(Down), None)?;
    menu.step_with_caller(press(Accept), None)?;
    let rows = &menu.script_frame().unwrap().commands;
    assert!(
        rows.iter()
            .any(|row| matches!(row, super::Draw::Text { text, .. } if text == "Open rematch"))
    );
    for button in [Accept, Down, Accept] {
        menu.step_with_caller(press(button), None)?;
    }
    // Reply::Duel(1, 5) selects the first visible visitor and second eligible fighter.
    let reply = menu.script_reply().unwrap();
    assert_eq!(reply, &[2, 1, 5].map(super::NativeValue::from));
    Ok(())
}

#[test]
fn system_event_returns_only_after_its_approved_destination_closes() -> Result<()> {
    let base = super::field_menu(Page::Main, crate::menu_fixture::fixture(), None);
    let system = Key::new(Page::System.screen())?;
    let request = super::ScreenRequest {
        interface: Arc::new(super::editor::INTERFACE.clone()),
        values: vec![1.into(), 1.into()],
    };
    for missing in [false, true] {
        let mut menu = base.clone();
        let mut catalog = super::Catalog::stock()?;
        if missing {
            Arc::make_mut(&mut catalog)
                .programs
                .remove(&Key::new("menus/load")?);
        }
        menu.install_scripts(catalog)?;
        menu.open_root(system.clone(), Caller::Event, Some(&request))?;
        menu.prime()?;
        choose_load(&mut menu);
        assert!(menu.script_reply().is_none());
        if missing {
            assert!(menu.closed && menu.command().is_none());
            assert_eq!(menu.script_key(), Some(&system));
            assert!(format!("{:#}", menu.take_failure().unwrap()).contains("menus/load"));
        } else {
            active(&menu, "menus/load");
            assert_eq!(menu.take_command(), Some(crate::menu::Command::ReadSlots));
            menu.finish(None);
            menu.step(press(Button::Cancel));
            assert!(menu.closed && menu.take_failure().is_none());
            assert_eq!(
                menu.script_reply().unwrap(),
                &[1, 1].map(super::NativeValue::from)
            );
        }
    }
    Ok(())
}

#[test]
fn returning_from_load_cannot_strand_a_pending_read_on_main() -> Result<()> {
    let catalog = super::Catalog::stock_overlay(&[(
        "scripts/menu/load.sym",
        "script menu; pub task run() {}",
    )])?;
    let mut menu = super::field_menu(
        Page::Main,
        crate::menu_fixture::fixture(),
        Some(Arc::new(catalog)),
    );
    menu.prepare_scripts()?;
    menu.select_main(Page::System);
    menu.step(press(Button::Accept));
    active(&menu, "menus/system");
    choose_load(&mut menu);
    assert!(menu.closed && !menu.busy && menu.command().is_none());
    assert!(format!("{:#}", menu.take_failure().unwrap()).contains("pending"));
    Ok(())
}

#[test]
fn nested_typed_screens_resume_each_waiter_once_with_its_own_locals() -> Result<()> {
    let files = library(&[
        ("menus/start/screen.jsonc", r#"{"module":"start"}"#),
        (
            "scripts/start.sym",
            r#"script menu;
            use api::Request;
            pub task run(rows: [i32; 63]) -> Request {
                return Request { row: rows[62], nested: true };
            }"#,
        ),
        ("menus/main/screen.jsonc", r#"{"module":"main"}"#),
        ("menus/party/screen.jsonc", r#"{"module":"details"}"#),
        (
            "scripts/api.sym",
            r#"script library;
            pub struct Request { row: i32, nested: bool }
            pub enum Answer { Cancelled, Selected(i32) }
            "#,
        ),
        (
            "scripts/main.sym",
            &r#"script menu;
            use game::page;
            use game::strategy;
            use game::tech;
            use game::ui;
            use game::ui::Action;
            use api::Request;
            use api::Answer;
            asset Start: ui::Screen<[i32; 63], Request> = "menus/start";
            asset Details: ui::Screen<Request, Answer> = "menus/party";
            pub task run() {
                let offset = 40;
                while true {
                    if page::begin() && ui::action() == Action::Confirm {
                        let length = strategy::load_name(0);
                        let edited = strategy::replace(0, 0, 5);
                        let recording = tech::edit(0, tech::arte(0, 0).id, tech::Operation::Record(0));
                        let reply = await ui::push(Details, await ui::push(Start, [ROWS]));
                        match reply {
                            Answer::Selected(row) => { ui::set_result(offset + row); },
                            Answer::Cancelled => { ui::set_result(-1); },
                        }
                        return;
                    }
                    await ui::next_tick();
                }
            }
            "#
            .replace("ROWS", &"3,".repeat(63)),
        ),
        (
            "scripts/details.sym",
            r#"script menu;
            use game::ui;
            use game::ui::Action;
            use api::Request;
            use api::Answer;
            asset Details: ui::Screen<Request, Answer> = "menus/party";
            instance selected: i32 = 0;
            pub task run(request: Request) -> Answer {
                if ui::route().entering { selected = request.row; }
                if request.nested {
                    let reply = await ui::push(Details, Request { row: selected + 1, nested: false });
                    match reply {
                        Answer::Selected(row) => { return Answer::Selected(selected + row); },
                        Answer::Cancelled => { return Answer::Cancelled; },
                    }
                }
                await ui::next_tick();
                if ui::route().entering || ui::action() == Action::Cancel { return Answer::Cancelled; }
                return Answer::Selected(selected);
            }
            "#,
        ),
    ])?;
    let mut menu = super::field_menu(Page::Main, crate::menu_fixture::fixture(), None);
    menu.install_scripts(Arc::new(prepare(&files)?))?;
    menu.prime_page()?;
    let root = menu.script_instance();
    menu.step(press(Button::Accept));
    menu.step(Default::default()); // Resume after the full-width request.
    active(&menu, "menus/party");
    let nested = menu.script_instance();
    assert_eq!(menu.page(), Page::Main);
    assert!(menu.drafts().strategy_name.is_empty());
    assert!(!menu.needs_physical_capture());
    assert!(!menu.can_change_language());
    assert_eq!(menu.ui.value("details::selected"), Some(4));
    let mut prediction = menu.clone();
    for (menu, button, expected) in [
        (&mut prediction, Button::Cancel, -1),
        (&mut menu, Button::Accept, 47),
    ] {
        menu.step(press(button));
        active(menu, "menus/party");
        assert_ne!(menu.script_instance(), nested);
        assert_eq!(menu.ui.value("details::selected"), Some(3));
        menu.step(Default::default());
        active(menu, "menus/main");
        assert_eq!(menu.script_instance(), root);
        assert_eq!(menu.drafts().strategy_name, "Airst");
        assert!(menu.needs_physical_capture());
        assert!(menu.capture_physical(&Default::default()));
        assert!(!menu.can_change_language());
        menu.step(Default::default());
        assert!(menu.closed && menu.take_failure().is_none());
        assert_eq!(menu.script_result(), expected);
        assert_eq!(menu.script_reply(), None);
    }
    Ok(())
}

#[test]
fn failed_typed_update_or_layout_publishes_neither_writes_nor_reply() -> Result<()> {
    let required = "typed screens return their result";
    for (operation, expected) in [
        ("ui::set_result(42);", required),
        ("page::leave();", required),
        // A helper continuing in layout cannot finish a pending update there.
        (
            "await ui::next_tick(); let update = page::begin();",
            "a page layout must yield",
        ),
    ] {
        let body = format!(
            r#"script menu;
            use game::ui;
            use game::page;
            session preference: i32 = 0;
            task finish() {{ {operation} }}
            pub task run(value: i32) -> i32 {{
                if !page::begin() {{ await ui::next_tick(); }}
                if page::begin() {{
                    preference = value;
                    let length = game::strategy::load_name(0);
                    await finish();
                }}
                return value;
            }}
            "#
        );
        let files = library(&[
            ("menus/details/screen.jsonc", r#"{"module":"details"}"#),
            ("scripts/details.sym", &body),
        ])?;
        let catalog = Arc::new(prepare(&files)?);
        let key = Key::new("menus/details")?;
        let request = super::ScreenRequest {
            interface: catalog.programs[&key]
                .authored()
                .unwrap()
                .screen
                .clone()
                .unwrap(),
            values: vec![9.into()],
        };
        let mut menu = super::field_menu(Page::Main, crate::menu_fixture::fixture(), None);
        menu.install_scripts(catalog)?;
        menu.open_root(key, Caller::Event, Some(&request))?;
        menu.prime_page()?;
        expect_failure(&mut menu, expected);
        assert!(menu.ui.retained().is_empty());
        assert!(menu.drafts().strategy_name.is_empty());
    }
    Ok(())
}

#[test]
fn failed_child_rolls_back_only_the_standalone_parents_current_tick() -> Result<()> {
    let catalog = Arc::new(prepare(&library(&[
        ("menus/main/screen.jsonc", r#"{"module":"main"}"#),
        ("menus/child/screen.jsonc", r#"{"module":"child"}"#),
        (
            "scripts/child.sym",
            "script menu; use game::paint; pub task run() {
                paint::frame(0.0, 0.0, -1.0, 32.0, false, false, paint::WindowStyle::Normal);
            }",
        ),
        (
            "scripts/main.sym",
            r#"script menu;
            use game::ui;
            use game::party;
            asset Child: ui::Screen = "menus/child";
            session preference: i32 = 0;
            instance failed: bool = false;
            pub task run() {
                let first = party::formation_at(0);
                let second = party::formation_at(1);
                if !party::exchange(party::position(first), party::position(second)) { return; }
                preference = 3;
                await ui::next_tick();
                preference = 4;
                failed = true;
                if !party::exchange(party::position(first), party::position(second)) { return; }
                let answer = await ui::push(Child);
            }"#,
        ),
    ])?)?);
    for prime in [false, true] {
        let mut menu = super::field_menu(
            Page::Main,
            crate::menu_fixture::fixture(),
            Some(catalog.clone()),
        );
        if prime {
            menu.prime_page()?;
        } else {
            menu.step(Default::default());
        }
        let (committed, _) = menu.take_party_changes().expect("first swap");
        assert_eq!(committed.formation[0], crate::menu_fixture::character(2));
        expect_failure(&mut menu, "menu dimensions");
        assert_eq!(menu.party().formation, committed.formation);
        let reopened = menu.ui.retained();
        assert_eq!(reopened.get("main::preference", -1), 3);
        assert_eq!(menu.ui.value("main::failed"), None);
        assert!(menu.take_party_changes().is_none());
    }
    Ok(())
}

#[track_caller]
fn expect_failure(menu: &mut Menu, reason: &str) {
    assert_eq!(menu.step(Default::default()), Some(ServiceCue::Error.raw()));
    let error = menu.take_failure().expect("script failure");
    assert!(format!("{error:#}").contains(reason), "{error:#}");
    assert!(menu.closed && menu.script_reply().is_none());
}

#[test]
fn encounter_state_requires_battle_and_rolls_back_shared_writes() -> Result<()> {
    let mut menu = state_menu(
        "visit page: i32 = 0; session row: i32 = 0; encounter actor: i32 = 0;",
        "page = 1; row = 2; await ui::next_tick(); page = 3; row = 4; actor = 1;",
    )?;
    menu.prime_page()?;
    expect_failure(&mut menu, "requires an active battle menu");
    assert_eq!(menu.ui.value("main::page"), Some(1));
    assert_eq!(menu.ui.retained().value("main::row"), Some(2));
    assert_eq!(menu.ui.value("main::actor"), None);
    Ok(())
}

#[test]
fn invalid_remembered_value_reports_the_declared_field() -> Result<()> {
    let mut menu = state_menu(
        "session enabled: bool = false;",
        "if enabled { ui::set_result(1); }",
    )?;
    menu.ui.retain("main::enabled", 2);
    expect_failure(&mut menu, "invalid script state: main::enabled");
    assert!(menu.script_frame().is_none());
    assert_eq!(menu.script_result(), 0);
    Ok(())
}

#[test]
fn menu_state_limits_allow_updates_but_reject_new_keys_atomically() -> Result<()> {
    for (count, scope, reason) in [
        (1024, "visit", "too many menu values"),
        (128, "session", "too many remembered menu values"),
    ] {
        let mut menu = state_menu(
            &format!("{scope} key0: i32 = 0; {scope} overflow: i32 = 0;"),
            "key0 = 8; await ui::next_tick(); key0 = 9; overflow = 1;",
        )?;
        for i in 0..count {
            let key = format!("main::key{i}");
            if scope == "session" {
                menu.ui.retain(&key, i);
            } else {
                menu.ui.set(&key, i);
            }
        }
        menu.prime_page()?;
        assert_eq!(menu.script_frame().unwrap().value("main::key0"), Some(8));
        expect_failure(&mut menu, reason);
        assert_eq!(menu.ui.get("main::key0", -1), 8);
        assert_eq!(menu.ui.get("main::overflow", -1), -1);
    }
    Ok(())
}

#[test]
fn runaway_code_and_recursive_screens_stop_with_a_diagnostic() -> Result<()> {
    let recurse = "let answer = await ui::push(Same);";
    for (body, reason) in [
        ("while true { ui::set_result(77); }", "instruction budget"),
        (recurse, "menu stack limit"),
    ] {
        let mut menu = state_menu(r#"asset Same: ui::Screen = "menus/main";"#, body)?;
        expect_failure(&mut menu, reason);
        assert!(menu.script_frame().is_none());
        assert_eq!(menu.script_result(), 0);
        assert_eq!(menu.step(Default::default()), None);
    }
    Ok(())
}

#[test]
fn emergency_exit_requires_a_continuous_hold_and_waits_for_busy_work() -> Result<()> {
    let mut menu = state_menu("", "while true { await ui::next_tick(); }")?;
    let escape = FieldInput {
        held_buttons: [Button::Cancel, Button::Menu].into(),
        ..Default::default()
    };
    for _ in 0..119 {
        menu.step(escape);
    }
    menu.step(Default::default());
    for _ in 0..119 {
        menu.step(escape);
    }
    active(&menu, "menus/main");
    menu.busy = true;
    menu.step(escape);
    active(&menu, "menus/main");
    menu.busy = false;
    assert_eq!(menu.step(escape), Some(ServiceCue::Cancel.raw()));
    assert!(menu.closed && menu.take_failure().is_none());
    Ok(())
}
