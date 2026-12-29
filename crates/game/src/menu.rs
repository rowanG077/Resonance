//! Player menus own input while the active scene remains at its checkpoint.
use crate::{Checkpoint, DirectionRepeat, field::FieldInput};
use anyhow::Context;
use resonance_content::{input::StandardAction, menu_data, prepared::Files};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use symphonia_constants::ServiceCue;
pub mod collection;
pub mod cooking;
pub mod customize;
pub mod equipment;
pub mod ex_skills;
pub mod figurines;
pub mod grade_shop;
pub mod input_capture;
pub mod items;
pub mod manual;
pub mod monsters;
mod party;
pub mod preview;
pub mod rename;
pub mod script;
pub mod stats;
pub mod status;
pub mod strategy;
pub mod synopsis;
/// Shared arte queries and validated combat transactions.
pub mod techniques;
pub mod unison;
pub mod world_map;

#[derive(Clone)]
pub struct Resources {
    pub scripts: Option<Arc<script::Catalog>>,
    pub session: Arc<resonance_content::session::SessionData>,
    pub data: Arc<resonance_content::menu_data::MenuData>,
    pub files: Arc<Files>,
}

/// One resolved menu action per update; input producers own edges and repeat clocks.
pub type Input = Option<MenuAction>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    Cancel,
    Confirm,
    Alternate,
    Menu,
    Details,
    PreviousTab,
    NextTab,
    PreviousPosition,
    NextPosition,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
}

impl MenuAction {
    fn controls(self) -> &'static [StandardAction] {
        use resonance_events::input::Button;
        match self {
            Self::PreviousPosition => &[StandardAction::CameraLeft],
            Self::NextPosition => &[StandardAction::CameraRight],
            Self::PageUp => &[StandardAction::CameraUp],
            Self::PageDown => &[StandardAction::CameraDown],
            _ => Button::ACTIONS
                .into_iter()
                .find(|(button, _)| Some(*button) == self.button())
                .map_or(&[], |(_, actions)| actions),
        }
    }

    fn button(self) -> Option<resonance_events::input::Button> {
        use resonance_events::input::Button;
        Some(match self {
            Self::Cancel => Button::Cancel,
            Self::Confirm => Button::Accept,
            Self::Alternate => Button::Ring,
            Self::Menu => Button::Menu,
            Self::Details => Button::Start,
            Self::PreviousTab => Button::PreviousPage,
            Self::NextTab => Button::NextPage,
            Self::Up => Button::Up,
            Self::Down => Button::Down,
            Self::Left => Button::Left,
            Self::Right => Button::Right,
            Self::PreviousPosition | Self::NextPosition | Self::PageUp | Self::PageDown => {
                return None;
            }
        })
    }

    fn pressed(self, input: FieldInput) -> bool {
        match self {
            Self::PreviousPosition => input.position_pressed[0],
            Self::NextPosition => input.position_pressed[1],
            Self::PageUp => input.scroll_pressed[0],
            Self::PageDown => input.scroll_pressed[1],
            _ => self.button().is_some_and(|button| input.pressed(button)),
        }
    }

    fn held(self, input: FieldInput) -> bool {
        self.button()
            .is_some_and(|button| input.held_buttons.contains(button))
            || match self {
                Self::Up => input.direction[1] > 0.5,
                Self::Down => input.direction[1] < -0.5,
                Self::Left => input.direction[0] < -0.5,
                Self::Right => input.direction[0] > 0.5,
                Self::PreviousPosition => input.preview_direction[0] < -0.5,
                Self::NextPosition => input.preview_direction[0] > 0.5,
                Self::PageUp => input.scroll_direction > 0,
                Self::PageDown => input.scroll_direction < 0,
                _ => false,
            }
    }
}

fn resolve_input(input: FieldInput, directions: [bool; 6]) -> Input {
    use MenuAction::*;
    // Button edges take priority over held navigation; cancel wins simultaneous presses.
    [
        Cancel,
        Confirm,
        Alternate,
        Menu,
        Details,
        PreviousTab,
        NextTab,
        PreviousPosition,
        NextPosition,
    ]
    .into_iter()
    .find(|a| a.pressed(input))
    .or_else(|| {
        let [left, right, up, down, page_up, page_down] = directions;
        [PageUp, PageDown, Up, Down, Left, Right]
            .into_iter()
            .zip([page_up, page_down, up, down, left, right])
            .find_map(|(action, active)| active.then_some(action))
    })
}

