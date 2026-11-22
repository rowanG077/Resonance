use crate::menu::{MenuAction, Transition, TransitionStatus, fade_description};
use resonance_battle::ActorId;
use symphonia_constants::BattleCue;
use symphonia_constants::InventoryTab;
use symphonia_constants::ServiceCue;

pub use crate::menu::Input as InventoryInput;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActorSelection {
    pub actor: ActorId,
    pub slot: u8,
    pub name: String,
    pub eligible: bool,
}

pub use crate::menu::items::ItemRow;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListFrame {
    pub rows: Vec<ItemRow>,
    pub selected: usize,
    pub first: usize,
    pub scroll: i8,
    pub fade: u8,
    pub description_previous: u16,
    pub description_blend: u8,
}

use super::{Input, InputKind, InventoryMemory, View};
use crate::battle::items::Inventory;
use anyhow::{Context, Result, ensure};
use resonance_battle::{
    Battle,
    item::{Effect, Release},
};

#[derive(Debug, Default, Clone)]
pub(super) struct Memory {
    pub slot: usize,
    row: usize,
    first: usize,
}
impl Memory {
    pub fn inventory(&self) -> InventoryMemory {
        InventoryMemory {
            selected: self.row,
            first: self.first,
        }
    }
    pub fn restore(&mut self, memory: InventoryMemory) {
        self.row = memory.selected;
        self.first = memory.first;
    }
}

#[derive(Debug, Clone)]
pub(super) struct Owner {
    phase: Phase,
    user: Option<ActorId>,
}

#[derive(Debug, Clone)]
enum Phase {
    User(ActorSelection),
    Inventory(List),
    Ally { item: u16, selected: ActorSelection },
    Enemy { item: u16, target: ActorId },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Outcome {
    #[default]
    Stay,
    Strip,
    Close,
}

#[derive(Default)]
pub(super) struct Visit {
    pub cues: Vec<u16>,
    pub outcome: Outcome,
}

impl Owner {
    pub fn new(memory: &mut Memory, inventory: &Inventory<'_>, battle: &Battle) -> Result<Self> {
        ensure!(
            !inventory.roster.is_empty()
                && inventory.roster.len() <= resonance_battle::PARTY_CAPACITY,
            "invalid item picker roster"
        );
        memory.slot = memory.slot.min(inventory.roster.len() - 1);
        Ok(Self {
            phase: Phase::User(selection(memory, inventory, battle, None)?),
            user: None,
        })
    }

    pub fn view(&self) -> View {
        match &self.phase {
            Phase::User(selected) => View::User(selected.clone()),
            Phase::Inventory(list) => View::Inventory(list.frame()),
            Phase::Ally { selected, .. } => View::Ally(selected.clone()),
            Phase::Enemy { target, .. } => View::Enemy { target: *target },
        }
    }

    pub(super) fn remember(&self, memory: &mut Memory) {
        if let Phase::Inventory(list) = &self.phase {
            memory.row = list.row;
            memory.first = list.first;
        }
    }

    pub fn input_kind(&self) -> InputKind {
        if matches!(self.phase, Phase::Inventory(_)) {
            InputKind::SharedMenu
        } else {
            InputKind::Command
        }
    }

