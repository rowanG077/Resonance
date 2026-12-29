use super::catalog::Caller;
use super::*;
use crate::menu::Drafts;
use crate::menu::techniques::Context as Combat;
use anyhow::Result;
use resonance_events::menu::{Request, Target};

const STACK_LIMIT: usize = 16;
const INSTRUCTION_LIMIT: u32 = 100_000;

impl Page {
    pub const fn screen(self) -> &'static str {
        match self {
            Self::Main => "menus/main",
            Self::Party => "menus/party",
            Self::Character => "menus/character",
            Self::Unison => "menus/unison",
            Self::Tech => "menus/tech",
            Self::Strategy => "menus/strategy",
            Self::Status => "menus/status",
            Self::Equip => "menus/equip",
            Self::Cooking => "menus/cooking",
            Self::System => "menus/system",
            Self::ExSkills => "menus/ex-skill",
            Self::Items => "menus/items",
            Self::Collection => "menus/collection",
            Self::Titles => "menus/titles",
            Self::Rename => "menus/rename",
            Self::Synopsis => "menus/synopsis",
            Self::Monsters => "menus/monsters",
            Self::Figurines => "menus/figurines",
            Self::WorldMap => "menus/world-map",
            Self::Manual => "menus/manual",
            Self::Customize => "menus/customize",
            Self::GradeShop => "menus/grade-shop",
            Self::Slots(Mode::Save) => "menus/save",
            Self::Slots(Mode::Load) => "menus/load",
        }
    }
}

/// Exactly one continuation per VM. Only ui::push expects a return value.
#[derive(Clone, PartialEq, Eq)]
enum Resume {
    Start,
    NextTick,
    Open(Key),
    // Both scalar and typed pushes validate the reply before popping the child.
    Push(Key),
}

impl Resume {
    fn expects_reply(&self) -> bool {
        matches!(self, Self::Push(_))
    }
}

/// One-shot delivery to the destination's next layout. A suspended VM
/// never consumes the arrival of another screen.
#[derive(Clone, PartialEq, Eq)]
enum Opening {
    Idle,
    Enter,
    Return(Key),
}

/// A typed service visit borrows the caller's formation cursor. If it
/// hands off to an approved operation, that operation finishes the same call.
#[derive(Clone)]
struct EditorCall {
    character: usize,
    forwarded: Option<Vec<NativeValue>>,
}

#[derive(Clone)]
struct Instance {
    editor: Option<EditorCall>,
    key: Key,
    // A standalone script can be running over a page without acquiring
    // that page's operations. Only admission grants the capability.
    admission: Option<Page>,
    opening: Opening,
    vm: Option<Vm>,
    locals: ui::Slots,
    drafts: Arc<Drafts>,
    resume: Resume,
    result: i32,
    frame: Frame,
}

/// Only a successful root return produces a reply. In particular, zero is
/// a valid choice and diagnostics may already have consumed a VM error.
#[derive(Default, Clone)]
enum RootOutcome {
    #[default]
    Pending,
    Scalar(i32),
    Typed(Vec<NativeValue>),
    Cancelled,
}

#[derive(Default, Clone)]
pub(crate) struct Runtime {
    pub(super) battle: Option<battle::State>,
    // A suspended battle lends its filtered roster for one VM tick.
    pub(in crate::menu) draft: Option<Box<resonance_events::party::Party>>,
    pub(in crate::menu) edit: Option<crate::menu::techniques::Edit>,
    pub(super) title: Option<title::State>,
    pub(super) edited_service: Option<Service>,
    pub(super) field_request: service::Request,
    pub(in crate::menu) pending: Option<Page>,
    pub(in crate::menu) defer_repeat: bool,
    // An update and its subsequent layout are one transaction. Keep the
    // lazy snapshot until the final frame (including a new child) succeeds.
    pub(super) pending_edit: Option<Box<PartySnapshot>>,
    catalog: Option<Arc<Catalog>>,
    stack: Vec<Instance>,
    // Only allocated by step_traced. A debugger can inspect a final update
    // even when a screen returns before publishing another paint frame.
    returns: Option<Vec<UiState>>,
    serial: u64,
    outcome: RootOutcome,
    escape: u8,
}

impl Runtime {
    pub(in crate::menu) fn drafts(&self) -> &Drafts {
        &self.stack.last().unwrap().drafts
    }

    pub(in crate::menu) fn drafts_mut(&mut self) -> &mut Drafts {
        Arc::make_mut(&mut self.stack.last_mut().unwrap().drafts)
    }

    pub(in crate::menu) fn at(page: Page) -> Self {
        let mut runtime = Self::default();
        runtime.mount(Key::new(page.screen()).unwrap(), Some(page), None);
        runtime
    }

    pub(super) fn has_waiter(&self) -> bool {
        self.stack.last().is_some_and(|s| s.editor.is_some())
            || self
                .stack
                .iter()
                .rev()
                .nth(1)
                .is_some_and(|s| matches!(s.resume, Resume::Open(_)) || s.resume.expects_reply())
    }

    // A scene can construct its root before loading the catalogue. The VM
    // starts lazily on the first pass, without a second navigation state.
    fn mount(&mut self, key: Key, admission: Option<Page>, vm: Option<Vm>) {
        if self.stack.is_empty() {
            self.outcome = RootOutcome::Pending;
        }
        self.serial = self.serial.wrapping_add(1);
        self.stack.push(Instance {
            editor: None,
            key,
            admission,
            // Script-only screens have no separate page admission to start their layout.
            opening: if admission.is_none() {
                Opening::Enter
            } else {
                Opening::Idle
            },
            vm,
            locals: Default::default(),
            drafts: Default::default(),
            resume: Resume::Start,
            result: 0,
            frame: Frame {
                instance: self.serial,
                ..Frame::default()
            },
        });
    }
}

