//! Replay identical inputs against the bundled programs and a published stock
//! layer. The recorded script state comes from the same ticks that matched
//! every native-controller digest in the original synthetic and Steam replays.
//! This catches a shared regression even when both script paths agree.

use super::*;
use resonance_events::ScriptResult;
mod state;
use resonance_content::menu_data::ItemView::*;
use resonance_events::input::Button::{self, *};
use resonance_game::menu::{Command, Mode};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{cell::RefCell, collections::BTreeMap, fmt::Write};
use symphonia_constants::EquipmentSlot;
use symphonia_script::Op;

const WEAPON: usize = EquipmentSlot::Weapon.index();

// Check the linked programs, including calls inside shared menu libraries and
// branches that require imported game data to execute.
fn check_published_programs(catalog: &menu::script::Catalog) {
    let mut pages = 0;
    for (key, screen) in &catalog.screens {
        let module = screen.program.authored().expect("authored menu");
        let calls = |name: &str| {
            module.natives.iter().any(|native| {
                native.name == name && module.code.contains(&Op::AuthoredNative(native.opcode))
            })
        };
        for fallback in ["game::ui::stock", "game::ui::drive", "game::ui::show_stock"] {
            assert!(!calls(fallback), "{key} calls {fallback}");
        }
        // These controllers run on their own scene clocks.
        if matches!(
            key.as_str(),
            "menus/battle" | "menus/casino" | "menus/crafting" | "menus/shop" | "menus/title"
        ) {
            continue;
        }
        assert!(calls("game::page::begin"), "{key} has no controller");
        assert!(
            calls("game::page::paint") && screen.paint.is_some(),
            "{key} has no paint program"
        );
        pages += 1;
    }
    assert_eq!(pages, 24);
}

fn new_menu(resources: Arc<Resources>, page: Page) -> Result<GameMenu> {
    let mut party = menu_fixture::formation(&resources.session, 8)?;
    let session = &resources.session;
    let first = &party.members[0];
    let (weapon, _) = session
        .rules
        .items
        .iter()
        .filter(|(key, item)| {
            item.fits_slot(&first.character, WEAPON) && Some(*key) != first.equipped(WEAPON)
        })
        .min_by_key(|(key, _)| *key)
        .context("missing alternate weapon")?;
    for item in [&session.rules.ex_skills.gem_items[0], weapon] {
        party.change_item(session, item, 1).runtime()?;
    }
    let mut progress = SavedProgress::new(party);
    menu_fixture::set_story(&mut progress, menu::unison::UNLOCK_STORY);
    Ok(opening_menu(resources, page, progress))
}

// All input forks contribute in replay order. Grouping by destination screen
// identifies which sequence diverged without storing thousands of snapshots.
#[derive(Default)]
struct Trace(RefCell<BTreeMap<&'static str, (usize, Sha256)>>);

impl Trace {
    fn record(&self, menu: &GameMenu, cue: Option<i16>, state: &Value) {
        let mut pages = self.0.borrow_mut();
        let (ticks, hash) = pages.entry(menu.page().screen()).or_default();
        *ticks += 1;
        hash.update(serde_json::to_vec(&(cue, state)).unwrap());
    }

    fn record_changes(&self, page: Page, before: &Value, after: &Value) {
        if let Some(mut delta) = changes(Some(before), Some(after)) {
            delta.sort_all_objects();
            let mut pages = self.0.borrow_mut();
            let (_, hash) = pages.get_mut(page.screen()).unwrap();
            hash.update(serde_json::to_vec(&delta).unwrap());
        }
    }

    fn assert_matches(self, expected: &str) {
        let mut lines = expected.lines();
        for (page, (ticks, hash)) in self.0.into_inner() {
            let mut line = format!("{page} {ticks} ");
            for byte in hash.finalize() {
                write!(line, "{byte:02x}").unwrap();
            }
            assert_eq!(
                Some(line.as_str()),
                lines.next(),
                "menu replay diverged on {page}"
            );
        }
        assert_eq!(lines.next(), None, "missing screen in replay");
    }
}

// Reduce each edit to changed paths and their old/new values. Unchanged
// fields (including save metadata) should never enter the frozen trace.
fn changes(before: Option<&Value>, after: Option<&Value>) -> Option<Value> {
    if before == after {
        return None;
    }
    let fields = match (before, after) {
        (Some(Value::Object(a)), Some(Value::Object(b))) => a
            .keys()
            .chain(b.keys().filter(|key| !a.contains_key(*key)))
            .filter_map(|key| Some((key.clone(), changes(a.get(key), b.get(key))?)))
            .collect(),
        (Some(Value::Array(a)), Some(Value::Array(b))) => (0..a.len().max(b.len()))
            .filter_map(|i| Some((i.to_string(), changes(a.get(i), b.get(i))?)))
            .collect(),
        // Distinguish a missing key from an explicit null.
        _ => {
            return Some(serde_json::json!([
                before.is_some(),
                before,
                after.is_some(),
                after
            ]));
        }
    };
    Some(Value::Object(fields))
}

#[derive(Clone)]
struct Replay<'a> {
    trace: &'a Trace,
    bundled: GameMenu,
    published: GameMenu,
}