    pub fn step(
        &mut self,
        input: Input,
        menu_owner: ActorId,
        memory: &mut Memory,
        inventory: &Inventory<'_>,
        battle: &mut Battle,
    ) -> Result<Visit> {
        if let Phase::Inventory(list) = &mut self.phase {
            let (returned, cues) =
                list.step(input.shared_menu, |item| battle.item_policy(item).is_some());
            let mut visit = Visit {
                cues,
                ..Default::default()
            };
            let Some(returned) = returned else {
                return Ok(visit);
            };
            memory.row = list.row;
            memory.first = list.first;
            let Some(item) = returned else {
                visit.outcome = Outcome::Strip;
                return Ok(visit);
            };
            match battle.item_policy(item).map(|p| p.effect) {
                Some(Effect::Scan) => {
                    let preferred = battle.target(menu_owner).unwrap_or(menu_owner);
                    let target = if battle.item_target_eligible(item, preferred)? {
                        Some(preferred)
                    } else {
                        battle.cycle_item_target(item, menu_owner, preferred, 1)?
                    };
                    if let Some(target) = target {
                        self.phase = Phase::Enemy { item, target };
                    } else {
                        visit.cues.push(ServiceCue::Error as u16);
                        self.phase = Phase::Inventory(List::open(memory, inventory, battle)?);
                    }
                }
                Some(
                    Effect::PartyRecover { .. }
                    | Effect::AllDivide
                    | Effect::AllMultiply
                    | Effect::UnisonGauge
                    | Effect::Hourglass,
                ) => {
                    let user = self.user.context("item inventory has no selected user")?;
                    battle.queue_item(Release {
                        user,
                        target: user,
                        item,
                    })?;
                    visit.outcome = Outcome::Close;
                }
                _ => {
                    self.phase = Phase::Ally {
                        item,
                        selected: selection(memory, inventory, battle, Some(item))?,
                    };
                }
            }
            return Ok(visit);
        }
        if matches!(self.phase, Phase::User(_) | Phase::Ally { .. }) {
            let mut cues = vec![];
            let cancelling = input.cancel_b.pressed || input.cancel_y.pressed;
            if !cancelling && !input.confirm_a.pressed {
                let step = if input.picker_directions & 1 != 0 {
                    -1
                } else if input.picker_directions & 2 != 0 {
                    1
                } else {
                    0
                };
                if step != 0 {
                    memory.slot = (memory.slot as isize + step)
                        .rem_euclid(inventory.roster.len() as isize)
                        as usize;
                    cues.push(ServiceCue::Navigate as u16);
                }
            }
            let item = match self.phase {
                Phase::Ally { item, .. } => Some(item),
                _ => None,
            };
            let selected = selection(memory, inventory, battle, item)?;
            self.phase = match item {
                Some(item) => Phase::Ally {
                    item,
                    selected: selected.clone(),
                },
                None => Phase::User(selected.clone()),
            };
            let mut visit = Visit {
                cues,
                ..Default::default()
            };
            if cancelling {
                visit.cues.push(ServiceCue::Cancel as u16);
                if item.is_some() {
                    let list = List::open(memory, inventory, battle)?;
                    self.phase = Phase::Inventory(list);
                } else {
                    visit.outcome = Outcome::Strip;
                }
                return Ok(visit);
            }
            if input.confirm_a.pressed {
                if selected.eligible {
                    visit.cues.push(ServiceCue::Confirm as u16);
                    if let Some(item) = item {
                        battle.queue_item(Release {
                            user: self.user.context("item target has no selected user")?,
                            target: selected.actor,
                            item,
                        })?;
                        visit.outcome = Outcome::Close;
                    } else {
                        self.user = Some(selected.actor);
                        let list = List::open(memory, inventory, battle)?;
                        self.phase = Phase::Inventory(list);
                    }
                    return Ok(visit);
                }
                visit.cues.push(ServiceCue::Error as u16);
            }
            return Ok(visit);
        }
        let Phase::Enemy { item, target } = &mut self.phase else {
            unreachable!()
        };
        let user = self
            .user
            .context("item enemy picker has no selected user")?;
        if input.cancel_b.pressed || input.cancel_y.pressed {
            return Ok(Visit {
                cues: vec![ServiceCue::Cancel as u16],
                outcome: Outcome::Strip,
            });
        }
        let mut cues = vec![];
        let direction = if !battle.item_target_eligible(*item, *target)? {
            if input.step == 0 { 1 } else { input.step }
        } else if !input.confirm_a.pressed {
            input.step
        } else {
            0
        };
        if direction != 0 {
            let Some(next) = battle.cycle_item_target(*item, user, *target, direction)? else {
                self.phase = Phase::Inventory(List::open(memory, inventory, battle)?);
                return Ok(Visit {
                    cues: vec![ServiceCue::Error as u16],
                    ..Default::default()
                });
            };
            if next != *target {
                *target = next;
                cues.push(BattleCue::TargetChanged.raw());
            }
        }
        let mut visit = Visit {
            cues,
            ..Default::default()
        };
        if input.confirm_a.pressed && battle.can_queue_item(user)? {
            battle.queue_item(Release {
                user,
                target: *target,
                item: *item,
            })?;
            visit.cues.push(ServiceCue::Confirm as u16);
            visit.outcome = Outcome::Close;
        }
        Ok(visit)
    }
}

fn selection(
    memory: &Memory,
    inventory: &Inventory<'_>,
    battle: &Battle,
    item: Option<u16>,
) -> Result<ActorSelection> {
    let (actor, character) = inventory
        .roster
        .get(memory.slot)
        .context("item picker slot is absent")?;
    let live = battle
        .actors()
        .get(actor.index())
        .context("item picker actor is absent")?;
    Ok(ActorSelection {
        actor: *actor,
        slot: memory.slot as u8,
        name: inventory.name(character)?,
        eligible: match item {
            Some(item) => battle.item_target_eligible(item, *actor)?,
            None => live.available(),
        },
    })
}

#[derive(Debug, Clone)]
struct List {
    rows: Vec<ItemRow>,
    row: usize,
    first: usize,
    scroll: i8,
    transition: Transition,
    closing: Option<Option<u16>>,
    previous: u16,
    blend: u8,
}
impl List {
    fn open(memory: &Memory, inventory: &Inventory<'_>, battle: &Battle) -> Result<Self> {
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
            rows.push((
                (definition.category, definition.sort_priority()),
                ItemRow {
                    id: resonance_content::menu_data::ui_handle(index)?,
                    count,
                    recent: inventory.party.recent_items.contains(key),
                    urgent: urgent(definition.attention, inventory, battle)?,
                },
            ));
        }
        rows.sort_by_key(|(order, _)| *order);
        let (row, first) = if memory.row < rows.len() {
            let first = memory.first.min(memory.row / 2 * 2) & !1;
            (
                memory.row,
                if memory.row < first + 18 {
                    first
                } else {
                    memory.row / 2 * 2
                },
            )
        } else {
            (0, 0)
        };
        Ok(Self {
            rows: rows.into_iter().map(|(_, row)| row).collect(),
            row,
            first,
            scroll: 0,
            transition: Transition::opening(),
            closing: None,
            previous: 0,
            blend: 240,
        })
    }

