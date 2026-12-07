#[cfg(test)]
use super::Input;
use super::{Event, MenuOrder, Request, Step, Transition, View};
use crate::{battle::items::Inventory, menu::items::ItemNeeds};

use Transition::{Close, Open, Stay};
use anyhow::{Context, Result, ensure};
use resonance_battle::{
    Actor, ActorId, Battle,
    item::{Effect, Release},
};
use symphonia_constants::{BattleCue, InventoryTab, ServiceCue};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ItemActor {
    pub actor: ActorId,
    pub name: String,
    pub eligible: bool,
}

pub use crate::menu::items::ItemRow;

/// Script arguments resolved against the current frame. No UI row number
/// survives the VM yield.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemSelection {
    Back,
    User(ActorId),
    Item(u16),
    Target(Option<ActorId>),
}

/// Complete item selection retained while choosing a target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Draft {
    pub user: ActorId,
    pub item: u16,
}

impl View {
    pub(super) fn open_items(
        request: Request,
        inventory: &Inventory<'_>,
        battle: &Battle,
    ) -> Result<Transition> {
        ensure!(
            (1..=resonance_battle::PARTY_CAPACITY).contains(&inventory.roster.len()),
            "invalid item picker roster"
        );
        Self::choose(request, None, None, inventory, battle)
    }

    fn choose(
        request: Request,
        user: Option<ActorId>,
        item: Option<u16>,
        inventory: &Inventory<'_>,
        battle: &Battle,
    ) -> Result<Transition> {
        Ok(Open(match request {
            Request::User => Self::User(actors(inventory, battle, None)?.into(), item),
            Request::Inventory => Self::Inventory(inventory_rows(inventory, battle)?, user),
            _ => anyhow::bail!("invalid initial item picker"),
        }))
    }