impl<'a> Replay<'a> {
    fn new(
        bundled: &Arc<Resources>,
        published: &Arc<Resources>,
        page: Page,
        trace: &'a Trace,
    ) -> Result<Self> {
        Ok(Self {
            trace,
            bundled: new_menu(bundled.clone(), page)?,
            published: new_menu(published.clone(), page)?,
        })
    }

    fn both(&mut self) -> [&mut GameMenu; 2] {
        [&mut self.bundled, &mut self.published]
    }

    #[track_caller]
    fn step(&mut self, input: FieldInput) {
        let before = (input != FieldInput::default()).then(|| self.checkpoint());
        let a = &mut self.bundled;
        let b = &mut self.published;
        let (cue, returned) = a.step_traced(input);
        let (actual, published) = b.step_traced(input);
        let page = a.page();
        let tick = a.tick;
        let context = format!("{page:?}, tick {tick}, {input:?}");
        observe!(context; returned => published;);
        for menu in [&mut *a, &mut *b] {
            if let Some(error) = menu.take_failure() {
                panic!("{context}: {error:#}");
            }
        }
        // Check the whole script store, including fields added since the
        // archived replay. Quiet ticks exercise in-flight animations too.
        observe!(context;
            a.script_key() => b.script_key();
            a.script_frame() => b.script_frame();
            cue => actual;
            page => b.page();
            a.main_entries().eq(b.main_entries()), "stock commands changed";
            a.command() => b.command();
            a.ui => b.ui;
        );
        if !b.closed {
            assert_eq!(b.script_key().map(|k| k.as_str()), Some(b.page().screen()));
            let frame = b.script_frame().expect("stock menu frame");
            observe!(format_args!("{context} rendering {frame:?}");
                frame.managed;
                frame.themed();
                frame.commands.is_empty(), "unexpected inline drawing";
                frame.panel.is_none(), "unexpected panel";
            );
        }
        let reference = state::snapshot(a, &returned);
        // The single file list has no native counterpart. Compare the two
        // scripts on every tick and assert its behavior in exercise_field.
        if !matches!(a.page(), Page::Slots(_)) {
            self.trace.record(a, cue, &reference);
        }
        observe!(context; reference => state::snapshot(b, &published););
        if let Some(before) = before {
            self.check_progress(before);
        }
    }

    fn checkpoint(&self) -> Value {
        serde_json::to_value(&self.bundled.checkpoint).unwrap()
    }

    fn check_progress(&self, before: Value) {
        let after = self.checkpoint();
        let page = self.bundled.page();
        observe!(format_args!("checkpoint on {page:?}, tick {}",self.bundled.tick);
            after => serde_json::to_value(&self.published.checkpoint).unwrap();
        );
        if matches!(page, Page::Slots(_)) {
            assert_eq!(before, after, "file browser changed the active checkpoint");
        } else {
            self.trace.record_changes(page, &before, &after);
        }
    }

