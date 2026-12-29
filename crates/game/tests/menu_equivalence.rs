//! Replay identical inputs against the bundled programs and a published stock
//! layer. The frozen per-screen digests come from the retired Rust controllers,
//! so a shared regression in both script paths still fails this test.

#[path = "common/archive/mod.rs"]
mod archive;
mod common;
#[path = "common/menu_fixture.rs"]
mod fixture;
#[path = "common/tech.rs"]
mod tech;

use anyhow::{Context, Result};
use resonance_content::{
    diagnostics::Diagnostics, library::Library, menu_data::ItemView, preparation, prepared::Files,
};
use resonance_events::{
    EventRecord, SavedProgress,
    input::Button::{self, *},
    party::Party,
};
use resonance_game::{
    Checkpoint,
    field::{FieldCheckpoint, FieldInput},
    menu::{self, Command, Menu as GameMenu, Mode, Page, Resources, Slot},
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{cell::RefCell, collections::BTreeMap, fmt::Write, sync::Arc};
use symphonia_constants::{EquipmentSlot, GlobalId};
use symphonia_script::{Op, scenario::known_global_address};

const WEAPON: usize = EquipmentSlot::Weapon.index();

// Check the linked programs, including calls inside shared menu libraries and
// branches that require imported game data to execute.
fn check_published_programs(catalog: &menu::script::Catalog) {
    let mut pages = 0;
    for (key, program) in &catalog.programs {
        let module = program.authored().expect("authored menu");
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
            calls("game::page::paint") && catalog.paints.contains_key(key),
            "{key} has no paint program"
        );
        pages += 1;
    }
    assert_eq!(pages, 24);
}