    pub(super) fn item_order(
        &mut self,
        order: MenuOrder,
        owner: ActorId,
        inventory: &Inventory<'_>,
        battle: &mut Battle,
        step: &mut Step,
    ) -> Result<Transition> {
        let MenuOrder::Items { request, selection } = order else {
            return Ok(Stay);
        };
        use ItemSelection::{Back, Item, Target, User};
        use ServiceCue::{Cancel, Confirm, Error};

        let on_roster = |actor| inventory.roster.iter().any(|&(id, _)| id == actor);
        let in_stock = |item| {
            inventory
                .menus
                .item_ui_key(item)
                .and_then(|key| inventory.party.items.get(key))
                .is_some_and(|&n| n > 0)
        };
        let choose = |request, user, item| Self::choose(request, user, item, inventory, battle);
        let inventory_open = matches!(self, Self::Inventory(..));
        // Inventory has already played its cue at the start of the closing slide.
        let accept = |step: &mut Step, next| {
            if !inventory_open {
                step.cue(if selection == Back { Cancel } else { Confirm });
            }
            Ok(next)
        };

        // Resolve either selection order to a complete draft. Revalidate each
        // live choice again when confirming, before reserving any inventory.
        let (draft, target) = match (self, request, selection) {
            (_, Request::Strip, Back) => return accept(step, Open(Self::Strip)),
            (picker, Request::Inventory | Request::User, Back) => {
                let next = match picker {
                    Self::Ally(_, draft) | Self::Enemy { draft, .. } => {
                        choose(request, Some(draft.user), Some(draft.item))?
                    }
                    _ => choose(request, None, None)?,
                };
                return accept(step, next);
            }
            (Self::User(..), Request::Stay, User(_))
            | (Self::Ally(..), Request::Stay, Target(Some(_))) => return Ok(Stay),
            (Self::User(_, item), _, User(user))
                if on_roster(user) && battle.can_queue_item(user)? =>
            {
                match (request, *item) {
                    (Request::Inventory, _) => {
                        return accept(step, choose(request, Some(user), None)?);
                    }
                    (Request::Target, Some(item)) => (Draft { user, item }, None),
                    _ => return Ok(step.reply(Error, Stay)),
                }
            }
            (Self::Inventory(list, user), _, Item(item))
                if ItemRow::supports(list, item)
                    && in_stock(item)
                    && battle.item_policy(item).is_some() =>
            {
                match (request, *user) {
                    (Request::User, _) => return choose(request, None, Some(item)),
                    (Request::Target, Some(user)) => (Draft { user, item }, None),
                    _ => return Ok(step.reply(Error, Stay)),
                }
            }
            (Self::Ally(_, draft), Request::Commit, Target(Some(id))) if on_roster(id) => {
                (*draft, Some(id))
            }
            (Self::Enemy { draft, target }, _, Target(actor)) => {
                // A stale order must never consume the item on another actor.
                if let Some(id) = actor.filter(|id| id.index() < battle.actors().len())
                    && battle.item_target_eligible(draft.item, id)?
                {
                    if id != *target {
                        *target = id;
                        step.events.push(Event::Cue(BattleCue::TargetChanged.raw()));
                    }
                } else {
                    step.cue(Error);
                    return choose(Request::Inventory, Some(draft.user), None);
                }
                if request != Request::Commit {
                    return Ok(Stay);
                }
                (*draft, Some(*target))
            }
            _ => return Ok(step.reply(Error, Stay)),
        };
        let Draft { user, item } = draft;
        let target = if let Some(target) = target {
            target
        } else {
            let Some(policy) = battle.item_policy(item) else {
                return Ok(step.reply(Error, Stay));
            };
            if !in_stock(item) || !battle.can_queue_item(user)? {
                return Ok(step.reply(Error, Stay));
            }
            match policy.effect {
                Effect::Scan => {
                    let preferred = battle.target(owner).unwrap_or(owner);
                    let target = if battle.item_target_eligible(item, preferred)? {
                        preferred
                    } else if let Some(id) = battle.cycle_item_target(item, owner, preferred, 1)? {
                        id
                    } else {
                        return Ok(step.reply(Error, Stay));
                    };
                    return accept(step, Open(Self::Enemy { draft, target }));
                }
                effect if effect.targets_user() => user,
                _ => {
                    let rows = actors(inventory, battle, Some(item))?;
                    return accept(step, Open(Self::Ally(rows.into(), draft)));
                }
            }
        };
        if !in_stock(item)
            || !on_roster(user)
            || !battle.can_queue_item(user)?
            || !battle.item_target_eligible(item, target)?
        {
            return Ok(step.reply(Error, Stay));
        }
        battle.queue_item(Release { user, item, target })?;
        accept(step, Close)
    }
}

fn actors(inventory: &Inventory<'_>, battle: &Battle, item: Option<u16>) -> Result<Vec<ItemActor>> {
    let mut rows = Vec::with_capacity(inventory.roster.len());
    for &(actor, ref key) in inventory.roster {
        let name = inventory.name(key)?;
        let eligible = match item {
            Some(id) => battle.item_target_eligible(id, actor)?,
            None => battle.can_queue_item(actor)?,
        };
        rows.push(ItemActor {
            actor,
            name,
            eligible,
        });
    }
    Ok(rows)
}

fn inventory_rows(inventory: &Inventory<'_>, battle: &Battle) -> Result<std::sync::Arc<[ItemRow]>> {
    // Live conditions can make several rows urgent. Sample each actor once.
    let needs = inventory
        .roster
        .iter()
        .map(|(id, _)| {
            battle
                .actors()
                .get(id.index())
                .map(item_needs)
                .context("item urgency actor is absent")
        })
        .collect::<Result<Vec<_>>>()?;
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
            ItemRow::inventory(
                inventory.party,
                key,
                id,
                &needs,
                definition.attention,
                battle.item_policy(id).is_some(),
            ),
        ));
    }
    rows.sort_by_key(|(order, _)| *order);
    Ok(rows.into_iter().map(|(_, row)| row).collect())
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

#[cfg(test)]
pub(super) mod tests {
    use super::super::{Owner, test_frame as frame, tests::battle};
    use super::*;
    use crate::battle::fixtures::{self, native_item, native_key, native_session};
    use crate::menu::{
        MenuAction::*,
        script::{External, UiState},
    };
    use resonance_content::characters::Entry;