/// A browser can request and draw one screenshot for every slot on a page.
pub const MAX_SLOT_PAGE: usize = 32;
pub const VISIBLE_PARTY: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Save,
    Load,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    GradeShop,
    Main,
    Party,
    Character,
    Status,
    Equip,
    Tech,
    ExSkills,
    Titles,
    Rename,
    Unison,
    Strategy,
    Synopsis,
    Cooking,
    Customize,
    Items,
    Collection,
    WorldMap,
    Monsters,
    Figurines,
    Manual,
    System,
    Slots(Mode),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    ReadSlots,
    Save(usize),
    Load(usize),
}

#[derive(Debug, Clone, Default)]
pub enum Slot {
    #[default]
    Empty,
    /// Occupied, with only a directory timestamp until the page is read.
    Loading(Option<i64>),
    Saved {
        location: String,
        saved_at: Option<time::OffsetDateTime>,
        /// Title of the latest unlocked synopsis, or empty before the first entry.
        synopsis: String,
        /// Compressed PNG shared only while this preview is cached or drawn.
        screenshot: Option<Arc<[u8]>>,
        played_ticks: u64,
        party: Arc<resonance_events::party::Party>,
    },
    Invalid(String),
}

/// Missing rows are vacant. Only files on disk need storage, even if a player
/// puts a save far beyond the last contiguous file.
#[derive(Debug, Clone, Default)]
pub struct SlotDirectory {
    files: BTreeMap<usize, Slot>,
    // Include undated saves in the count. The lower row wins timestamp ties.
    by_time: BTreeSet<(Option<i64>, Reverse<usize>)>,
}

impl SlotDirectory {
    pub fn get(&self, row: usize) -> &Slot {
        self.files.get(&row).unwrap_or(&Slot::Empty)
    }

    pub fn insert(&mut self, row: usize, slot: Slot) {
        let key = |slot: &Slot| {
            let time = match slot {
                Slot::Saved { saved_at, .. } => saved_at.map(|t| t.unix_timestamp()),
                Slot::Loading(modified) => *modified,
                _ => return None,
            };
            Some((time, Reverse(row)))
        };
        if let Some(old) = key(self.get(row)) {
            self.by_time.remove(&old);
        }
        if let Some(new) = key(&slot) {
            self.by_time.insert(new);
        }
        if matches!(slot, Slot::Empty) {
            self.files.remove(&row);
        } else {
            self.files.insert(row, slot);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }
}

/// Host-side values that belong to one screen, including while its VM is suspended.
/// A pending recorder accepts physical input only when its screen is active.
#[derive(Default, Clone)]
pub struct Drafts {
    pub rename: rename::Rename,
    pub strategy_name: String,
    pub cooked_meal: Option<resonance_events::party::Meal>,
    pub arte_binding: techniques::Recording,
    pub key_capture: Option<(StandardAction, input_capture::Capture)>,
    pub binding_error: Option<String>,
}

#[derive(Clone)]
pub struct Menu {
    scripts: script::Runtime,
    /// Opaque script memory follows this visit, including predicted frames.
    pub ui: script::UiState,
    pub resources: Option<Arc<Resources>>,
    manual_data: Option<Arc<menu_data::TrainingManual>>,
    figurines_data: Option<resonance_content::figurine::FigurineBook>,
    synopsis_data: Option<Arc<menu_data::SynopsisData>>,
    customize_data: Option<resonance_content::options::Prepared>,
    rename_data: Option<Arc<menu_data::RenameData>>,
    failure: Option<Arc<anyhow::Error>>,
    /// Index into the party's formation, independent of the current list row.
    pub character: usize,
    /// Current input-provider connection samples for the shared page.
    pub tech_connected: [bool; 4],
    pub customize: customize::Customize,
    party_changed: bool,
    initial_field_leader: Option<resonance_content::characters::Key>,
    pub play_time: crate::clock::PlayTime,
    slot_consent: Option<usize>,
    /// None until listing succeeds. Predicted frames share the listed files.
    pub slots: Option<Arc<SlotDirectory>>,
    pub notice: Option<String>,
    /// Retain the localized message while a script animates its dismissal.
    pub popup_notice: Option<String>,
    pub busy: bool,
    pub closed: bool,
    pub tick: u32,
    pub checkpoint: Option<Checkpoint>,
    pub at_save_point: bool,
    command: Option<Command>,
    /// Return to the caller without opening Main when this menu closes.
    pub(crate) direct: bool,
    held: [bool; 6],
    repeat: [DirectionRepeat; 6],
}
impl Menu {
    /// Options has finished closing. Keep the current selection, progress
    /// and open menu, and read optional pages in the new language on demand.
    pub(crate) fn change_language(&mut self, resources: Arc<Resources>) {
        if let Some(checkpoint) = &mut self.checkpoint {
            checkpoint
                .progress_mut()
                .party
                .bind_rules(&resources.session);
        }
        self.scripts = script::Runtime::default();
        self.start_at(Page::Main);
        self.resources = Some(resources);
        self.manual_data = None;
        self.figurines_data = None;
        self.synopsis_data = None;
        self.customize_data = None;
        self.rename_data = None;
    }