    fn selected(&self) -> Option<u16> {
        self.rows.get(self.row).map(|r| r.id)
    }

    fn step(
        &mut self,
        input: InventoryInput,
        supported: impl Fn(u16) -> bool,
    ) -> (Option<Option<u16>>, Vec<u16>) {
        if self.blend == 0 {
            self.previous = self.selected().unwrap_or(0);
        }
        let mut returned = None;
        let mut cues = vec![];
        if self.scroll != 0 {
            self.scroll = (self.scroll + self.scroll.signum()) % 5;
        }
        match self.transition.advance() {
            TransitionStatus::Closed => returned = self.closing,
            TransitionStatus::Ready if self.scroll == 0 => match input {
                Some(MenuAction::Cancel) => {
                    self.closing = Some(None);
                    self.transition.close();
                    cues.push(ServiceCue::Cancel as u16);
                }
                Some(MenuAction::Confirm) if !self.rows.is_empty() => {
                    let item = self.selected().unwrap();
                    if supported(item) {
                        self.closing = Some(Some(item));
                        self.transition.close();
                        cues.push(ServiceCue::Confirm as u16);
                    } else {
                        cues.push(ServiceCue::Error as u16);
                    }
                }
                Some(MenuAction::Details) => cues.push(ServiceCue::Navigate as u16),
                action if !self.rows.is_empty() => self.navigate(action, &mut cues),
                _ => {}
            },
            _ => {}
        }
        let current = self.selected().unwrap_or(0);
        if current != 0 {
            fade_description(&mut self.blend, current != self.previous);
        }
        (returned, cues)
    }

