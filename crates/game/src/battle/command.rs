use super::results::{Candidate, Cast, EditorFault};
use crate::menu::{Page as MenuPage, script::UiState};
use anyhow::{Context, Result, ensure};
use resonance_battle::{ActorId, Battle, ButtonInput, Control, ControllerPort, Side, TechniqueId};
use symphonia_constants::{BattleCue, ServiceCue};
mod items;
mod script;
pub use items::{ItemActor, ItemRow, ItemSelection, ListFrame};
pub(super) use script::Script;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Input {
    pub controller: ControllerPort,
    /// Current physical-pad connections in stable local slots. Keyboard input
    /// does not imply an attached pad; the default preserves the no-pad route.
    pub connected: [bool; 4],
    pub open: ButtonInput,
    pub confirm_a: ButtonInput,
    pub cancel_b: ButtonInput,
    /// Actor selectors use physical Y, independent of the mapped menu action.
    pub cancel_y: ButtonInput,
    /// Start shows the actor's control mode, or cycles it while the label is visible.
    pub control_mode: bool,
    /// Z cycles player one's character while the command strip is open.
    pub change_character: bool,
    /// Either physical shoulder displays or reverses the current party formation.
    pub formation: bool,
    /// Independent left/right events (bits1/2), including digital repeat.
    pub picker_directions: u8,
    /// Physical sample accompanying the resolved action.
    pub raw_menu: crate::field::FieldInput,
    /// Resolved action for this sample, including directional repeat.
    pub shared_menu: crate::menu::Input,
    /// Shared analog repeat event, -1/0/1.
    pub step: i8,
}

/// One destination requested by the controller on this tick. The battle
/// checks the active picker and its selections before changing pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    Stay,
    Open,
    User,
    Inventory,
    Target,
    Commit,
    Strip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuOrder {
    Idle,
    Close,
    Submenu {
        action: crate::menu::Input,
    },
    Strip {
        selected: Command,
        request: Request,
        cancel: bool,
        change_character: bool,
        control_mode: bool,
        formation: bool,
    },
    Target {
        actor: Option<ActorId>,
        confirm: bool,
        cancel: bool,
    },
    Items {
        request: Request,
        selection: ItemSelection,
    },
}

impl MenuOrder {
    fn editor_input(self, input: Input) -> (crate::field::FieldInput, crate::menu::Input) {
        match self {
            Self::Submenu { action } => (input.raw_menu, action),
            _ => Default::default(),
        }
    }
}

/// A pending cast retains its actor and issuer while the script selects a
/// live enemy. The battle checks the chosen target again before casting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TechTarget {
    pub actor: ActorId,
    pub issuer: ActorId,
    pub technique: TechniqueId,
    pub selected: Option<ActorId>,
}

use crate::menu::unison::UNLOCK_STORY as UNISON_UNLOCK_STORY;
const COLISEUM_EQUIPMENT_CHANGE_TICKS: u32 = 300;

pub fn enabled_rows(escape_restricted: bool, story: i32) -> u8 {
    let mut enabled = 0xff;
    if escape_restricted {
        enabled &= !Command::Escape.mask();
    }
    if story < UNISON_UNLOCK_STORY {
        enabled &= !Command::Unison.mask();
    }
    enabled
}

/// Formation order and base capabilities are prepared once; eligibility and
/// the coliseum equipment deadline are sampled when opening the menu.
#[derive(Debug, Clone)]
pub struct Setup {
    actors: Vec<ActorId>,
    enabled: u8,
    coliseum: bool,
}
impl Setup {
    pub fn new(
        actors: Vec<ActorId>,
        enabled: u8,
        roster: &[resonance_battle::Actor],
        coliseum: bool,
    ) -> Result<Self> {
        ensure!(
            (1..=resonance_battle::PARTY_CAPACITY).contains(&actors.len()),
            "invalid command roster size"
        );
        for (slot, &id) in actors.iter().enumerate() {
            let actor = roster.get(id.index()).context("command actor is absent")?;
            ensure!(
                actor.side == Side::Party && !actors[..slot].contains(&id),
                "invalid command party actor"
            );
        }
        Ok(Self {
            actors,
            enabled,
            coliseum,
        })
    }

