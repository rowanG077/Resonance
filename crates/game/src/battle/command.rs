use super::lifecycle::QuickOrder;
use super::results::{Candidate, Cast, EditorFault};
use crate::menu::{Page as MenuPage, script::UiState};
use ServiceCue::{Cancel, Confirm, Error, Navigate};
use Transition::{Close, Open, Stay};
use anyhow::Result;
use resonance_battle::{ActorId, Battle, ButtonInput, Control, ControllerPort, TechniqueId};
use symphonia_constants::{BattleCue, ServiceCue};
mod items;
mod script;
pub use items::{Draft, ItemActor, ItemRow, ItemSelection};
pub(super) use script::Script;
use std::sync::Arc;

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

pub use crate::menu::script::battle::{Command, Request};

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

/// Sample the live controls in the same formation order used for results.
/// The coliseum deadline only locks equipment when the menu is opened.
pub(super) fn admit(
    battle: &Battle,
    controller: ControllerPort,
    mut enabled: u8,
    coliseum: bool,
    mut actors: impl Iterator<Item = ActorId>,
) -> Option<Frame> {
    if !battle.command_admission_allowed() {
        return None;
    }
    if coliseum && battle.ledger().elapsed_ticks >= COLISEUM_EQUIPMENT_CHANGE_TICKS {
        enabled &= !Command::Equipment.mask();
    }
    actors.find_map(|id| {
        let actor = battle.actors().get(id.index())?;
        let slot = actor.control_slot;
        if actor.availability == resonance_battle::ActorAvailability::Absent
            || slot != controller
            || matches!(actor.control, Control::Auto | Control::Enemy)
                && slot != ControllerPort::One
        {
            return None;
        }
        Some(Frame::strip(id, slot, enabled))
    })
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

impl Frame {
    pub fn strip(actor: ActorId, controller: ControllerPort, enabled: u8) -> Self {
        Self {
            actor,
            controller,
            enabled,
            view: View::Strip,
            connected: Default::default(),
            escape_requested: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum View {
    Strip,
    /// A user or inventory picker retains the choice made on the preceding page.
    User(Arc<[ItemActor]>, Option<u16>),
    Inventory(Arc<[ItemRow]>, Option<ActorId>),
    Editor(MenuPage),
    Ally(Arc<[ItemActor]>, Draft),
    Enemy {
        target: ActorId,
        draft: Draft,
    },
    TechTarget(TechTarget),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum InputKind {
    #[default]
    Command,
    SharedMenu,
}

impl Command {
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
    fn reply(&mut self, cue: ServiceCue, next: Transition) -> Transition {
        self.cue(cue);
        next
    }

    fn cue(&mut self, cue: impl Into<Option<ServiceCue>>) {
        if let Some(cue) = cue.into() {
            self.events.push(Event::Cue(cue as u16));
        }
    }
}

enum Transition {
    Stay,
    Open(View),
    Close,
}

impl View {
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
            _ => {}
        }
        Ok(())
    }

    fn targets(&self, battle: &Battle) -> Result<Vec<ActorId>> {
        match self {
            Self::TechTarget(target) => {
                Ok(battle.command_targets_in_screen_order(target.actor, target.technique))
            }
            Self::Enemy { draft, .. } => {
                let mut targets = Vec::new();
                for actor in battle.actor_ids() {
                    if battle.item_target_eligible(draft.item, actor)? {
                        targets.push(actor);
                    }
                }
                Ok(targets)
            }
            _ => Ok(Vec::new()),
        }
    }

    fn input_kind(&self) -> InputKind {
        match self {
            // A strip child still belongs to the admitting controller.
            Self::Editor(MenuPage::Main) => InputKind::Command,
            Self::Editor(_) | Self::Inventory(..) => InputKind::SharedMenu,
            _ => InputKind::Command,
        }
    }

    pub fn target(&self) -> Option<ActorId> {
        match self {
            Self::Enemy { target, .. } => Some(*target),
            Self::TechTarget(tech) => tech.selected,
            _ => None,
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
    commands: Option<u8>,
    pub(super) events: Vec<Event>,
    order: QuickOrder,
    order_revision: u32,
    order_age: u8,
    formation: Option<FormationNotice>,
    session: Option<Frame>,
    ui: UiState,
    failure: Option<String>,
    items_available: bool,
}
const ORDER_APPLY_DELAY: u8 = 60;
const ORDER_RESELECT_DELAY: u8 = 160;

impl Owner {
    pub(super) fn new(commands: Option<u8>) -> Self {
        Self {
            commands,
            ..Self::default()
        }
    }

    /// Take one command sample and advance tactics on the same clock, including
    /// the re-selection window. The return value pauses ordinary battle updates.
    pub(super) fn advance(
        &mut self,
        input: Input,
        order: Option<QuickOrder>,
        battle: &mut Battle,
        candidate: &mut Candidate,
    ) -> Result<bool> {
        use resonance_battle::BattlePhase;
        let phase = battle.phase();
        let accepts_orders = matches!(phase, BattlePhase::Entry | BattlePhase::Combat);
        let command_kind = self.input_kind();
        let command = self.step_with_candidate(input, None, battle, candidate)?;
        if accepts_orders
            && !command.consumed
            && command_kind == InputKind::Command
            && let Some(order) = order
            && (order != self.order || self.order_age >= ORDER_RESELECT_DELAY)
        {
            if order != self.order {
                self.events
                    .push(Event::Cue(symphonia_constants::EffectId::Navigate.raw()));
            }
            self.order = order;
            self.order_age = 0;
            self.order_revision = self.order_revision.wrapping_add(1);
        }
        self.events.extend(command.events);
        if accepts_orders {
            // Opening orders set the initial tactics. Mid-fight changes wait for the notice.
            if (phase == BattlePhase::Entry || self.order_age >= ORDER_APPLY_DELAY)
                && self.controller().is_none()
                && candidate.active_order() != self.order
            {
                candidate.apply_order(battle, self.order)?;
                if phase == BattlePhase::Combat {
                    battle.record_strategy_order(self.order != QuickOrder::Cancel);
                }
            }
            self.order_age = self.order_age.saturating_add(1).min(ORDER_RESELECT_DELAY);
        }
        Ok(command.paused)
    }

    /// Failed shared-page drawing returns input to the retained command strip.
    pub(super) fn return_to_strip(
        &mut self,
        battle: &mut Battle,
        candidate: &mut Candidate,
    ) -> Result<()> {
        if let Some(session) = self.session.as_mut() {
            session.view.leave(battle, candidate)?;
            session.view = View::Strip;
            self.prime_restarted_strip(&mut candidate.script, battle)?;
        }
        Ok(())
    }

    pub(super) fn formation_notice(&self) -> Option<FormationNotice> {
        self.formation
    }

    pub fn memory(&self) -> UiState {
        self.ui.retained()
    }
    pub fn restore_memory(&mut self, ui: UiState) {
        self.ui = ui;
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
    }

    pub fn order(&self) -> QuickOrder {
        self.order
    }

    pub fn revision(&self) -> u32 {
        self.order_revision
    }

    pub fn controller(&self) -> Option<ControllerPort> {
        self.session.as_ref().map(|session| session.controller)
    }
    pub(super) fn strip_open(&self) -> bool {
        matches!(
            self.session.as_ref().map(|session| &session.view),
            Some(View::Strip | View::Editor(MenuPage::Main))
        )
    }

    pub fn input_kind(&self) -> InputKind {
        self.session
            .as_ref()
            .map_or(InputKind::Command, |session| session.view.input_kind())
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

    fn snapshot(&self, session: &Frame) -> Frame {
        let mut frame = session.clone();
        frame.enabled = self.effective_enabled(frame.enabled);
        // A linked editor may be suspended behind the strip.
        if matches!(frame.view, View::Editor(MenuPage::Main)) {
            frame.view = View::Strip;
        }
        frame
    }

    fn menu_input(
        &mut self,
        session: &Frame,
        script: &mut Script,
        battle: &Battle,
        mut input: Input,
        events: &mut Vec<Event>,
    ) -> Result<MenuOrder> {
        // Only inventory and shared editors accept another pad. The script
        // still needs a neutral sample to follow changes to live targets.
        let other_pad = session.view.input_kind() == InputKind::Command
            && input.controller != session.controller;
        if other_pad {
            input = Input {
                controller: session.controller,
                connected: input.connected,
                ..Default::default()
            };
        }
        let mut child = matches!(session.view, View::Editor(MenuPage::Main));
        if let Some(screen) = &mut script.screen {
            screen.set_battle_command(&self.snapshot(session));
            if !self.ui.is_empty() {
                screen
                    .ui_mut()
                    .merge_retained(&std::mem::take(&mut self.ui));
            }
            screen.set_battle_targets(session.view.targets(battle)?);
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

    pub(super) fn step_with_candidate(
        &mut self,
        input: Input,
        admission: Option<Frame>,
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
        self.items_available = battle.item_cooldown() == 0 && battle.pending_item().is_none();
        let opening = self.session.is_none();
        let mut session = if let Some(frame) = self.session.take() {
            frame
        } else if input.open.pressed
            && let Some(frame) = admission
                .or_else(|| candidate.command_frame(battle, input.controller, self.commands?))
        {
            frame
        } else {
            return Ok(Step::default());
        };
        session.connected = input.connected;
        session.escape_requested = battle.escape_frame().is_some_and(|frame| frame.requested);
        let mut result = Step {
            paused: true,
            ..Default::default()
        };
        let order = if opening {
            candidate.refresh_menu_roster(battle);
            let resources = candidate.menu_resources();
            self.open_script(
                &mut candidate.script,
                &self.snapshot(&session),
                Some(resources),
            );
            result.cue(Confirm);
            result.events.push(Event::VoiceStreamsPaused(true));
            // A replacement may push a child even on its first yield.
            MenuOrder::Idle
        } else {
            let order = self.menu_input(
                &session,
                &mut candidate.script,
                battle,
                input,
                &mut result.events,
            )?;
            result.consumed = matches!(order, MenuOrder::Idle | MenuOrder::Close)
                || matches!(session.view, View::Editor(MenuPage::Main));
            order
        };
        let next = match self.dispatch(&mut session, input, order, battle, candidate, &mut result) {
            Err(error) if error.is::<EditorFault>() => {
                self.failure = Some(format!("{error:#}"));
                result.cue(Error);
                if !matches!(session.view, View::Editor(_)) {
                    // Opening failed before the new page took ownership.
                    candidate.leave_editor();
                }
                Open(View::Strip)
            }
            other => other?,
        };
        if !matches!(next, Stay) {
            session.view.leave(battle, candidate)?;
        }
        match next {
            Stay => self.session = Some(session),
            Open(page) => {
                self.session = Some(Frame {
                    view: page,
                    ..session
                });
                self.prime_restarted_strip(&mut candidate.script, battle)?;
            }
            Close => {
                self.close_script(&mut candidate.script);
                result.events.push(Event::VoiceStreamsPaused(false));
            }
        }
        Ok(result)
    }

    fn dispatch(
        &mut self,
        session: &mut Frame,
        input: Input,
        order: MenuOrder,
        battle: &mut Battle,
        candidate: &mut Candidate,
        result: &mut Step,
    ) -> Result<Transition> {
        let actor = session.actor;
        let page = &mut session.view;
        if order == MenuOrder::Close {
            return Ok(result.reply(Cancel, Close));
        }
        match page {
            View::TechTarget(target) => return target.step(order, input.step, battle, result),
            View::Editor(page) => {
                let action = order.editor_input(input);
                let (visit, cast) =
                    candidate.advance_editor(*page, battle, &input.connected, actor, action)?;
                result.cue(visit.cue);
                return Ok(match (visit.closed, cast) {
                    (false, _) => Stay,
                    (_, Some(Cast::Enemy(target))) => Open(View::TechTarget(target)),
                    (_, Some(Cast::SelfTarget)) => Close,
                    (_, Some(Cast::Ally) | None) => Open(View::Strip),
                });
            }
            View::Strip => {}
            _ => return page.item_order(order, actor, &candidate.items(), battle, result),
        }
        let page = if let Some(menu) = candidate.editor() {
            menu.page()
        } else {
            let MenuOrder::Strip {
                selected,
                request,
                cancel,
                change_character,
                control_mode,
                formation,
            } = order
            else {
                return Ok(Stay);
            };
            if change_character
                && let Some(id) = candidate.change_character(battle, session.controller)?
            {
                session.actor = id;
                result.cue(Navigate);
            }
            if control_mode {
                candidate.show_or_cycle_control_mode(battle, session.actor)?;
                result.cue(Navigate);
            }
            if formation {
                let notice = self.formation.get_or_insert_default();
                if notice.remaining > 0 {
                    battle.reverse_party_formation();
                    notice.reversed = !notice.reversed;
                }
                notice.remaining = 30;
                notice.age = 0;
            }
            let enabled = self.effective_enabled(session.enabled);
            let confirm = request != Request::Stay;
            if confirm && enabled & selected.mask() == 0 {
                result.cue(Error);
            }
            let selected = match selected.intent(confirm, cancel, enabled) {
                StripIntent::Stay => return Ok(Stay),
                StripIntent::Close => return Ok(result.reply(Cancel, Close)),
                StripIntent::Choose(command) => command,
            };
            if selected != Command::Escape {
                result.cue(Confirm);
            }
            match selected {
                Command::Escape => {
                    session.escape_requested = candidate.toggle_escape(battle, session.actor)?;
                    let cue = if session.escape_requested {
                        Confirm
                    } else {
                        Cancel
                    };
                    return Ok(result.reply(cue, Close));
                }
                Command::Items => return View::open_items(request, &candidate.items(), battle),
                Command::Tech => MenuPage::Tech,
                Command::Unison => MenuPage::Unison,
                Command::Strategy => MenuPage::Strategy,
                Command::Equipment => MenuPage::Equip,
            }
        };
        let visit = candidate.start_editor(page, battle, input.connected)?;
        result.cue(visit.cue);
        // A replacement may return before its first yield.
        if visit.closed {
            candidate.leave_editor();
            Ok(Stay)
        } else {
            Ok(Open(View::Editor(page)))
        }
    }
}

impl TechTarget {
    fn step(
        &mut self,
        order: MenuOrder,
        step: i8,
        battle: &mut Battle,
        result: &mut Step,
    ) -> Result<Transition> {
        let Self {
            actor,
            issuer,
            technique,
            selected: previous,
        } = *self;
        let (target, confirm, cancel) = match order {
            MenuOrder::Target {
                actor,
                confirm,
                cancel,
            } => (actor, confirm, cancel),
            _ => (previous, false, false),
        };
        let action = battle
            .prepared_technique(actor, technique)
            .map(|row| row.action);
        let eligible =
            |id| action.is_some_and(|action| battle.technique_target_eligible(actor, action, id));
        let selected = target.filter(|&id| eligible(id));
        if selected.is_some()
            && selected != previous
            && (step != 0 || previous.is_some_and(eligible))
        {
            result
                .events
                .push(Event::Cue(BattleCue::TargetChanged.raw()));
        }
        if confirm
            && let Some((action, target)) = action.zip(selected)
            && battle.queue_technique_target_from(actor, action, target, issuer)?
        {
            return Ok(result.reply(Confirm, Close));
        }
        if cancel {
            return Ok(result.reply(Cancel, Open(View::Strip)));
        }
        if selected.is_some() {
            self.selected = battle.select_command_target(issuer, actor, technique, selected, 0)?;
        } else {
            self.selected = None;
            battle.clear_command_target();
        }
        result.paused = self.selected.is_none();
        if confirm {
            result.cue(Error);
        }
        Ok(Stay)
    }
}

#[cfg(test)]
fn test_tech(actor: ActorId) -> View {
    View::TechTarget(TechTarget {
        actor,
        issuer: actor,
        technique: TechniqueId(1),
        selected: Some(actor),
    })
}

#[cfg(test)]
pub(super) fn test_frame(view: View) -> Frame {
    Frame {
        view,
        ..Frame::strip(ActorId::from_index(0).unwrap(), Default::default(), 0xff)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_battle::{
        Actor, ActorAvailability::*, EquipmentAttributes, PreparedBattle, Side,
    };

    fn single_actor(configure: impl FnOnce(&mut Actor)) -> Battle {
        let mut gear = EquipmentAttributes::new(100, 30, Default::default());
        gear.normal_combo_limit = 3;
        let mut actor = Actor::new(Side::Party, Control::SemiAuto, gear);
        actor.hp = 100;
        actor.tp = 20;
        configure(&mut actor);
        let prepared =
            PreparedBattle::new(vec![(actor, Default::default())], Default::default(), 1).unwrap();
        prepared.finish().unwrap()
    }
    fn admission(battle: &Battle, controller: ControllerPort) -> Option<Frame> {
        admit(battle, controller, 0xdd, false, battle.actor_ids())
    }

    pub(super) fn battle() -> Battle {
        single_actor(|_| {})
    }

    #[test]
    fn commands_wrap_and_admit_only_the_owner_and_enabled_choice() -> Result<()> {
        let session = Frame {
            controller: ControllerPort::Three,
            ..test_frame(View::Strip)
        };
        let mut owner = Owner::default();
        let battle = battle();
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
            observe!(format_args!("{command:?} strip confirmation");
                command.intent(true, true, command.mask()) => StripIntent::Choose(command);
                command.intent(true, true, 0) => StripIntent::Close;
                command.intent(true, false, 0) => StripIntent::Stay;
            );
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
            let mut battle = single_actor(|member| {
                member.availability = availability;
                if availability == Dead {
                    member.hp = 0;
                }
            });
            observe!(format_args!("{availability:?} admission");
                admission(&battle, ControllerPort::Two).is_none();
                admission(&battle, ControllerPort::One).is_some() => availability != Absent;
            );
            if availability == Dead {
                battle.recognize_result();
                assert!(admission(&battle, ControllerPort::One).is_none());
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
            let battle = single_actor(|member| {
                member.control = control;
                member.control_slot = ControllerPort::Two;
            });
            observe!(format_args!("{control:?} admission");
                admission(&battle, ControllerPort::Two).is_some() => allowed;
                admission(&battle, ControllerPort::One).is_none();
            );
        }
    }

    #[test]
    fn coliseum_equipment_deadline_excludes_paused_updates() {
        let mut battle = battle();
        let equipment_enabled = |battle: &Battle, coliseum| {
            admit(
                battle,
                ControllerPort::One,
                0xdd,
                coliseum,
                battle.actor_ids(),
            )
            .unwrap()
            .enabled
                & Command::Equipment.mask()
                != 0
        };
        for _ in 1..COLISEUM_EQUIPMENT_CHANGE_TICKS {
            battle.step(Default::default()).unwrap();
        }
        assert!(equipment_enabled(&battle, true));
        for _ in 0..60 {
            battle
                .step(resonance_battle::BattleInput {
                    paused: true,
                    ..Default::default()
                })
                .unwrap();
        }
        assert!(equipment_enabled(&battle, true));
        battle.step(Default::default()).unwrap();
        assert!(!equipment_enabled(&battle, true));
        assert!(equipment_enabled(&battle, false));
    }
}
