//! Menu fixtures shared by the controller, field and renderer tests.
#![allow(dead_code)] // Each target uses a subset of the scenario steps.
#[path = "menu_party.rs"]
mod party;
pub use party::*;
use resonance_content::{menu_data::MenuData, session::SessionData};
use resonance_events::{SavedProgress, input::Button, party::Party};
use resonance_game::{
    Checkpoint,
    field::{FieldCheckpoint, FieldInput},
    menu::{Menu, Page, Resources, Slot, SlotDirectory, script::Catalog},
};
use std::sync::Arc;

pub fn formation(session: &SessionData, count: usize) -> anyhow::Result<Party> {
    let mut party = Party::new(session, Default::default())?;
    party.formation = party
        .members
        .iter()
        .take(count)
        .map(|m| m.character.clone())
        .collect();
    Ok(party)
}

pub fn set_story(progress: &mut SavedProgress, story: i32) {
    let address =
        symphonia_script::scenario::known_global_address(symphonia_constants::GlobalId::Story);
    progress.script_globals[usize::from(address / 4)] = story;
}

pub fn learn_manual(
    progress: &mut SavedProgress,
    files: &resonance_content::prepared::Files,
) -> anyhow::Result<()> {
    use resonance_content::menu_data::{MANUAL_PATH, TrainingManual};
    let manual = files.document::<TrainingManual>(MANUAL_PATH)?;
    for chapter in &manual.chapters {
        progress
            .event_flags
            .extend(chapter.topics.iter().map(|topic| topic.learned_flag));
    }
    Ok(())
}

pub fn record(tick: u32) -> resonance_events::EventRecord {
    resonance_events::EventRecord {
        value: 1,
        extra: 0,
        tick,
        level: None,
        recorded_at: None,
    }
}

pub fn saved_slot(party: &Party, played_ticks: u64, [location, synopsis]: [&str; 2]) -> Slot {
    Slot::Saved {
        location: location.into(),
        saved_at: None,
        synopsis: synopsis.into(),
        screenshot: None,
        played_ticks,
        party: party.clone().into(),
    }
}

pub fn finish_slots(menu: &mut Menu, slot: Slot) {
    let mut directory = SlotDirectory::default();
    directory.insert(0, slot);
    menu.slots = Some(directory.into());
    menu.finish(None);
}

pub fn rules_mut(session: &mut Arc<SessionData>) -> &mut MenuData {
    Arc::make_mut(&mut Arc::make_mut(session).rules)
}

pub fn menu_rules_mut(menu: &mut Menu) -> &mut MenuData {
    rules_mut(&mut Arc::make_mut(menu.resources.as_mut().unwrap()).session)
}

/// Jump the script cursor while keeping its nine-row window aligned.
pub fn customize_row(menu: &mut Menu, row: usize) {
    menu.ui
        .set_instance("menu::customize_state::row", row as i32);
    menu.ui
        .set_instance("menu::customize_state::first", row.saturating_sub(8) as i32);
}

pub fn field_menu(page: Page, session: Arc<SessionData>, party: Party) -> Menu {
    with_scripts(page, (session, party), Some(Catalog::stock().unwrap()))
}

/// Both unit and integration scenarios start from the same complete checkpoint.
/// A caller exercising lazy admission can omit the script catalogue.
pub fn with_scripts(
    page: Page,
    (session, party): (Arc<SessionData>, Party),
    scripts: Option<Arc<Catalog>>,
) -> Menu {
    let resources = Resources::prepared(Default::default(), session, scripts);
    from_checkpoint(resources, page, SavedProgress::new(party), false)
}

pub fn from_checkpoint(
    resources: Arc<Resources>,
    page: Page,
    progress: SavedProgress,
    at_save_point: bool,
) -> Menu {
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
    let mut menu = Menu::new(page, Some(checkpoint), at_save_point);
    menu.resources = Some(resources);
    menu
}

/// Text commands in submission order, including repeated labels.
pub fn text(menu: &Menu) -> Vec<&str> {
    use resonance_game::menu::script::Draw;
    menu.script_frame()
        .unwrap()
        .commands
        .iter()
        .filter_map(|draw| match draw {
            Draw::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

pub use resonance_game::field::tap;

/// A tap consumes a simulation tick. Only the trailing idle samples
/// can advance a slide or confirmation without adding a new input.
pub fn inputs(buttons: &[Button], wait: usize) -> impl Iterator<Item = FieldInput> {
    buttons
        .iter()
        .copied()
        .map(tap)
        .chain(std::iter::repeat_n(FieldInput::default(), wait))
}

/// Release any key that opened the recorder, capture the whole chord, then
/// release it to commit. A false return identifies a lost recording request.
#[track_caller]
pub fn capture(
    menu: &mut Menu,
    held: &std::collections::BTreeSet<resonance_content::input::PhysicalInput>,
) {
    let up = Default::default();
    for sample in [&up, held, &up] {
        assert!(
            menu.capture_physical(sample),
            "recording {held:?} lost at {sample:?}"
        );
    }
}

#[track_caller]
pub fn press(menu: &mut Menu, buttons: impl IntoIterator<Item = Button>) -> Option<i16> {
    let mut cue = None;
    for button in buttons {
        cue = menu.step(tap(button));
        if let Some(error) = menu.take_failure() {
            panic!("{button:?}: {error:#}");
        }
    }
    cue
}
