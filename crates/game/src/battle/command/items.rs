#[cfg(test)]
use super::Input;
use super::{Event, InputKind, MenuOrder, Page, Request, Transition, View};
use crate::{battle::items::Inventory, menu::items::ItemNeeds};
use anyhow::{Context, Result, ensure};
use resonance_battle::{
    Actor, ActorId, Battle,
    item::{Effect, Release},
};
use symphonia_constants::{BattleCue, InventoryTab, ServiceCue};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemActor {
    pub actor: ActorId,
    pub name: String,
    pub eligible: bool,
}

pub use crate::menu::items::ItemRow;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListFrame {
    pub rows: Vec<ItemRow>,
}

/// Script arguments resolved against the current frame. No UI row number
/// survives the VM yield.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemSelection {
    Back,
    User(ActorId),
    Item(u16),
    Target(Option<ActorId>),
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Draft {
    user: ActorId,
    item: u16,
}

/// A picker retains only the *other* selection. A target picker always has
/// both, independent of which order the controller requested them in.
#[derive(Debug, Clone)]
pub(super) enum Picker {
    User {
        item: Option<u16>,
        actors: Vec<ItemActor>,
    },
    Inventory {
        user: Option<ActorId>,
        list: ListFrame,
    },
    Ally {
        draft: Draft,
        actors: Vec<ItemActor>,
    },
    Enemy {
        draft: Draft,
        target: ActorId,
    },
}

fn reject(events: &mut Vec<Event>) -> Transition {
    events.push(Event::Cue(ServiceCue::Error as u16));
    Transition::Stay
}

impl Picker {
    pub(super) fn open(
        request: Request,
        inventory: &Inventory<'_>,
        battle: &Battle,
    ) -> Result<Transition> {
        ensure!(
            (1..=resonance_battle::PARTY_CAPACITY).contains(&inventory.roster.len()),
            "invalid item picker roster"
        );
        match request {
            Request::User => Self::user(None, inventory, battle),
            Request::Inventory => Self::inventory(None, inventory, battle),
            _ => anyhow::bail!("invalid initial item picker"),
        }
    }

    fn user(item: Option<u16>, inventory: &Inventory<'_>, battle: &Battle) -> Result<Transition> {
        Ok(Transition::Open(Page::Items(Self::User {
            item,
            actors: actors(inventory, battle, None)?,
        })))
    }

    fn inventory(
        user: Option<ActorId>,
        inventory: &Inventory<'_>,
        battle: &Battle,
    ) -> Result<Transition> {
        Ok(Transition::Open(Page::Items(Self::Inventory {
            user,
            list: ListFrame::open(inventory, battle)?,
        })))
    }

    pub fn view(&self) -> View {
        match self {
            Self::User { actors, .. } => View::User(actors.clone()),
            Self::Inventory { list, .. } => View::Inventory(list.clone()),
            Self::Ally { actors, .. } => View::Ally(actors.clone()),
            Self::Enemy { target, .. } => View::Enemy { target: *target },
        }
    }

    pub fn input_kind(&self) -> InputKind {
        if matches!(self, Self::Inventory { .. }) {
            InputKind::SharedMenu
        } else {
            InputKind::Command
        }
    }

    pub(super) fn targets(&self, battle: &Battle) -> Result<Vec<ActorId>> {
        let mut targets = Vec::new();
        if let Self::Enemy { draft, .. } = self {
            for actor in battle.actor_ids() {
                if battle.item_target_eligible(draft.item, actor)? {
                    targets.push(actor);
                }
            }
        }
        Ok(targets)
    }