fn new_menu(resources: Arc<Resources>, page: Page) -> Result<GameMenu> {
    let mut party = Party::new(&resources.session, Default::default())?;
    party.formation = party
        .members
        .iter()
        .take(8)
        .map(|m| m.character.clone())
        .collect();
    party
        .change_item(
            &resources.session,
            &resources.data.ex_skills.gem_items[0],
            1,
        )
        .map_err(anyhow::Error::msg)?;
    let first = &party.members[0];
    let (weapon, _) = resources
        .session
        .items
        .iter()
        .find(|(key, item)| {
            item.fits_slot(&first.character, WEAPON) && Some(*key) != first.equipped(WEAPON)
        })
        .context("missing alternate weapon")?;
    party
        .change_item(&resources.session, weapon, 1)
        .map_err(anyhow::Error::msg)?;
    let mut progress = SavedProgress::new(party);
    progress.script_globals[usize::from(known_global_address(GlobalId::Story) / 4)] =
        menu::unison::UNLOCK_STORY;
    let checkpoint = Checkpoint::Field(FieldCheckpoint {
        allow_incomplete_scripts: false,
        new_game_plus: false,
        field: resources.session.initial.start_field.clone(),
        position: [0.; 3],
        heading: 0.,
        camera: None,
        played_ticks: 0,
        progress,
    });
    let mut menu = GameMenu::new(page, Some(checkpoint), true);
    menu.resources = Some(resources);
    menu.begin_opening();
    Ok(menu)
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
                "native replay diverged on {page}"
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
    history: [archive::History; 2],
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
            history: Default::default(),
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
        assert_eq!(returned, published, "returned screens on tick {}", a.tick);
        for (history, screens) in self.history.iter_mut().zip([returned, published]) {
            for screen in screens {
                history.observe(&screen);
            }
        }
        for menu in [&mut *a, &mut *b] {
            if let Some(error) = menu.take_failure() {
                panic!(
                    "{:?}, tick {}, {input:?}: {error:#}",
                    menu.page(),
                    menu.tick
                );
            }
        }
        assert_eq!(a.script_key(), b.script_key(), "tick {}, {input:?}", a.tick);
        assert_eq!(
            a.script_frame(),
            b.script_frame(),
            "{:?}, tick {}, {input:?}",
            a.page(),
            a.tick
        );
        assert_eq!(
            cue,
            actual,
            "cue on {:?}, tick {}, {input:?}",
            a.page(),
            a.tick
        );
        assert_eq!(a.page(), b.page(), "tick {}, {input:?}", a.tick);
        assert!(
            a.main_entries().eq(b.main_entries()),
            "stock commands changed"
        );
        if !b.closed {
            assert_eq!(b.script_key().map(|k| k.as_str()), Some(b.page().screen()));
            let frame = b.script_frame().expect("stock menu frame");
            assert!(
                frame.managed
                    && frame.themed()
                    && frame.commands.is_empty()
                    && frame.panel.is_none(),
                "{:?} changed rendering on tick {}: {frame:?}",
                b.page(),
                b.tick
            );
        }
        assert_eq!(a.command(), b.command());
        // Check the whole script store, including fields added since the
        // archived replay. Quiet ticks exercise in-flight animations too.
        assert_eq!(a.ui, b.ui, "{:?}, tick {}, {input:?}", a.page(), a.tick);
        let reference = archive::snapshot(a, &mut self.history[0]);
        // The single file list has no native counterpart. Compare the two
        // scripts on every tick and assert its behavior in exercise_field.
        if !matches!(a.page(), Page::Slots(_)) {
            self.trace.record(a, cue, &reference);
        }
        assert_eq!(
            reference,
            archive::snapshot(b, &mut self.history[1]),
            "{:?}, tick {}, {input:?}",
            a.page(),
            a.tick
        );
        if let Some(before) = before {
            self.check_progress(before);
        }
    }

    fn checkpoint(&self) -> Value {
        serde_json::to_value(&self.bundled.checkpoint).unwrap()
    }

    fn check_progress(&self, before: Value) {
        let after = self.checkpoint();
        assert_eq!(
            after,
            serde_json::to_value(&self.published.checkpoint).unwrap(),
            "checkpoint on {:?}, tick {}",
            self.bundled.page(),
            self.bundled.tick
        );
        if matches!(self.bundled.page(), Page::Slots(_)) {
            assert_eq!(before, after, "file browser changed the active checkpoint");
        } else {
            self.trace
                .record_changes(self.bundled.page(), &before, &after);
        }
    }

    fn press(&mut self, buttons: &[Button]) {
        for &button in buttons {
            self.step(FieldInput {
                pressed_buttons: [button].into(),
                ..Default::default()
            });
        }
    }

    fn press_and_wait(&mut self, buttons: &[Button], ticks: usize) {
        self.press(buttons);
        self.wait(ticks);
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
            self.clone().press(&[button]);
        }
        // The wheel and shoulder buttons resolve to different actions.
        for scroll_pressed in [[true, false], [false, true]] {
            self.clone().step(FieldInput {
                scroll_pressed,
                ..Default::default()
            });
        }
    }

    fn wait(&mut self, ticks: usize) {
        // Include transactions that commit at the end of a transition.
        let before = self.checkpoint();
        for _ in 0..ticks {
            if self.bundled.closed {
                break;
            }
            self.step(Default::default());
        }
        self.check_progress(before);
    }

    #[track_caller]
    fn expect(&self, page: Page, key: &str) {
        assert_eq!(
            self.bundled.page(),
            page,
            "notice: {:?}",
            self.bundled.notice
        );
        assert_eq!(self.published.script_key().map(|k| k.as_str()), Some(key));
    }

    fn open(&self, page: Page) -> Self {
        let mut replay = self.clone();
        let index = common::MAIN_ENTRIES
            .iter()
            .position(|&(p, _)| p == page)
            .unwrap();
        for _ in 0..index {
            replay.press(&[Right]);
        }
        replay.press_and_wait(&[Accept], 1);
        if matches!(
            page,
            Page::Tech | Page::Status | Page::Equip | Page::ExSkills
        ) {
            replay.expect(Page::Character, "menus/character");
            assert_eq!(common::selected_main_page(&replay.bundled), page);
            replay.probe_controls();
            replay.press(&[Down, Up, Accept]);
        }
        replay.wait(28);
        replay
    }

    fn use_item(&self, key: &resonance_content::items::Key) -> Result<Self> {
        let mut replay = self.clone();
        for menu in replay.both() {
            let resources = menu.resources.as_ref().unwrap();
            let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
            party
                .change_item(&resources.session, key, 1)
                .map_err(anyhow::Error::msg)?;
            // Select the item through the Recent tab without assuming a
            // particular catalogue order, inventory sort mode or UI handle.
            party.recent_items = vec![key.clone()];
            menu.ui.set("menu::items_state::category", 0);
        }
        let mut items = replay.open(Page::Items);
        items.expect(Page::Items, "menus/items");
        items.press_and_wait(&[Accept], 28);
        Ok(items)
    }
}