impl Catalog {
    /// Check the installed controller, including its nominal types, before
    /// suspending another screen or replacing an existing field menu.
    fn start_controller(
        &self,
        key: &Key,
        caller: Caller,
        request: Option<&ScreenRequest>,
    ) -> Result<Vm> {
        // An automatic entry is the same task as an explicit call. Static
        // asset references still have to declare the exact installed type.
        let (expected, args) = match request {
            Some(r) => (Some(r.interface.as_ref()), r.values.as_slice()),
            None if caller == Caller::Engine && self.automatic_editor(key) => {
                (Some(&*editor::INTERFACE), &editor::CURRENT[..])
            }
            None => (None, &[][..]),
        };
        let program = self.controller(key, caller, expected)?;
        Vm::with_values(program.clone(), program.entry(), args)
            .with_context(|| format!("starting menu screen {key}"))
    }
}

impl Menu {
    fn push_screen(&mut self, key: Key, admission: Option<Page>) -> Result<()> {
        let vm = self.child_controller(&key, Caller::Engine, None)?;
        self.mount_child(key, admission, vm);
        Ok(())
    }

    // Only the strip can lend a new child the battle roster and canvas.
    // An admitted editor already has both.
    fn can_push_script(&self) -> bool {
        self.scripts.battle.as_ref().is_none_or(|battle| {
            self.battle_child_active() || matches!(battle.view, crate::battle::command::View::Strip)
        })
    }

    fn child_controller(
        &self,
        key: &Key,
        caller: Caller,
        request: Option<&ScreenRequest>,
    ) -> Result<Vm> {
        ensure!(
            self.scripts.stack.len() < STACK_LIMIT,
            "menu stack limit exceeded"
        );
        let catalog = self
            .scripts
            .catalog
            .as_ref()
            .context("missing menu catalogue")?;
        ensure!(
            self.can_push_script()
                || catalog
                    .screens
                    .get(key)
                    .is_none_or(|s| s.access != Service::Script),
            "open {key} from the battle strip, outside target or item selection"
        );
        catalog.start_controller(key, caller, request)
    }

    fn mount_child(&mut self, key: Key, admission: Option<Page>, vm: Vm) {
        if let Some(parent) = self.scripts.stack.last_mut() {
            parent.locals = std::mem::take(&mut self.ui.instance);
        }
        self.scripts.mount(key, admission, Some(vm));
    }

    fn pop_screen(&mut self) {
        if let Some(trace) = &mut self.scripts.returns {
            trace.push(self.ui.clone());
        }
        if let Some(screen) = self.scripts.stack.pop() {
            if matches!(screen.admission, Some(Page::Slots(_))) && !self.has_file_browser() {
                self.slots = None;
            }
            if let Some(call) = screen.editor {
                self.character = call.character;
            }
        }
        self.ui.instance = self
            .scripts
            .stack
            .last_mut()
            .map(|parent| std::mem::take(&mut parent.locals))
            .unwrap_or_default();
    }

    fn unwind(&mut self) {
        while self.scripts.stack.len() > 1 {
            self.pop_screen();
        }
    }

    /// The directory belongs to the browser even while a child editor is active.
    pub fn has_file_browser(&self) -> bool {
        self.scripts
            .stack
            .iter()
            .any(|screen| matches!(screen.admission, Some(Page::Slots(_))))
    }

    /// Presentation context of the active VM. A script-only child uses
    /// its caller's context, without inheriting private scene operations.
    pub fn page(&self) -> Page {
        self.scripts
            .stack
            .iter()
            .rev()
            .find_map(|s| s.admission)
            .unwrap_or(Page::Main)
    }

    pub fn begin_opening(&mut self) {
        self.scripts.stack.last_mut().unwrap().opening = Opening::Enter;
    }

    pub(in crate::menu) fn opening(&self) -> bool {
        self.scripts
            .stack
            .last()
            .is_some_and(|s| s.opening != Opening::Idle)
    }

    pub(super) fn returning_from(&self) -> Option<&Key> {
        match &self.scripts.stack.last()?.opening {
            Opening::Return(key) => Some(key),
            _ => None,
        }
    }

    /// Start a scene at a particular screen, without replaying input.
    pub fn start_at(&mut self, page: Page) {
        self.scripts.stack.clear();
        self.ui.instance = Default::default();
        self.scripts
            .mount(Key::new(page.screen()).unwrap(), Some(page), None);
        self.scripts.pending = None;
    }

    /// Reloading replaces the compiled catalogue and cannot resume a
    /// suspended VM. A script-only child can also present as Page::Main.
    pub fn can_change_language(&self) -> bool {
        matches!(self.scripts.stack.as_slice(), [root] if root.admission == Some(Page::Main)
            && matches!(root.resume, Resume::Start | Resume::NextTick))
            && self.settled()
    }

    pub(crate) fn battle_child_active(&self) -> bool {
        self.scripts.stack.len() > 1
    }

    fn back(&mut self, fallback: Page) {
        self.pop_screen();
        if self.scripts.stack.is_empty() {
            // A direct entry has no suspended caller. Mount its fallback
            // without discarding a destination already approved by System.
            self.scripts
                .mount(Key::new(fallback.screen()).unwrap(), Some(fallback), None);
        }
    }

    fn cancel(&mut self) {
        self.scripts.outcome = RootOutcome::Cancelled;
        self.command = None;
        self.busy = false;
        self.closed = true;
    }

    /// Never retry a broken Main. A script-only child can also present as
    /// Main, but still has a parent to return to.
    pub fn recover_render_failure(&mut self) {
        if self.busy
            || matches!(self.scripts.stack.as_slice(), [root] if root.admission == Some(Page::Main))
        {
            self.cancel();
        } else {
            self.return_to_main();
        }
    }