    /// Optional pages decode their own verified bytes only when selected.
    fn admit_page(&mut self, page: Page) -> bool {
        let result = (|| -> anyhow::Result<()> {
            let resources = self
                .resources
                .as_ref()
                .context("menu resources are unavailable")?;
            match page {
                Page::Manual if self.manual_data.is_none() => {
                    self.manual_data = Some(resources.files.validated_document(
                        menu_data::MANUAL_PATH,
                        menu_data::TrainingManual::validate,
                    )?);
                }
                Page::Figurines if self.figurines_data.is_none() => {
                    self.figurines_data = Some(resonance_content::figurine::FigurineBook::load(
                        &resources.files,
                    )?);
                }
                Page::Synopsis if self.synopsis_data.is_none() => {
                    self.synopsis_data = Some(resources.files.validated_document(
                        menu_data::SYNOPSIS_PATH,
                        menu_data::SynopsisData::validate,
                    )?);
                }
                Page::Customize if self.customize_data.is_none() => {
                    self.customize_data = Some(resonance_content::options::load(&resources.files)?);
                }
                Page::Rename if self.rename_data.is_none() => {
                    self.rename_data = Some(resources.files.validated_document(
                        menu_data::RENAME_PATH,
                        menu_data::RenameData::validate,
                    )?);
                }
                _ => {}
            }
            Ok(())
        })();
        match result {
            Ok(()) => true,
            Err(error) => {
                self.report_failure("This page is unavailable", error);
                false
            }
        }
    }

    fn report_failure(&mut self, context: &str, error: anyhow::Error) {
        self.notice = Some(format!("{context}: {error:#}"));
        let reported = match &self.resources {
            Some(resources) => resources.files.diagnostics().report(context, error),
            None => Err(error),
        };
        if let Err(error) = reported
            && self.failure.is_none()
        {
            self.failure = Some(Arc::new(error));
        }
    }

    pub fn take_failure(&mut self) -> Option<anyhow::Error> {
        self.failure.take().map(|error| {
            Arc::try_unwrap(error).unwrap_or_else(|error| anyhow::anyhow!("{error:#}"))
        })
    }

    #[cfg(test)]
    fn select_main(&mut self, page: Page) {
        let index = self.main_entry_index(page.screen()).unwrap();
        self.ui.set("menu::main_state::selected", index as i32);
    }