    fn frame(&self) -> ListFrame {
        ListFrame {
            rows: self.rows.clone(),
            selected: self.row,
            first: self.first,
            scroll: self.scroll,
            fade: self.transition.page_fade,
            description_previous: self.previous,
            description_blend: self.blend,
        }
    }

    fn navigate(&mut self, action: Option<MenuAction>, cues: &mut Vec<u16>) {
        let before = self.row;
        match action {
            Some(MenuAction::Left) if self.row > 0 => self.row -= 1,
            Some(MenuAction::Right) if self.row + 1 < self.rows.len() => self.row += 1,
            Some(MenuAction::Up) if self.row >= 2 => self.row -= 2,
            Some(MenuAction::Down) if self.row + 2 < self.rows.len() => self.row += 2,
            Some(MenuAction::PageDown) if self.rows.len().div_ceil(2) > self.first / 2 + 9 => {
                self.first += 18;
                self.row = (self.row + 18).min(self.rows.len() - 1);
                cues.push(ServiceCue::Page as u16);
                return;
            }
            Some(MenuAction::PageUp) if self.first != 0 => {
                let next = self.first.saturating_sub(18);
                self.row -= self.first - next;
                self.first = next;
                cues.push(ServiceCue::Page as u16);
                return;
            }
            _ => (),
        }
        if self.row == before {
            return;
        }
        cues.push(ServiceCue::Navigate as u16);
        if self.row < self.first && self.first != 0 {
            self.first -= 2;
            self.scroll = -1;
        } else if self.row >= self.first + 18 {
            self.first += 2;
            self.scroll = 1;
        }
    }
}

