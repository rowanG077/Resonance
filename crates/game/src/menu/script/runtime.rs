use super::catalog::Caller;
use super::*;
use crate::battle::command::View;
use crate::menu::Drafts;
use crate::menu::techniques::Combat;
use anyhow::bail;
use resonance_events::menu::{Request, Target};
use std::mem::take;

const STACK_LIMIT: usize = 16;

/// One successful controller transaction, regardless of which scene lends
/// it a party or an input sample. Only the scene owner commits its request.
#[derive(Default)]
pub struct Visit {
    pub cue: Option<ServiceCue>,
    pub closed: bool,
    pub battle: Option<crate::battle::command::MenuOrder>,
    pub(crate) changed: bool,
    pub(crate) service: Option<Service>,
    pub(crate) edit: Option<crate::menu::techniques::Edit>,
    pub(crate) order: service::Request,
    pub(crate) title: Option<title::State>,
}

impl Visit {
    pub(crate) fn raw_cue(&self) -> Option<i16> {
        self.cue.map(ServiceCue::raw)
    }
}

/// A child and its first layout must observe the parent's request. The
/// rollback image stays local to the tick and never escapes to a caller.
#[derive(Default)]
pub(super) struct Tick<'a> {
    input: FieldInput,
    action: Input,
    combat: Option<Combat<'a>>,
    service: Option<Vendor<'a>>,
    pub(super) effects: Visit,
    pub(super) underlay: bool,
}

impl<'a> Tick<'a> {
    pub(super) fn vendor(activity: &'a crate::field::Activity, party: &'a Party) -> Self {
        Self {
            service: Some(Vendor { activity, party }),
            ..Default::default()
        }
    }
}

/// A task owns its continuation. A freshly mounted task hasn't published
/// a frame. Only ui::push suspends with a return slot to fill.
#[derive(Clone, Default)]
enum Controller {
    #[default]
    Lazy,
    Prepared(Vm),
    Tick(Vm),
    Open(Vm, Key),
    Push(Vm, Key),
}

impl Controller {
    fn fresh(&self) -> bool {
        matches!(self, Self::Lazy | Self::Prepared(_))
    }

    fn expects_reply(&self) -> bool {
        matches!(self, Self::Push(..))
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

resonance_events::scene_state! {
    #[derive(Clone)]
    struct Instance {
        editor: Option<EditorCall>,
        key: Key = key,
        // A standalone script can be running over a page without acquiring
        // that page's operations. Only admission grants the capability.
        admission: Option<Page> = admission,
        // Script-only screens have no separate page admission for their first layout.
        opening: Opening = if admission.is_none() { Opening::Enter } else { Opening::Idle },
        controller: Controller = vm.map_or(Controller::Lazy, Controller::Prepared),
        locals: ui::Slots,
        drafts: Arc<Drafts>,
        result: i32,
        frame: Frame = Frame { instance, ..Default::default() },
    }
    fn new(instance: u64, key: Key, admission: Option<Page>, vm: Option<Vm>) -> Self;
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
    pub(in crate::menu) draft: Option<Party>,
    pub(in crate::menu) pending: Option<Page>,
    pub(in crate::menu) defer_repeat: bool,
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
    // Only mounting and unmounting may observe an empty stack.
    fn current(&self) -> &Instance {
        self.stack.last().unwrap()
    }

    fn current_mut(&mut self) -> &mut Instance {
        self.stack.last_mut().unwrap()
    }

    pub(super) fn catalog(&self) -> Result<&Arc<Catalog>> {
        self.catalog.as_ref().context("missing menu catalogue")
    }

    fn strip(&self) -> bool {
        matches!(self.battle.as_ref().map(|b| &b.view), Some(View::Strip))
    }

    pub(in crate::menu) fn drafts(&self) -> &Drafts {
        &self.current().drafts
    }

    pub(in crate::menu) fn drafts_mut(&mut self) -> &mut Drafts {
        Arc::make_mut(&mut self.current_mut().drafts)
    }

    pub(in crate::menu) fn at(page: Page) -> Self {
        let mut runtime = Self::default();
        runtime.mount(Key::new(page.screen()).unwrap(), Some(page), None);
        runtime
    }

    pub(super) fn has_waiter(&self) -> bool {
        self.current().editor.is_some()
            || matches!(self.stack.as_slice(), [.., parent, _]
                 if matches!(parent.controller, Controller::Open(..) | Controller::Push(..)))
    }

    // A scene can construct its root before loading the catalogue. The VM
    // starts lazily on the first pass, without a second navigation state.
    fn mount(&mut self, key: Key, admission: Option<Page>, vm: Option<Vm>) {
        if self.stack.is_empty() {
            self.outcome = RootOutcome::Pending;
        }
        self.serial = self.serial.wrapping_add(1);
        self.stack
            .push(Instance::new(self.serial, key, admission, vm));
    }
}

impl crate::menu::Resources {
    pub(super) fn menu_catalog(&self) -> Result<Arc<Catalog>> {
        match &self.scripts {
            Some(catalog) => Ok(catalog.clone()),
            None => Catalog::prepare(&self.files).map(Arc::new),
        }
    }
}

impl InstalledScreen {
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
            None if caller == Caller::Engine && Page::editor(self.access).is_some() => {
                (Some(&*editor::INTERFACE), &editor::CURRENT[..])
            }
            None => (None, &[][..]),
        };
        self.check(key, caller, expected)?;
        let program = &self.program;
        Vm::with_values(program.clone(), program.entry(), args)
            .with_context(|| format!("starting menu screen {key}"))
    }
}