    fn fork(&self, buttons: &[Button], ticks: usize) -> Self {
        let mut replay = self.clone();
        replay.play(buttons, ticks);
        replay
    }

    fn ui(&self, key: &str, default: i32) -> i32 {
        self.published.ui.get(&format!("menu::{key}"), default)
    }

    fn play(&mut self, buttons: &[Button], wait: usize) {
        let mut samples = menu_fixture::inputs(buttons, wait);
        for input in samples.by_ref().take(buttons.len()) {
            self.step(input);
        }
        // Capture the complete change from transactions that commit at
        // the end of a slide, even if an idle tick closes this screen.
        if wait > 0 {
            let before = self.checkpoint();
            for input in samples {
                if self.bundled.closed {
                    break;
                }
                self.step(input);
            }
            self.check_progress(before);
        }
    }

    fn hold_direction(&mut self, direction: [f32; 2], ticks: usize) {
        for _ in 0..ticks {
            self.step(FieldInput {
                direction,
                ..Default::default()
            });
        }
    }

    // Fork before every input so accepting or leaving a page cannot prevent
    // the remaining controls from being exercised in the same focus state.
    fn probe_controls(&self) {
        for button in [
            Left,
            Right,
            Up,
            Down,
            PreviousPage,
            NextPage,
            Ring,
            Start,
            Menu,
            Accept,
            Cancel,
        ] {
            self.clone().step(menu_fixture::tap(button));
        }
        // The wheel and shoulder buttons resolve to different actions.
        for scroll_pressed in [[true, false], [false, true]] {
            self.clone().step(FieldInput {
                scroll_pressed,
                ..Default::default()
            });
        }
    }

    #[track_caller]
    fn expect(&self, page: Page, key: &str) {
        observe!(format_args!("notice: {:?}",self.bundled.notice);
            self.bundled.page() => page;
            self.published.script_key().map(|k| k.as_str()) => Some(key);
        );
    }

    fn visit(&self, page: Page, key: &str) -> Self {
        let replay = self.open(page);
        replay.expect(page, key);
        replay.probe_controls();
        replay
    }

    fn open(&self, page: Page) -> Self {
        let mut replay = self.clone();
        let index = common::MAIN_ENTRIES
            .iter()
            .position(|&(p, _)| p == page)
            .unwrap();
        for _ in 0..index {
            replay.step(menu_fixture::tap(Right));
        }
        replay.play(&[Accept], 1);
        if matches!(
            page,
            Page::Tech | Page::Status | Page::Equip | Page::ExSkills
        ) {
            replay.expect(Page::Character, "menus/character");
            assert_eq!(common::selected_main_page(&replay.bundled), page);
            replay.probe_controls();
            replay.play(&[Down, Up, Accept], 0);
        }
        replay.play(&[], 28);
        replay
    }

    fn use_item(&self, key: &resonance_content::items::Key) -> Result<Self> {
        let mut replay = self.clone();
        for menu in replay.both() {
            let resources = menu.resources.as_ref().unwrap();
            let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
            party.change_item(&resources.session, key, 1).runtime()?;
            // Select the item through the Recent tab without assuming a
            // particular catalogue order, inventory sort mode or UI handle.
            party.recent_items = vec![key.clone()];
            menu.ui.set("menu::items_state::category", 0);
        }
        let mut items = replay.open(Page::Items);
        items.expect(Page::Items, "menus/items");
        items.play(&[Accept], 28);
        Ok(items)
    }
}

