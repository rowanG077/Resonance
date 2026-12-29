//! A snapshot of the admitted command visit. The scene keeps the live battle,
//! actor state and result candidate outside the menu VM.
use super::*;
use crate::battle::command::{self, Command, ItemSelection, MenuOrder, Request, View};
use resonance_battle::ActorId;

menu_enum!(
    pub(super) PAGE,
    "game::battle::MenuPage",
    Active {
        Strip,
        User,
        Inventory,
        Tech,
        Strategy,
        Unison,
        Equipment,
        Ally,
        Enemy,
        TechTarget,
        Closed,
    }
);

#[derive(Clone)]
pub(super) struct State {
    pub(super) view: View,
    enabled: u8,
    targets: Vec<ActorId>,
    input: Option<command::Input>,
    pub(super) submission: Option<MenuOrder>,
}

impl State {
    pub(super) fn enables(&self, service: Service) -> bool {
        let command = match service {
            Service::Tech => Command::Tech,
            Service::Strategy => Command::Strategy,
            Service::Equip => Command::Equipment,
            Service::Unison => Command::Unison,
            _ => return false,
        };
        self.enabled & command.mask() != 0
    }

    fn enemy(&self, id: i32) -> Result<Option<ActorId>, String> {
        if self.targets.is_empty() && id == -1 {
            return Ok(None);
        }
        let actor = self
            .targets
            .iter()
            .find(|actor| actor.index() == id as usize)
            .ok_or("ineligible battle target")?;
        Ok(Some(*actor))
    }

    fn item_selection(&self, request: Request, choice: i32) -> Result<ItemSelection, String> {
        use Request::*;
        let invalid = "invalid battle item request";
        Ok(match (&self.view, request) {
            (View::User(_) | View::Inventory(_) | View::Ally(_) | View::Enemy { .. }, Strip)
                if choice == -1 =>
            {
                ItemSelection::Back
            }
            (View::Ally(_) | View::Enemy { .. }, Inventory | User)
            | (View::User(_), Inventory)
            | (View::Inventory(_), User)
                if choice == -1 =>
            {
                ItemSelection::Back
            }
            (View::User(actors), Stay | Inventory | Target) => {
                ItemSelection::User(actors.get(choice as usize).ok_or(invalid)?.actor)
            }
            (View::Inventory(list), User | Target) => {
                let item = u16::try_from(choice).map_err(|_| invalid)?;
                if !list.supports(item) {
                    return Err("unavailable inventory item".into());
                }
                ItemSelection::Item(item)
            }
            (View::Ally(actors), Stay | Commit) => {
                ItemSelection::Target(Some(actors.get(choice as usize).ok_or(invalid)?.actor))
            }
            (View::Enemy { .. }, Stay | Commit) => ItemSelection::Target(self.enemy(choice)?),
            _ => return Err(invalid.into()),
        })
    }
}

impl View {
    fn page(&self) -> Result<Active, String> {
        Ok(match self {
            View::Strip => Active::Strip,
            View::User(_) => Active::User,
            View::Inventory(_) => Active::Inventory,
            View::Editor(Page::Tech) => Active::Tech,
            View::Editor(Page::Strategy) => Active::Strategy,
            View::Editor(Page::Unison) => Active::Unison,
            View::Editor(Page::Equip) => Active::Equipment,
            View::Editor(_) => return Err("unsupported battle editor".into()),
            View::Ally(_) => Active::Ally,
            View::Enemy { .. } => Active::Enemy,
            View::TechTarget { .. } => Active::TechTarget,
        })
    }
}

impl paint::query::BattleCommands {
    /// Formation feedback may outlive the controller that triggered it.
    pub fn sample(
        frame: Option<&command::Frame>,
        formation: Option<command::FormationNotice>,
        pending: bool,
        fraction: f32,
    ) -> Result<Self, String> {
        let page = frame.map_or(Ok(Active::Closed), |f| f.view.page())?;
        Ok(Self {
            page: page as i32,
            enabled: frame.map_or(0, |f| f.enabled.into()),
            controller: frame.map_or(-1, |f| f.controller.index() as i32),
            escape_requested: frame.is_some_and(|f| f.escape_requested),
            pending,
            fraction,
            formation_age: formation.map_or(-1, |f| f.age as i32),
            formation_remaining: formation.map_or(0, |f| f.remaining),
            formation_reversed: formation.is_some_and(|f| f.reversed),
        })
    }
}

impl From<&command::Frame> for State {
    fn from(frame: &command::Frame) -> Self {
        Self {
            view: frame.view.clone(),
            enabled: frame.enabled,
            targets: Vec::new(),
            input: None,
            submission: None,
        }
    }
}

impl External {
    pub(crate) fn open_battle_with_resources(
        catalog: Arc<Catalog>,
        command: &command::Frame,
        ui: UiState,
        resources: Option<Arc<crate::menu::Resources>>,
    ) -> anyhow::Result<Self> {
        Self::prepare(catalog, "menus/battle", ui, None, |menu| {
            menu.scripts.battle = Some(command.into());
            menu.resources = resources;
        })
    }

    /// A link from the strip suspends its caller. The child reads the same
    /// admitted sample directly while the candidate lends it the party.
    pub(crate) fn battle_child_input(&mut self, input: command::Input) -> MenuOrder {
        if self.0.escape(input.raw_menu) {
            return MenuOrder::Close;
        }
        if let Some(state) = self.0.scripts.battle.as_mut() {
            state.input = Some(input);
        }
        MenuOrder::Submenu {
            action: input.shared_menu,
        }
    }

    pub(crate) fn restrict_unison(&mut self) {
        if let Some(state) = self.0.scripts.battle.as_mut() {
            state.enabled &= !Command::Unison.mask();
        }
    }