    pub(super) fn step(
        &mut self,
        order: MenuOrder,
        menu_owner: ActorId,
        inventory: &Inventory<'_>,
        battle: &mut Battle,
        events: &mut Vec<Event>,
    ) -> Result<Transition> {
        let MenuOrder::Items { request, selection } = order else {
            return Ok(Transition::Stay);
        };
        let inventory_open = matches!(self, Self::Inventory { .. });
        let next = match (self, selection) {
            (picker, ItemSelection::Back) => {
                let draft = match picker {
                    Self::Ally { draft, .. } | Self::Enemy { draft, .. } => Some(*draft),
                    _ => None,
                };
                match request {
                    Request::Strip => Transition::Open(Page::Strip),
                    Request::Inventory => {
                        Self::inventory(draft.map(|d| d.user), inventory, battle)?
                    }
                    Request::User => Self::user(draft.map(|d| d.item), inventory, battle)?,
                    _ => return Ok(reject(events)),
                }
            }
            (Self::User { .. }, ItemSelection::User(_))
            | (Self::Ally { .. }, ItemSelection::Target(Some(_)))
                if request == Request::Stay =>
            {
                Transition::Stay
            }
            (Self::User { item, .. }, ItemSelection::User(user))
                if on_roster(inventory, user) && battle.can_queue_item(user)? =>
            {
                match (request, *item) {
                    (Request::Inventory, _) => Self::inventory(Some(user), inventory, battle)?,
                    (Request::Target, Some(item)) => {
                        Draft { user, item }.target(menu_owner, inventory, battle, events)?
                    }
                    _ => return Ok(reject(events)),
                }
            }
            (Self::Inventory { user, list }, ItemSelection::Item(item))
                if list.supports(item)
                    && in_stock(inventory, item)
                    && battle.item_policy(item).is_some() =>
            {
                match (request, *user) {
                    (Request::User, _) => Self::user(Some(item), inventory, battle)?,
                    (Request::Target, Some(user)) => {
                        Draft { user, item }.target(menu_owner, inventory, battle, events)?
                    }
                    _ => return Ok(reject(events)),
                }
            }
            (Self::Ally { draft, .. }, ItemSelection::Target(Some(target)))
                if request == Request::Commit && on_roster(inventory, target) =>
            {
                draft.queue(target, inventory, battle, events)?
            }
            (Self::Enemy { draft, target }, ItemSelection::Target(actor)) => {
                // A stale order must never consume the item on another actor.
                if let Some(next) = actor.filter(|id| id.index() < battle.actors().len())
                    && battle.item_target_eligible(draft.item, next)?
                {
                    if next != *target {
                        *target = next;
                        events.push(Event::Cue(BattleCue::TargetChanged.raw()));
                    }
                } else {
                    events.push(Event::Cue(ServiceCue::Error as u16));
                    return Self::inventory(Some(draft.user), inventory, battle);
                }
                if request == Request::Commit {
                    draft.queue(*target, inventory, battle, events)?
                } else {
                    Transition::Stay
                }
            }
            _ => return Ok(reject(events)),
        };
        // Inventory has already played its cue at the start of the closing slide.
        if !inventory_open && !matches!(next, Transition::Stay) {
            let cue = if selection == ItemSelection::Back {
                ServiceCue::Cancel
            } else {
                ServiceCue::Confirm
            };
            events.push(Event::Cue(cue as u16));
        }
        Ok(next)
    }
}

fn on_roster(inventory: &Inventory<'_>, actor: ActorId) -> bool {
    inventory.roster.iter().any(|&(id, _)| id == actor)
}

fn in_stock(inventory: &Inventory<'_>, item: u16) -> bool {
    inventory
        .menus
        .item_ui_key(item)
        .and_then(|key| inventory.party.items.get(key))
        .is_some_and(|&n| n > 0)
}