// A stock visit exercises both layouts. The first member edits directional
// and assist slots, while the second edits AI usage on the two-column list.
fn exercise_tech(main: &Replay) {
    use tech::{Focus, TestTech};

    let mut setup = main.clone();
    for menu in setup.both() {
        let party = teach_pair(menu, 3);
        party.settings.battle_controls[..2].copy_from_slice(&[1, 2]);
        party.assign_technique(0, 0, None).unwrap();
        party.assign_technique(0, 4, None).unwrap();
    }
    let mut tech = setup.visit(Page::Tech, "menus/tech");
    observe!(tech.published.tech_focus() => Focus::Shortcuts, tech.published.tech_columns() => 1);
    let frame = tech.published.script_frame().unwrap();
    assert!(frame.paint.is_some());

    let value = |replay: &Replay, field: &str| replay.ui(&format!("tech_state::{field}"), 0);
    run_steps!(|key| tech.step(menu_fixture::tap(key));
        [Accept, Down] tech.published.tech_focus() => Focus::List;
        [] value(&tech, "row") => 1;
    );
    tech.probe_controls();
    let choice = tech.published.selected_technique().unwrap();
    run_steps!(|key| tech.step(menu_fixture::tap(key));
        [Accept] tech.published.tech_focus() => Focus::Shortcuts;
        [] !tech.published.needs_physical_capture();
        [] tech.published.party().members[0].shortcut(0).as_ref() => Some(&choice);
        [Accept] tech.published.selected_technique() => Some(choice);
        [Cancel, Ring] tech.published.party().members[0].shortcut(0) => None;
        [Down, Down, Down, Down, Accept] tech.published.tech_focus() => Focus::AssistCharacter;
    );
    tech.probe_controls();
    run_steps!(|key| tech.step(menu_fixture::tap(key));
        [Right, Accept] tech.published.tech_focus() => Focus::AssistList;
        [] tech.published.tech_columns() => 2;
        [] tech.published.script_frame().unwrap().paint.is_some();
    );
    tech.probe_controls();
    let assist = tech.published.selected_technique().unwrap();
    run_steps!(|key| tech.step(menu_fixture::tap(key));
        [] assist.character => tech.published.party().formation[1];
        [Accept] tech.published.tech_focus() => Focus::Shortcuts;
        [] tech.published.party().members[0].shortcut(4) => Some(assist);
        [NextPage] tech.published.tech_focus() => Focus::List;
        [] tech.published.tech_columns() => 2;
    );
    tech.probe_controls();
    tech.step(menu_fixture::tap(Down));
    assert_eq!(value(&tech, "row"), 2);
    let ai = tech.published.selected_technique().unwrap().technique;
    let enabled = |replay: &Replay| {
        !replay.published.party().members[1]
            .disabled_techniques
            .contains(&ai)
    };
    let before = enabled(&tech);
    run_steps!(|key| tech.step(menu_fixture::tap(key));
        [Menu] enabled(&tech) != before;
        [Menu] enabled(&tech) => before;
        [Cancel] tech.published.tech_focus() => Focus::Character;
    );
    tech.probe_controls();
    run_steps!(|key| tech.step(menu_fixture::tap(key));
        [Menu] value(&tech, "directions_only") => 1;
        [] tech.published.tech_columns() => 1;
        [] value(&tech, "slot") => 0;
    );
    tech.probe_controls();
    run_steps!(|key| tech.step(menu_fixture::tap(key));
        [Up, Accept] value(&tech, "slot") => 3;
        [Accept, Cancel, Up] tech.published.tech_focus() => Focus::Control;
    );
    tech.probe_controls();
    tech.play(&[Left, Cancel], 28);
    tech.expect(Page::Main, "menus/main");
    assert_eq!(tech.published.party().settings.battle_controls[1], 1);
}