    pub fn new(page: Page, checkpoint: Option<Checkpoint>, at_save_point: bool) -> Self {
        let direct = matches!(page, Page::Slots(_));
        Self {
            scripts: script::Runtime::at(page),
            ui: Default::default(),
            resources: None,
            manual_data: None,
            figurines_data: None,
            synopsis_data: None,
            customize_data: None,
            rename_data: None,
            failure: None,
            character: 0,
            tech_connected: [true, false, false, false],
            customize: Default::default(),
            party_changed: false,
            initial_field_leader: checkpoint
                .as_ref()
                .and_then(|c| c.progress().party.field_leader.clone()),
            play_time: Default::default(),
            slot_consent: None,
            slots: Default::default(),
            notice: None,
            popup_notice: None,
            busy: direct,
            closed: false,
            tick: 0,
            checkpoint,
            at_save_point,
            command: direct.then_some(Command::ReadSlots),
            direct,
            held: [false; 6],
            repeat: Default::default(),
        }
    }
    pub fn entering_page(&self) -> Option<Page> {
        self.scripts.pending
    }
    pub fn settled(&self) -> bool {
        !self.busy
            && !self.opening()
            && self.scripts.pending.is_none()
            && self.script_frame().is_none_or(|f| !f.animating)
    }
    pub fn main_animating(&self) -> bool {
        matches!(
            self.page(),
            Page::Main | Page::System | Page::Party | Page::Character
        ) && !self.settled()
    }
    pub fn default_keymap(&self) -> bool {
        self.script_frame().is_some_and(|f| f.default_keymap)
    }
    pub fn background_fade(&self) -> u8 {
        self.script_frame().map_or(0, |f| f.background)
    }
    pub fn foreground_fade(&self) -> u8 {
        self.script_frame().map_or(0, |f| f.foreground)
    }
    pub(crate) fn take_party_changes(
        &mut self,
    ) -> Option<(
        resonance_events::party::Party,
        resonance_events::GameplayRandom,
    )> {
        std::mem::take(&mut self.party_changed).then(|| {
            let progress = &self.checkpoint.as_ref().unwrap().progress();
            (progress.party.clone(), progress.gameplay_random)
        })
    }
    pub(crate) fn field_leader_changed(&self) -> bool {
        self.checkpoint
            .as_ref()
            .and_then(|c| c.progress().party.field_leader.clone())
            != self.initial_field_leader
    }
    pub(crate) fn set_play_time(&mut self, time: crate::clock::PlayTime) {
        self.play_time = time;
        if let Some(checkpoint) = &mut self.checkpoint {
            checkpoint.set_played_ticks(time.total());
        }
    }
    pub fn command(&self) -> Option<Command> {
        self.command
    }
    pub fn take_command(&mut self) -> Option<Command> {
        self.command.take()
    }
    pub fn finish(&mut self, notice: Option<String>) {
        self.busy = false;
        self.notice = notice;
        self.refresh_notice();
    }
    fn refresh_notice(&mut self) {
        if let Err(error) = self.refresh_layout() {
            self.closed = true;
            self.report_failure("Refreshing menu notice", error);
        }
    }

    /// Validate the requested operation before the caller starts its slide.
    /// The script stack owns entry and return, including custom asset keys.
    fn prepare_destination(&mut self, page: Page) -> bool {
        if page == Page::System {
            return true;
        }
        if self.checkpoint.is_none() || self.resources.is_none() || !self.admit_page(page) {
            return false;
        }
        match page {
            Page::Tech | Page::Equip | Page::Status | Page::ExSkills => {
                let party = self.party();
                let Some(member) = party
                    .formation
                    .get(self.character)
                    .and_then(|id| party.member(id))
                else {
                    return false;
                };
                if matches!(page, Page::Tech | Page::Equip) && member.knocked_out() {
                    return false;
                }
                page != Page::Tech || self.open_techniques()
            }
            Page::Unison => self.open_unison() == Some(ServiceCue::Confirm),
            Page::Cooking | Page::Synopsis | Page::Strategy | Page::Items => true,
            _ => false,
        }
    }

    /// Whether polling physical input can change this menu's recorder or notice.
    pub fn needs_physical_capture(&self) -> bool {
        let drafts = self.drafts();
        !self.closed
            && (drafts.key_capture.is_some()
                || drafts.binding_error.is_some()
                || matches!(drafts.arte_binding, techniques::Recording::Capturing { .. }))
    }

