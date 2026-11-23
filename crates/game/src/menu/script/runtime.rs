use super::catalog::Caller;
use super::*;
use crate::battle::command::View;
use crate::menu::Drafts;
use crate::menu::techniques::Context as Combat;
use anyhow::{Result, bail};
use resonance_events::menu::{Request, Target};
use resonance_events::party::Party;
use std::mem::take;

const STACK_LIMIT: usize = 16;
const INSTRUCTION_LIMIT: u32 = 100_000;

/// One sample is shared by the update and any direct handoffs. Layout and
/// initial presentation may borrow the same live data but never consume input.
#[derive(Clone, Copy, Default)]
struct Sample<'a> {
    input: FieldInput,
    action: Input,
    combat: Option<Combat<'a>>,
    service: Option<ServiceView<'a>>,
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
    pub(in crate::menu) draft: Option<Box<Party>>,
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
    // Only mounting and unmounting may observe an empty stack.
    fn current(&self) -> &Instance {
        self.stack.last().unwrap()
    }

    fn current_mut(&mut self) -> &mut Instance {
        self.stack.last_mut().unwrap()
    }

    fn catalog(&self) -> Result<&Arc<Catalog>> {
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
                 if matches!(parent.resume, Resume::Open(_) | Resume::Push(_)))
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

impl crate::menu::Resources {
    pub(super) fn menu_catalog(&self) -> Result<Arc<Catalog>> {
        match &self.scripts {
            Some(catalog) => Ok(catalog.clone()),
            None => Catalog::prepare(&self.files).map(Arc::new),
        }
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
        self.scripts.battle.is_none() || self.battle_child_active() || self.scripts.strip()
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
        let catalog = self.scripts.catalog()?;
        let access = catalog.screens.get(key).map(|s| s.access);
        ensure!(
            self.can_push_script() || access != Some(Service::Script),
            "open {key} from the battle strip, outside target or item selection"
        );
        catalog.start_controller(key, caller, request)
    }