impl Menu {
    // Only the strip can lend a new child the battle roster and canvas.
    // An admitted editor already has both.
    fn can_push_script(&self) -> bool {
        self.scripts.battle.is_none() || self.battle_child_active() || self.scripts.strip()
    }

    fn pop_screen(&mut self) {
        if let Some(trace) = &mut self.scripts.returns {
            trace.push(self.ui.clone());
        }
        let screen = self.scripts.stack.pop().unwrap();
        if matches!(screen.admission, Some(Page::Slots(_))) && !self.has_file_browser() {
            self.slots = None;
        }
        if let Some(call) = screen.editor {
            self.character = call.character;
        }
        let parent = self.scripts.stack.last_mut();
        self.ui.instance = parent.map(|p| take(&mut p.locals)).unwrap_or_default();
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
        self.scripts.current_mut().opening = Opening::Enter;
    }

    pub(in crate::menu) fn opening(&self) -> bool {
        self.scripts.current().opening != Opening::Idle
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
            && !matches!(root.controller, Controller::Open(..) | Controller::Push(..)))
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
        if self.scripts.stack[0].admission == Some(Page::Main) {
            self.unwind_to_caller();
        } else {
            self.start_at(Page::Main);
        }
        self.scripts.pending = None;
        self.scripts.current_mut().opening = Opening::Return(source);
        self.clamp_party_view();
    }
}

impl Menu {
    /// A strip may submit a command each frame or await a typed editor.
    /// Only the first kind of strip continues running under the editor.
    pub(crate) fn awaiting_battle_editor(&self) -> bool {
        matches!(self.scripts.stack.as_slice(), [_, child, ..] if child.editor.is_some())
    }

    pub(crate) fn enter_battle_page(&mut self, page: Page) -> Result<()> {
        self.scripts
            .battle
            .is_some()
            .require("expected the battle command screen")?;
        View::Editor(page).page().runtime()?;
        if self.awaiting_battle_editor() {
            (self.page() == page).require("wrong battle editor request")?;
        } else {
            (!self.battle_child_active()).require("battle editor already open")?;
            self.visit(Key::new(page.screen())?, Entry::Battle(page), None)?;
        }
        // The very first layout must see the admitted page, before the next
        // live input sample refreshes the command snapshot.
        self.scripts.battle.as_mut().unwrap().view = View::Editor(page);
        Ok(())
    }