// A stock visit exercises both layouts. The first member edits directional
// and assist slots, while the second edits AI usage on the two-column list.
fn exercise_tech(main: &Replay) {
    use tech::{Focus, TestTech};

    let mut setup = main.clone();
    for menu in setup.both() {
        let session = &menu.resources.as_ref().unwrap().session;
        let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
        party.settings.battle_controls[..2].copy_from_slice(&[1, 2]);
        for member in &mut party.members[..2] {
            member.techniques.extend(
                session.characters[&member.character]
                    .allowed_techniques
                    .iter()
                    .take(3)
                    .cloned(),
            );
        }
        party.assign_technique(0, 0, None).unwrap();
        party.assign_technique(0, 4, None).unwrap();
    }
    let mut tech = setup.open(Page::Tech);
    tech.expect(Page::Tech, "menus/tech");
    assert_eq!(tech.published.tech_focus(), Focus::Shortcuts);
    assert_eq!(tech.published.tech_columns(), 1);
    let frame = tech.published.script_frame().unwrap();
    assert!(frame.paint.is_some());
    tech.probe_controls();

    tech.press(&[Accept, Down]);
    assert_eq!(tech.published.tech_focus(), Focus::List);
    assert_eq!(tech.published.ui.get("menu::tech_state::row", 0), 1);
    tech.probe_controls();
    let choice = tech.published.selected_technique().unwrap();
    tech.press(&[Accept]);
    assert_eq!(tech.published.tech_focus(), Focus::Shortcuts);
    assert!(!tech.published.needs_physical_capture());
    assert_eq!(
        tech.published.party().members[0].shortcut(0).as_ref(),
        Some(&choice)
    );
    tech.press(&[Accept]);
    assert_eq!(tech.published.selected_technique(), Some(choice));
    tech.press(&[Cancel, Ring]);
    assert_eq!(tech.published.party().members[0].shortcut(0), None);

    tech.press(&[Down, Down, Down, Down, Accept]);
    assert_eq!(tech.published.tech_focus(), Focus::AssistCharacter);
    tech.probe_controls();
    tech.press(&[Right, Accept]);
    assert_eq!(tech.published.tech_focus(), Focus::AssistList);
    assert_eq!(tech.published.tech_columns(), 2);
    assert!(tech.published.script_frame().unwrap().paint.is_some());
    tech.probe_controls();
    let assist = tech.published.selected_technique().unwrap();
    assert_eq!(assist.character, tech.published.party().formation[1]);
    tech.press(&[Accept]);
    assert_eq!(tech.published.tech_focus(), Focus::Shortcuts);
    assert_eq!(tech.published.party().members[0].shortcut(4), Some(assist));

    tech.press(&[NextPage]);
    assert_eq!(tech.published.tech_focus(), Focus::List);
    assert_eq!(tech.published.tech_columns(), 2);
    tech.probe_controls();
    tech.press(&[Down]);
    assert_eq!(tech.published.ui.get("menu::tech_state::row", 0), 2);
    let ai = tech.published.selected_technique().unwrap().technique;
    let enabled = |replay: &Replay| {
        !replay.published.party().members[1]
            .disabled_techniques
            .contains(&ai)
    };
    let before = enabled(&tech);
    tech.press(&[Menu]);
    assert_ne!(enabled(&tech), before);
    tech.press(&[Menu]);
    assert_eq!(enabled(&tech), before);

    tech.press(&[Cancel]);
    assert_eq!(tech.published.tech_focus(), Focus::Character);
    tech.probe_controls();
    tech.press(&[Menu]);
    let ui = &tech.published.ui;
    assert_eq!(ui.get("menu::tech_state::directions_only", 0), 1);
    assert_eq!(tech.published.tech_columns(), 1);
    assert_eq!(ui.get("menu::tech_state::slot", 0), 0);
    tech.probe_controls();
    tech.press(&[Up, Accept]);
    assert_eq!(tech.published.ui.get("menu::tech_state::slot", 0), 3);
    tech.press(&[Accept, Cancel, Up]);
    assert_eq!(tech.published.tech_focus(), Focus::Control);
    tech.probe_controls();
    tech.press_and_wait(&[Left, Cancel], 28);
    tech.expect(Page::Main, "menus/main");
    assert_eq!(tech.published.party().settings.battle_controls[1], 1);
}

