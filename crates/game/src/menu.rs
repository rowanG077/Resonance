//! Player menus own input while the active scene remains at its checkpoint.
use crate::prelude::*;
use crate::{Checkpoint, DirectionRepeat, field::FieldInput};
use resonance_content::{input::StandardAction, menu_data, menu_screen::Access};
use std::cmp::Reverse;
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
pub use techniques::Roster;
pub mod unison;
pub mod world_map;

/// Immutable across scene visits, menus and predictions. Only an admission
/// boundary can pair a new capture with the shared party definitions.
#[derive(Clone)]
pub struct Resources(Arc<MenuAssets>);

#[derive(Clone)]
pub struct MenuAssets {
    pub scripts: Option<Arc<script::Catalog>>,
    pub session: Arc<SessionData>,
    pub files: Arc<Files>,
}

impl std::ops::Deref for Resources {
    type Target = MenuAssets;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Resources {
    /// Load party definitions without activating the script controller.
    pub fn load(files: impl Into<Arc<Files>>) -> anyhow::Result<Self> {
        let files = files.into();
        let session = Arc::new(SessionData::load(&files)?);
        Self::probe(files, session)
    }

    /// Cold admission. Controllers and party definitions see one captured namespace.
    pub fn prepare(files: impl Into<Arc<Files>>) -> anyhow::Result<Self> {
        let files = files.into();
        let scripts = Arc::new(script::Catalog::prepare(&files)?);
        let mut menu = Self::load(files)?;
        menu.set_scripts(scripts);
        Ok(menu)
    }

    /// Field probes use the session's party definitions without activating menus.
    pub fn probe(files: Arc<Files>, session: Arc<SessionData>) -> anyhow::Result<Self> {
        files
            .library()
            .is_some_and(|library| library.same_namespace(&session.namespace))
            .require("scene and party use different resource namespaces")?;
        Ok(Self(Arc::new(MenuAssets {
            files,
            session,
            scripts: None,
        })))
    }

    /// Mods can change any imported module between visits, even within a namespace.
    pub fn scripts_for(&self, files: &Files) -> anyhow::Result<Arc<script::Catalog>> {
        if let Some(scripts) = &self.scripts
            && self.files.same_script_sources(files)
        {
            return Ok(scripts.clone());
        }
        Ok(Arc::new(script::Catalog::prepare(files)?))
    }

    pub fn recapture(&self, files: Arc<Files>) -> anyhow::Result<Self> {
        let mut menu = Self::probe(files, self.session.clone())?;
        menu.set_scripts(self.scripts_for(&menu.files)?);
        Ok(menu)
    }

    /// Editors may be launched without a field package or optional page files.
    pub fn editor(session: Arc<SessionData>, scripts: Option<Arc<script::Catalog>>) -> Self {
        Self(Arc::new(MenuAssets {
            files: Arc::default(),
            session,
            scripts,
        }))
    }

    pub(crate) fn set_scripts(&mut self, scripts: Arc<script::Catalog>) {
        Arc::make_mut(&mut self.0).scripts = Some(scripts);
    }

    pub fn with_stock_scripts(mut self) -> anyhow::Result<Self> {
        self.set_scripts(script::Catalog::stock()?);
        Ok(self)
    }

    pub fn rules_mut(&mut self) -> &mut menu_data::MenuData {
        let session = &mut Arc::make_mut(&mut self.0).session;
        Arc::make_mut(&mut Arc::make_mut(session).rules)
    }

    pub(crate) fn extend(
        &mut self,
        snapshot: &resonance_content::library::Snapshot,
    ) -> anyhow::Result<&Files> {
        let files = Arc::make_mut(&mut Arc::make_mut(&mut self.0).files);
        files.extend(&Files::capture_snapshot(snapshot)?)?;
        Ok(files)
    }
}

/// Only indexed reads need a sorted copy. Tie-break by the catalogue key so
/// imported records with the same number have the same order across layers.
fn ordered<T, K: Ord>(
    rows: impl Iterator<Item = T>,
    rank: impl FnMut(&T) -> K,
) -> std::vec::IntoIter<T> {
    let mut list: Vec<_> = rows.collect();
    list.sort_by_key(rank);
    list.into_iter()
}

/// One resolved menu action per update; input producers own edges and repeat clocks.
pub type Input = Option<MenuAction>;

pub use script::controls::MenuAction;

fn resolve_input(input: FieldInput, directions: [bool; 6]) -> Input {
    // Button edges take priority over held navigation. Cancel wins simultaneous presses.
    MenuAction::EDGES
        .iter()
        .copied()
        .find(|a| a.pressed(input))
        .or_else(|| MenuAction::repeated(directions))
}

/// A browser can request and draw one screenshot for every slot on a page.
pub const MAX_SLOT_PAGE: usize = 32;
pub const VISIBLE_PARTY: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Save,
    Load,
}
// Use the same keys to open a page and to check the installed graph. Direct
// destinations must exist even when no script declares a link to them.
// Editor access also applies to a modded screen with a different key.
macro_rules! pages {
    (direct {$($root:ident => $path:literal $(, $access:ident)?;)+}
     linked {$($link:ident => $name:literal $(, $editor:ident)?;)+}) => {
        pages!($($root => $path $(, $access)?;)+ $($link => $name $(, $editor)?;)+);
        impl Page {
            const ENGINE_ROOTS: &'static [&'static str] = &[
                "menus/title", "menus/battle", "menus/shop", "menus/crafting", "menus/casino",
                Self::Main.screen(),
                Self::Slots(Mode::Save).screen(), Self::Slots(Mode::Load).screen(),
                $(Self::$root.screen(),)+
            ];
        }
    };
    ($($page:ident => $screen:literal $(, $service:ident)?;)+) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum Page {
            Main,
            $($page,)+
            #[serde(untagged)]
            Slots(Mode),
        }

        impl Page {
            fn editor(access: Access) -> Option<Self> {
                match access {
                    $($(Access::$service => Some(Self::$page),)?)+
                    Access::Script | Access::Scene => None,
                }
            }

            fn required_access(key: &str) -> Option<Access> {
                match key {
                    $($(concat!("menus/", $screen) => Some(Access::$service),)?)+
                    _ => None,
                }
            }

            pub const fn screen(self) -> &'static str {
                match self {
                    Self::Main => "menus/main",
                    $(Self::$page => concat!("menus/", $screen),)+
                    Self::Slots(Mode::Save) => "menus/save",
                    Self::Slots(Mode::Load) => "menus/load",
                }
            }
        }
    };
}