impl Draft {
    fn target(
        self,
        menu_owner: ActorId,
        inventory: &Inventory<'_>,
        battle: &mut Battle,
        events: &mut Vec<Event>,
    ) -> Result<Transition> {
        let Some(policy) = battle.item_policy(self.item) else {
            return Ok(reject(events));
        };
        if !in_stock(inventory, self.item) || !battle.can_queue_item(self.user)? {
            return Ok(reject(events));
        }
        let picker = match policy.effect {
            Effect::Scan => {
                let preferred = battle.target(menu_owner).unwrap_or(menu_owner);
                let target = if battle.item_target_eligible(self.item, preferred)? {
                    preferred
                } else if let Some(target) =
                    battle.cycle_item_target(self.item, menu_owner, preferred, 1)?
                {
                    target
                } else {
                    return Ok(reject(events));
                };
                Picker::Enemy {
                    draft: self,
                    target,
                }
            }
            Effect::PartyRecover { .. }
            | Effect::AllDivide
            | Effect::AllMultiply
            | Effect::UnisonGauge
            | Effect::Hourglass => return self.queue(self.user, inventory, battle, events),
            _ => Picker::Ally {
                draft: self,
                actors: actors(inventory, battle, Some(self.item))?,
            },
        };
        Ok(Transition::Open(Page::Items(picker)))
    }

    fn queue(
        self,
        target: ActorId,
        inventory: &Inventory<'_>,
        battle: &mut Battle,
        events: &mut Vec<Event>,
    ) -> Result<Transition> {
        if !in_stock(inventory, self.item)
            || !on_roster(inventory, self.user)
            || !battle.can_queue_item(self.user)?
            || !battle.item_target_eligible(self.item, target)?
        {
            return Ok(reject(events));
        }
        battle.queue_item(Release {
            user: self.user,
            item: self.item,
            target,
        })?;
        Ok(Transition::Close)
    }
}

fn actors(inventory: &Inventory<'_>, battle: &Battle, item: Option<u16>) -> Result<Vec<ItemActor>> {
    inventory
        .roster
        .iter()
        .map(|(actor, character)| {
            Ok(ItemActor {
                actor: *actor,
                name: inventory.name(character)?,
                eligible: match item {
                    Some(item) => battle.item_target_eligible(item, *actor)?,
                    None => battle.can_queue_item(*actor)?,
                },
            })
        })
        .collect()
}

impl ListFrame {
    pub(crate) fn supports(&self, item: u16) -> bool {
        self.rows
            .iter()
            .any(|row| row.id == item && row.battle_supported)
    }

    fn open(inventory: &Inventory<'_>, battle: &Battle) -> Result<Self> {
        let mut rows = vec![];
        for (key, &count) in &inventory.party.items {
            let (index, _, definition) = inventory
                .menus
                .items
                .get_full(key)
                .context("inventory item definition is absent")?;
            if count == 0
                || !definition.battle_usable
                || (definition.category.inventory_tab() != Some(InventoryTab::Items)
                    && definition.battle_use.is_none())
            {
                continue;
            }
            let id = resonance_content::menu_data::ui_handle(index)?;
            rows.push((
                (definition.category, definition.sort_priority()),
                ItemRow {
                    id,
                    count,
                    recent: inventory.party.recent_items.contains(key),
                    urgent: urgent(definition.attention, inventory, battle)?,
                    battle_supported: battle.item_policy(id).is_some(),
                },
            ));
        }
        rows.sort_by_key(|(order, _)| *order);
        Ok(Self {
            rows: rows.into_iter().map(|(_, row)| row).collect(),
        })
    }
}

fn item_needs(actor: &Actor) -> ItemNeeds {
    use resonance_battle::{ActorAvailability, conditions::Cure};
    let knocked_out = actor.availability == ActorAvailability::Dead;
    ItemNeeds {
        hp: [i64::from(actor.hp), i64::from(actor.equipment.max_hp)],
        tp: [i64::from(actor.tp), i64::from(actor.equipment.max_tp)],
        knocked_out,
        physical_ailment: !knocked_out && actor.conditions.needs_cure(Cure::Physical),
        magical_ailment: !knocked_out && actor.conditions.needs_cure(Cure::AntiMagic),
    }
}