    /// Only the current input sample can be used to select an enemy.
    pub fn set_battle_targets(&mut self, targets: Vec<ActorId>) {
        if let Some(state) = self.0.scripts.battle.as_mut() {
            state.targets = targets;
        }
    }

    /// Sample the admitted controller's independent edges, including any
    /// simultaneous presses that cannot be represented by one ui::Action.
    /// Only publish a decision after a complete, successful VM yield.
    pub fn advance_battle(
        &mut self,
        input: command::Input,
    ) -> anyhow::Result<(ExternalStep, Option<MenuOrder>)> {
        let state = self
            .0
            .scripts
            .battle
            .as_mut()
            .context("missing battle snapshot")?;
        state.input = Some(input);
        let result = if self.0.page() == Page::Main {
            self.advance_action(input.raw_menu, input.shared_menu)
        } else {
            self.0
                .battle_command_input(input.raw_menu, input.shared_menu)
        };
        let order = self.0.scripts.battle.as_mut().and_then(|state| {
            state.input = None;
            state.submission.take()
        });
        Ok((result?, order))
    }
}

const SAMPLE: Type = record! {
    "game::battle::Sample",
    step, left: Bool, right: Bool, confirm: Bool, cancel: Bool, open: Bool, cancel_y: Bool,
    change_character: Bool, control_mode: Bool, formation: Bool, count, target, page: PAGE, enabled,
};

const COMMAND: Type = variants! {
    "game::battle::Command",
    Command, Tech, Unison, Strategy, Equipment, Items, Escape,
};

const REQUEST: Type = variants! {
    "game::battle::Request",
    Request, Stay, Open, User, Inventory, Target, Commit, Strip,
};

const ORDER: Type = variants! {
    "game::battle::Order",
    Strip(COMMAND, REQUEST, Bool, Bool, Bool, Bool) = 0,
    Target(I32, Bool, Bool) = 1,
    Submenu(controls::ACTION) = 2,
    Items(REQUEST, I32) = 3,
};

fn request(tag: i32) -> Result<Request, String> {
    use Request::*;
    [Stay, Open, User, Inventory, Target, Commit, Strip]
        .get(tag as usize)
        .copied()
        .ok_or_else(|| "invalid battle request".into())
}

impl Host<'_> {
    fn command_state(&self) -> Result<&State, String> {
        self.menu
            .scripts
            .battle
            .as_ref()
            .ok_or_else(|| "no active battle command".into())
    }

    fn battle_submit(&mut self, order: MenuOrder) -> Result<NativeResult, String> {
        self.require_writable()?;
        if !self.root {
            return Err("only the battle screen may submit a command".into());
        }
        let state = self
            .menu
            .scripts
            .battle
            .as_mut()
            .filter(|state| state.input.is_some())
            .ok_or("battle decision outside an input update")?;
        if state.submission.is_some() {
            return Err("duplicate battle menu decision".into());
        }
        state.submission = Some(order);
        Ok(NativeResult::Continue(None))
    }
}

menu_api! {
    battle::sample() -> SAMPLE => |h, _| {
        let state = h.command_state()?;
        let input = state.input.unwrap_or_default();
        Ok(NativeResult::Values(vec![
            input.step.signum().into(),
            (input.picker_directions & 1 != 0).into(),
            (input.picker_directions & 2 != 0).into(),
            input.confirm_a.pressed.into(),
            input.cancel_b.pressed.into(),
            input.open.pressed.into(),
            input.cancel_y.pressed.into(),
            input.change_character.into(),
            input.control_mode.into(),
            input.formation.into(),
            match &state.view {
                View::Inventory(list) => list.rows.len() as i32,
                View::User(actors) | View::Ally(actors) => actors.len() as i32,
                _ => state.targets.len() as i32,
            },
            match state.view {
                View::Enemy { target }
                | View::TechTarget {
                    target: Some(target),
                } => target.index() as i32,
                _ => -1,
            },
            state.view.page()? as i32, state.enabled.into(),
        ]))
    };
    battle::submit(order: ORDER) => |h, a| {
        let state = h.command_state()?;
        let order = match (a[0], state.view.page()?) {
            (0, Active::Strip) => {
                let selected = *Command::ALL.get(a[1] as usize).ok_or("invalid battle command")?;
                let request = request(a[2])?;
                match (selected, request) {
                    (_, Request::Stay) | (Command::Items, Request::User | Request::Inventory) => {}
                    (Command::Items, _) => return Err("expected an initial item picker".into()),
                    (_, Request::Open) => {}
                    _ => return Err("invalid battle strip request".into()),
                }
                MenuOrder::Strip {
                    selected, request, cancel: a[3] != 0, change_character: a[4] != 0,
                    control_mode: a[5] != 0, formation: a[6] != 0,
                }
            }
            (1, Active::TechTarget) => MenuOrder::Target {
                actor: state.enemy(a[1])?, confirm: a[2] != 0, cancel: a[3] != 0,
            },
            (2, Active::Tech | Active::Strategy | Active::Unison | Active::Equipment) =>
                MenuOrder::Submenu { action: controls::action(a[1]) },
            (3, _) => {
                let request = request(a[1])?;
                MenuOrder::Items { request, selection: state.item_selection(request, a[2])? }
            }
            _ => return Err("battle order unavailable in the active phase".into()),
        };
        h.battle_submit(order)
    };
    battle::enemy(row) -> I32 => |h, a| {
        let id = h
            .command_state()?
            .targets
            .get(a[0] as usize)
            .ok_or("invalid enemy row")?;
        scalar(id.index() as i32)
    };
}