pages! {
    direct {
        Customize => "customize";
        GradeShop => "grade-shop";
        // Battle and shops open these editors directly.
        Tech => "tech", Tech;
        Unison => "unison", Unison;
        Strategy => "strategy", Strategy;
        Equip => "equip", Equip;
        // Item destinations come from gameplay data.
        Collection => "collection";
        Monsters => "monsters";
        Figurines => "figurines";
        Manual => "manual";
        WorldMap => "world-map";
        Rename => "rename";
    }
    linked {
        Party => "party";
        Character => "character";
        Status => "status", Status;
        ExSkills => "ex-skill", ExSkills;
        Titles => "titles";
        Synopsis => "synopsis", Synopsis;
        Cooking => "cooking", Cooking;
        Items => "items", Items;
        System => "system", System;
    }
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
        party: resonance_events::party::Party,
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

// An optional page owns its loader, public accessor and failure diagnostic.
// Only successful loads are shared by menu clones. A language switch discards
// every cached page together, and a failed admission can always be retried.
macro_rules! optional_pages {
    (|$files:ident| $($page:ident => $field:ident: $ty:ty, $label:literal, $load:expr;)+) => {
        #[derive(Default, Clone)]
        struct OptionalPages {
            $($field: Option<Arc<$ty>>,)+
        }
        impl OptionalPages {
            fn prepare(&mut self, page: Page, $files: &Files) -> anyhow::Result<()> {
                match page {
                    $(Page::$page if self.$field.is_none() => self.$field = Some($load?.into()),)+
                    _ => {}
                }
                Ok(())
            }
        }
        impl Menu {
            $(pub fn $field(&self) -> anyhow::Result<&$ty> {
                self.optional.$field.as_deref().context(concat!($label, " page has not been prepared"))
            })+
        }
    };
}

optional_pages! { |files|
    Manual => manual_data: menu_data::TrainingManual, "manual",
        files.validated_document(menu_data::MANUAL_PATH, menu_data::TrainingManual::validate);
    Figurines => figurines_data: resonance_content::figurine::FigurineBook, "figurines",
        resonance_content::figurine::FigurineBook::load(files);
    Synopsis => synopsis_data: menu_data::SynopsisData, "synopsis",
        files.validated_document(menu_data::SYNOPSIS_PATH, menu_data::SynopsisData::validate);
    Customize => customize_data: resonance_content::options::Prepared, "customization",
        resonance_content::options::load(files);
    Rename => rename_data: menu_data::RenameData, "name editor",
        files.validated_document(menu_data::RENAME_PATH, menu_data::RenameData::validate);
}

resonance_events::scene_state! {
    #[derive(Clone)]
    pub struct Menu {
        scripts: script::Runtime = script::Runtime::at(page),
        /// Opaque script memory follows this visit, including predicted frames.
        pub ui: script::UiState,
        pub resources: Option<Resources>,
        optional: OptionalPages,
        failure: Option<Arc<anyhow::Error>>,
        /// Index into the party's formation, independent of the current list row.
        pub character: usize,
        /// Current input-provider connection samples for the shared page.
        pub tech_connected: [bool; 4] = [true, false, false, false],
        pub customize: customize::Customize,
        party_changed: bool,
        initial_field_leader: Option<resonance_content::characters::Key> =
            checkpoint.as_ref().and_then(|c| c.progress().party.field_leader.clone()),
        pub play_time: crate::clock::PlayTime,
        slot_consent: Option<usize>,
        /// None until listing succeeds. Predicted frames share the listed files.
        pub slots: Option<Arc<SlotDirectory>>,
        pub notice: Option<String>,
        /// Retain the localized message while a script animates its dismissal.
        pub popup_notice: Option<String>,
        pub busy: bool = direct,
        pub closed: bool,
        pub tick: u32,
        pub checkpoint: Option<Checkpoint> = checkpoint,
        pub at_save_point: bool = at_save_point,
        command: Option<Command> = direct.then_some(Command::ReadSlots),
        /// Return to the caller without opening Main when this menu closes.
        pub(crate) direct: bool = direct,
        held: [bool; 6],
        repeat: [DirectionRepeat; 6],
    }
    fn create(page: Page, checkpoint: Option<Checkpoint>, at_save_point: bool, direct: bool) -> Self;
}
impl Menu {
    /// Options has finished closing. Keep the current selection, progress
    /// and open menu, and read optional pages in the new language on demand.
    pub(crate) fn change_language(&mut self, resources: Resources) {
        if let Some(checkpoint) = &mut self.checkpoint {
            checkpoint
                .progress_mut()
                .party
                .bind_rules(&resources.session);
        }
        self.scripts = script::Runtime::default();
        self.start_at(Page::Main);
        self.resources = Some(resources);
        self.optional = Default::default();
    }

    fn admit_page(&mut self, page: Page) -> bool {
        let result = self
            .resources
            .as_ref()
            .context("menu resources are unavailable")
            .and_then(|resources| self.optional.prepare(page, &resources.files));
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
        Self::create(
            page,
            checkpoint,
            at_save_point,
            matches!(page, Page::Slots(_)),
        )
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
            let progress = self.progress().unwrap();
            (progress.party.clone(), progress.gameplay_random)
        })
    }
    pub(crate) fn field_leader_changed(&self) -> bool {
        self.progress().and_then(|p| p.party.field_leader.clone()) != self.initial_field_leader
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

    fn accept_formation(&mut self, check: anyhow::Result<()>) -> bool {
        check
            .inspect_err(|error| self.notice = Some(error.to_string()))
            .is_ok()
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
                let id = party.formation.get(self.character);
                let Some(member) = id.and_then(|id| party.member(id)) else {
                    return false;
                };
                if matches!(page, Page::Tech | Page::Equip) && member.knocked_out() {
                    return false;
                }
                page != Page::Tech || self.open_techniques()
            }
            Page::Unison => self.accept_formation(unison::validate_formation(self.party())),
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
            let labels = self.optional.customize_data.as_ref().map_or_else(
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
                &resources.session.rules,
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
    use resonance_events::input::Button::{self, Accept, Cancel, NextPage};

    #[test]
    #[ignore = "requires prepared menu/session data; no devices"]
    fn optional_pages_decode_on_selection_and_preserve_the_menu_on_failure() -> anyhow::Result<()> {
        let library = crate::common::library();
        let files = crate::common::gameplay(&library, true)?;
        let mut session = resonance_content::session::SessionData::load(&files)?;
        let data = Arc::make_mut(&mut session.rules);
        data.validate()?;
        let labels = data.presentation.labels.clone();
        data.presentation = menu_data::MenuPresentation {
            labels,
            ..Default::default()
        };
        data.validate_gameplay()?;
        assert!(data.validate().is_err());
        let session = Arc::new(session);
        fn page_files(menu: &mut Menu) -> &mut Files {
            let resources = Arc::make_mut(&mut menu.resources.as_mut().unwrap().0);
            Arc::make_mut(&mut resources.files)
        }
        for paranoid in [false, true] {
            let files = resonance_content::preparation::capture(
                &library,
                &[],
                || false,
                resonance_content::diagnostics::Diagnostics::new(paranoid),
            )?;
            let resources = Resources::probe(files.into(), session.clone())?;
            let page_menu = || {
                let mut menu = Menu::new(Page::Items, None, false);
                menu.resources = Some(resources.clone());
                menu
            };
            for (page, path, invalid_field) in [
                (Page::Manual, menu_data::MANUAL_PATH, "title"),
                (Page::Figurines, menu_data::FIGURINES_PATH, "title"),
                (Page::Synopsis, menu_data::SYNOPSIS_PATH, "entries"),
                (Page::Customize, menu_data::CUSTOMIZE_PATH, "options"),
                (Page::Rename, menu_data::RENAME_PATH, "keyboard"),
            ] {
                let valid = library
                    .snapshot()
                    .read(path, resonance_content::preparation::JSON_LIMIT)?;
                let mut invalid: serde_json::Value = serde_json::from_slice(&valid)?;
                invalid[invalid_field] = if invalid[invalid_field].is_array() {
                    serde_json::json!([])
                } else {
                    serde_json::json!("")
                };
                let invalid = serde_json::to_vec(&invalid)?;
                for payload in [None, Some(&b"{"[..]), Some(invalid.as_slice())] {
                    let mut menu = page_menu();
                    let snapshot = page_files(&mut menu);
                    // Only the edited page needs a byte fixture.
                    snapshot.insert(path.into(), valid.clone());
                    snapshot.remove(path);
                    if let Some(bytes) = payload {
                        snapshot.insert(path.into(), bytes.into());
                    }
                    let diagnostics = snapshot.diagnostics().clone();
                    let occurrences = || {
                        diagnostics
                            .entries()
                            .iter()
                            .map(|entry| entry.occurrences)
                            .sum::<u64>()
                    };
                    let before = occurrences();
                    observe!(path;
                        !menu.admit_page(page);
                        menu.page() => Page::Items;
                        menu.notice.take().is_some();
                        menu.take_failure().is_some() => paranoid;
                        occurrences() => before + 1;
                    );
                    page_files(&mut menu).insert(path.into(), valid.clone());
                    assert!(menu.admit_page(page), "failed admission must not be cached");
                    page_files(&mut menu).remove(path);
                    assert!(
                        menu.admit_page(page),
                        "successful admission keeps its typed data"
                    );
                }
            }
            let mut menu = page_menu();
            use Page::*;
            for page in [Items, Equip, Status, Tech, Strategy] {
                assert!(menu.admit_page(page), "captions should load on use");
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

    fn sample<const N: usize>(direction: [f32; 2], buttons: [Button; N]) -> FieldInput {
        FieldInput {
            direction,
            pressed_buttons: buttons.into(),
            ..Default::default()
        }
    }

    fn save_browser(first: Slot) -> Menu {
        let mut menu = Menu::new(Page::Slots(Mode::Save), None, true);
        assert_eq!(menu.take_command(), Some(Command::ReadSlots));
        crate::menu_fixture::finish_slots(&mut menu, first);
        menu
    }

    #[test]
    fn field_menu_commits_one_action_and_repeats_only_after_a_hold() {
        let mut main = Menu::new(Page::Main, None, false);
        main.prepare_scripts().unwrap();
        main.select_main(Page::System);
        main.step(sample([-1., 1.], [Accept, NextPage]));
        assert_eq!(main.page(), Page::System);

        let mut menu = Menu::new(Page::System, None, false);
        let down = [0., -1.];
        let held = sample(down, []);
        let selected = |m: &Menu| m.ui.get("menu::main_state::selected", 0);
        for tick in 1..=30 {
            menu.step(held);
            assert_eq!(selected(&menu), 1, "held for {tick} ticks");
        }
        run_steps!(|input| menu.step(input);
            [held, held, held, held] selected(&menu) => 2;
            [FieldInput::default(), held] selected(&menu) => 0;
            [sample(down, [Cancel, Accept])] menu.ui.get("menu::system_state::closing", 0) => 1;
            [] menu.scripts.pending.is_none();
        );
        let mut slots = Menu::new(Page::Slots(Mode::Save), None, true);
        slots.slots = Some(Default::default());
        slots.finish(None);
        slots.step(sample([1., 0.], [Accept]));
        assert_eq!(slots.ui.get("menu::slots_state::answer", -1), 1);
        assert_eq!(slots.slot_consent, Some(0));
    }

    #[test]
    fn a_slot_needs_explicit_confirmation_and_a_write_holds_input() {
        let mut menu = save_browser(Slot::Empty);
        let accept = script::press(Accept);
        run_steps!(|input| menu.step(input);
            [accept] menu.ui.get("menu::slots_state::answer", -1) => 1;
            [] menu.take_command().is_none();
            [sample([0., -1.], []), accept => Some(3)] menu.take_command().is_none();
            [accept, sample([0., -1.], [Accept])] menu.take_command() => Some(Command::Save(0));
            [script::press(Cancel)] !menu.closed;
        );
        menu.finish(Some("Save successful.".into()));
        run_steps!(|input| menu.step(input);
            [accept] menu.notice.is_none();
            [script::press(Cancel)] menu.closed;
        );
    }

    #[test]
    fn overwriting_an_unreadable_slot_defaults_to_no() {
        let mut menu = save_browser(Slot::Invalid("Invalid save".into()));
        let accept = script::press(Accept);
        run_steps!(|input| menu.step(input);
            [accept] menu.ui.get("menu::slots_state::answer", -1) => 0;
            [sample([-1., 0.], []) => None, accept => Some(3)] menu.take_command().is_none();
        );
    }
}