    fn return_to_main(&mut self) {
        if self.direct || self.in_battle() {
            // A forced return cannot supply an event caller with a value.
            self.cancel();
            return;
        }
        let source = Key::new(self.main_command_key()).expect("validated menu screen");
        if self
            .scripts
            .stack
            .first()
            .is_some_and(|s| s.admission == Some(Page::Main))
        {
            self.unwind_to_caller();
        } else {
            self.start_at(Page::Main);
        }
        self.scripts.pending = None;
        self.scripts.stack.last_mut().unwrap().opening = Opening::Return(source);
        self.clamp_party_view();
    }
}

impl Menu {
    /// A strip may submit a command each frame or await a typed editor.
    /// Only the first kind of strip continues running under the editor.
    pub(crate) fn awaiting_battle_editor(&self) -> bool {
        self.scripts
            .stack
            .get(1)
            .is_some_and(|child| child.editor.is_some())
    }

    pub(crate) fn enter_battle_page(&mut self, page: Page) -> Result<()> {
        ensure!(
            self.scripts.battle.is_some(),
            "expected the battle command screen"
        );
        ensure!(
            matches!(
                page,
                Page::Tech | Page::Equip | Page::Strategy | Page::Unison
            ),
            "unsupported battle editor"
        );
        if self.awaiting_battle_editor() {
            ensure!(self.page() == page, "wrong battle editor request");
        } else {
            ensure!(!self.battle_child_active(), "battle editor already open");
            self.push_screen(Key::new(page.screen())?, Some(page))?;
        }
        // The very first layout must see the admitted page, before the next
        // live input sample refreshes the command snapshot.
        self.scripts.battle.as_mut().unwrap().view = crate::battle::command::View::Editor(page);
        Ok(())
    }

    pub(crate) fn reject_battle_editor(&mut self) -> Result<()> {
        ensure!(
            self.awaiting_battle_editor(),
            "expected a typed battle editor"
        );
        self.pop_screen();
        self.complete_unavailable()
    }

    /// A cast or failed draw can remove a branch before a child answers.
    /// Drop the waiting VM with it. An activation expects no value, so the
    /// original controller can continue without inventing a reply.
    fn unwind_to_caller(&mut self) {
        let interrupted =
            self.scripts.stack.len() > 1 && self.scripts.stack[0].resume.expects_reply();
        self.unwind();
        if interrupted {
            let root = self.scripts.stack.pop().unwrap();
            self.ui.instance = Default::default();
            self.scripts.mount(root.key, root.admission, None);
        }
    }

    pub(crate) fn leave_battle_page(&mut self) {
        self.unwind_to_caller();
        self.closed = false;
        self.notice = None;
        self.popup_notice = None;
        self.character = 0;
    }

    pub(crate) fn battle_root_frame(&self) -> Option<&Frame> {
        if self.page() == Page::Main || self.awaiting_battle_editor() {
            self.script_frame()
        } else {
            self.scripts.stack.first().map(|root| &root.frame)
        }
    }

    fn main_links(&self) -> &[Key] {
        self.scripts
            .catalog
            .as_ref()
            .map(|catalog| catalog.links(Page::Main.screen()))
            .unwrap_or_default()
    }

    pub fn main_entries(&self) -> impl ExactSizeIterator<Item = (Option<Page>, &str)> {
        self.main_links().iter().map(|key| {
            let catalog = self.scripts.catalog.as_ref().unwrap();
            let page = catalog.destination(key).ok().flatten();
            (
                page,
                catalog.screens[key].entries[Page::Main.screen()]
                    .label
                    .as_str(),
            )
        })
    }

    pub(super) fn link_enabled(&self, key: &Key, from_main: bool) -> bool {
        let catalog = self.scripts.catalog.as_ref().unwrap();
        match catalog.destination(key) {
            Err(_) => false,
            // The catalogue already checks that script entries are untyped.
            Ok(None) => self.can_push_script(),
            Ok(Some(page)) => {
                (from_main && page.screen() == key.as_str() || self.can_enter_field_page())
                    && self.field_service(catalog.screens[key].access)
            }
        }
    }

    pub fn main_entry_key(&self, index: usize) -> Option<&Key> {
        self.main_links().get(index)
    }

    pub fn main_entry_index(&self, key: &str) -> Option<usize> {
        self.main_links().iter().position(|k| k.as_str() == key)
    }

    /// The command owning this branch, including when a System popup has
    /// already handed off to a file browser or Customize.
    fn main_command_key(&self) -> &str {
        let stack = &self.scripts.stack;
        let command = match stack.as_slice() {
            [main, child, ..] if main.admission == Some(Page::Main) => {
                if let Resume::Open(key) | Resume::Push(key) = &main.resume {
                    return key.as_str();
                }
                child
            }
            _ => &stack[0],
        };
        match command.admission {
            Some(Page::Slots(_) | Page::Customize) => Page::System.screen(),
            _ => command.key.as_str(),
        }
    }

    pub fn main_parent_index(&self) -> Option<usize> {
        self.scripts.stack.first()?;
        self.main_entry_index(self.main_command_key())
    }

    pub fn script_frame(&self) -> Option<&Frame> {
        self.scripts
            .stack
            .last()
            .filter(|s| s.vm.is_some() && s.resume != Resume::Start)
            .map(|instance| &instance.frame)
    }
    pub fn script_key(&self) -> Option<&Key> {
        self.scripts.stack.last().map(|i| &i.key)
    }
    pub fn script_instance(&self) -> u64 {
        self.scripts.stack.last().map_or(0, |i| i.frame.instance)
    }
    pub fn drafts(&self) -> &Drafts {
        self.scripts.drafts()
    }
    pub fn drafts_mut(&mut self) -> &mut Drafts {
        self.scripts.drafts_mut()
    }
    #[cfg(test)]
    pub(super) fn script_result(&self) -> i32 {
        match self.scripts.outcome {
            RootOutcome::Scalar(value) => value,
            _ => 0,
        }
    }

