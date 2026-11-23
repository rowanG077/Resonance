//! A snapshot of the admitted command visit. The scene keeps the live battle,
//! actor state and result candidate outside the menu VM.
use super::*;
use crate::battle::command::{self, Command, ItemSelection, MenuOrder, Request, View};
use resonance_battle::ActorId;

// A page with a service is also a possible battle editor. Its command
// bit and its script page are selected from this same entry.
macro_rules! battle_pages {
    ($($tag:ident $(($service:ident))? => $pattern:pat,)+) => {
        menu_enum! { pub(super) PAGE = battle::MenuPage as Active { $($tag,)+ Closed } }

        impl View {
            pub(super) fn page(&self) -> Reply<Active> {
                match self {
                    $($pattern => Ok(Active::$tag),)+
                    View::Editor(_) => Err("unsupported battle editor".into()),
                }
            }
        }
        impl State {
            pub(super) fn enables(&self, service: Service) -> bool {
                match service {
                    $($(Service::$service => self.enabled & Command::$tag.mask() != 0,)?)+
                    _ => false,
                }
            }
        }
    };
}

battle_pages! {
    Strip => View::Strip,
    User => View::User(_),
    Inventory => View::Inventory(_),
    Tech(Tech) => View::Editor(Page::Tech),
    Strategy(Strategy) => View::Editor(Page::Strategy),
    Unison(Unison) => View::Editor(Page::Unison),
    Equipment(Equip) => View::Editor(Page::Equip),
    Ally => View::Ally(_),
    Enemy => View::Enemy { .. },
    TechTarget => View::TechTarget { .. },
}

#[derive(Clone)]
pub(super) struct State {
    pub(super) view: View,
    enabled: u8,
    targets: Vec<ActorId>,
    input: Option<command::Input>,
    pub(super) submission: Option<MenuOrder>,
}

impl State {
    fn enemy(&self, id: i32) -> Reply<Option<ActorId>> {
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

    fn item_selection(&self, request: Request, choice: i32) -> Reply<ItemSelection> {
        use Request::*;
        let invalid = "invalid battle item request";
        Ok(match (&self.view, request, choice) {
            (View::User(_), Strip | Inventory, -1)
            | (View::Inventory(_), Strip | User, -1)
            | (View::Ally(_) | View::Enemy { .. }, Strip | Inventory | User, -1) => {
                ItemSelection::Back
            }
            (View::User(actors), Stay | Inventory | Target, _) => {
                ItemSelection::User(actors.get(choice as usize).ok_or(invalid)?.actor)
            }
            (View::Inventory(list), User | Target, _) => {
                let item = u16::try_from(choice).map_err(|_| invalid)?;
                reject!(!list.supports(item), "unavailable inventory item");
                ItemSelection::Item(item)
            }
            (View::Ally(actors), Stay | Commit, _) => {
                ItemSelection::Target(Some(actors.get(choice as usize).ok_or(invalid)?.actor))
            }
            (View::Enemy { .. }, Stay | Commit, _) => ItemSelection::Target(self.enemy(choice)?),
            _ => return Err(invalid.into()),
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
    ) -> Reply<Self> {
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
        let state = &mut self.0.scripts.battle;
        state.as_mut().context("missing battle snapshot")?.input = Some(input);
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

fn request(tag: i32) -> Reply<Request> {
    use Request::*;
    [Stay, Open, User, Inventory, Target, Commit, Strip]
        .get(tag as usize)
        .copied()
        .ok_or_else(|| "invalid battle request".into())
}

impl Host<'_> {
    fn command_state(&self) -> Reply<&State> {
        self.menu
            .scripts
            .battle
            .as_ref()
            .ok_or_else(|| "no active battle command".into())
    }
}

menu_api! {
    battle::sample() => |h| {
        let state = h.command_state()?;
        let input = state.input.unwrap_or_default();
    } -> Sample {
        step = input.step.signum(),
        left: Bool = input.picker_directions & 1 != 0,
        right: Bool = input.picker_directions & 2 != 0,
        confirm: Bool = input.confirm_a.pressed,
        cancel: Bool = input.cancel_b.pressed,
        open: Bool = input.open.pressed,
        cancel_y: Bool = input.cancel_y.pressed,
        change_character: Bool = input.change_character,
        control_mode: Bool = input.control_mode,
        formation: Bool = input.formation,
        count = match &state.view {
            View::Inventory(list) => list.rows.len() as i32,
            View::User(actors) | View::Ally(actors) => actors.len() as i32,
            _ => state.targets.len() as i32,
        },
        target = match state.view {
            View::Enemy { target } | View::TechTarget { target: Some(target) } => target.index() as i32,
            _ => -1,
        },
        page: PAGE = state.view.page()? as i32,
        enabled = state.enabled,
    };
    battle::submit(order: [ORDER]) => |h| {
        let state = h.command_state()?;
        let order = match (order[0], state.view.page()?) {
            (0, Active::Strip) => {
                let selected = *Command::ALL.get(order[1] as usize).ok_or("invalid battle command")?;
                let request = request(order[2])?;
                match (selected, request) {
                    (_, Request::Stay) | (Command::Items, Request::User | Request::Inventory) => {}
                    (Command::Items, _) => return Err("expected an initial item picker".into()),
                    (_, Request::Open) => {}
                    _ => return Err("invalid battle strip request".into()),
                }
                MenuOrder::Strip {
                    selected, request, cancel: order[3] != 0, change_character: order[4] != 0,
                    control_mode: order[5] != 0, formation: order[6] != 0,
                }
            }
            (1, Active::TechTarget) => MenuOrder::Target {
                actor: state.enemy(order[1])?, confirm: order[2] != 0, cancel: order[3] != 0,
            },
            (2, Active::Tech | Active::Strategy | Active::Unison | Active::Equipment) =>
                MenuOrder::Submenu { action: controls::action(order[1]) },
            (3, _) => {
                let request = request(order[1])?;
                MenuOrder::Items { request, selection: state.item_selection(request, order[2])? }
            }
            _ => return Err("battle order unavailable in the active phase".into()),
        };
        h.require_writable()?;
        reject!(!h.root, "only the battle screen may submit a command");
        let state = h.menu.scripts.battle.as_mut().filter(|s| s.input.is_some())
            .ok_or("battle decision outside an input update")?;
        reject!(state.submission.is_some(), "duplicate battle menu decision");
        state.submission = Some(order);
    };
    battle::enemy(row: usize) -> I32 => |h| {
        let id = h.command_state()?.targets.get(row).ok_or("invalid enemy row")?;
        id.index() as i32
    };
}