fn urgent(
    attention: Option<resonance_content::menu_data::ItemAttention>,
    inventory: &Inventory<'_>,
    battle: &Battle,
) -> Result<bool> {
    use resonance_battle::{ActorAvailability, conditions::Cure};
    for (id, _) in inventory.roster {
        let actor = battle
            .actors()
            .get(id.index())
            .context("item urgency actor is absent")?;
        let knocked_out = actor.availability == ActorAvailability::Dead;
        let needs = crate::menu::items::ItemNeeds {
            hp: [i64::from(actor.hp), i64::from(actor.equipment.max_hp)],
            tp: [i64::from(actor.tp), i64::from(actor.equipment.max_tp)],
            knocked_out,
            physical_ailment: !knocked_out && actor.conditions.needs_cure(Cure::Physical),
            magical_ailment: !knocked_out && actor.conditions.needs_cure(Cure::AntiMagic),
        };
        if needs.urgent(attention) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle::results::item_tests::{native_item, native_session};

    fn supported(ui: u16) -> bool {
        let session = native_session();
        session
            .rules
            .as_ref()
            .unwrap()
            .item_ui(ui)
            .is_some_and(|item| item.battle_use.is_some())
    }

    fn list(count: u16) -> List {
        List {
            rows: (1..=count)
                .map(|id| ItemRow {
                    id,
                    count: 2,
                    recent: false,
                    urgent: false,
                })
                .collect(),
            row: 0,
            first: 0,
            scroll: 0,
            transition: Transition::opening(),
            closing: None,
            previous: 0,
            blend: 240,
        }
    }
    fn ready(count: u16) -> List {
        let mut list = list(count);
        for _ in 0..16 {
            list.step(InventoryInput::default(), |_| true);
        }
        list
    }

    #[test]
    fn inventory_returns_confirmation_or_cancellation_after_closing() {
        let session = native_session();
        let item = session
            .rules
            .as_ref()
            .unwrap()
            .item_ui_handle(&native_item(session, 13).unwrap())
            .unwrap();
        for (input, cue, expected) in [
            (MenuAction::Confirm, 2, Some(item)),
            (MenuAction::Cancel, 3, None),
        ] {
            let mut list = ready(14);
            list.row = 12;
            list.rows[12].id = item;
            let (returned, cues) = list.step(Some(input), supported);
            assert_eq!((returned, cues), (None, vec![cue]));
            let choice = (0..16).find_map(|_| list.step(InventoryInput::default(), |_| true).0);
            assert_eq!(choice, Some(expected));
            assert_eq!(list.frame().selected, 12);
        }
    }

    #[test]
    fn inventory_scrolling_keeps_the_selected_row_visible() {
        let mut list = ready(32);
        list.row = 17;
        list.step(Some(MenuAction::Right), |_| true);
        assert_eq!((list.row, list.first), (18, 2));
        for _ in 0..6 {
            list.step(InventoryInput::default(), |_| true);
        }
        assert_eq!(list.scroll, 0);
        list.step(Some(MenuAction::PageDown), |_| true);
        assert_eq!(list.row, 31);
        assert!((list.first..list.first + 18).contains(&list.row));
        list.step(Some(MenuAction::PageUp), |_| true);
        assert!(list.row < 31);
        assert!((list.first..list.first + 18).contains(&list.row));
    }

    #[test]
    fn unsupported_rows_remain_visible_and_never_enter_a_close_or_queue() {
        let session = native_session();
        let item = session
            .rules
            .as_ref()
            .unwrap()
            .item_ui_handle(&native_item(session, 22).unwrap())
            .unwrap();
        let mut list = ready(23);
        list.row = 21;
        list.rows[21].id = item;
        let (returned, cues) = list.step(Some(MenuAction::Confirm), supported);
        assert_eq!(list.selected(), Some(item));
        assert_eq!(cues, [4]);
        assert!(returned.is_none() && list.closing.is_none());
        let (_, cues) = list.step(Some(MenuAction::Details), supported);
        assert_eq!(cues, [1]);
    }

    #[test]
    fn details_action_does_not_also_move_the_inventory_selection() {
        let mut list = ready(32);
        let (_, cues) = list.step(Some(MenuAction::Details), |_| true);
        assert_eq!(cues, [1]);
        assert_eq!(list.row, 0);
    }

    #[test]
    fn empty_inventory_can_cancel_but_cannot_confirm_or_age_description() {
        let mut list = ready(0);
        let (_, cues) = list.step(Some(MenuAction::Confirm), |_| true);
        assert_eq!(list.frame().description_blend, 240);
        assert!(cues.is_empty() && list.closing.is_none());
        let (_, cues) = list.step(Some(MenuAction::Cancel), |_| true);
        assert_eq!(cues, [3]);
        assert_eq!(list.closing, Some(None));
    }
    #[test]
    fn shared_cursor_survives_a_new_owner_and_clamps_to_filtered_inventory() {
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
        let (mut battle, setup) = super::super::tests::battle();
        let id = setup.actors[0];
        let roster = [(
            id,
            super::super::super::results::item_tests::native_key::<
                resonance_content::characters::Entry,
            >(session, 1)
            .unwrap(),
        )];
        let inventory = Inventory {
            party: &party,
            menus: &menus,
            font: None,
            roster: &roster,
        };
        let mut list = ready(32);
        list.row = 20;
        list.first = 4;
        let mut inner = Owner {
            phase: Phase::Inventory(list),
            user: Some(id),
        };
        let mut memory = Memory::default();
        inner
            .step(
                Input {
                    shared_menu: Some(MenuAction::Cancel),
                    ..Default::default()
                },
                id,
                &mut memory,
                &inventory,
                &mut battle,
            )
            .unwrap();
        let mut closed = false;
        for _ in 0..32 {
            if inner
                .step(Input::default(), id, &mut memory, &inventory, &mut battle)
                .unwrap()
                .outcome
                == Outcome::Strip
            {
                closed = true;
                break;
            }
        }
        assert!(closed, "inventory should finish its closing animation");
        let first_owner = super::super::Owner {
            item_memory: memory,
            item_statistics: true,
            ..Default::default()
        };
        let retained = first_owner.memory().inventory;
        assert_eq!(
            retained,
            InventoryMemory {
                selected: 20,
                first: 4
            }
        );
        let mut next_owner = super::super::Owner::default();
        next_owner.restore_memory(super::super::Memory {
            inventory: retained,
            item_statistics: first_owner.memory().item_statistics,
            ..Default::default()
        });
        assert!(next_owner.memory().item_statistics);
        let reopened = List::open(&next_owner.item_memory, &inventory, &battle).unwrap();
        assert_eq!((reopened.row, reopened.first), (20, 4));
        assert_eq!(menus.item_ui_key(reopened.rows[30].id), Some(&added));
        assert_eq!(reopened.rows[30].id, 1);
        assert_eq!(menus.item_ui_key(reopened.rows[31].id), Some(&other_tab));
        assert!(reopened.rows[0].recent);
        assert!(!reopened.rows[0].urgent);
        let mut fewer = party.clone();
        fewer.items.retain(|key, _| {
            [
                native_item(session, 1).unwrap(),
                native_item(session, 2).unwrap(),
            ]
            .contains(key)
        });
        let inventory = Inventory {
            party: &fewer,
            ..inventory
        };
        let reopened = List::open(&next_owner.item_memory, &inventory, &battle).unwrap();
        assert_eq!((reopened.row, reopened.first), (0, 0));
    }
    #[test]
    #[ignore = "requires current prepared battle assets; CPU only"]
    fn lens_picker_returns_to_inventory_when_its_last_target_becomes_ineligible() -> Result<()> {
        let loaded = crate::battle::results::item_tests::load_fixture(
            &[4],
            2,
            &[],
            Default::default(),
            |_, _, _, _, _| Ok(()),
        )?;
        let lens = crate::battle::results::item_tests::native_item_id(&loaded.session, 37)?;
        let crate::battle::results::item_tests::PreparedFixture {
            mut candidate,
            mut battle,
            ..
        } = loaded.prepare(2500, |sound| Ok(Some(sound)))?;
        crate::battle::results::item_tests::enter_battle(&mut candidate, &mut battle)?;
        let inventory = candidate.items();
        let stock = inventory.party.items.clone();
        let user = inventory.roster[0].0;
        let target = battle
            .actor_ids()
            .find(|&id| battle.item_target_eligible(lens, id).unwrap())
            .context("fixture has no eligible Lens target")?;
        let mut owner = Owner {
            phase: Phase::Enemy { item: lens, target },
            user: Some(user),
        };
        let mut memory = Memory::default();
        assert!(matches!(owner.view(), View::Enemy { target: id } if id == target));
        assert!(battle.pending_item().is_none());

        // Cleanup invalidates every enemy while the picker still holds its prior target.
        battle.recognize_escape(true)?;
        assert!(battle.recognize_result().is_some());
        battle.retire_combat()?;
        battle.hide_result_enemies()?;
        assert_eq!(battle.cycle_item_target(lens, user, target, 1)?, None);
        let visit = owner.step(
            Input {
                confirm_a: resonance_battle::ButtonInput {
                    pressed: true,
                    ..Default::default()
                },
                ..Default::default()
            },
            user,
            &mut memory,
            &inventory,
            &mut battle,
        )?;
        assert_eq!(visit.outcome, Outcome::Stay);
        assert!(visit.cues.contains(&4));
        assert!(matches!(owner.view(), View::Inventory(_)));
        assert!(battle.pending_item().is_none());

        let mut cancelled = false;
        for _ in 0..64 {
            let visit = owner.step(
                Input {
                    shared_menu: Some(MenuAction::Cancel),
                    ..Default::default()
                },
                user,
                &mut memory,
                &inventory,
                &mut battle,
            )?;
            if visit.outcome == Outcome::Strip {
                cancelled = true;
                break;
            }
        }
        assert!(
            cancelled,
            "inventory should remain cancellable after losing the Lens target"
        );
        assert!(battle.pending_item().is_none());
        crate::battle::results::item_tests::step(&mut candidate, &mut battle)?;
        assert_eq!(candidate.items().party.items, stock);
        assert!(battle.pending_item().is_none());
        assert!(!battle.enemy_scanned(target)?);
        Ok(())
    }

    #[test]
    fn urgency_uses_live_cure_policy_and_wide_vitals() -> Result<()> {
        use resonance_battle::{
            PreparedBattle,
            conditions::{
                Condition::{AttackDown, AttackUp, Petrified, Weak},
                ConditionSet, Conditions, Layers,
            },
        };
        use resonance_content::menu_data::ItemAttention;
        let (initial, setup) = super::super::tests::battle();
        let session = native_session();
        let party = resonance_events::party::Party::new(session, Default::default())?;
        let roster = [(
            setup.actors[0],
            crate::battle::results::item_tests::native_key::<resonance_content::characters::Entry>(
                session, 1,
            )?,
        )];
        let inventory = Inventory {
            party: &party,
            menus: session.rules.as_ref().unwrap(),
            font: None,
            roster: &roster,
        };
        for (base, intrinsic, petrified, expected) in [
            (
                Petrified.into(),
                ConditionSet::EMPTY,
                false,
                [true, true, false],
            ),
            (ConditionSet::EMPTY, Petrified.into(), true, [false; 3]),
            (Weak.into(), ConditionSet::EMPTY, false, [false, true, true]),
            (
                AttackDown.into(),
                ConditionSet::EMPTY,
                false,
                [false, true, true],
            ),
            (AttackUp.into(), ConditionSet::EMPTY, false, [false; 3]),
        ] {
            let mut actors = initial.actors().to_vec();
            actors[0].conditions = Conditions::new(Layers {
                base,
                intrinsic,
                ..Default::default()
            });
            actors[0].availability = if petrified {
                resonance_battle::ActorAvailability::Petrified
            } else {
                resonance_battle::ActorAvailability::Active
            };
            let live = PreparedBattle::new(
                (actors)
                    .into_iter()
                    .map(|actor| (actor, Default::default()))
                    .collect(),
                Default::default(),
                1,
            )?
            .finish()?;
            for (attention, expected) in [
                ItemAttention::Ailment,
                ItemAttention::AllAilments,
                ItemAttention::MagicalAilment,
            ]
            .into_iter()
            .zip(expected)
            {
                assert_eq!(urgent(Some(attention), &inventory, &live)?, expected);
            }
        }
        for low in [false, true] {
            let mut actors = initial.actors().to_vec();
            actors[0].equipment.max_hp = i32::MAX;
            actors[0].hp = if low { 1 } else { i32::MAX };
            actors[0].equipment.max_tp = u16::MAX;
            actors[0].tp = if low { 1 } else { u16::MAX };
            let live = PreparedBattle::new(
                (actors)
                    .into_iter()
                    .map(|actor| (actor, Default::default()))
                    .collect(),
                Default::default(),
                1,
            )?
            .finish()?;
            for attention in [
                ItemAttention::LowHp,
                ItemAttention::LowTp,
                ItemAttention::LowVitals,
            ] {
                assert_eq!(urgent(Some(attention), &inventory, &live)?, low);
            }
        }
        Ok(())
    }
}