    /// A typed call receives values only when its root task returned.
    #[cfg(test)]
    pub(super) fn script_reply(&self) -> Option<&[NativeValue]> {
        match &self.scripts.outcome {
            RootOutcome::Typed(values) => Some(values),
            _ => None,
        }
    }

    /// Event calls prepare the requested root now and run on the next tick.
    pub(crate) fn prepare_event(&mut self, target: &Target) -> Result<()> {
        match target {
            Target::Script { key, input } => {
                self.open_root(key.clone(), Caller::Event, input.as_deref())
            }
            Target::Main | Target::GradeShop | Target::ClearSave => self.prepare_scripts(),
            _ => anyhow::bail!("menu target requires a separate service"),
        }
    }

    pub(crate) fn step_with_caller(
        &mut self,
        input: FieldInput,
        caller: Option<&Request>,
    ) -> Result<Option<i16>> {
        // A cancelled caller must never execute another frame of its screen.
        let cue = if caller.is_some_and(|request| !request.operation.is_pending()) {
            self.closed = true;
            None
        } else {
            self.step(input)
        };
        if let Some(error) = self.take_failure() {
            return Err(error);
        }
        Ok(cue)
    }

    /// Both field and world actors deliver replies after scene cleanup.
    pub(crate) fn finish_caller(
        &self,
        events: &mut resonance_events::EventRuntime,
        caller: &Request,
    ) -> Result<()> {
        let operation = &caller.operation;
        if let Some(outcome) = operation.progress().outcome {
            if outcome == resonance_events::Outcome::Cancelled {
                events.cancel_screen(operation);
            }
            return Ok(());
        }
        let Target::Script { key, input } = &caller.target else {
            // Imported scenario menus always return zero, even when driven
            // by a replacement controller that sets its own result.
            return operation.complete(Some(0)).map_err(anyhow::Error::msg);
        };
        match (&self.scripts.outcome, input) {
            (RootOutcome::Scalar(value), None) => events.finish_screen_choice(operation, *value),
            (RootOutcome::Typed(values), Some(_)) => events.finish_screen(operation, values),
            (RootOutcome::Cancelled, _) => {
                events.cancel_screen(operation);
                Ok(())
            }
            _ => anyhow::bail!("screen {key} closed without returning its result"),
        }
    }

    pub fn prepare_scripts(&mut self) -> Result<()> {
        if self.scripts.catalog.is_some() {
            return Ok(());
        }
        let Some(resources) = &self.resources else {
            return self.install_scripts(Catalog::stock()?);
        };
        let catalog = match &resources.scripts {
            Some(scripts) => scripts.clone(),
            None => Arc::new(Catalog::prepare(&resources.files)?),
        };
        self.install_scripts(catalog)
    }

    pub fn install_scripts(&mut self, catalog: Arc<Catalog>) -> Result<()> {
        if self.scripts.catalog.is_some() {
            self.start_at(self.page());
        }
        self.scripts.catalog = Some(catalog);
        Ok(())
    }

    /// Initialize an ordinary page on the opening tick. Event calls choose a
    /// separate key and wait for their own menu update before running.
    pub fn prime_page(&mut self) -> Result<Option<i16>> {
        self.prepare_scripts()?;
        if self.controlled() {
            self.refresh_layout()?;
        }
        self.prime()
    }

    /// Resolve the screen before replacing the current stack.
    pub(super) fn open_root(
        &mut self,
        key: Key,
        caller: Caller,
        request: Option<&ScreenRequest>,
    ) -> Result<()> {
        self.prepare_scripts()?;
        let catalog = self.scripts.catalog.as_ref().unwrap();
        let vm = catalog.start_controller(&key, caller, request)?;
        let page = if caller == Caller::Event {
            catalog.destination(&key)?
        } else {
            None
        };
        let character = self.character;
        if let Some(page) = page
            && !self.admit_editor(catalog.screens[&key].access, page, request)
        {
            self.scripts.outcome = RootOutcome::Typed(editor::UNAVAILABLE.into());
            self.closed = true;
            return Ok(());
        }
        self.scripts.stack.clear();
        self.ui.instance = Default::default();
        self.scripts.pending = None;
        self.scripts.mount(key, page, Some(vm));
        self.direct = caller == Caller::Event;
        if page.is_some() {
            self.begin_editor(Some(character));
        }
        Ok(())
    }

    fn begin_editor(&mut self, caller: Option<usize>) {
        self.scripts.stack.last_mut().unwrap().editor = caller.map(|character| EditorCall {
            character,
            forwarded: None,
        });
        self.begin_opening();
    }

    pub(super) fn can_enter_field_page(&self) -> bool {
        self.checkpoint.is_some()
            && !self.in_battle()
            && self.scripts.battle.is_none()
            && self.scripts.pending.is_none()
            && !self.busy
            && !self.closed
    }

    fn push_child(
        &mut self,
        key: Key,
        request: Option<&ScreenRequest>,
        finish_picker: bool,
    ) -> Result<bool> {
        let catalog = self.scripts.catalog.as_ref().unwrap();
        let page = catalog.destination(&key)?;
        // Only automatic activation may supply a default. In particular,
        // ui::link().screen is a dynamic screen key and cannot erase a contract.
        let caller = if self.scripts.stack.last().unwrap().resume.expects_reply() {
            Caller::Menu
        } else {
            Caller::Engine
        };
        let vm = self.child_controller(&key, caller, request)?;
        let character = self.character;
        if let Some(page) = page
            && !self.admit_editor(catalog.screens[&key].access, page, request)
        {
            return Ok(false);
        }
        // A rejected wearer leaves the picker live. Once accepted, Main
        // waits for the selected command, just as if it opened it directly.
        if finish_picker {
            self.back(Page::Main);
            let main = self.scripts.stack.last_mut().unwrap();
            if main.resume != Resume::Start {
                main.resume = Resume::Open(key.clone());
            }
        }
        self.mount_child(key, page, vm);
        if page.is_some() {
            self.begin_editor(request.map(|_| character));
        }
        Ok(true)
    }