    pub fn admission(&self, battle: &Battle, controller: ControllerPort) -> Option<Admission> {
        if !battle.command_admission_allowed() {
            return None;
        }
        let mut enabled = self.enabled;
        if self.coliseum && battle.ledger().elapsed_ticks >= COLISEUM_EQUIPMENT_CHANGE_TICKS {
            enabled &= !Command::Equipment.mask();
        }
        self.actors.iter().find_map(|&id| {
            let actor = battle.actors().get(id.index())?;
            let slot = actor.control_slot;
            if actor.availability == resonance_battle::ActorAvailability::Absent
                || slot != controller
                || matches!(actor.control, Control::Auto | Control::Enemy)
                    && slot != ControllerPort::One
            {
                return None;
            }
            Some(Admission {
                actor: id,
                controller: slot,
                enabled,
            })
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Admission {
    pub actor: ActorId,
    pub controller: ControllerPort,
    pub enabled: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub actor: ActorId,
    /// Static command capabilities projected through the sampled item lock.
    pub enabled: u8,
    pub controller: ControllerPort,
    /// Connection sample from this retained menu visit, shared by input and draw.
    pub connected: [bool; 4],
    pub view: View,
    pub escape_requested: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum View {
    Strip,
    User(Vec<ItemActor>),
    Inventory(ListFrame),
    Editor(MenuPage),
    Ally(Vec<ItemActor>),
    Enemy { target: ActorId },
    TechTarget { target: Option<ActorId> },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum InputKind {
    #[default]
    Command,
    SharedMenu,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Command {
    #[default]
    Tech,
    Unison,
    Strategy,
    Equipment,
    Items,
    Escape,
}
impl Command {
    pub const ALL: [Self; 6] = [
        Self::Tech,
        Self::Unison,
        Self::Strategy,
        Self::Equipment,
        Self::Items,
        Self::Escape,
    ];

    pub fn index(self) -> u8 {
        self as u8
    }
    pub fn mask(self) -> u8 {
        1 << self.index()
    }
    fn intent(self, confirm: bool, cancel: bool, enabled: u8) -> StripIntent {
        if confirm && enabled & self.mask() != 0 {
            StripIntent::Choose(self)
        } else if cancel {
            StripIntent::Close
        } else {
            StripIntent::Stay
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StripIntent {
    Stay,
    Close,
    Choose(Command),
}

/// Retained script data, independent of the save.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Memory {
    pub ui: UiState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Cue(u16),
    VoiceStreamsPaused(bool),
}

#[derive(Debug, Default)]
pub struct Step {
    pub events: Vec<Event>,
    pub paused: bool,
    pub(super) consumed: bool,
}

impl Step {
    fn cue(&mut self, cue: ServiceCue) {
        self.events.push(Event::Cue(cue as u16));
    }
}

#[derive(Debug, Clone)]
struct Session {
    admission: Admission,
    page: Page,
}

#[derive(Debug, Clone)]
enum Page {
    Strip,
    Items(items::Picker),
    Editor(MenuPage),
    TechTarget(TechTarget),
}

enum Transition {
    Stay,
    Open(Page),
    Close,
}

impl Page {
    /// A failed draw and a successful command must release the same combat state.
    fn leave(&self, battle: &mut Battle, candidate: &mut Candidate) -> Result<()> {
        match self {
            Self::Editor(_) => {
                // Refresh accepted changes even when a later frame failed.
                if candidate.script.strategy_pending {
                    candidate.finish_strategy(battle)?;
                }
                candidate.leave_editor();
            }
            Self::TechTarget(_) => battle.clear_command_target(),
            Self::Strip | Self::Items(_) => {}
        }
        Ok(())
    }

    fn targets(&self, battle: &Battle) -> Result<Vec<ActorId>> {
        match self {
            Self::TechTarget(target) => {
                Ok(battle.command_targets_in_screen_order(target.actor, target.technique))
            }
            Self::Items(items) => items.targets(battle),
            _ => Ok(Vec::new()),
        }
    }

    fn input_kind(&self) -> InputKind {
        match self {
            Self::Items(items) => items.input_kind(),
            // A script opened by the strip still belongs to the admitting
            // controller and supplies its own overlay.
            Self::Strip | Self::Editor(MenuPage::Main) | Self::TechTarget(_) => InputKind::Command,
            Self::Editor(_) => InputKind::SharedMenu,
        }
    }
    fn view(&self) -> View {
        match self {
            Self::Strip | Self::Editor(MenuPage::Main) => View::Strip,
            Self::TechTarget(target) => View::TechTarget {
                target: target.selected,
            },
            Self::Items(items) => items.view(),
            Self::Editor(page) => View::Editor(*page),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FormationNotice {
    pub reversed: bool,
    /// Time since the formation command and its remaining reversal window.
    pub age: u32,
    pub remaining: i32,
}

#[derive(Debug, Default, Clone)]
pub struct Owner {
    formation: Option<FormationNotice>,
    session: Option<Session>,
    connected: [bool; 4],
    ui: UiState,
    failure: Option<String>,
    items_available: bool,
    escape_requested: bool,
}
impl Owner {
    /// Failed shared-page drawing returns input to the retained command strip.
    pub(super) fn return_to_strip(
        &mut self,
        battle: &mut Battle,
        candidate: &mut Candidate,
    ) -> Result<()> {
        if let Some(session) = self.session.as_mut() {
            session.page.leave(battle, candidate)?;
            session.page = Page::Strip;
            self.prime_restarted_strip(&mut candidate.script, battle)?;
        }
        Ok(())
    }

    pub(super) fn formation_notice(&self) -> Option<FormationNotice> {
        self.formation
    }

    pub fn memory(&self) -> Memory {
        Memory {
            ui: self.ui.retained(),
        }
    }

    pub fn restore_memory(&mut self, memory: Memory) {
        self.ui = memory.ui;
    }

    pub(super) fn take_failure(&mut self) -> Option<anyhow::Error> {
        self.failure.take().map(anyhow::Error::msg)
    }

    pub(super) fn close(&mut self, candidate: Option<&mut Candidate>) {
        if let Some(candidate) = candidate
            && self.session.is_some()
        {
            candidate.leave_editor();
            self.close_script(&mut candidate.script);
        }
        self.session = None;
        self.escape_requested = false;
    }

    pub fn controller(&self) -> Option<ControllerPort> {
        self.session
            .as_ref()
            .map(|session| session.admission.controller)
    }
    pub(super) fn strip_open(&self) -> bool {
        matches!(
            self.session.as_ref().map(|session| &session.page),
            Some(Page::Strip | Page::Editor(MenuPage::Main))
        )
    }

    pub fn input_kind(&self) -> InputKind {
        self.session
            .as_ref()
            .map_or(InputKind::Command, |session| session.page.input_kind())
    }
    fn effective_enabled(&self, capabilities: u8) -> u8 {
        if self.items_available {
            capabilities
        } else {
            capabilities & !Command::Items.mask()
        }
    }

    pub fn frame(&self) -> Option<Frame> {
        self.session.as_ref().map(|session| self.snapshot(session))
    }

    fn snapshot(&self, session: &Session) -> Frame {
        Frame {
            actor: session.admission.actor,
            controller: session.admission.controller,
            enabled: self.effective_enabled(session.admission.enabled),
            connected: self.connected,
            view: session.page.view(),
            escape_requested: self.escape_requested,
        }
    }

    fn menu_input(
        &mut self,
        session: &Session,
        script: &mut Script,
        battle: &Battle,
        mut input: Input,
        events: &mut Vec<Event>,
    ) -> Result<MenuOrder> {
        // Only inventory and shared editors accept another pad. The script
        // still needs a neutral sample to follow changes to live targets.
        let other_pad = session.page.input_kind() == InputKind::Command
            && input.controller != session.admission.controller;
        if other_pad {
            input = Input {
                controller: session.admission.controller,
                connected: input.connected,
                ..Default::default()
            };
        }
        let mut child = matches!(session.page, Page::Editor(MenuPage::Main));
        if let Some(screen) = &mut script.screen {
            screen.set_battle_command(&self.snapshot(session));
            if !self.ui.is_empty() {
                screen
                    .ui_mut()
                    .merge_retained(&std::mem::take(&mut self.ui));
            }
            screen.set_battle_targets(session.page.targets(battle)?);
            child |= screen.0.awaiting_battle_editor();
        }
        if child {
            if other_pad {
                return Ok(MenuOrder::Idle);
            }
            return Ok(script
                .active()
                .map_or(MenuOrder::Close, |s| s.battle_child_input(input)));
        }
        let (order, cue) = self.advance_script(script, input);
        events.extend(cue.map(|cue| Event::Cue(cue as u16)));
        Ok(order)
    }

    pub fn step_with_candidate(
        &mut self,
        input: Input,
        admission: Option<Admission>,
        battle: &mut Battle,
        candidate: &mut Candidate,
    ) -> Result<Step> {
        if let Some(formation) = &mut self.formation {
            formation.age = formation.age.saturating_add(1);
            // The reversal window only runs while combat owns input.
            if self.session.is_none() || formation.remaining <= 0 {
                formation.remaining = formation.remaining.saturating_sub(1);
            }
        }
        self.connected = input.connected;
        self.items_available = battle.item_cooldown() == 0 && battle.pending_item().is_none();
        self.escape_requested = battle.escape_frame().is_some_and(|frame| frame.requested);
        let mut result = Step {
            paused: true,
            ..Default::default()
        };
        let (mut session, order) = if let Some(session) = self.session.take() {
            let order = self.menu_input(
                &session,
                &mut candidate.script,
                battle,
                input,
                &mut result.events,
            )?;
            result.consumed = matches!(order, MenuOrder::Idle | MenuOrder::Close)
                || matches!(session.page, Page::Editor(MenuPage::Main));
            (session, order)
        } else {
            let Some(admission) = admission.filter(|_| input.open.pressed) else {
                return Ok(Step::default());
            };
            candidate.refresh_menu_roster(battle);
            let session = Session {
                admission,
                page: Page::Strip,
            };
            let resources = candidate.menu_resources();
            self.open_script(
                &mut candidate.script,
                &self.snapshot(&session),
                Some(resources),
            );
            result.events.extend([
                Event::Cue(ServiceCue::Confirm as u16),
                Event::VoiceStreamsPaused(true),
            ]);
            // A replacement may push a child even on its first yield.
            (session, MenuOrder::Idle)
        };
        let next = match self.dispatch(&mut session, input, order, battle, candidate, &mut result) {
            Err(error) if error.is::<EditorFault>() => {
                self.failure = Some(format!("{error:#}"));
                result.cue(ServiceCue::Error);
                if !matches!(session.page, Page::Editor(_)) {
                    // Opening failed before the new page took ownership.
                    candidate.leave_editor();
                }
                Transition::Open(Page::Strip)
            }
            other => other?,
        };
        if !matches!(next, Transition::Stay) {
            session.page.leave(battle, candidate)?;
        }
        match next {
            Transition::Stay => self.session = Some(session),
            Transition::Open(page) => {
                session.page = page;
                self.session = Some(session);
                self.prime_restarted_strip(&mut candidate.script, battle)?;
            }
            Transition::Close => {
                self.close_script(&mut candidate.script);
                result.events.push(Event::VoiceStreamsPaused(false));
            }
        }
        Ok(result)
    }

    fn dispatch(
        &mut self,
        session: &mut Session,
        input: Input,
        order: MenuOrder,
        battle: &mut Battle,
        candidate: &mut Candidate,
        result: &mut Step,
    ) -> Result<Transition> {
        Ok(match &mut session.page {
            _ if order == MenuOrder::Close => {
                result.cue(ServiceCue::Cancel);
                Transition::Close
            }
            Page::Strip => {
                if let Some(menu) = candidate.editor() {
                    return Self::open_editor(menu.page(), input, battle, candidate, result);
                }
                let MenuOrder::Strip {
                    selected,
                    request,
                    cancel,
                    change_character,
                    control_mode,
                    formation,
                } = order
                else {
                    return Ok(Transition::Stay);
                };
                if change_character
                    && let Some(actor) =
                        candidate.change_character(battle, session.admission.controller)?
                {
                    session.admission.actor = actor;
                    result.cue(ServiceCue::Navigate);
                }
                if control_mode {
                    candidate.show_or_cycle_control_mode(battle, session.admission.actor)?;
                    result.cue(ServiceCue::Navigate);
                }
                if formation {
                    let formation = self.formation.get_or_insert_default();
                    if formation.remaining > 0 {
                        battle.reverse_party_formation();
                        formation.reversed = !formation.reversed;
                    }
                    formation.remaining = 30;
                    formation.age = 0;
                }
                let enabled = self.effective_enabled(session.admission.enabled);
                let confirm = request != Request::Stay;
                if confirm && enabled & selected.mask() == 0 {
                    result.cue(ServiceCue::Error);
                }
                match selected.intent(confirm, cancel, enabled) {
                    StripIntent::Stay => Transition::Stay,
                    StripIntent::Close => {
                        result.cue(ServiceCue::Cancel);
                        Transition::Close
                    }
                    StripIntent::Choose(command) => {
                        let page = match command {
                            Command::Tech => MenuPage::Tech,
                            Command::Unison => MenuPage::Unison,
                            Command::Strategy => MenuPage::Strategy,
                            Command::Equipment => MenuPage::Equip,
                            Command::Items => {
                                result.cue(ServiceCue::Confirm);
                                return items::Picker::open(request, &candidate.items(), battle);
                            }
                            Command::Escape => {
                                self.escape_requested =
                                    candidate.toggle_escape(battle, session.admission.actor)?;
                                result.cue(if self.escape_requested {
                                    ServiceCue::Confirm
                                } else {
                                    ServiceCue::Cancel
                                });
                                return Ok(Transition::Close);
                            }
                        };
                        result.cue(ServiceCue::Confirm);
                        Self::open_editor(page, input, battle, candidate, result)?
                    }
                }
            }
            Page::Editor(page) => {
                let (visit, cast) = candidate.advance_editor(
                    *page,
                    battle,
                    &input.connected,
                    session.admission.actor,
                    order.editor_input(input),
                )?;
                if let Some(cue) = visit.cue {
                    result.cue(cue);
                }
                if visit.closed {
                    match cast {
                        Some(Cast::Enemy(target)) => Transition::Open(Page::TechTarget(target)),
                        Some(Cast::SelfTarget) => Transition::Close,
                        Some(Cast::Ally) | None => Transition::Open(Page::Strip),
                    }
                } else {
                    Transition::Stay
                }
            }
            Page::TechTarget(target) => {
                let previous = target.selected;
                let (actor, confirm, cancel) = match order {
                    MenuOrder::Target {
                        actor,
                        confirm,
                        cancel,
                    } => (actor, confirm, cancel),
                    _ => (previous, false, false),
                };
                let eligible = |id| {
                    battle
                        .prepared_technique(target.actor, target.technique)
                        .is_some_and(|row| {
                            battle.technique_target_eligible(target.actor, row.action, id)
                        })
                };
                target.selected = actor.filter(|&id| eligible(id));
                if target.selected != previous
                    && target.selected.is_some()
                    && (input.step != 0 || previous.is_some_and(eligible))
                {
                    result
                        .events
                        .push(Event::Cue(BattleCue::TargetChanged.raw()));
                }
                if confirm && candidate.queue_tech_target(battle, *target)? {
                    result.cue(ServiceCue::Confirm);
                    Transition::Close
                } else if cancel {
                    result.cue(ServiceCue::Cancel);
                    Transition::Open(Page::Strip)
                } else {
                    if target.selected.is_some() {
                        target.selected = battle.select_command_target(
                            target.issuer,
                            target.actor,
                            target.technique,
                            target.selected,
                            0,
                        )?;
                    } else {
                        battle.clear_command_target();
                    }
                    result.paused = target.selected.is_none();
                    if confirm {
                        result.cue(ServiceCue::Error);
                    }
                    Transition::Stay
                }
            }
            Page::Items(items) => items.step(
                order,
                session.admission.actor,
                &candidate.items(),
                battle,
                &mut result.events,
            )?,
        })
    }

    fn open_editor(
        page: MenuPage,
        input: Input,
        battle: &Battle,
        candidate: &mut Candidate,
        result: &mut Step,
    ) -> Result<Transition> {
        let visit = candidate.start_editor(page, battle, input.connected)?;
        if let Some(cue) = visit.cue {
            result.cue(cue);
        }
        // A replacement may return before its first yield.
        if visit.closed {
            candidate.leave_editor();
            Ok(Transition::Stay)
        } else {
            Ok(Transition::Open(Page::Editor(page)))
        }
    }
}

#[cfg(test)]
pub(super) fn test_frame(view: View) -> Frame {
    Frame {
        actor: ActorId::from_index(0).unwrap(),
        controller: Default::default(),
        enabled: 0xff,
        connected: Default::default(),
        view,
        escape_requested: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_battle::{Actor, ActorAvailability::*, EquipmentAttributes, PreparedBattle};

    fn single_actor(configure: impl FnOnce(&mut Actor)) -> (Battle, Setup) {
        let mut gear = EquipmentAttributes::new(100, 30, Default::default());
        gear.normal_combo_limit = 3;
        let mut actor = Actor::new(Side::Party, Control::SemiAuto, gear);
        actor.hp = 100;
        actor.tp = 20;
        configure(&mut actor);
        let prepared =
            PreparedBattle::new(vec![(actor, Default::default())], Default::default(), 1).unwrap();
        let setup = Setup {
            actors: prepared.actor_ids().collect(),
            enabled: 0xdd,
            coliseum: false,
        };
        (prepared.finish().unwrap(), setup)
    }

    pub(super) fn battle() -> (Battle, Setup) {
        single_actor(|_| {})
    }

    #[test]
    fn commands_wrap_and_admit_only_the_owner_and_enabled_choice() -> Result<()> {
        let session = Session {
            admission: Admission {
                actor: ActorId::from_index(0)?,
                controller: ControllerPort::Three,
                enabled: 0xff,
            },
            page: Page::Strip,
        };
        let mut owner = Owner::default();
        let battle = battle().0;
        let mut script = Script::default();
        for (index, start) in Command::ALL.into_iter().enumerate() {
            for step in [-1, 0, 1] {
                owner
                    .ui
                    .set_encounter("menu::battle_state::selected", start as i32);
                owner.open_script(&mut script, &owner.snapshot(&session), None);
                let mut input = Input::confirm();
                input.step = step;
                input.cancel_b.pressed = true;
                input.controller = ControllerPort::Three;
                let resolved =
                    owner.menu_input(&session, &mut script, &battle, input, &mut vec![])?;
                // Movement precedes confirmation, including both wrap points.
                let next = (index as i8 + 6 + step) % 6;
                let expected = Command::ALL[next as usize];
                let destination = if expected == Command::Items {
                    Request::User
                } else {
                    Request::Open
                };
                assert!(matches!(resolved, MenuOrder::Strip {
                    selected, request, cancel: true, ..
                } if selected == expected && request == destination));
                input.controller = ControllerPort::Two;
                let ignored =
                    owner.menu_input(&session, &mut script, &battle, input, &mut vec![])?;
                assert!(matches!(ignored, MenuOrder::Strip {
                    selected, request: Request::Stay, cancel: false, ..
                } if selected == expected));
                owner.close_script(&mut script);
            }
        }
        for command in Command::ALL {
            assert_eq!(
                command.intent(true, true, command.mask()),
                StripIntent::Choose(command)
            );
            assert_eq!(command.intent(true, true, 0), StripIntent::Close);
            assert_eq!(command.intent(true, false, 0), StripIntent::Stay);
        }
        Ok(())
    }

    #[test]
    fn scripted_visits_only_apply_submitted_orders() {
        use crate::menu::MenuAction::{Cancel, Confirm};
        let input = Input::shared(Confirm);
        assert_eq!(MenuOrder::Idle.editor_input(input).1, None);
        for action in [Some(Cancel), None] {
            let order = MenuOrder::Submenu { action };
            assert_eq!(order.editor_input(input).1, action);
        }
    }

    #[test]
    fn story_and_encounter_gates_are_independent() {
        assert_eq!(enabled_rows(true, 2500) & Command::Escape.mask(), 0);
        assert_eq!(enabled_rows(false, 2500) & Command::Unison.mask(), 0);
        assert_ne!(
            enabled_rows(false, UNISON_UNLOCK_STORY) & Command::Unison.mask(),
            0
        );
        assert_ne!(enabled_rows(false, 2500) & Command::Escape.mask(), 0);
    }
    #[test]
    fn admission_excludes_absent_members_but_allows_dead_and_petrified_members() {
        for availability in [Active, Dead, Petrified, Absent] {
            let (mut battle, setup) = single_actor(|member| {
                member.availability = availability;
                if availability == Dead {
                    member.hp = 0;
                }
            });
            assert!(setup.admission(&battle, ControllerPort::Two).is_none());
            assert_eq!(
                setup.admission(&battle, ControllerPort::One).is_some(),
                availability != Absent
            );
            if availability == Dead {
                battle.recognize_result();
                assert!(setup.admission(&battle, ControllerPort::One).is_none());
            }
        }
    }

    #[test]
    fn nonzero_controller_slot_admits_manual_and_semi_auto_only() {
        for (control, allowed) in [
            (Control::Manual, true),
            (Control::SemiAuto, true),
            (Control::Auto, false),
        ] {
            let (battle, setup) = single_actor(|member| {
                member.control = control;
                member.control_slot = ControllerPort::Two;
            });
            assert_eq!(
                setup.admission(&battle, ControllerPort::Two).is_some(),
                allowed
            );
            assert!(setup.admission(&battle, ControllerPort::One).is_none());
        }
    }

    #[test]
    fn coliseum_equipment_deadline_excludes_paused_updates() {
        let (mut battle, mut setup) = battle();
        setup.coliseum = true;
        let equipment_enabled = |battle: &Battle, setup: &Setup| {
            setup
                .admission(battle, ControllerPort::One)
                .unwrap()
                .enabled
                & Command::Equipment.mask()
                != 0
        };
        for _ in 1..COLISEUM_EQUIPMENT_CHANGE_TICKS {
            battle.step(Default::default()).unwrap();
        }
        assert!(equipment_enabled(&battle, &setup));
        for _ in 0..60 {
            battle
                .step(resonance_battle::BattleInput {
                    paused: true,
                    ..Default::default()
                })
                .unwrap();
        }
        assert!(equipment_enabled(&battle, &setup));
        battle.step(Default::default()).unwrap();
        assert!(!equipment_enabled(&battle, &setup));
        setup.coliseum = false;
        assert!(equipment_enabled(&battle, &setup));
    }
}