    pub(crate) fn reject_battle_editor(&mut self) -> Result<()> {
        self.awaiting_battle_editor()
            .require("expected a typed battle editor")?;
        self.pop_screen();
        self.complete_unavailable()
    }

    /// A cast or failed draw can remove a branch before a child answers.
    /// Drop the waiting VM with it. An activation expects no value, so the
    /// original controller can continue without inventing a reply.
    fn unwind_to_caller(&mut self) {
        let interrupted =
            self.scripts.stack.len() > 1 && self.scripts.stack[0].controller.expects_reply();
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

    pub(super) fn main_links(&self) -> &[catalog::Link] {
        self.scripts
            .catalog
            .as_ref()
            .map(|catalog| catalog.links(Page::Main.screen()))
            .unwrap_or_default()
    }

    pub fn main_entries(&self) -> impl ExactSizeIterator<Item = (Option<Page>, &str)> {
        self.main_links()
            .iter()
            .map(|link| (Page::editor(link.access), link.entry.label.as_str()))
    }

    pub(super) fn link_enabled(&self, link: &catalog::Link, from_main: bool) -> bool {
        match Page::editor(link.access) {
            None => link.access == Service::Script && self.can_push_script(),
            Some(page) => {
                (from_main && page.screen() == link.key.as_str() || self.can_enter_field_page())
                    && self.field_service(link.access)
            }
        }
    }

    pub fn main_entry_key(&self, index: usize) -> Option<&Key> {
        self.main_links().get(index).map(|link| &link.key)
    }

    pub fn main_entry_index(&self, key: &str) -> Option<usize> {
        self.main_links()
            .iter()
            .position(|link| link.key.as_str() == key)
    }

    /// The command owning this branch, including when a System popup has
    /// already handed off to a file browser or Customize.
    fn main_command_key(&self) -> &str {
        let stack = &self.scripts.stack;
        let command = match stack.as_slice() {
            [main, child, ..] if main.admission == Some(Page::Main) => {
                if let Controller::Open(_, key) | Controller::Push(_, key) = &main.controller {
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
        let s = self.scripts.stack.last()?;
        (!s.controller.fresh()).then_some(&s.frame)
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
            _ => bail!("menu target requires a separate service"),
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
            return operation.complete(Some(0)).runtime();
        };
        match (&self.scripts.outcome, input) {
            (RootOutcome::Scalar(value), None) => events.finish_screen_choice(operation, *value),
            (RootOutcome::Typed(values), Some(_)) => events.finish_screen(operation, values),
            (RootOutcome::Cancelled, _) => {
                events.cancel_screen(operation);
                Ok(())
            }
            _ => bail!("screen {key} closed without returning its result"),
        }
    }

    pub fn prepare_scripts(&mut self) -> Result<()> {
        if self.scripts.catalog.is_some() {
            return Ok(());
        }
        let catalog = match &self.resources {
            Some(resources) => resources.menu_catalog()?,
            None => Catalog::stock()?,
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
        self.refresh_layout()?;
        self.prime()
    }

    /// Resolve the new task before replacing the current stack. Event roots
    /// and pushed editors use the same admission and cursor restoration.
    pub(super) fn open_root(
        &mut self,
        key: Key,
        caller: Caller,
        request: Option<&ScreenRequest>,
    ) -> Result<()> {
        self.prepare_scripts()?;
        self.visit(key, Entry::Root(caller), request)?;
        Ok(())
    }

    pub(super) fn can_enter_field_page(&self) -> bool {
        self.checkpoint.is_some()
            && !self.in_battle()
            && self.scripts.battle.is_none()
            && self.scripts.pending.is_none()
            && !self.busy
            && !self.closed
    }

    /// Resolve every incoming screen through the same gate before releasing
    /// a parent VM or consuming its private cursor and pending reply.
    fn visit(
        &mut self,
        key: Key,
        entry: Entry,
        request: Option<&ScreenRequest>,
    ) -> Result<Option<ServiceCue>> {
        use Entry::*;
        let target = self.scripts.catalog()?.screen(&key)?;
        let access = target.access;
        let page = match entry {
            Subview(page) => page,
            Pending(page) | Battle(page) => Some(page),
            Root(Caller::Event) => Page::editor(access),
            Root(_) => None,
            _ => {
                (access != Service::Scene)
                    .require_with(|| format!("page operation unavailable on {key}"))?;
                Page::editor(access)
            }
        };
        let caller = if let Root(caller) = entry {
            caller
        } else {
            (self.scripts.stack.len() < STACK_LIMIT).require("menu stack limit exceeded")?;
            if access == Service::Script && !self.can_push_script() {
                bail!("open {key} from the battle strip, outside target or item selection");
            }
            if entry == Push {
                Caller::Menu
            } else {
                Caller::Engine
            }
        };
        let vm = target.start_controller(&key, caller, request)?;
        let character = self.character;
        if let Some(page) = page
            && matches!(entry, Root(_) | Push | Activate | Picker)
            && !self.admit_editor(access, page, request)
        {
            // A failed selection is normal gameplay. Finish a typed call or
            // resume the requesting task without suspending a second frame.
            match entry {
                Root(_) => {
                    self.scripts.outcome = RootOutcome::Typed(editor::UNAVAILABLE.into());
                    self.closed = true;
                }
                Push => {
                    request
                        .is_some()
                        .require_with(|| format!("menu screen {key} is unavailable"))?;
                    self.complete_unavailable()?;
                }
                _ => return Ok(Some(ServiceCue::Error)),
            }
            return Ok(None);
        }

        let mut editor = (page.is_some() && (matches!(entry, Root(_)) || request.is_some()))
            .then_some(EditorCall {
                character,
                forwarded: None,
            });
        let mut rename = None;
        match entry {
            Root(caller) => {
                self.scripts.stack.clear();
                self.ui.instance = Default::default();
                self.scripts.pending = None;
                self.direct = caller == Caller::Event;
            }
            Picker => self.back(Page::Main),
            Subview(Some(Page::Rename)) => rename = Some(take(&mut self.drafts_mut().rename)),
            Pending(_) if self.page() == Page::Character => self.back(Page::Main),
            Pending(_) if self.page() == Page::System && self.scripts.has_waiter() => {
                editor = self.scripts.current_mut().editor.take();
                self.pop_screen();
            }
            _ => {}
        }
        if let Some(parent) = self.scripts.stack.last_mut() {
            // A failed selection leaves the picker live. Once accepted,
            // Main owns the activation even when a picker made the request.
            if matches!(entry, Activate | Picker) {
                parent.controller = match take(&mut parent.controller) {
                    Controller::Tick(vm) | Controller::Open(vm, _) | Controller::Push(vm, _) => {
                        Controller::Open(vm, key.clone())
                    }
                    fresh => fresh,
                };
            }
            parent.locals = take(&mut self.ui.instance);
        }
        self.scripts.mount(key, page, Some(vm));
        self.scripts.current_mut().editor = editor;
        if let Some(draft) = rename {
            self.drafts_mut().rename = draft;
        }
        if !matches!(entry, Battle(_)) {
            self.begin_opening();
        }
        if matches!(entry, Pending(Page::Slots(_))) {
            self.slot_consent = None;
            if self.slots.is_none() {
                self.queue_file(crate::menu::Command::ReadSlots);
            }
        }
        Ok(None)
    }

    // All passes in one tick share a rollback point, even across screen
    // transitions. Drafts, UI and the party fork on their first edit.
    fn transaction<'a>(
        &mut self,
        mut tick: Tick<'a>,
        run: impl FnOnce(&mut Self, &mut Tick<'a>) -> Result<Option<ServiceCue>>,
    ) -> Result<Visit> {
        let origin = self.scripts.current();
        let (id, drafts) = (origin.frame.instance, origin.drafts.clone());
        let mut ui = self.ui.clone();
        let committed = self.customize.committed;
        let party = self.has_party().then(|| self.party().clone());
        let changed = self.party_changed;
        let random = self.progress().map(|p| p.gameplay_random);
        match run(self, &mut tick) {
            Ok(cue) => {
                tick.effects.cue = cue;
                tick.effects.changed = self.party_changed;
                tick.effects.closed = self.closed;
                Ok(tick.effects)
            }
            Err(error) => {
                // Preserve the failed scene identity while undoing edits to
                // the originating instance, even if a child is active now.
                self.scripts.outcome = RootOutcome::Cancelled;
                self.customize.committed = committed;
                let active = self.script_instance() == id;
                let stack = &mut self.scripts.stack;
                if let Some(origin) = stack.iter_mut().find(|s| s.frame.instance == id) {
                    origin.drafts = drafts;
                    if !active {
                        origin.locals = take(&mut ui.instance);
                    }
                }
                if !active {
                    ui.instance = take(&mut self.ui.instance);
                }
                self.ui = ui;
                self.party_changed = changed;
                if let Some(party) = party {
                    *self.party_mut() = party;
                }
                if let Some(random) = random {
                    self.checkpoint
                        .as_mut()
                        .unwrap()
                        .progress_mut()
                        .gameplay_random = random;
                }
                Err(error)
            }
        }
    }

    fn script_failure(&mut self, error: anyhow::Error) -> i16 {
        // Preserve the failed scene identity for diagnostics and cleanup,
        // but never expose a partial frame or a resumable controller.
        self.unwind();
        self.scripts.stack[0].controller = Controller::Lazy;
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
        match self.tick_input(input, None, Tick::default()) {
            Ok(writes) => writes.raw_cue(),
            Err(error) => Some(self.script_failure(error)),
        }
    }

    /// The caller collects scene orders only after every pass has yielded.
    /// Behind an editor only the battle strip can translate its controller.
    pub(super) fn external(
        &mut self,
        input: FieldInput,
        action: Option<Input>,
        mut tick: Tick<'_>,
    ) -> Result<Visit> {
        (!tick.underlay || self.battle_child_active()).require("missing battle editor")?;
        if (!tick.underlay && self.closed) || self.escape(input) {
            tick.effects.closed = true;
            return Ok(tick.effects);
        }
        self.tick_input(input, action, tick)
    }

    /// Only input advances the simulation clock. An external scene can
    /// supply its own resolved action, including an explicit idle sample.
    fn tick_input(
        &mut self,
        raw: FieldInput,
        resolved: Option<Input>,
        mut tick: Tick<'_>,
    ) -> Result<Visit> {
        tick.input = raw;
        self.transaction(tick, |menu, sample| menu.run_menu(sample, resolved))
    }

    fn run_menu(
        &mut self,
        sample: &mut Tick<'_>,
        resolved: Option<Input>,
    ) -> Result<Option<ServiceCue>> {
        if sample.underlay {
            sample.action = resolved.flatten();
            let managed = self.scripts.stack[0].frame.managed;
            let pass = if managed { Pass::Update } else { Pass::Inline };
            let (_, cue) = self.resume(pass, sample)?;
            if managed && !self.closed {
                self.resume(Pass::Layout, sample)?;
            }
            return Ok(cue);
        }
        self.prepare_scripts()?;
        let raw = sample.input;
        if self.controlled() && self.busy && matches!(self.page(), Page::Monsters | Page::Figurines)
        {
            self.publish_layout(sample)?;
            return Ok(None);
        }

        // Resolve physical input once, regardless of how many VMs or passes
        // run this tick. Scene-supplied actions already have a repeat clock.
        let navigation = raw.navigation();
        let held = navigation.map(|(held, _)| held);
        let mut repeat = self.repeat.clone();
        sample.action = resolved.unwrap_or_else(|| {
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
        let cue = self.run_frame(sample)?;
        // A slide can suspend repeat until its first interactive pose.
        if !take(&mut self.scripts.defer_repeat) && resolved.is_none() {
            self.held = held;
            self.repeat = repeat;
        }
        Ok(cue)
    }

    fn run_frame(&mut self, sample: &mut Tick<'_>) -> Result<Option<ServiceCue>> {
        let inline = (!self.controlled())
            .then(|| self.resume(Pass::Inline, sample))
            .transpose()?;
        self.tick = self.tick.wrapping_add(1);
        // A newly managed layout may consume this same edge, never
        // a parent or child selected by a standalone controller.
        if let Some((transition, cue)) = inline
            && (!matches!(transition, Transition::Stay) || !self.controlled())
        {
            if self.scripts.pending.is_some() && matches!(transition, Transition::Stay) {
                self.advance_entry()?;
            }
            let returning = matches!(transition, Transition::Leave);
            let cue = self
                .transition(transition, cue)?
                .or(self.prime_stack(sample)?);
            if returning && !self.closed && !self.returned_to_strip() && self.controlled() {
                self.publish_layout(sample)?;
            }
            return Ok(cue);
        }

        let mut cue = None;
        if !self.busy {
            for handoffs in 1..=STACK_LIMIT {
                if self.closed || !self.controlled() {
                    break;
                }
                let id = self.script_instance();
                let (transition, sound) = self.resume(Pass::Update, sample)?;
                let handoff = matches!(transition, Transition::Back { handoff: true, .. });
                cue = cue.or(self.transition(transition, sound)?);
                if !handoff {
                    break;
                }
                (id != self.script_instance()).require("invalid page handoff")?;
                self.prime_stack(sample)?;
                (handoffs < STACK_LIMIT).require("too many menu handoffs in a tick")?;
            }
        }
        self.clamp_party_view();
        if !self.returned_to_strip() {
            match self.controlled() {
                true if !self.closed || self.page() == Page::Main => self.publish_layout(sample)?,
                false if !self.closed => cue = cue.or(self.prime_stack(sample)?),
                _ => {}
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
        self.visit(Key::new(page.screen())?, Entry::Pending(page), None)?;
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
            Transition::Visit(key, entry, request) => {
                return Ok(self.visit(key, entry, request.as_ref())?.or(cue));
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
        let Controller::Push(vm, _) = &mut self.scripts.current_mut().controller else {
            bail!("missing typed screen caller");
        };
        vm.complete_screen(&editor::UNAVAILABLE)?;
        Ok(())
    }

    pub(in crate::menu) fn refresh_layout(&mut self) -> Result<()> {
        if self.controlled() && !self.closed {
            self.transaction(Tick::default(), |menu, sample| {
                menu.publish_layout(sample).map(|()| None)
            })?;
        }
        Ok(())
    }

    fn publish_layout(&mut self, sample: &mut Tick<'_>) -> Result<()> {
        // An update suspended on ui::push still has to finish. Its last
        // complete frame stays visible until the next input tick.
        if self.scripts.current().controller.expects_reply() {
            return Ok(());
        }
        let (transition, _) = self.resume(Pass::Layout, sample)?;
        (matches!(transition, Transition::Stay) && self.controlled())
            .require("a page layout must yield with ui::next_tick()")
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
        self.prime_with(Tick::default())
    }

    pub(super) fn prime_with(&mut self, tick: Tick<'_>) -> Result<Option<i16>> {
        let result = self.transaction(tick, Self::prime_stack)?;
        Ok(result.raw_cue())
    }

    fn prime_stack(&mut self, sample: &mut Tick<'_>) -> Result<Option<ServiceCue>> {
        let mut cue = None;
        while !self.closed && self.scripts.current().controller.fresh() {
            // The battle owner lends the roster and combat context together.
            // A linked screen may query either during its very first layout.
            if self.scripts.strip()
                && self.battle_child_active()
                && self.resources.is_some()
                && !self.in_battle()
            {
                break;
            }
            let (transition, extra) = self.resume(Pass::Start, sample)?;
            cue = cue.or(self.transition(transition, extra)?);
        }
        Ok(cue)
    }

    fn resume(
        &mut self,
        pass: Pass,
        sample: &mut Tick<'_>,
    ) -> Result<(Transition, Option<ServiceCue>)> {
        let active = !sample.underlay;
        let depth = if active {
            self.scripts.stack.len().saturating_sub(1)
        } else {
            0
        };
        let catalog = self.scripts.catalog()?.clone();
        let instance = self
            .scripts
            .stack
            .get_mut(depth)
            .context("missing active screen")?;
        let key = instance.key.clone();
        let screen = catalog.screen(&key)?;
        // Inline entry may consume the edge. A neutral prime or layout must not.
        let (input, action) = match pass {
            Pass::Start | Pass::Layout => Default::default(),
            _ => (sample.input, sample.action),
        };
        let controller = take(&mut instance.controller);
        let pass = if controller.fresh() {
            Pass::Start
        } else {
            pass
        };
        let managed = pass == Pass::Update && controller.expects_reply() && instance.frame.managed;
        let (vm, complete) = match controller {
            Controller::Lazy => (screen.start_controller(&key, Caller::Engine, None)?, false),
            Controller::Prepared(vm) | Controller::Push(vm, _) => (vm, false),
            Controller::Tick(vm) | Controller::Open(vm, _) => (vm, true),
        };
        if self.notice.is_some() && self.popup_notice != self.notice {
            self.popup_notice.clone_from(&self.notice);
        }
        let mut ui = self.ui.clone();
        if !active {
            ui.instance.clone_from(&instance.locals);
        }
        Host {
            effects: &mut sample.effects,
            access: instance.admission,
            entering: active && instance.opening != Opening::Idle && pass != Pass::Update,
            frame: Frame {
                instance: instance.frame.instance,
                managed,
                ui,
                ..Frame::default()
            },
            result: instance.result,
            slot_confirmation: self.slot_consent,
            menu: self,
            catalog: &catalog,
            key: &key,
            screen,
            pass,
            root: depth == 0,
            combat: sample.combat,
            service: sample.service,
            input,
            action,
            transition: Transition::Stay,
            cue: None,
            panel: false,
            scene: None,
            clip_depth: 0,
            glyphs: 0,
            cache: Default::default(),
            texts: Default::default(),
        }
        .run_pass(depth, active, vm, complete)
    }

    fn leave(
        &mut self,
        depth: usize,
        reply: Option<Vec<NativeValue>>,
        result: i32,
        memory: &mut Memory,
    ) -> Result<()> {
        if depth == 0 {
            self.scripts.outcome = reply.map_or(RootOutcome::Scalar(result), RootOutcome::Typed);
            self.closed = true;
            return Ok(());
        }
        let parent = &mut self.scripts.stack[depth - 1];
        // Complete the caller inside the child transaction. It runs on its own next tick.
        if let Controller::Push(caller, _) = &mut parent.controller {
            match reply {
                Some(values) => caller.complete_screen(&values)?,
                None => caller.complete(Some(result), memory)?,
            }
        }
        self.pop_screen();
        Ok(())
    }
}

impl Host<'_> {
    fn run_pass(
        mut self,
        depth: usize,
        active: bool,
        mut vm: Vm,
        complete: bool,
    ) -> Result<(Transition, Option<ServiceCue>)> {
        let waiting = self.menu.scripts.has_waiter();
        let mut memory = Memory::default();
        // Validate the entire pass before publishing even its local state.
        let key = self.key;
        if complete {
            vm.complete(None, &mut memory)
                .with_context(|| format!("menu {key}"))?;
        }
        let event = run_vm(&mut vm, &mut self, &mut memory, format_args!("menu {key}"))?;
        (!matches!(self.pass, Pass::Update | Pass::Layout) || self.frame.managed)
            .require_with(|| format!("menu {key}: controller omitted page::begin()"))?;
        (!self.panel && self.scene.is_none() && self.clip_depth == 0)
            .require_with(|| format!("menu {key}: unfinished draw scope"))?;
        (self.frame.panel.is_none() || self.frame.themed())
            .require_with(|| format!("menu {key}: a party panel requires a stock background"))?;
        let typed = catalog::interface(&self.screen.program).is_some();
        let menu = self.menu;
        let instance = &mut menu.scripts.stack[depth];
        // The battle strip and its editor share all but their local slots.
        let mut ui = self.frame.ui.clone();
        if !active {
            instance.locals = ui.instance;
            ui.instance = take(&mut menu.ui.instance);
        } else if self.pass != Pass::Update {
            instance.opening = Opening::Idle;
        }
        instance.result = self.result;
        menu.ui = ui;
        let mut transition = self.transition;
        if event == RunEvent::Halted {
            matches!(transition, Transition::Stay | Transition::Leave)
                .require("cannot navigate while returning")?;
            transition = match instance.admission {
                // Automatic commands preserve the header's slide and return
                // pose. Explicit calls always resume their suspended caller.
                Some(Page::System) if !waiting => Transition::Back {
                    fallback: Page::Main,
                    arrival: false,
                    handoff: true,
                },
                Some(Page::System) if menu.scripts.pending.is_some() => {
                    if let Some(call) = &mut instance.editor {
                        call.forwarded = Some(vm.result_values().context("missing System reply")?);
                    }
                    Transition::Enter
                }
                Some(_) if !waiting && typed => Transition::Home,
                _ => Transition::Leave,
            };
        }
        // A save belongs to the issuing browser, even on a handoff.
        (!menu.busy || matches!(transition, Transition::Stay))
            .require_with(|| format!("cannot leave {key} with a pending operation"))?;
        if matches!(transition, Transition::Visit(..)) {
            active.require("cannot navigate during a battle editor")?;
            menu.scripts
                .pending
                .is_none()
                .require("destination already committed")?;
            self.effects
                .battle
                .is_none()
                .require("cannot open a child and submit a battle order together")?;
        }
        if matches!(transition, Transition::Leave) {
            let forwarded = instance
                .editor
                .as_mut()
                .and_then(|call| call.forwarded.take());
            let reply = if typed && forwarded.is_none() {
                Some(vm.result_values().with_context(|| {
                    format!("typed screen {key} must return its result from run()")
                })?)
            } else {
                forwarded
            };
            menu.leave(depth, reply, self.result, &mut memory)?;
        } else {
            instance.controller = match &transition {
                Transition::Visit(key, Entry::Push, _) => Controller::Push(vm, key.clone()),
                _ => Controller::Tick(vm),
            };
            // Keep the last complete frame on a mid-update or inline push.
            if self.pass != Pass::Update
                && !(self.pass == Pass::Inline && instance.controller.expects_reply())
            {
                instance.frame = self.frame;
            }
        }
        Ok((transition, self.cue))
    }
}

impl Menu {
    /// Lend the live roster to the script without constructing a field save.
    /// Successful layout returns the edited draft. Combat applies any live
    /// effects before publishing it to the persistent party.
    pub(crate) fn battle_editor_tick(
        &mut self,
        party: &mut Option<Party>,
        input: Option<(FieldInput, Input)>,
        combat: Option<Combat<'_>>,
    ) -> Result<Visit> {
        party.is_some().require("missing battle menu party")?;
        self.scripts.draft = party.take();
        self.party_changed = false;
        let tick = Tick {
            combat,
            ..Default::default()
        };
        let result = match input {
            Some((raw, action)) if !self.closed => self.tick_input(raw, Some(action), tick),
            _ => self.transaction(tick, Self::prime_stack),
        };
        *party = self.scripts.draft.take();
        let mut visit =
            result.with_context(|| format!("battle editor {}", self.page().screen()))?;
        visit.closed |= self.scripts.battle.is_some() && !self.battle_child_active();
        Ok(visit)
    }
}