    // All VM passes in a tick, including standalone scripts and newly
    // pushed screens, share the snapshot taken on the first edit.
    pub(super) fn transaction<T>(&mut self, run: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let parent = self.scripts.stack.last().unwrap();
        let (id, drafts) = (parent.frame.instance, parent.drafts.clone());
        let mut ui = self.ui.clone();
        let committed = self.customize.committed;
        let result = run(self);
        if result.is_err() {
            // A task can return before the enclosing layout is accepted.
            // Never publish that result if the frame itself failed.
            self.scripts.outcome = RootOutcome::Cancelled;
            // The title persists this signal without a party checkpoint. A
            // failed layout must roll it back just like the field party.
            self.customize.committed = committed;
            // A child can fail its first layout after suspending the caller.
            // Restore the caller's own drafts and locals before unwinding.
            let active = self.script_instance() == id;
            if let Some(origin) = self
                .scripts
                .stack
                .iter_mut()
                .find(|s| s.frame.instance == id)
            {
                origin.drafts = drafts;
                if !active {
                    origin.locals = std::mem::take(&mut ui.instance);
                }
            }
            if !active {
                ui.instance = std::mem::take(&mut self.ui.instance);
            }
            self.ui = ui;
        }
        if let Some(snapshot) = self.scripts.pending_edit.take()
            && result.is_err()
        {
            snapshot.restore(self);
        }
        result
    }

    fn script_failure(&mut self, error: anyhow::Error) -> i16 {
        // Preserve the failed scene identity for diagnostics and cleanup,
        // but never expose a partial frame or a resumable controller.
        self.unwind();
        self.scripts.stack[0].vm = None;
        self.cancel();
        self.report_failure("Menu script failed", error);
        ServiceCue::Error.raw()
    }

    /// Admit the player's menu only after its first layout succeeds. Until
    /// then the scene still owns input, audio and the original checkpoint.
    pub(crate) fn prime_player_menu(mut self) -> Result<(Option<Self>, i16)> {
        let cue = self.prime_page();
        let opened = cue.is_ok();
        let cue = match cue {
            Ok(cue) => cue.unwrap_or(ServiceCue::MenuOpen.raw()),
            Err(error) => self.script_failure(error),
        };
        if let Some(error) = self.take_failure() {
            return Err(error);
        }
        Ok((opened.then_some(self), cue))
    }

    /// Advance normally, also reporting each returned screen's last state,
    /// innermost first. Normal simulation never retains discarded instances.
    pub fn step_traced(&mut self, input: FieldInput) -> (Option<i16>, Vec<UiState>) {
        self.scripts.returns = Some(Vec::new());
        let cue = self.step(input);
        (cue, self.scripts.returns.take().unwrap_or_default())
    }

    pub fn step(&mut self, input: FieldInput) -> Option<i16> {
        if self.closed {
            return None;
        }
        if self.escape(input) {
            return Some(ServiceCue::Cancel.raw());
        }
        match self.transaction(|menu| menu.run_menu(input, None, None, None)) {
            Ok(cue) => cue.map(ServiceCue::raw),
            Err(error) => Some(self.script_failure(error)),
        }
    }

    /// Field, combat and service menus all use this dispatch path. A scene
    /// can resolve input on its own clock and lend its data for this tick.
    pub(super) fn run_menu(
        &mut self,
        raw: FieldInput,
        resolved: Option<Input>,
        combat: Option<Combat<'_>>,
        service: Option<ServiceView<'_>>,
    ) -> Result<Option<ServiceCue>> {
        self.prepare_scripts()?;
        if self.controlled() && self.busy && matches!(self.page(), Page::Monsters | Page::Figurines)
        {
            self.publish_layout(combat, service)?;
            return Ok(None);
        }

        // Resolve physical input once, regardless of how many VMs or passes
        // run this tick. Scene-supplied actions already have a repeat clock.
        let navigation = raw.navigation();
        let held = navigation.map(|(held, _)| held);
        let mut repeat = self.repeat.clone();
        let action = resolved.unwrap_or_else(|| {
            let directions = std::array::from_fn(|i| {
                let (held, pressed) = navigation[i];
                repeat[i].step(
                    held,
                    pressed || held && !self.held[i],
                    self.tick.wrapping_add(1),
                )
            });
            super::super::resolve_input(raw, directions)
        });
        // Block only a continuous horizontal hold across display confirmation.
        self.customize.display_input_blocked &=
            (self.held[0] || self.held[1]) && (held[0] || held[1]);
        let cue = self.run_frame(raw, action, combat, service)?;
        // A slide can suspend repeat until its first interactive pose.
        if !std::mem::take(&mut self.scripts.defer_repeat) && resolved.is_none() {
            self.held = held;
            self.repeat = repeat;
        }
        Ok(cue)
    }