fn exercise_field(main: &Replay) {
    main.expect(Page::Main, "menus/main");
    main.probe_controls();
    // Visit every edge of the two-row command grid from its first and last column.
    let mut grid = main.clone();
    grid.press(&[Left, Up, Down, Right, Down, Up]);
    assert_eq!(grid.published.ui.get("menu::main_state::selected", 0), 0);

    let mut locked = main.clone();
    for menu in locked.both() {
        let progress = menu.checkpoint.as_mut().unwrap().progress_mut();
        progress.script_globals[usize::from(known_global_address(GlobalId::Story) / 4)] = 0;
        menu.at_save_point = false;
    }
    locked.press_and_wait(&[Right, Accept], 28);
    locked.expect(Page::Main, "menus/main");
    locked.press_and_wait(&[Left, Left, Accept], 12);
    locked.press_and_wait(&[Accept], 32);
    locked.expect(Page::System, "menus/system");

    let mut repeat = main.clone();
    repeat.hold_direction([1., 0.], 40);
    repeat.step(FieldInput {
        pressed_buttons: [Accept, Cancel].into(),
        ..Default::default()
    });
    repeat.wait(14);
    assert!(repeat.published.closed);

    let mut party = main.clone();
    party.press_and_wait(&[Start, Down, Down], 1);
    party.expect(Page::Party, "menus/party");
    party.probe_controls();
    let mut cancelled = party.clone();
    cancelled.press(&[Menu, NextPage, Cancel]);
    cancelled.expect(Page::Party, "menus/party");
    assert_eq!(cancelled.published.ui.get("menu::main_state::swap", -1), -1);
    assert_eq!(
        cancelled.published.party().formation,
        main.published.party().formation
    );
    party.press_and_wait(&[Menu, Down, Menu, NextPage, PreviousPage, Cancel], 1);
    assert_ne!(
        party.published.party().formation,
        main.published.party().formation
    );
    party.expect(Page::Main, "menus/main");

    let mut status = main.open(Page::Status);
    status.expect(Page::Status, "menus/status");
    status.probe_controls();
    status.press(&[NextPage, PreviousPage]);
    for _ in 0..2 {
        status.press_and_wait(&[Down, Accept], 16);
        status.expect(Page::Titles, "menus/titles");
        status.probe_controls();
        status.press_and_wait(&[Down, Up, Cancel], 16);
        status.expect(Page::Status, "menus/status");
    }
    status.press_and_wait(&[Cancel], 28);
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
        let mut replay = main.open(page);
        replay.expect(page, key);
        replay.probe_controls();
        if page == Page::Equip {
            let mut preview = replay.clone();
            preview.press(&[Ring, Menu, Accept, Down, Menu, Up, Cancel]);
            assert_eq!(
                preview.published.ui.get("menu::equip_state::focus", -1),
                1,
                "equipment slots"
            );
            assert_eq!(
                preview.published.party().members[0].equipped(WEAPON),
                main.published.party().members[0].equipped(WEAPON),
            );
            preview.press(&[Cancel, Left, Right, Menu, Down, Accept]);
        }
        if page == Page::Strategy {
            let focus = |replay: &Replay| {
                replay
                    .published
                    .ui
                    .get("menu::strategy_state::view.focus", -1)
            };
            let mut presets = replay.clone();
            presets.press_and_wait(&[Ring, Right, Left], 12);
            presets.probe_controls();
            let mut editor = presets.clone();
            editor.press_and_wait(&[Ring], 12);
            assert_eq!(focus(&editor), 7, "strategy Rename");
            editor.probe_controls();
            // Cancel selects the keyboard's Cancel command. Confirm it on
            // one branch and move up to save the edited name on the other.
            editor.press(&[Start, Right, Accept, PreviousPage, Cancel]);
            let mut discard = editor.clone();
            discard.press(&[Accept]);
            editor.press(&[Up, Accept]);
            for branch in [discard, editor] {
                assert_eq!(focus(&branch), 3, "strategy Presets");
            }
            presets.press_and_wait(
                &[
                    Accept, Right, Down, Accept, Down, Cancel, Left, Cancel, Cancel,
                ],
                12,
            );
            assert_eq!(focus(&presets), 0, "strategy Character");
        }
        replay.press(actions);
        assert!(!replay.bundled.needs_physical_capture());
        assert!(!replay.published.needs_physical_capture());
        if page == Page::Equip {
            assert_ne!(
                main.published.party().members[0].equipped(WEAPON),
                replay.published.party().members[0].equipped(WEAPON),
            );
        }
        replay.wait(18);
        for _ in 0..6 {
            if replay.bundled.page() == Page::Main {
                break;
            }
            replay.press_and_wait(&[Cancel], 28);
        }
        replay.expect(Page::Main, "menus/main");
    }

    let system = main.open(Page::System);
    system.expect(Page::System, "menus/system");
    system.probe_controls();
    for (mode, key, command) in [
        (Mode::Save, "menus/save", Command::Save(0)),
        (Mode::Load, "menus/load", Command::Load(0)),
    ] {
        let mut slots = system.clone();
        if mode == Mode::Load {
            slots.press(&[Down]);
        }
        slots.press_and_wait(&[Accept], 32);
        slots.expect(Page::Slots(mode), key);
        for menu in slots.both() {
            assert_eq!(menu.take_command(), Some(Command::ReadSlots));
            let mut directory = menu::SlotDirectory::default();
            directory.insert(
                0,
                Slot::Saved {
                    location: "Field".into(),
                    saved_at: None,
                    synopsis: "Chapter one".into(),
                    screenshot: None,
                    played_ticks: 120,
                    party: menu.party().clone().into(),
                },
            );
            menu.slots = Some(directory.into());
            menu.finish(None);
        }
        slots.probe_controls();
        slots.press(&[Left, Right]);
        assert_eq!(slots.published.ui.value("menu::slots_state::row"), Some(6));
        assert_eq!(
            slots.published.ui.value("menu::slots_state::first"),
            Some(6)
        );
        slots.press(&[Left]);
        assert_eq!(slots.published.ui.value("menu::slots_state::row"), Some(0));
        assert_eq!(
            slots.published.ui.value("menu::slots_state::first"),
            Some(0)
        );
        let mut held = slots.clone();
        held.hold_direction([0., -1.], 40);
        held.wait(1);
        assert!(
            held.published.ui.get("menu::slots_state::row", 0) > 1,
            "held direction did not repeat"
        );
        slots.press_and_wait(&[NextPage, PreviousPage, Accept], 12);
        assert_eq!(
            slots.published.ui.get("menu::slots_state::answer", -1),
            i32::from(mode == Mode::Load),
            "overwrite defaults to No and loading defaults to Yes"
        );
        let mut recovered = slots.published.clone();
        recovered.recover_render_failure();
        assert_eq!(recovered.page(), Page::Main);
        assert_eq!(recovered.ui.get("menu::slots_state::answer", -1), -1);
        slots.probe_controls();
        let mut dismissed = slots.clone();
        dismissed.press_and_wait(&[Up, Down, Cancel], 12);
        assert_eq!(
            dismissed.published.ui.get("menu::slots_state::answer", -1),
            -1
        );
        assert!(dismissed.published.command().is_none());
        slots.press(&[Up, Accept]);
        for menu in slots.both() {
            assert_eq!(menu.take_command(), Some(command));
            menu.finish(Some("Done".into()));
        }
        // Keep the notice fade at the same tick when returning to Main.
        slots.press_and_wait(&[Accept], 1);
        slots.press_and_wait(&[Cancel], 28);
        slots.expect(Page::Main, "menus/main");
    }
}