    fn mount_child(&mut self, key: Key, admission: Option<Page>, vm: Vm) {
        if let Some(parent) = self.scripts.stack.last_mut() {
            parent.locals = take(&mut self.ui.instance);
        }
        self.scripts.mount(key, admission, Some(vm));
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
        ensure!(
            self.scripts.battle.is_some(),
            "expected the battle command screen"
        );
        View::Editor(page).page().map_err(anyhow::Error::msg)?;
        if self.awaiting_battle_editor() {
            ensure!(self.page() == page, "wrong battle editor request");
        } else {
            ensure!(!self.battle_child_active(), "battle editor already open");
            self.push_screen(Key::new(page.screen())?, Some(page))?;
        }
        // The very first layout must see the admitted page, before the next
        // live input sample refreshes the command snapshot.
        self.scripts.battle.as_mut().unwrap().view = View::Editor(page);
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
            let entry = &catalog.screens[key].entries[Page::Main.screen()];
            (page, entry.label.as_str())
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
        let s = self.scripts.stack.last()?;
        (s.vm.is_some() && s.resume != Resume::Start).then_some(&s.frame)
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
            return operation.complete(Some(0)).map_err(anyhow::Error::msg);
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
        if self.controlled() {
            self.refresh_layout()?;
        }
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
        self.visit(key, Entry::Root(caller), request, None)?;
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

    fn visit(
        &mut self,
        key: Key,
        entry: Entry,
        request: Option<&ScreenRequest>,
        cue: Option<ServiceCue>,
    ) -> Result<Option<ServiceCue>> {
        let catalog = self.scripts.catalog()?;
        let root = matches!(entry, Entry::Root(_));
        let caller = match entry {
            Entry::Root(caller) => caller,
            Entry::Push => Caller::Menu,
            _ => Caller::Engine,
        };
        let (vm, page) = if root {
            let vm = catalog.start_controller(&key, caller, request)?;
            let page = (caller == Caller::Event)
                .then(|| catalog.destination(&key))
                .transpose()?
                .flatten();
            (vm, page)
        } else {
            let page = catalog.destination(&key)?;
            (self.child_controller(&key, caller, request)?, page)
        };
        let character = self.character;
        if let Some(page) = page
            && !self.admit_editor(catalog.screens[&key].access, page, request)
        {
            // A failed selection is normal gameplay. Finish a typed call or
            // resume the requesting task without suspending a second frame.
            match entry {
                Entry::Root(_) => {
                    self.scripts.outcome = RootOutcome::Typed(editor::UNAVAILABLE.into());
                    self.closed = true;
                }
                Entry::Push => {
                    // A dynamic link cannot supply defaults for a typed contract.
                    ensure!(request.is_some(), "menu screen {key} is unavailable");
                    self.complete_unavailable()?;
                }
                _ => {
                    self.scripts.current_mut().resume = Resume::NextTick;
                    return Ok(Some(ServiceCue::Error));
                }
            }
            return Ok(cue);
        }
        if root {
            self.scripts.stack.clear();
            self.ui.instance = Default::default();
            self.scripts.pending = None;
            self.direct = caller == Caller::Event;
        } else if entry == Entry::Picker {
            // A rejected wearer leaves the picker live. Once accepted,
            // Main waits for the selected command as a direct activation.
            self.back(Page::Main);
            let main = self.scripts.current_mut();
            if main.resume != Resume::Start {
                main.resume = Resume::Open(key.clone());
            }
        }
        self.mount_child(key, page, vm);
        self.begin_opening();
        if page.is_some() && (root || request.is_some()) {
            self.scripts.current_mut().editor = Some(EditorCall {
                character,
                forwarded: None,
            });
        }
        Ok(cue)
    }

    // A tick can run multiple VMs. Drafts and UI are copy-on-write. The
    // heavier party snapshot is taken only on the first admitted edit.
    pub(super) fn transaction<T>(&mut self, run: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let origin = self.scripts.current();
        let (id, drafts) = (origin.frame.instance, origin.drafts.clone());
        let mut ui = self.ui.clone();
        let committed = self.customize.committed;
        let result = run(self);
        let party = self.scripts.pending_edit.take();
        if result.is_err() {
            // Neither a return nor a title preference can be published before
            // the entire layout (including a child's first frame) succeeds.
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
            if let Some(party) = party {
                party.restore(self);
            }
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
        let mut sample = Sample {
            combat,
            service,
            ..Default::default()
        };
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
        sample.input = raw;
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

    fn run_frame(&mut self, sample: Sample<'_>) -> Result<Option<ServiceCue>> {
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
        let mut handoffs = 0;
        if !self.busy {
            while !self.closed && self.controlled() {
                let id = self.script_instance();
                let (transition, sound) = self.resume(Pass::Update, sample)?;
                let handoff = matches!(transition, Transition::Back { handoff: true, .. });
                cue = cue.or(self.transition(transition, sound)?);
                if !handoff {
                    break;
                }
                ensure!(id != self.script_instance(), "invalid page handoff");
                self.prime_stack(sample)?;
                handoffs += 1;
                ensure!(handoffs < STACK_LIMIT, "too many menu handoffs in a tick");
            }
        }
        self.clamp_party_view();
        if !self.returned_to_strip() {
            if self.controlled() {
                if !self.closed || self.page() == Page::Main {
                    self.publish_layout(sample)?;
                }
            } else if !self.closed {
                cue = cue.or(self.prime_stack(sample)?);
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
            editor = self.scripts.current_mut().editor.take();
            self.pop_screen();
        }
        self.mount_child(key, Some(page), vm);
        self.scripts.current_mut().editor = editor;
        self.begin_opening();
        if matches!(page, Page::Slots(_)) {
            self.slot_consent = None;
            if self.slots.is_none() {
                self.queue_file(crate::menu::Command::ReadSlots);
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
            Transition::Visit(key, entry, request) => {
                return self.visit(key, entry, request.as_ref(), cue);
            }
            Transition::Show(key, admission) => {
                // Items and Status validate the target before the closing slide.
                let rename =
                    (admission == Some(Page::Rename)).then(|| take(&mut self.drafts_mut().rename));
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
        let caller = self.scripts.current_mut();
        let vm = caller.vm.as_mut().context("missing typed screen caller")?;
        vm.complete_screen(&editor::UNAVAILABLE)?;
        Ok(())
    }

    pub(in crate::menu) fn refresh_layout(&mut self) -> Result<()> {
        if self.controlled() && !self.closed {
            self.transaction(|menu| menu.publish_layout(Default::default()))?;
        }
        Ok(())
    }

    fn publish_layout(&mut self, sample: Sample<'_>) -> Result<()> {
        // An update suspended on ui::push still has to finish. Its last
        // complete frame stays visible until the next input tick.
        if self.scripts.current().resume.expects_reply() {
            return Ok(());
        }
        let (transition, _) = self.resume(Pass::Layout, sample)?;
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
        self.transaction(|menu| {
            menu.prime_stack(Sample {
                service,
                ..Default::default()
            })
        })
        .map(|cue| cue.map(ServiceCue::raw))
    }

    fn prime_stack(&mut self, sample: Sample<'_>) -> Result<Option<ServiceCue>> {
        let mut cue = None;
        while !self.closed && self.scripts.current().resume == Resume::Start {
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
        sample: Sample<'_>,
    ) -> Result<(Transition, Option<ServiceCue>)> {
        let depth = self
            .scripts
            .stack
            .len()
            .checked_sub(1)
            .context("missing active screen")?;
        self.resume_at(depth, pass, sample)
    }

    fn resume_at(
        &mut self,
        depth: usize,
        pass: Pass,
        sample: Sample<'_>,
    ) -> Result<(Transition, Option<ServiceCue>)> {
        let active = depth + 1 == self.scripts.stack.len();
        let instance = &mut self.scripts.stack[depth];
        let key = instance.key.clone();
        let catalog = self.scripts.catalog.clone().unwrap();
        let program = catalog.program(&key)?;
        let vm = match instance.vm.take() {
            Some(vm) => vm,
            None => catalog.start_controller(&key, Caller::Engine, None)?,
        };
        // Inline entry may consume the edge. A neutral prime or layout must not.
        let (input, action) = match pass {
            Pass::Start | Pass::Layout => Default::default(),
            _ => (sample.input, sample.action),
        };
        let resume = &instance.resume;
        let pass = if *resume == Resume::Start {
            Pass::Start
        } else {
            pass
        };
        let managed = pass == Pass::Update && resume.expects_reply() && instance.frame.managed;
        let complete = matches!(resume, Resume::NextTick | Resume::Open(_));
        if self.notice.is_some() && self.popup_notice != self.notice {
            self.popup_notice.clone_from(&self.notice);
        }
        let mut ui = self.ui.clone();
        if !active {
            ui.instance.clone_from(&instance.locals);
        }
        Host {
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
            program,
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
        if parent.resume.expects_reply() {
            let caller = parent.vm.as_mut().context("missing screen caller")?;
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
    // Execute and validate the whole pass before publishing any of its output.
    fn execute(&mut self, vm: &mut Vm, memory: &mut Memory, complete: bool) -> Result<RunEvent> {
        if complete {
            vm.complete(None, memory)?;
        }
        let outcome = vm
            .run(self, memory, INSTRUCTION_LIMIT)
            .map_err(|error| anyhow::anyhow!("{error} at {:?}", vm.source_trace(error.pc)))?;
        ensure!(
            !matches!(self.pass, Pass::Update | Pass::Layout) || self.frame.managed,
            "controller omitted page::begin()"
        );
        ensure!(
            !self.panel && self.scene.is_none() && self.clip_depth == 0,
            "unfinished draw scope"
        );
        ensure!(
            self.frame.panel.is_none() || self.frame.themed(),
            "a party panel requires a stock background"
        );
        Ok(outcome.event)
    }

    fn run_pass(
        mut self,
        depth: usize,
        active: bool,
        mut vm: Vm,
        complete: bool,
    ) -> Result<(Transition, Option<ServiceCue>)> {
        let waiting = self.menu.scripts.has_waiter();
        let mut memory = Memory::default();
        let event = self
            .execute(&mut vm, &mut memory, complete)
            .with_context(|| format!("menu {}", self.key))?;
        let typed = catalog::interface(self.program).is_some();
        let menu = self.menu;
        let instance = &mut menu.scripts.stack[depth];
        if active {
            if self.pass != Pass::Update {
                instance.opening = Opening::Idle;
            }
        } else {
            instance.locals.clone_from(&self.frame.ui.instance);
        }
        instance.result = self.result;
        // A battle strip and its editor borrow shared scopes but keep separate local state.
        let mut ui = self.frame.ui.clone();
        if !active {
            ui.instance = take(&mut menu.ui.instance);
        }
        menu.ui = ui;
        let mut transition = self.transition;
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
        let key = self.key;
        ensure!(
            !menu.busy || matches!(transition, Transition::Stay),
            "cannot leave {key} with a pending operation"
        );
        if matches!(transition, Transition::Visit(..) | Transition::Show(..)) {
            ensure!(active, "cannot navigate during a battle editor");
            ensure!(
                menu.scripts.pending.is_none(),
                "destination already committed"
            );
            let battle = menu.scripts.battle.as_ref();
            ensure!(
                battle.is_none_or(|s| s.submission.is_none()),
                "cannot open a child and submit a battle order together"
            );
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
            instance.vm = Some(vm);
            instance.resume = match &transition {
                Transition::Visit(key, Entry::Push, _) => Resume::Push(key.clone()),
                Transition::Visit(key, ..) => Resume::Open(key.clone()),
                _ => Resume::NextTick,
            };
            // Keep the last complete frame on a mid-update or inline push.
            if self.pass != Pass::Update
                && !(self.pass == Pass::Inline && instance.resume.expects_reply())
            {
                instance.frame = self.frame;
            }
        }
        Ok((transition, self.cue))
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
            let (_, cue) = menu.resume_at(
                0,
                pass,
                Sample {
                    input: raw,
                    action,
                    ..Default::default()
                },
            )?;
            if managed && !menu.closed {
                menu.resume_at(0, Pass::Layout, Default::default())?;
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
        party: &mut Option<Box<Party>>,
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
                menu.prime_stack(Sample {
                    combat,
                    ..Default::default()
                })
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