    fn run_frame(
        &mut self,
        raw: FieldInput,
        action: Input,
        combat: Option<Combat<'_>>,
        service: Option<ServiceView<'_>>,
    ) -> Result<Option<ServiceCue>> {
        if !self.controlled() {
            let (transition, cue) = self.resume_pass(raw, action, service, Pass::Inline, combat)?;
            // A new two-pass controller has just produced its first layout.
            // Only it may consume this same edge, never a child or parent.
            if !matches!(transition, Transition::Stay) || !self.controlled() {
                self.tick = self.tick.wrapping_add(1);
                if self.scripts.pending.is_some() && matches!(transition, Transition::Stay) {
                    self.advance_entry()?;
                }
                let returning = matches!(transition, Transition::Leave);
                let cue = self.transition(transition, cue)?;
                let initial = self.prime_stack(service, combat)?;
                if returning && self.controlled() && !self.closed && !self.returned_to_strip() {
                    self.publish_layout(combat, service)?;
                }
                return Ok(cue.or(initial));
            }
        }

        self.tick = self.tick.wrapping_add(1);
        let cue = if self.busy {
            None
        } else {
            self.dispatch_page(raw, action, combat, service)?
        };
        self.clamp_party_view();
        if self.returned_to_strip() {
            return Ok(cue);
        }
        if !self.closed || (self.page() == Page::Main && self.controlled()) {
            if self.controlled() {
                self.publish_layout(combat, service)?;
            } else {
                return Ok(cue.or(self.prime_stack(service, combat)?));
            }
        }
        Ok(cue)
    }

    fn returned_to_strip(&self) -> bool {
        self.in_battle() && self.scripts.battle.is_some() && !self.battle_child_active()
    }

    fn advance_entry(&mut self) -> Result<()> {
        let page = self
            .scripts
            .pending
            .take()
            .context("no pending destination")?;
        // System can itself be the root of an event call. Resolve the
        // handoff before removing the only VM that can report its failure.
        let key = Key::new(page.screen())?;
        let vm = self.child_controller(&key, Caller::Engine, None)?;
        let mut editor = None;
        if self.page() == Page::Character {
            self.back(Page::Main);
        } else if self.page() == Page::System && self.scripts.has_waiter() {
            editor = self.scripts.stack.last_mut().unwrap().editor.take();
            self.pop_screen();
        }
        self.mount_child(key, Some(page), vm);
        self.scripts.stack.last_mut().unwrap().editor = editor;
        self.begin_opening();
        if matches!(page, Page::Slots(_)) {
            self.slot_consent = None;
            if self.slots.is_none() {
                self.command = Some(crate::menu::Command::ReadSlots);
                self.busy = true;
            }
        }
        Ok(())
    }

    fn controlled(&self) -> bool {
        self.script_frame().is_some_and(|frame| frame.managed)
    }

    /// Both inline and two-pass controllers use the same stack. Push awaits
    /// a result, Open resumes on the next tick without a reply.
    fn transition(
        &mut self,
        transition: Transition,
        cue: Option<ServiceCue>,
    ) -> Result<Option<ServiceCue>> {
        match transition {
            Transition::Open { key, finish_picker } => {
                // A failed selection is normal gameplay. No child was
                // started, so let the requesting task finish its tick.
                if !self.push_child(key, None, finish_picker)? {
                    self.scripts.stack.last_mut().unwrap().resume = Resume::NextTick;
                    return Ok(Some(ServiceCue::Error));
                }
            }
            Transition::Push(key, request) => {
                if !self.push_child(key.clone(), request.as_ref(), false)? {
                    ensure!(request.is_some(), "menu screen {key} is unavailable");
                    self.complete_unavailable()?;
                }
            }
            Transition::Show(key, admission) => {
                // Items and Status validate the target before the closing slide.
                let rename = (admission == Some(Page::Rename))
                    .then(|| std::mem::take(&mut self.drafts_mut().rename));
                self.push_screen(key, admission)?;
                if let Some(rename) = rename {
                    self.drafts_mut().rename = rename;
                }
                self.begin_opening();
            }
            Transition::Back {
                fallback, arrival, ..
            } => {
                self.back(fallback);
                if arrival {
                    self.begin_opening();
                }
            }
            Transition::Enter => self.advance_entry()?,
            Transition::Home => self.return_to_main(),
            Transition::Stay | Transition::Leave => {}
        }
        Ok(cue)
    }

    fn complete_unavailable(&mut self) -> Result<()> {
        self.scripts
            .stack
            .last_mut()
            .and_then(|s| s.vm.as_mut())
            .context("missing typed screen caller")?
            .complete_screen(&editor::UNAVAILABLE)?;
        Ok(())
    }

    fn dispatch_page(
        &mut self,
        input: FieldInput,
        action: Input,
        combat: Option<Combat<'_>>,
        service: Option<ServiceView<'_>>,
    ) -> Result<Option<ServiceCue>> {
        let mut cue = None;
        for _ in 0..STACK_LIMIT {
            if self.closed || !self.controlled() {
                return Ok(cue);
            }
            let instance = self.script_instance();
            let (transition, sound) =
                self.resume_pass(input, action, service, Pass::Update, combat)?;
            let handoff = matches!(transition, Transition::Back { handoff: true, .. });
            cue = cue.or(self.transition(transition, sound)?);
            if !handoff {
                return Ok(cue);
            }
            ensure!(self.script_instance() != instance, "invalid page handoff");
            self.prime_stack(service, combat)?;
        }
        anyhow::bail!("too many menu handoffs in a tick")
    }

    pub(in crate::menu) fn refresh_layout(&mut self) -> Result<()> {
        if self.controlled() && !self.closed {
            self.transaction(|menu| menu.publish_layout(None, None))?;
        }
        Ok(())
    }

    fn publish_layout(
        &mut self,
        combat: Option<Combat<'_>>,
        service: Option<ServiceView<'_>>,
    ) -> Result<()> {
        // An update suspended on ui::push still has to finish. Its last
        // complete frame stays visible until the next input tick.
        if self
            .scripts
            .stack
            .last()
            .is_some_and(|s| s.resume.expects_reply())
        {
            return Ok(());
        }
        let (transition, _) =
            self.resume_pass(Default::default(), None, service, Pass::Layout, combat)?;
        ensure!(
            matches!(transition, Transition::Stay) && self.controlled(),
            "a page layout must yield with ui::next_tick()"
        );
        Ok(())
    }