#[test]
fn bundled_and_published_stock_screens_match_native_trace() -> Result<()> {
    let (root, library) = fixture::library_with(|_| Ok(()))?;
    let bundled = common::menu_resources_with_catalog(
        (*fixture::files(&library)?).clone(),
        menu::script::Catalog::stock()?,
    )?;
    let layer = common::published_menus()?;
    let composed = Library::open_paths(root.path(), &[layer.path().to_owned()])?;
    let mut snapshot = composed.metadata_snapshot()?;
    preparation::scripts(&mut snapshot, &|| false)?;
    let published = common::menu_resources(Files::from_snapshot(
        snapshot,
        || false,
        // The headless fixture deliberately omits optional media records.
        Diagnostics::new(false),
    )?)?;
    check_published_programs(published.scripts.as_ref().unwrap());
    let trace = Trace::default();
    let mut main = Replay::new(&bundled, &published, Page::Main, &trace)?;
    main.wait(12);
    exercise_field(&main);

    let mut grade = Replay::new(&bundled, &published, Page::GradeShop, &trace)?;
    for menu in grade.both() {
        let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
        party.new_game_plus.cleared = true;
        party.grade_hundredths = 1_000;
    }
    grade.wait(1);
    grade.expect(Page::GradeShop, "menus/grade-shop");
    grade.probe_controls();
    grade.press(&[Down, Accept, Start, Accept, Up, Cancel, Accept, Up, Accept]);
    assert!(grade.published.closed);
    assert!(grade.published.party().grade_hundredths < 1_000);
    trace.assert_matches(include_str!("fixtures/menu-native.sha256"));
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
    let figurines = resources
        .files
        .catalogue::<resonance_content::figurine::Figurine>()?;
    let monsters = resources
        .data
        .presentation
        .monsters
        .as_ref()
        .context("missing monster book")?;
    for menu in main.both() {
        let progress = menu.checkpoint.as_mut().unwrap().progress_mut();
        progress.party.members[0].hp = 1;
        let manual = resources
            .files
            .document::<resonance_content::menu_data::TrainingManual>(
                resonance_content::menu_data::MANUAL_PATH,
            )?;
        for chapter in &manual.chapters {
            progress
                .event_flags
                .extend(chapter.topics.iter().map(|t| t.learned_flag));
        }
        progress
            .party
            .figurines
            .extend(figurines.iter().take(3).map(|(k, _)| k.clone()));
        for key in monsters.records.keys().take(3) {
            progress
                .party
                .monsters
                .insert(key.clone(), Default::default());
        }
        for id in 0..3 {
            progress.event_records.insert(
                id,
                EventRecord {
                    value: 1,
                    extra: 0,
                    tick: 0,
                    level: None,
                    recorded_at: None,
                },
            );
        }
    }
    main.wait(12);
    exercise_field(&main);

    let mut synopsis = main.open(Page::Synopsis);
    synopsis.expect(Page::Synopsis, "menus/synopsis");
    synopsis.probe_controls();
    synopsis.press_and_wait(&[Down, Accept], 16);
    assert!(
        synopsis
            .published
            .ui
            .get("menu::synopsis_state::view.reading", 0)
            != 0
    );
    synopsis.probe_controls();
    synopsis.press_and_wait(&[Down], 6);
    synopsis.press_and_wait(&[Cancel], 16);
    synopsis.press_and_wait(&[Cancel], 28);
    synopsis.expect(Page::Main, "menus/main");

    let mut customize = main.open(Page::System);
    customize.press_and_wait(&[Up, Accept], 40);
    customize.expect(Page::Customize, "menus/customize");
    customize.probe_controls();
    customize.press_and_wait(&[Down, Right, Left, Up, Cancel], 28);

    let mut gel = main.use_item(&resonance_content::items::Key::new("items/apple-gel")?)?;
    gel.probe_controls();
    gel.press_and_wait(&[Accept], 16);
    assert!(gel.published.party().members[0].hp > 1);
    for (view, page, screen) in [
        (
            ItemView::CollectorsBook,
            Page::Collection,
            "menus/collection",
        ),
        (ItemView::MonsterList, Page::Monsters, "menus/monsters"),
        (ItemView::FigurineBook, Page::Figurines, "menus/figurines"),
        (ItemView::TrainingManual, Page::Manual, "menus/manual"),
        (ItemView::SylvarantMap, Page::WorldMap, "menus/world-map"),
        (ItemView::TetheallaMap, Page::WorldMap, "menus/world-map"),
        (ItemView::NameEditor, Page::Rename, "menus/rename"),
    ] {
        let (key, _) = resources
            .data
            .items
            .iter()
            .find(|(_, item)| item.view == Some(view))
            .with_context(|| format!("missing {view:?}"))?;
        let mut replay = main.use_item(key)?;
        if view == ItemView::NameEditor {
            replay.press_and_wait(&[Accept], 28);
        }
        replay.expect(page, screen);
        replay.probe_controls();
        if page == Page::Rename {
            replay.press_and_wait(&[Accept, Right, Accept, Cancel, Up, Accept], 28);
            assert_ne!(
                replay.published.character_name(0),
                main.published.character_name(0)
            );
        } else {
            if page == Page::Manual {
                replay.press(&[Accept]);
                assert_eq!(
                    replay
                        .published
                        .script_frame()
                        .unwrap()
                        .instance_value("menu::manual_state::view.reading"),
                    Some(1)
                );
                replay.probe_controls();
            }
            replay.press(&[Down, Right, NextPage, PreviousPage]);
            replay.step(FieldInput {
                preview_direction: [1., -1.],
                ..Default::default()
            });
            replay.wait(18);
            if matches!(page, Page::Collection | Page::Manual) {
                replay.press(&[Cancel]);
            }
            replay.press_and_wait(&[Cancel], 28);
        }
        replay.expect(Page::Items, "menus/items");
    }
    trace.assert_matches(include_str!("fixtures/menu-native-steam.sha256"));
    Ok(())
}