fn exercise_field(main: &Replay) {
    main.expect(Page::Main, "menus/main");
    main.probe_controls();
    // Visit every edge of the two-row command grid from its first and last column.
    let grid = main.fork(&[Left, Up, Down, Right, Down, Up], 0);
    assert_eq!(grid.ui("main_state::selected", 0), 0);

    let mut locked = main.clone();
    for menu in locked.both() {
        let progress = menu.checkpoint.as_mut().unwrap().progress_mut();
        menu_fixture::set_story(progress, 0);
        menu.at_save_point = false;
    }
    locked.play(&[Right, Accept], 28);
    locked.expect(Page::Main, "menus/main");
    locked.play(&[Left, Left, Accept], 12);
    locked.play(&[Accept], 32);
    locked.expect(Page::System, "menus/system");

    let mut repeat = main.clone();
    repeat.hold_direction([1., 0.], 40);
    repeat.step(FieldInput {
        pressed_buttons: [Accept, Cancel].into(),
        ..Default::default()
    });
    repeat.play(&[], 14);
    assert!(repeat.published.closed);

    let mut party = main.fork(&[Start, Down, Down], 1);
    party.expect(Page::Party, "menus/party");
    party.probe_controls();
    let cancelled = party.fork(&[Menu, NextPage, Cancel], 0);
    cancelled.expect(Page::Party, "menus/party");
    let formation = &main.published.party().formation;
    observe!("cancel swap";
        cancelled.ui("main_state::swap",-1) => -1;
        &cancelled.published.party().formation => formation;
    );
    party.play(&[Menu, Down, Menu, NextPage, PreviousPage, Cancel], 1);
    assert_ne!(&party.published.party().formation, formation);
    party.expect(Page::Main, "menus/main");

    let mut status = main.visit(Page::Status, "menus/status");
    status.play(&[NextPage, PreviousPage], 0);
    for _ in 0..2 {
        status.play(&[Down, Accept], 16);
        status.expect(Page::Titles, "menus/titles");
        status.probe_controls();
        status.play(&[Down, Up, Cancel], 16);
        status.expect(Page::Status, "menus/status");
    }
    status.play(&[Cancel], 28);
    status.expect(Page::Main, "menus/main");

    exercise_tech(main);

    for (page, key, actions) in [
        (Page::Unison, "menus/unison", &[Accept, Down, Accept][..]),
        (
            Page::Strategy,
            "menus/strategy",
            &[Right, Down, Accept, Down, Accept],
        ),
        (Page::Items, "menus/items", &[Start, Cancel, Right, Accept]),
        (Page::ExSkills, "menus/ex-skill", &[Down, Up, Accept]),
        (
            Page::Equip,
            "menus/equip",
            &[Start, Accept, Down, Up, Accept],
        ),
        (Page::Cooking, "menus/cooking", &[NextPage, Down, Up]),
    ] {
        let mut replay = main.visit(page, key);
        if page == Page::Equip {
            let mut preview = replay.clone();
            run_steps!(|key| preview.step(menu_fixture::tap(key));
                [Ring, Menu, Accept, Down, Menu, Up, Cancel]
                    preview.ui("equip_state::focus", -1) => 1, "equipment slots";
                [] preview.published.party().members[0].equipped(WEAPON)
                    => main.published.party().members[0].equipped(WEAPON);
                [Cancel, Left, Right, Menu, Down, Accept];
            );
        }
        if page == Page::Strategy {
            let focus = |r: &Replay| r.ui("strategy_state::view.focus", -1);
            let mut presets = replay.fork(&[Ring, Right, Left], 12);
            presets.probe_controls();
            let mut editor = presets.fork(&[Ring], 12);
            assert_eq!(focus(&editor), 7, "strategy Rename");
            editor.probe_controls();
            // Cancel selects the keyboard's Cancel command. Confirm it on
            // one branch and move up to save the edited name on the other.
            editor.play(&[Start, Right, Accept, PreviousPage, Cancel], 0);
            let discard = editor.fork(&[Accept], 0);
            editor.play(&[Up, Accept], 0);
            for branch in [discard, editor] {
                assert_eq!(focus(&branch), 3, "strategy Presets");
            }
            presets.play(
                &[
                    Accept, Right, Down, Accept, Down, Cancel, Left, Cancel, Cancel,
                ],
                12,
            );
            assert_eq!(focus(&presets), 0, "strategy Character");
        }
        replay.play(actions, 0);
        assert!(!replay.bundled.needs_physical_capture());
        assert!(!replay.published.needs_physical_capture());
        if page == Page::Equip {
            assert_ne!(
                main.published.party().members[0].equipped(WEAPON),
                replay.published.party().members[0].equipped(WEAPON),
            );
        }
        replay.play(&[], 18);
        for _ in 0..6 {
            if replay.bundled.page() == Page::Main {
                break;
            }
            replay.play(&[Cancel], 28);
        }
        replay.expect(Page::Main, "menus/main");
    }

    let system = main.visit(Page::System, "menus/system");
    for (mode, key, command) in [
        (Mode::Save, "menus/save", Command::Save(0)),
        (Mode::Load, "menus/load", Command::Load(0)),
    ] {
        let mut slots = system.clone();
        if mode == Mode::Load {
            slots.step(menu_fixture::tap(Down));
        }
        slots.play(&[Accept], 32);
        slots.expect(Page::Slots(mode), key);
        for menu in slots.both() {
            assert_eq!(menu.take_command(), Some(Command::ReadSlots));
            let saved = menu_fixture::saved_slot(menu.party(), 120, ["Field", "Chapter one"]);
            menu_fixture::finish_slots(menu, saved);
        }
        slots.probe_controls();
        for (keys, row) in [(&[Left, Right][..], 6), (&[Left], 0)] {
            slots.play(keys, 0);
            let ui = &slots.published.ui;
            observe!(format_args!("{mode:?}, {keys:?}");
                ui.value("menu::slots_state::row") => Some(row);
                ui.value("menu::slots_state::first") => Some(row);
            );
        }
        let mut held = slots.clone();
        held.hold_direction([0., -1.], 40);
        held.play(&[], 1);
        assert!(
            held.ui("slots_state::row", 0) > 1,
            "held direction did not repeat"
        );
        slots.play(&[NextPage, PreviousPage, Accept], 12);
        let answer = |r: &Replay| r.ui("slots_state::answer", -1);
        assert_eq!(
            answer(&slots),
            i32::from(mode == Mode::Load),
            "overwrite defaults to No and loading defaults to Yes"
        );
        let mut recovered = slots.published.clone();
        recovered.recover_render_failure();
        assert_eq!(recovered.page(), Page::Main);
        assert_eq!(recovered.ui.get("menu::slots_state::answer", -1), -1);
        slots.probe_controls();
        let dismissed = slots.fork(&[Up, Down, Cancel], 12);
        observe!(answer(&dismissed) => -1, dismissed.published.command().is_none());
        slots.play(&[Up, Accept], 0);
        for menu in slots.both() {
            assert_eq!(menu.take_command(), Some(command));
            menu.finish(Some("Done".into()));
        }
        // Keep the notice fade at the same tick when returning to Main.
        slots.play(&[Accept], 1);
        slots.play(&[Cancel], 28);
        slots.expect(Page::Main, "menus/main");
    }
}