    pub(in crate::battle::command) fn list(count: u16) -> Vec<ItemRow> {
        (1..=count)
            .map(|id| ItemRow {
                id,
                count: 2,
                recent: false,
                urgent: false,
                battle_supported: true,
            })
            .collect()
    }

    fn open(view: View, ui: UiState) -> External {
        let catalog = crate::menu::script::Catalog::stock().unwrap();
        External::open_battle(catalog, &frame(view), ui).unwrap()
    }

    fn advance(task: &mut External, action: crate::menu::Input) -> (MenuOrder, Option<ServiceCue>) {
        let input = action.map(Input::shared).unwrap_or_default();
        let step = task.advance_battle(input).unwrap();
        assert!(!step.closed);
        (step.battle.unwrap_or(MenuOrder::Idle), step.cue)
    }

    fn ready(list: Vec<ItemRow>, row: i32, first: i32) -> External {
        let mut ui = UiState::default();
        ui.retain("menu::items_state::battle_row", row);
        ui.retain("menu::items_state::battle_first", first);
        let mut task = open(View::Inventory(list.into(), None), ui);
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
        let tech = super::super::test_tech;
        let lens = |target| View::Enemy {
            target,
            draft: Draft {
                user: left,
                item: 1,
            },
        };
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
            let order = task.advance_battle(input)?.battle;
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
        task.set_battle_command(&frame(View::User([user].into(), None)));
        for (cancel, request, selection) in [
            (true, Request::Strip, ItemSelection::Back),
            (false, Request::Inventory, ItemSelection::User(actor)),
        ] {
            let mut input = Input::confirm();
            input.cancel_y.pressed = cancel;
            let order = task.advance_battle(input)?.battle;
            assert_eq!(order, Some(MenuOrder::Items { request, selection }));
        }
        task.set_battle_command(&frame(View::Inventory(list(1).into(), None)));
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
            observe!(format_args!("{action:?} inventory scroll");
                ui.get("menu::items_state::description_previous", -1) => 18;
                ui.get("menu::items_state::description_opacity", 0) => 255 - blend;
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
        list[21].battle_supported = false;
        for id in [0, 22, 24, u16::MAX] {
            assert!(!ItemRow::supports(&list, id));
        }
        let mut task = ready(list, 21, 4);
        for (action, cue) in [
            (Confirm, ServiceCue::Error),
            (Details, ServiceCue::Navigate),
        ] {
            observe!(format_args!("{action:?} on unsupported item");
                advance(&mut task, Some(action)) => (MenuOrder::Idle, Some(cue));
                task.ui().get("menu::battle_state::pending", 0) => -2;
                cursor(&task) => (21, 4, 0);
            );
        }
    }

    #[test]
    fn empty_inventory_can_cancel_but_cannot_confirm_or_age_description() {
        let mut task = ready(list(0), 0, 0);
        run_steps!(|action| advance(&mut task, Some(action));
            [Confirm => (MenuOrder::Idle, None)]
            task.ui().get("menu::items_state::description_opacity", 0) => 15;
            [Cancel => (MenuOrder::Idle, Some(ServiceCue::Cancel))]
            task.ui().get("menu::battle_state::pending", 0) => -1;
        );
    }

    fn cancel_inventory(
        task: &mut External,
        mut picker: View,
        inventory: &Inventory<'_>,
        battle: &mut Battle,
    ) -> Result<()> {
        let actor = inventory.roster[0].0;
        for _ in 0..32 {
            let (order, _) = advance(task, Some(Cancel));
            let next = picker.item_order(order, actor, inventory, battle, &mut Step::default())?;
            if matches!(next, Transition::Open(View::Strip)) {
                return Ok(());
            }
        }
        anyhow::bail!("inventory should finish its closing animation")
    }

    #[test]
    fn shared_cursor_survives_a_new_owner_and_clamps_to_filtered_inventory() -> Result<()> {
        let session = native_session();
        let mut menus = session.rules.as_ref().clone();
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
        let mut battle = battle();
        let id = battle.actor_ids().next().unwrap();
        let roster = [(id, native_key::<Entry>(session, 1)?)];
        let inventory = Inventory {
            party: &party,
            menus: &menus,
            font: None,
            roster: &roster,
        };
        let mut task = ready(list(32), 20, 4);
        let picker = View::Inventory(list(32).into(), Some(id));
        cancel_inventory(&mut task, picker, &inventory, &mut battle)?;
        let first_owner = Owner {
            ui: task.ui().clone(),
            ..Default::default()
        };
        let mut next_owner = Owner::default();
        next_owner.restore_memory(first_owner.memory());
        let reopened = inventory_rows(&inventory, &battle)?;
        let mut task = open(View::Inventory(reopened.clone(), None), next_owner.memory());
        advance(&mut task, None);
        assert_eq!(cursor(&task), (20, 4, 0));
        assert_eq!(menus.item_ui_key(reopened[30].id), Some(&added));
        assert_eq!(reopened[30].id, 1);
        assert_eq!(menus.item_ui_key(reopened[31].id), Some(&other_tab));
        assert!(reopened[0].recent);
        assert!(!reopened[0].urgent);
        let mut fewer = party.clone();
        let keep = [native_item(session, 1)?, native_item(session, 2)?];
        fewer.items.retain(|key, _| keep.contains(key));
        let inventory = Inventory {
            party: &fewer,
            ..inventory
        };
        let reopened = inventory_rows(&inventory, &battle)?;
        task.set_battle_command(&frame(View::Inventory(reopened.clone(), None)));
        advance(&mut task, None);
        assert_eq!(cursor(&task), (0, 0, 0));
        let mut task = open(View::Inventory(reopened, None), next_owner.memory());
        advance(&mut task, None);
        assert_eq!(cursor(&task), (0, 0, 0));
        Ok(())
    }

    #[test]
    #[ignore = "requires current prepared battle assets; CPU only"]
    fn lens_picker_returns_to_inventory_when_its_last_target_becomes_ineligible() -> Result<()> {
        let mut f = fixtures::Scenario::active(&[4], 2)?;
        let (_, lens) = f.item(37)?;
        let inventory = f.candidate.items();
        let battle = &mut f.battle;
        let stock = inventory.party.items.clone();
        let user = inventory.roster[0].0;
        let target = battle
            .actor_ids()
            .find(|&id| battle.item_target_eligible(lens, id).unwrap())
            .context("fixture has no eligible Lens target")?;
        let mut owner = View::Enemy {
            draft: Draft { item: lens, user },
            target,
        };
        assert_eq!(owner.target(), Some(target));
        assert!(owner.targets(battle)?.contains(&target));
        assert!(battle.pending_item().is_none());

        // Cleanup invalidates every enemy while the picker still holds its prior target.
        battle.recognize_escape(true)?;
        assert!(battle.recognize_result().is_some());
        battle.retire_combat()?;
        battle.hide_result_enemies()?;
        assert!(owner.targets(battle)?.is_empty());
        let mut step = Step::default();
        let Transition::Open(owner @ View::Inventory(..)) = owner.item_order(
            MenuOrder::Items {
                request: Request::Commit,
                selection: ItemSelection::Target(Some(target)),
            },
            user,
            &inventory,
            battle,
            &mut step,
        )?
        else {
            anyhow::bail!("lost target did not reopen inventory");
        };
        assert_eq!(step.events, [Event::Cue(4)]);
        assert!(battle.pending_item().is_none());
        let mut task = open(owner.clone(), UiState::default());
        cancel_inventory(&mut task, owner, &inventory, battle)?;
        assert!(battle.pending_item().is_none());
        f.step()?;
        assert_eq!(f.candidate.items().party.items, stock);
        assert!(f.battle.pending_item().is_none());
        assert!(!f.battle.enemy_scanned(target)?);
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
        let initial = battle();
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