    pub(super) fn escape(&mut self, input: FieldInput) -> bool {
        use resonance_events::input::Button;
        if input.held_buttons.contains(Button::Cancel) && input.held_buttons.contains(Button::Menu)
        {
            self.scripts.escape = self.scripts.escape.saturating_add(1);
            if self.scripts.escape >= 120 && !self.busy {
                self.cancel();
                return true;
            }
        } else {
            self.scripts.escape = 0;
        }
        false
    }

    /// Publish an initial frame with neutral input, without advancing the
    /// scene controller or letting one Confirm affect two screens.
    pub fn prime(&mut self) -> Result<Option<i16>> {
        self.prime_with_service(None)
    }

    pub(super) fn prime_with_service(
        &mut self,
        service: Option<ServiceView<'_>>,
    ) -> Result<Option<i16>> {
        self.transaction(|menu| menu.prime_stack(service, None))
            .map(|cue| cue.map(ServiceCue::raw))
    }

    fn prime_stack(
        &mut self,
        service: Option<ServiceView<'_>>,
        combat: Option<Combat<'_>>,
    ) -> Result<Option<ServiceCue>> {
        let mut cue = None;
        while !self.closed
            && self
                .scripts
                .stack
                .last()
                .is_some_and(|s| s.resume == Resume::Start)
        {
            // The battle owner lends the roster and combat context together.
            // A linked screen may query either during its very first layout.
            if self
                .scripts
                .battle
                .as_ref()
                .is_some_and(|s| matches!(s.view, crate::battle::command::View::Strip))
                && self.battle_child_active()
                && self.resources.is_some()
                && !self.in_battle()
            {
                break;
            }
            let (transition, extra) =
                self.resume_pass(FieldInput::default(), None, service, Pass::Start, combat)?;
            cue = cue.or(self.transition(transition, extra)?);
        }
        Ok(cue)
    }

    fn resume_pass(
        &mut self,
        input: FieldInput,
        action: Input,
        service: Option<ServiceView<'_>>,
        pass: Pass,
        combat: Option<Combat<'_>>,
    ) -> Result<(Transition, Option<ServiceCue>)> {
        let depth = self
            .scripts
            .stack
            .len()
            .checked_sub(1)
            .context("missing active screen")?;
        self.resume_at(depth, pass, (input, action), service, combat)
    }

    fn resume_at(
        &mut self,
        depth: usize,
        pass: Pass,
        (input, action): (FieldInput, Input),
        service: Option<ServiceView<'_>>,
        combat: Option<Combat<'_>>,
    ) -> Result<(Transition, Option<ServiceCue>)> {
        let waiting = self.scripts.has_waiter();
        let stack = &mut self.scripts.stack;
        let active = depth + 1 == stack.len();
        let instance = &mut stack[depth];
        let pass = if instance.resume == Resume::Start {
            Pass::Start
        } else {
            pass
        };
        let key = instance.key.clone();
        let catalog = self.scripts.catalog.as_ref().unwrap().clone();
        let program = catalog
            .programs
            .get(&key)
            .with_context(|| format!("unprepared menu screen {key}"))?;
        let mut vm = match instance.vm.take() {
            Some(vm) => vm,
            None => catalog.start_controller(&key, Caller::Engine, None)?,
        };
        let resume = instance.resume.clone();
        let managed = instance.frame.managed;
        let result = instance.result;
        let mut memory = Memory::default();

        if let Some(message) = &self.notice {
            if self.popup_notice.as_ref() != Some(message) {
                self.popup_notice = Some(message.clone());
            }
        }
        let mut host = Host {
            access: instance.admission,
            locals: std::mem::take(if active {
                &mut self.ui.instance
            } else {
                &mut instance.locals
            }),
            cache: Default::default(),
            combat,
            pass,
            root: depth == 0,
            entering: active && instance.opening != Opening::Idle && pass != Pass::Update,
            slot_confirmation: self.slot_consent,
            service,
            menu: self,
            catalog: &catalog,
            key: &key,
            program,
            frame: Frame {
                managed: pass == Pass::Update && resume.expects_reply() && managed,
                ..Frame::default()
            },
            input,
            action,
            transition: Transition::Stay,
            result,
            cue: None,
            panel: false,
            scene: None,
            glyphs: 0,
            texts: Default::default(),
            clip_depth: 0,
        };
        let result = (|| -> Result<_> {
            match resume {
                Resume::Start | Resume::Push(_) => {}
                Resume::NextTick | Resume::Open(_) => vm.complete(None, &mut memory)?,
            }
            let outcome = vm
                .run(&mut host, &mut memory, INSTRUCTION_LIMIT)
                .map_err(|error| anyhow::anyhow!("{error} at {:?}", vm.source_trace(error.pc)))?;
            ensure!(
                !matches!(pass, Pass::Update | Pass::Layout) || host.frame.managed,
                "controller omitted page::begin()"
            );
            ensure!(
                !host.panel && host.scene.is_none() && host.clip_depth == 0,
                "unfinished draw scope"
            );
            ensure!(
                host.frame.panel.is_none() || host.frame.themed(),
                "a party panel requires a stock background"
            );
            Ok(outcome.event)
        })();
        let event = result.with_context(|| format!("menu {key}"))?;
        let Host {
            mut frame,
            locals,
            mut transition,
            cue,
            result,
            ..
        } = host;
        let instance = &mut self.scripts.stack[depth];
        if active && pass != Pass::Update {
            instance.opening = Opening::Idle;
        }
        if active {
            self.ui.instance = locals;
        } else {
            instance.locals = locals;
        }
        instance.result = result;
        if event == RunEvent::Halted {
            ensure!(
                matches!(transition, Transition::Stay | Transition::Leave),
                "cannot navigate while returning"
            );
            transition = match instance.admission {
                // Automatic commands preserve the header's slide and return
                // pose. Explicit calls always resume their suspended caller.
                Some(Page::System) if !waiting => Transition::Back {
                    fallback: Page::Main,
                    arrival: false,
                    handoff: true,
                },
                Some(Page::System) if self.scripts.pending.is_some() => {
                    if let Some(call) = &mut instance.editor {
                        call.forwarded = Some(vm.result_values().context("missing System reply")?);
                    }
                    Transition::Enter
                }
                Some(_) if !waiting && program.authored().is_some_and(|m| m.screen.is_some()) => {
                    Transition::Home
                }
                _ => Transition::Leave,
            };
        }
        // A pending operation belongs to the screen that issued it. In
        // particular the save worker only accepts commands on the file browser.
        ensure!(
            !self.busy || matches!(transition, Transition::Stay),
            "cannot leave {key} with a pending operation"
        );
        if matches!(
            transition,
            Transition::Push(..) | Transition::Open { .. } | Transition::Show(..)
        ) {
            ensure!(active, "cannot navigate during a battle editor");
            ensure!(
                self.scripts.pending.is_none(),
                "destination already committed"
            );
            ensure!(
                self.scripts
                    .battle
                    .as_ref()
                    .is_none_or(|s| s.submission.is_none()),
                "cannot open a child and submit a battle order together"
            );
        }
        if matches!(transition, Transition::Leave) {
            let reply = if let Some(call) = &mut instance.editor
                && call.forwarded.is_some()
            {
                call.forwarded.take()
            } else if program.authored().is_some_and(|m| m.screen.is_some()) {
                Some(vm.result_values().with_context(|| {
                    format!("typed screen {key} must return its result from run()")
                })?)
            } else {
                None
            };
            if depth == 0 {
                self.scripts.outcome = match reply {
                    Some(values) => RootOutcome::Typed(values),
                    None => RootOutcome::Scalar(result),
                };
                self.closed = true;
            } else {
                let parent = &mut self.scripts.stack[depth - 1];
                // The VM checks the suspension kind and reply type within the
                // child's transaction. The caller runs on its own next tick.
                if parent.resume.expects_reply() {
                    let caller = parent.vm.as_mut().context("missing screen caller")?;
                    match reply {
                        Some(values) => caller.complete_screen(&values)?,
                        None => caller.complete(Some(result), &mut memory)?,
                    }
                }
                self.pop_screen();
            }
        } else {
            instance.vm = Some(vm);
            instance.resume = match &transition {
                Transition::Push(key, _) => Resume::Push(key.clone()),
                Transition::Open { key, .. } => Resume::Open(key.clone()),
                _ => Resume::NextTick,
            };
            // A push can suspend an inline task before it draws anything.
            // Keep the last complete frame until the caller reaches next_tick,
            // just as for a separate update and layout.
            if pass != Pass::Update && !(pass == Pass::Inline && instance.resume.expects_reply()) {
                frame.instance = instance.frame.instance;
                frame.ui = self.ui.clone();
                if !active {
                    frame.ui.instance = instance.locals.clone();
                }
                instance.frame = frame;
            }
        }
        Ok((transition, cue))
    }
}