fn urgent(
    attention: Option<resonance_content::menu_data::ItemAttention>,
    inventory: &Inventory<'_>,
    battle: &Battle,
) -> Result<bool> {
    for (id, _) in inventory.roster {
        let actor = battle
            .actors()
            .get(id.index())
            .context("item urgency actor is absent")?;
        if item_needs(actor).urgent(attention) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::{Owner, test_frame as frame, tests::battle};
    use super::*;
    use crate::battle::results::item_tests::{self, native_item, native_key, native_session};
    use crate::menu::{
        MenuAction::*,
        script::{External, UiState},
    };
    use resonance_content::characters::Entry;

    pub(in crate::battle::command) fn list(count: u16) -> ListFrame {
        ListFrame {
            rows: (1..=count)
                .map(|id| ItemRow {
                    id,
                    count: 2,
                    recent: false,
                    urgent: false,
                    battle_supported: true,
                })
                .collect(),
        }
    }

    fn open(view: View, ui: UiState) -> External {
        let catalog = crate::menu::script::Catalog::stock().unwrap();
        External::open_battle(catalog, &frame(view), ui).unwrap()
    }

    fn advance(task: &mut External, action: crate::menu::Input) -> (MenuOrder, Option<ServiceCue>) {
        let input = action.map(Input::shared).unwrap_or_default();
        let (step, order) = task.advance_battle(input).unwrap();
        assert!(!step.closed);
        (
            order.unwrap_or(MenuOrder::Idle),
            step.cue.map(|cue| ServiceCue::try_from(cue).unwrap()),
        )
    }

    fn ready(list: ListFrame, row: i32, first: i32) -> External {
        let mut ui = UiState::default();
        ui.retain("menu::items_state::battle_row", row);
        ui.retain("menu::items_state::battle_first", first);
        let mut task = open(View::Inventory(list), ui);
        for _ in 0..16 {
            assert_eq!(advance(&mut task, None), (MenuOrder::Idle, None));
        }
        task
    }

    fn cursor(task: &External) -> (i32, i32, i32) {
        let ui = task.ui();
        (
            ui.get("menu::items_state::battle_row", 0),
            ui.get("menu::items_state::battle_first", 0),
            ui.get("menu::items_state::scroll", 0),
        )
    }

    #[test]
    fn stock_script_selects_enemy_ids_and_recovers_lost_targets() -> Result<()> {
        let [left, middle, right, gone] = [7, 9, 3, 5].map(|i| ActorId::from_index(i).unwrap());
        let tech = |actor| View::TechTarget {
            target: Some(actor),
        };
        let lens = |target| View::Enemy { target };
        let screen = [left, middle, right];
        let by_id = [right, left, middle];
        let mut task = open(View::Strip, UiState::default());
        for (view, targets, step, confirm, expected) in [
            (tech(left), screen, 1, true, middle),
            (tech(left), screen, -1, false, right),
            (tech(gone), screen, -1, false, left),
            (lens(left), by_id, 1, true, left),
            (lens(left), by_id, 1, false, middle),
            (lens(gone), by_id, 0, false, left),
            (lens(gone), by_id, -1, false, right),
        ] {
            let lens = matches!(view, View::Enemy { .. });
            task.set_battle_command(&frame(view));
            task.set_battle_targets(targets.to_vec());
            let mut input = Input::step(step);
            input.confirm_a.pressed = confirm;
            let (_, order) = task.advance_battle(input)?;
            let actor = Some(expected);
            let request = if confirm {
                Request::Commit
            } else {
                Request::Stay
            };
            let selection = ItemSelection::Target(actor);
            let expected = if lens {
                MenuOrder::Items { request, selection }
            } else {
                MenuOrder::Target {
                    actor,
                    confirm,
                    cancel: false,
                }
            };
            assert_eq!(order, Some(expected));
        }
        Ok(())
    }

    #[test]
    fn reentering_items_cannot_finish_an_interrupted_transaction() -> Result<()> {
        let mut task = ready(list(1), 0, 0);
        advance(&mut task, Some(Confirm));
        assert_eq!(task.ui().value("menu::battle_state::pending"), Some(1));

        // A failed draw takes the player back to the strip mid-slide.
        task.set_battle_command(&frame(View::Strip));
        let actor = ActorId::from_index(0)?;
        let user = ItemActor {
            actor,
            name: "Player".into(),
            eligible: true,
        };
        task.set_battle_command(&frame(View::User(vec![user])));
        for (cancel, request, selection) in [
            (true, Request::Strip, ItemSelection::Back),
            (false, Request::Inventory, ItemSelection::User(actor)),
        ] {
            let mut input = Input::confirm();
            input.cancel_y.pressed = cancel;
            let (_, order) = task.advance_battle(input)?;
            assert_eq!(order, Some(MenuOrder::Items { request, selection }));
        }
        task.set_battle_command(&frame(View::Inventory(list(1))));
        for _ in 0..24 {
            assert_eq!(advance(&mut task, None), (MenuOrder::Idle, None));
        }
        Ok(())
    }

    #[test]
    fn inventory_returns_confirmation_or_cancellation_after_closing() {
        use ItemSelection::{Back, Item};
        for (input, cue, request, selection) in [
            (Confirm, ServiceCue::Confirm, Request::Target, Item(13)),
            (Cancel, ServiceCue::Cancel, Request::Strip, Back),
        ] {
            let mut task = ready(list(14), 12, 0);
            assert_eq!(
                advance(&mut task, Some(input)),
                (MenuOrder::Idle, Some(cue))
            );
            for _ in 0..10 {
                assert_eq!(advance(&mut task, Some(Left)), (MenuOrder::Idle, None));
                assert_eq!(cursor(&task), (12, 0, 0));
            }
            let order = MenuOrder::Items { request, selection };
            assert_eq!(advance(&mut task, None), (order, None));
        }
    }

    #[test]
    fn inventory_scrolling_keeps_the_selected_row_visible() {
        let mut task = ready(list(32), 17, 0);
        for (action, expected, blend, cue) in [
            (Right, (18, 2, 1), 224, Some(ServiceCue::Navigate)),
            // Ignore input until the scroll settles.
            (PageDown, (18, 2, 2), 208, None),
            (Confirm, (18, 2, 3), 192, None),
            (Left, (18, 2, 4), 176, None),
            (PageDown, (31, 20, 0), 160, Some(ServiceCue::Page)),
            (PageUp, (13, 2, 0), 144, Some(ServiceCue::Page)),
        ] {
            assert_eq!(advance(&mut task, Some(action)), (MenuOrder::Idle, cue));
            assert_eq!(cursor(&task), expected);
            let ui = task.ui();
            assert_eq!(ui.get("menu::items_state::description_previous", -1), 18);
            assert_eq!(
                ui.get("menu::items_state::description_opacity", 0),
                255 - blend
            );
        }
        for (row, top, action, expected) in [
            (2, 2, Up, (0, 0, -1)),
            (1, 0, PageDown, (19, 18, 0)),
            (30, 18, Right, (30, 18, 0)),
        ] {
            let mut task = ready(list(31), row, top);
            advance(&mut task, Some(action));
            assert_eq!(cursor(&task), expected);
        }
    }

    #[test]
    fn unsupported_rows_remain_visible_and_never_enter_a_close_or_queue() {
        let mut list = list(23);
        list.rows[21].battle_supported = false;
        for id in [0, 22, 24, u16::MAX] {
            assert!(!list.supports(id));
        }
        let mut task = ready(list, 21, 4);
        for (action, cue) in [
            (Confirm, ServiceCue::Error),
            (Details, ServiceCue::Navigate),
        ] {
            assert_eq!(
                advance(&mut task, Some(action)),
                (MenuOrder::Idle, Some(cue))
            );
            assert_eq!(task.ui().get("menu::battle_state::pending", 0), -2);
            assert_eq!(cursor(&task), (21, 4, 0));
        }
    }

    #[test]
    fn empty_inventory_can_cancel_but_cannot_confirm_or_age_description() {
        let mut task = ready(list(0), 0, 0);
        assert_eq!(advance(&mut task, Some(Confirm)), (MenuOrder::Idle, None));
        assert_eq!(
            task.ui().get("menu::items_state::description_opacity", 0),
            15
        );
        assert_eq!(
            advance(&mut task, Some(Cancel)),
            (MenuOrder::Idle, Some(ServiceCue::Cancel))
        );
        assert_eq!(task.ui().get("menu::battle_state::pending", 0), -1);
    }

    fn cancel_inventory(
        task: &mut External,
        mut picker: Picker,
        inventory: &Inventory<'_>,
        battle: &mut Battle,
    ) -> Result<()> {
        let actor = inventory.roster[0].0;
        for _ in 0..32 {
            let (order, _) = advance(task, Some(Cancel));
            let next = picker.step(order, actor, inventory, battle, &mut vec![])?;
            if matches!(next, Transition::Open(Page::Strip)) {
                return Ok(());
            }
        }
        anyhow::bail!("inventory should finish its closing animation")
    }

    #[test]
    fn shared_cursor_survives_a_new_owner_and_clamps_to_filtered_inventory() -> Result<()> {
        let session = native_session();
        let mut menus = session.rules.as_ref().unwrap().as_ref().clone();
        // The unbound item sorts before all native entries in the key catalogue.
        let added = resonance_content::items::Key::new("items/reward-1").unwrap();
        let keys = (1..=31)
            .map(|id| native_item(session, id).unwrap())
            .chain([added.clone()])
            .collect::<std::collections::BTreeSet<_>>();
        menus.items.retain(|key, _| keys.contains(key));
        for item in menus.items.values_mut() {
            item.category = symphonia_constants::ItemCategory::Gel;
            item.battle_usable = true;
        }
        let other_tab = native_item(session, 13).unwrap(); // Explicit AntiMagic action.
        menus.items[&other_tab].category = symphonia_constants::ItemCategory::KeyItem;
        let mut party = resonance_events::party::Party::new(session, Default::default()).unwrap();
        party.items = keys.into_iter().map(|key| (key, 1)).collect();
        party.recent_items = vec![native_item(session, 1).unwrap()];
        let (mut battle, setup) = battle();
        let id = setup.actors[0];
        let roster = [(id, native_key::<Entry>(session, 1)?)];
        let inventory = Inventory {
            party: &party,
            menus: &menus,
            font: None,
            roster: &roster,
        };
        let mut task = ready(list(32), 20, 4);
        let picker = Picker::Inventory {
            list: list(32),
            user: Some(id),
        };
        cancel_inventory(&mut task, picker, &inventory, &mut battle)?;
        let first_owner = Owner {
            ui: task.ui().clone(),
            ..Default::default()
        };
        let mut next_owner = Owner::default();
        next_owner.restore_memory(first_owner.memory());
        let reopened = ListFrame::open(&inventory, &battle)?;
        let mut task = open(View::Inventory(reopened.clone()), next_owner.memory().ui);
        advance(&mut task, None);
        assert_eq!(cursor(&task), (20, 4, 0));
        assert_eq!(menus.item_ui_key(reopened.rows[30].id), Some(&added));
        assert_eq!(reopened.rows[30].id, 1);
        assert_eq!(menus.item_ui_key(reopened.rows[31].id), Some(&other_tab));
        assert!(reopened.rows[0].recent);
        assert!(!reopened.rows[0].urgent);
        let mut fewer = party.clone();
        let keep = [native_item(session, 1)?, native_item(session, 2)?];
        fewer.items.retain(|key, _| keep.contains(key));
        let inventory = Inventory {
            party: &fewer,
            ..inventory
        };
        let reopened = ListFrame::open(&inventory, &battle)?;
        task.set_battle_command(&frame(View::Inventory(reopened.clone())));
        advance(&mut task, None);
        assert_eq!(cursor(&task), (0, 0, 0));
        let mut task = open(View::Inventory(reopened), next_owner.memory().ui);
        advance(&mut task, None);
        assert_eq!(cursor(&task), (0, 0, 0));
        Ok(())
    }

    #[test]
    #[ignore = "requires current prepared battle assets; CPU only"]
    fn lens_picker_returns_to_inventory_when_its_last_target_becomes_ineligible() -> Result<()> {
        let loaded =
            item_tests::load_fixture(&[4], 2, &[], Default::default(), |_, _, _, _, _| Ok(()))?;
        let lens = item_tests::native_item_id(&loaded.session, 37)?;
        let item_tests::PreparedFixture {
            mut candidate,
            mut battle,
            ..
        } = loaded.prepare(2500, |sound| Ok(Some(sound)))?;
        item_tests::enter_battle(&mut candidate, &mut battle)?;
        let inventory = candidate.items();
        let stock = inventory.party.items.clone();
        let user = inventory.roster[0].0;
        let target = battle
            .actor_ids()
            .find(|&id| battle.item_target_eligible(lens, id).unwrap())
            .context("fixture has no eligible Lens target")?;
        let mut owner = Picker::Enemy {
            draft: Draft { item: lens, user },
            target,
        };
        assert!(matches!(owner.view(), View::Enemy { target: id } if id == target));
        assert!(owner.targets(&battle)?.contains(&target));
        assert!(battle.pending_item().is_none());

        // Cleanup invalidates every enemy while the picker still holds its prior target.
        battle.recognize_escape(true)?;
        assert!(battle.recognize_result().is_some());
        battle.retire_combat()?;
        battle.hide_result_enemies()?;
        assert!(owner.targets(&battle)?.is_empty());
        let mut events = vec![];
        let Transition::Open(Page::Items(owner @ Picker::Inventory { .. })) = owner.step(
            MenuOrder::Items {
                request: Request::Commit,
                selection: ItemSelection::Target(Some(target)),
            },
            user,
            &inventory,
            &mut battle,
            &mut events,
        )?
        else {
            anyhow::bail!("lost target did not reopen inventory");
        };
        assert_eq!(events, [Event::Cue(4)]);
        assert!(battle.pending_item().is_none());
        let mut task = open(owner.view(), UiState::default());
        cancel_inventory(&mut task, owner, &inventory, &mut battle)?;
        assert!(battle.pending_item().is_none());
        item_tests::step(&mut candidate, &mut battle)?;
        assert_eq!(candidate.items().party.items, stock);
        assert!(battle.pending_item().is_none());
        assert!(!battle.enemy_scanned(target)?);
        Ok(())
    }

    #[test]
    fn urgency_uses_live_cure_policy_and_wide_vitals() {
        use resonance_battle::{
            ActorAvailability::{Active, Petrified},
            conditions::{
                Condition::{self, AttackDown, AttackUp, Weak},
                ConditionSet, Conditions, Layers,
            },
        };
        use resonance_content::menu_data::ItemAttention::*;
        let (initial, _) = battle();
        let empty = ConditionSet::EMPTY;
        let petrified = Condition::Petrified.into();
        for (base, intrinsic, availability, expected) in [
            (petrified, empty, Active, [true, true, false]),
            (empty, petrified, Petrified, [false; 3]),
            (Weak.into(), empty, Active, [false, true, true]),
            (AttackDown.into(), empty, Active, [false, true, true]),
            (AttackUp.into(), empty, Active, [false; 3]),
        ] {
            let mut actor = initial.actors()[0].clone();
            actor.conditions = Conditions::new(Layers {
                base,
                intrinsic,
                ..Default::default()
            });
            actor.availability = availability;
            let needs = item_needs(&actor);
            let ailments = [Ailment, AllAilments, MagicalAilment];
            assert_eq!(ailments.map(|kind| needs.urgent(Some(kind))), expected);
        }
        for low in [false, true] {
            let mut actor = initial.actors()[0].clone();
            actor.equipment.max_hp = i32::MAX;
            actor.hp = if low { 1 } else { i32::MAX };
            actor.equipment.max_tp = u16::MAX;
            actor.tp = if low { 1 } else { u16::MAX };
            let needs = item_needs(&actor);
            for kind in [LowHp, LowTp, LowVitals] {
                assert_eq!(needs.urgent(Some(kind)), low);
            }
        }
    }
}