#[test]
fn bundled_and_published_stock_screens_match_native_trace() -> Result<()> {
    let (root, library) = menu_fixture::library_with(|_| Ok(()))?;
    let bundled = bundled_resources(&library)?;
    let layer = common::published_menus()?;
    let composed = Library::open_paths(root.path(), &[layer.path().to_owned()])?;
    let published = common::menu_resources(scripted_files(composed.metadata_snapshot()?)?)?;
    check_published_programs(published.scripts.as_ref().unwrap());
    let trace = Trace::default();
    let mut main = Replay::new(&bundled, &published, Page::Main, &trace)?;
    main.play(&[], 12);
    exercise_field(&main);

    let mut grade = Replay::new(&bundled, &published, Page::GradeShop, &trace)?;
    for menu in grade.both() {
        let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
        party.new_game_plus.cleared = true;
        party.grade_hundredths = 1_000;
    }
    grade.play(&[], 1);
    grade.expect(Page::GradeShop, "menus/grade-shop");
    grade.probe_controls();
    grade.play(
        &[Down, Accept, Start, Accept, Up, Cancel, Accept, Up, Accept],
        0,
    );
    assert!(grade.published.closed);
    assert!(grade.published.party().grade_hundredths < 1_000);
    trace.assert_matches(include_str!("../fixtures/menu-replay.sha256"));
    Ok(())
}