    /// Physical recording is shared by title, field and world menus.
    pub fn capture_physical(
        &mut self,
        held: &std::collections::BTreeSet<resonance_content::input::PhysicalInput>,
    ) -> bool {
        if self.closed {
            return false;
        }
        let drafts = self.scripts.drafts_mut();
        if drafts.key_capture.is_some() || drafts.binding_error.is_some() {
            let labels = self.customize_data.as_ref().map_or_else(
                || &resonance_content::options::engine().labels,
                |data| &data.document.labels,
            );
            let captured = self.customize.capture_input(drafts, held, labels);
            if let Some(error) = drafts.binding_error.take() {
                self.notice = Some(error);
                self.refresh_notice();
            }
            return captured;
        }
        if let Some(checkpoint) = &mut self.checkpoint
            && let Some(resources) = &self.resources
        {
            let (captured, changed) = drafts.arte_binding.capture_physical(
                &mut checkpoint.progress_mut().party,
                &resources.data,
                held,
            );
            self.party_changed |= changed;
            return captured;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::FieldInput;
    use resonance_events::input::Button;

    #[test]
    #[ignore = "requires prepared menu/session data; no devices"]
    fn optional_pages_decode_on_selection_and_preserve_the_menu_on_failure() -> anyhow::Result<()> {
        let root = std::env::var_os("RESONANCE_TEST_ASSETS")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../local/steam-assets")
            });
        let mut snapshot = resonance_content::library::Library::open(&root, &[])?.snapshot();
        let diagnostics = resonance_content::diagnostics::Diagnostics::new(true);
        resonance_content::preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
        let files =
            resonance_content::prepared::Files::from_snapshot(snapshot, || false, diagnostics)?;
        let mut data = menu_data::MenuData::load(&files)?;
        data.validate()?;
        let labels = data.presentation.labels.clone();
        data.presentation = menu_data::MenuPresentation {
            labels,
            ..Default::default()
        };
        data.validate_gameplay()?;
        assert!(data.validate().is_err());
        let data = Arc::new(data);
        let session: Arc<resonance_content::session::SessionData> =
            Arc::new(resonance_content::session::SessionData::load(&files)?);
        for paranoid in [false, true] {
            let files = resonance_content::preparation::capture(
                &resonance_content::library::Library::open(&root, &[])?,
                &[],
                || false,
                resonance_content::diagnostics::Diagnostics::new(paranoid),
            )?;
            for (page, path, invalid_field) in [
                (Page::Manual, menu_data::MANUAL_PATH, "title"),
                (Page::Figurines, menu_data::FIGURINES_PATH, "title"),
                (Page::Synopsis, menu_data::SYNOPSIS_PATH, "entries"),
                (Page::Customize, menu_data::CUSTOMIZE_PATH, "options"),
                (Page::Rename, menu_data::RENAME_PATH, "keyboard"),
            ] {
                let valid = files.read(path)?;
                let mut invalid: serde_json::Value = serde_json::from_slice(&valid)?;
                invalid[invalid_field] = if invalid[invalid_field].is_array() {
                    serde_json::json!([])
                } else {
                    serde_json::json!("")
                };
                let invalid = serde_json::to_vec(&invalid)?;
                for payload in [None, Some(&b"{"[..]), Some(invalid.as_slice())] {
                    let mut snapshot = files.clone();
                    snapshot.remove(path);
                    if let Some(bytes) = payload {
                        snapshot.insert(path.into(), bytes.into());
                    }
                    let diagnostics = snapshot.diagnostics().clone();
                    let before = diagnostics
                        .entries()
                        .iter()
                        .map(|entry| entry.occurrences)
                        .sum::<u64>();
                    let mut menu = Menu::new(Page::Items, None, false);
                    menu.resources = Some(Arc::new(Resources {
                        session: session.clone(),
                        data: data.clone(),
                        files: Arc::new(snapshot),
                        scripts: None,
                    }));
                    assert!(!menu.admit_page(page));
                    assert_eq!(menu.page(), Page::Items);
                    assert!(menu.notice.take().is_some());
                    assert_eq!(menu.take_failure().is_some(), paranoid);
                    assert_eq!(
                        diagnostics
                            .entries()
                            .iter()
                            .map(|entry| entry.occurrences)
                            .sum::<u64>(),
                        before + 1
                    );
                    let resources = Arc::get_mut(menu.resources.as_mut().unwrap()).unwrap();
                    Arc::get_mut(&mut resources.files)
                        .unwrap()
                        .insert(path.into(), valid.clone());
                    assert!(menu.admit_page(page), "failed admission must not be cached");
                    let resources = Arc::get_mut(menu.resources.as_mut().unwrap()).unwrap();
                    Arc::get_mut(&mut resources.files).unwrap().remove(path);
                    assert!(
                        menu.admit_page(page),
                        "successful admission keeps its typed data"
                    );
                }
            }
            let mut menu = Menu::new(Page::Items, None, false);
            menu.resources = Some(Arc::new(Resources {
                session: session.clone(),
                data: data.clone(),
                files: Arc::new(files),
                scripts: None,
            }));
            for page in [
                Page::Items,
                Page::Equip,
                Page::Status,
                Page::Tech,
                Page::Strategy,
            ] {
                assert!(
                    menu.admit_page(page),
                    "captions are admitted when used, not when opening a page"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn unopened_optional_pages_have_no_render_data_or_preview() {
        let menu = Menu::new(Page::Figurines, None, false);
        assert!(menu.manual_data().is_err());
        assert!(menu.figurines_data().is_err());
        assert!(menu.synopsis_data().is_err());
        assert!(menu.customize_data().is_err());
        assert!(menu.rename_data().is_err());
        assert!(menu.manual_chapters().is_empty());
        assert!(menu.figurine_records().is_empty());
        assert!(menu.preview().is_none());
    }

    #[test]
    fn field_menu_commits_one_action_and_repeats_only_after_a_hold() {
        let mut main = Menu::new(Page::Main, None, false);
        main.prepare_scripts().unwrap();
        main.select_main(Page::System);
        main.step(FieldInput {
            pressed_buttons: [
                resonance_events::input::Button::Accept,
                resonance_events::input::Button::NextPage,
            ]
            .into(),
            direction: [-1., 1.],
            ..Default::default()
        });
        assert_eq!(main.page(), Page::System);
        let mut menu = Menu::new(Page::System, None, false);
        let down = FieldInput {
            direction: [0., -1.],
            ..Default::default()
        };
        menu.step(down);
        assert_eq!(menu.ui.get("menu::main_state::selected", 0), 1);
        for _ in 0..29 {
            menu.step(down);
            assert_eq!(menu.ui.get("menu::main_state::selected", 0), 1);
        }
        for _ in 0..4 {
            menu.step(down);
        }
        assert_eq!(menu.ui.get("menu::main_state::selected", 0), 2);
        menu.step(FieldInput::default());
        menu.step(down);
        assert_eq!(menu.ui.get("menu::main_state::selected", 0), 0);
        menu.step(FieldInput {
            pressed_buttons: [
                resonance_events::input::Button::Cancel,
                resonance_events::input::Button::Accept,
            ]
            .into(),
            ..down
        });
        assert_eq!(menu.ui.get("menu::system_state::closing", 0), 1);
        assert!(menu.scripts.pending.is_none());
        let mut slots = Menu::new(Page::Slots(Mode::Save), None, true);
        slots.slots = Some(Default::default());
        slots.finish(None);
        slots.step(FieldInput {
            pressed_buttons: [resonance_events::input::Button::Accept].into(),
            direction: [1., 0.],
            ..Default::default()
        });
        assert_eq!(slots.ui.get("menu::slots_state::answer", -1), 1);
        assert_eq!(slots.slot_consent, Some(0));
    }

    #[test]
    fn a_slot_needs_explicit_confirmation_and_a_write_holds_input() {
        let mut menu = Menu::new(Page::Slots(Mode::Save), None, true);
        assert_eq!(menu.take_command(), Some(Command::ReadSlots));
        menu.slots = Some(Default::default());
        menu.finish(None);
        let accept = FieldInput {
            pressed_buttons: [Button::Accept].into(),
            ..Default::default()
        };
        menu.step(accept);
        assert_eq!(menu.ui.get("menu::slots_state::answer", -1), 1);
        assert!(menu.take_command().is_none());
        menu.step(FieldInput {
            direction: [0., -1.],
            ..Default::default()
        });
        assert_eq!(menu.step(accept), Some(3));
        assert!(menu.take_command().is_none());
        menu.step(accept);
        menu.step(FieldInput {
            direction: [0., -1.],
            ..accept
        });
        assert_eq!(menu.take_command(), Some(Command::Save(0)));
        menu.step(FieldInput {
            pressed_buttons: [Button::Cancel].into(),
            ..Default::default()
        });
        assert!(!menu.closed);
        menu.finish(Some("Save successful.".into()));
        menu.step(accept);
        assert!(menu.notice.is_none());
        menu.step(FieldInput {
            pressed_buttons: [Button::Cancel].into(),
            ..Default::default()
        });
        assert!(menu.closed);
    }

    #[test]
    fn overwriting_an_unreadable_slot_defaults_to_no() {
        let mut menu = Menu::new(Page::Slots(Mode::Save), None, true);
        menu.take_command();
        let mut slots = SlotDirectory::default();
        slots.insert(0, Slot::Invalid("Invalid save".into()));
        menu.slots = Some(slots.into());
        menu.finish(None);
        let accept = FieldInput {
            pressed_buttons: [Button::Accept].into(),
            ..Default::default()
        };
        menu.step(accept);
        assert_eq!(menu.ui.get("menu::slots_state::answer", -1), 0);
        assert_eq!(
            menu.step(FieldInput {
                direction: [-1., 0.],
                ..Default::default()
            }),
            None
        );
        assert_eq!(menu.step(accept), Some(3));
        assert!(menu.take_command().is_none());
    }
}