#[derive(Default)]
pub(crate) struct EditorVisit {
    pub cue: Option<ServiceCue>,
    pub closed: bool,
    pub changed: bool,
    pub service: Option<Service>,
    pub edit: Option<crate::menu::techniques::Edit>,
}

impl Menu {
    // An editor owns the page and the clock. The root may translate its
    // input, but may neither navigate the editor nor consume its VM reply.
    pub(super) fn battle_command_input(
        &mut self,
        raw: FieldInput,
        action: Input,
    ) -> Result<ExternalStep> {
        ensure!(self.scripts.stack.len() >= 2, "missing battle editor");
        if self.escape(raw) {
            return Ok(ExternalStep {
                cue: None,
                closed: true,
            });
        }
        self.transaction(|menu| {
            let managed = menu.scripts.stack[0].frame.managed;
            let pass = if managed { Pass::Update } else { Pass::Inline };
            let (_, cue) = menu.resume_at(0, pass, (raw, action), None, None)?;
            if managed && !menu.closed {
                menu.resume_at(0, Pass::Layout, Default::default(), None, None)?;
            }
            Ok(ExternalStep {
                cue: cue.map(ServiceCue::raw),
                closed: menu.closed,
            })
        })
    }

    /// Lend the live roster to the script without constructing a field save.
    /// Successful layout returns the edited draft. Combat applies any live
    /// effects before publishing it to the persistent party.
    pub(crate) fn battle_editor_tick(
        &mut self,
        party: &mut Option<Box<resonance_events::party::Party>>,
        input: Option<(FieldInput, Input)>,
        combat: Option<Combat<'_>>,
    ) -> Result<EditorVisit> {
        ensure!(party.is_some(), "missing battle menu party");
        self.scripts.draft = party.take();
        self.scripts.edited_service = None;
        self.party_changed = false;
        let result = self.transaction(|menu| {
            if menu.closed {
                Ok(None)
            } else if let Some((raw, action)) = input {
                menu.run_menu(raw, Some(action), combat, None)
            } else {
                menu.prime_stack(None, combat)
            }
        });
        let edit = self.scripts.edit.take();
        let changed = self.party_changed;
        *party = self.scripts.draft.take();
        let cue = result.with_context(|| format!("battle editor {}", self.page().screen()))?;
        Ok(EditorVisit {
            cue,
            closed: self.closed || (self.scripts.battle.is_some() && !self.battle_child_active()),
            service: self.scripts.edited_service.take(),
            changed,
            edit,
        })
    }
}