#[test]
#[ignore = "requires unmodified imported Steam library (RESONANCE_TEST_ASSETS)"]
fn imported_stock_screens_match_native_trace_including_item_subpages() -> Result<()> {
    let resources = common::menu_resources(common::gameplay(&common::library(), true)?)?;
    // Compare bundled programs to the actual imported scripts on identical data.
    let mut bundled = resources.clone();
    Arc::make_mut(&mut bundled).scripts = Some(menu::script::Catalog::stock()?);
    let published = resources.clone();
    check_published_programs(published.scripts.as_ref().unwrap());
    let trace = Trace::default();
    let mut main = Replay::new(&bundled, &published, Page::Main, &trace)?;
    let files = &resources.files;
    let figurines = files.catalogue::<resonance_content::figurine::Figurine>()?;
    let monsters = resources
        .session
        .rules
        .presentation
        .monsters
        .as_ref()
        .context("missing monster book")?;
    for menu in main.both() {
        let progress = menu.checkpoint.as_mut().unwrap().progress_mut();
        menu_fixture::learn_manual(progress, files)?;
        let party = &mut progress.party;
        party.members[0].hp = 1;
        party
            .figurines
            .extend(figurines.iter().take(3).map(|(k, _)| k.clone()));
        for key in monsters.records.keys().take(3) {
            party.monsters.insert(key.clone(), Default::default());
        }
        for id in 0..3 {
            progress.event_records.insert(id, menu_fixture::record(0));
        }
    }
    main.play(&[], 12);
    exercise_field(&main);

    let mut synopsis = main.visit(Page::Synopsis, "menus/synopsis");
    synopsis.play(&[Down, Accept], 16);
    assert_ne!(synopsis.ui("synopsis_state::view.reading", 0), 0);
    synopsis.probe_controls();
    synopsis.play(&[Down], 6);
    synopsis.play(&[Cancel], 16);
    synopsis.play(&[Cancel], 28);
    synopsis.expect(Page::Main, "menus/main");

    let mut customize = main.open(Page::System);
    customize.play(&[Up, Accept], 40);
    customize.expect(Page::Customize, "menus/customize");
    customize.probe_controls();
    customize.play(&[Down, Right, Left, Up, Cancel], 28);

    let mut gel = main.use_item(&resonance_content::items::Key::new("items/apple-gel")?)?;
    gel.probe_controls();
    gel.play(&[Accept], 16);
    assert!(gel.published.party().members[0].hp > 1);
    for (view, page, screen) in [
        (CollectorsBook, Page::Collection, "menus/collection"),
        (MonsterList, Page::Monsters, "menus/monsters"),
        (FigurineBook, Page::Figurines, "menus/figurines"),
        (TrainingManual, Page::Manual, "menus/manual"),
        (SylvarantMap, Page::WorldMap, "menus/world-map"),
        (TetheallaMap, Page::WorldMap, "menus/world-map"),
        (NameEditor, Page::Rename, "menus/rename"),
    ] {
        let (key, _) = resources
            .session
            .rules
            .items
            .iter()
            .find(|(_, item)| item.view == Some(view))
            .with_context(|| format!("missing {view:?}"))?;
        let mut replay = main.use_item(key)?;
        if view == NameEditor {
            replay.play(&[Accept], 28);
        }
        replay.expect(page, screen);
        replay.probe_controls();
        if page == Page::Rename {
            replay.play(&[Accept, Right, Accept, Cancel, Up, Accept], 28);
            assert_ne!(
                replay.published.character_name(0),
                main.published.character_name(0)
            );
        } else {
            if page == Page::Manual {
                replay.step(menu_fixture::tap(Accept));
                let frame = replay.published.script_frame().unwrap();
                assert_eq!(
                    frame.instance_value("menu::manual_state::view.reading"),
                    Some(1)
                );
                replay.probe_controls();
            }
            replay.play(&[Down, Right, NextPage, PreviousPage], 0);
            replay.step(FieldInput {
                preview_direction: [1., -1.],
                ..Default::default()
            });
            replay.play(&[], 18);
            if matches!(page, Page::Collection | Page::Manual) {
                replay.step(menu_fixture::tap(Cancel));
            }
            replay.play(&[Cancel], 28);
        }
        replay.expect(Page::Items, "menus/items");
    }
    trace.assert_matches(include_str!("../fixtures/menu-replay-steam.sha256"));
    Ok(())
}
