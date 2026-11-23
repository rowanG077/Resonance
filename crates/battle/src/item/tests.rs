use super::*;
#[path = "all_divide_tests.rs"]
mod all_divide_tests;
use crate::{
    Activity, Actor, ActorAvailability, BattleFrame, BattleInput, Control, MotionBinding,
    conditions::{Condition, ConditionSet, Conditions, Layers, Traits},
    tests::assert_cue,
};
use crate::{RecoveryKind::Hp, conditions::ConditionLabel::Applied};

use resonance_content::diagnostics::Diagnostics;
use std::{
    collections::{BTreeMap, btree_map::Entry},
    sync::Arc,
};

const USER: ActorId = ActorId(0);
const PARTNER: ActorId = ActorId(1);
const FOE: ActorId = ActorId(2);

fn enemy() -> Actor {
    crate::tests::actor(Side::Enemy)
}
fn party_and_foe() -> Vec<Actor> {
    vec![actor(), actor(), enemy()]
}
fn item_motion(clip: u16) -> MotionBinding {
    MotionBinding {
        model: crate::ResourceId(7),
        clip,
    }
}
fn actor() -> Actor {
    let mut actor = crate::tests::actor(Side::Party);
    actor.control = Control::SemiAuto;
    actor.equipment.max_hp = 328;
    actor.hp = 300;
    actor.equipment.max_tp = 36;
    actor.tp = 32;
    actor
}

fn prepared(actors: Vec<Actor>) -> PreparedBattle {
    let user = ActorDefinition {
        motion: Some(item_motion(20)),
        quick: false,
    };
    let users = actors
        .iter()
        .map(|actor| (actor.side == Side::Party).then_some(user))
        .collect();
    let count = actors.len();
    crate::tests::prepare_actors(actors, 0x1234_5678)
        .with_items(Definition {
            policies: Arc::new(policies()),
            actors: users,
            targets: vec![TargetDefinition::default(); count],
        })
        .unwrap()
}

#[test]
fn enemy_item_benefits_reuse_recovery_without_party_inventory_or_accounting() -> Result<()> {
    let user = Actor {
        side: Side::Enemy,
        ..actor()
    };
    let recipient = Actor {
        hp: 0,
        tp: 0,
        availability: ActorAvailability::Dead,
        ..user.clone()
    };
    let mut battle = prepared(vec![actor(), user, recipient]).finish()?;
    let owner = PARTNER;
    let target = FOE;
    let ledger = battle.ledger().clone();
    let mut cues = Vec::new();
    battle.release_enemy_item(owner, target, 11, &mut cues)?;
    let revived = &battle.actors[2];
    assert_eq!((revived.hp, revived.tp), (98, 5));
    assert!(revived.available());
    assert_eq!(battle.activity(target), Activity::GettingUp);
    assert_cue!(cues, Cue::Recovered { actor, kind: Hp, applied: 98, .. } if *actor == target);
    let recovered = cues.len();
    battle.release_enemy_item(owner, target, 11, &mut cues)?;
    assert_eq!(
        cues.len(),
        recovered,
        "living recipient must not receive revival twice"
    );
    battle.release_enemy_item(owner, target, 0, &mut cues)?;
    assert_eq!(battle.actors[2].tp, 26);
    battle.release_enemy_item(owner, target, 14, &mut cues)?;
    let buffs = battle.actors[2].conditions.effective();
    assert!(buffs.contains(Condition::Flare));
    battle.release_enemy_item(owner, USER, 39, &mut cues)?;
    let stopped = battle.actors.iter().map(|actor| actor.time_stop);
    assert!(stopped.eq([HOURGLASS_TICKS, 0, 0]));
    assert_eq!(battle.ledger(), &ledger);
    assert_eq!(battle.item_cooldown(), 0);
    assert!(battle.pending_item().is_none());
    assert_cue!(not cues, Cue::ItemNotice { .. });
    use Effect::{Hourglass, Recover, Revive};
    let releases = cues.iter().filter_map(|cue| match cue {
        Cue::ItemReleased {
            user,
            target,
            effect,
            discovered,
        } => Some((*user, *target, *effect, *discovered)),
        _ => None,
    });
    let flare = Effect::Buff(crate::conditions::Buff::Flare);
    let expected = [
        (target, Revive),
        (target, Recover { hp: 0, tp: 60 }),
        (target, flare),
        (USER, Hourglass),
    ];
    assert!(releases.eq(expected.map(|(to, effect)| (owner, to, effect, false))));
    Ok(())
}

// Explicit fixture descriptors exercise the runtime without an inventory-ID interpreter.
fn policies() -> BTreeMap<u16, Policy> {
    use crate::{
        Element,
        conditions::{Buff, Cure},
    };
    use Effect::*;
    [
        (0, Recover { hp: 0, tp: 60 }, false),
        (1, Recover { hp: 30, tp: 0 }, true),
        (2, Recover { hp: 60, tp: 0 }, true),
        (3, Recover { hp: 0, tp: 30 }, true),
        (4, Recover { hp: 0, tp: 60 }, true),
        (5, Recover { hp: 30, tp: 30 }, true),
        (6, Recover { hp: 60, tp: 60 }, true),
        (7, FullRecovery, false),
        (8, PartyRecover { hp: 30, tp: 0 }, false),
        (9, PartyRecover { hp: 0, tp: 30 }, false),
        (10, Effect::Cure(Cure::Physical), false),
        (11, Revive, false),
        (12, Effect::Cure(Cure::All), false),
        (13, Effect::Cure(Cure::AntiMagic), false),
        (14, Effect::Buff(Buff::Flare), false),
        (15, Effect::Buff(Buff::Flare), false),
        (16, Effect::Buff(Buff::Guard), false),
        (17, Effect::Buff(Buff::Acuity), false),
        (18, Effect::Buff(Buff::PhysicalAilmentGuard), false),
        (19, Effect::Buff(Buff::PhysicalAilmentGuard), false),
        (20, Effect::Buff(Buff::MagicalAilmentGuard), false),
        (21, Effect::Buff(Buff::MagicalAilmentGuard), false),
        (37, Scan, false),
        (38, AllDivide, false),
        (39, Hourglass, false),
        (44, Effect::Buff(Buff::Quartz(Element::Water)), false),
        (45, Effect::Buff(Buff::Quartz(Element::Wind)), false),
        (46, Effect::Buff(Buff::Quartz(Element::Fire)), false),
        (47, Effect::Buff(Buff::Quartz(Element::Earth)), false),
        (48, Effect::Buff(Buff::Quartz(Element::Ice)), false),
        (49, Effect::Buff(Buff::Quartz(Element::Lightning)), false),
        (50, Effect::Buff(Buff::Quartz(Element::Darkness)), false),
        (51, Effect::Buff(Buff::Quartz(Element::Light)), false),
        (600, Recover { hp: 25, tp: 0 }, true),
        (601, Effect::Buff(Buff::Flare), false),
        (602, PartyRecover { hp: 25, tp: 0 }, false),
        (603, Scan, true),
    ]
    .into_iter()
    .map(|(id, effect, records_gel_use)| {
        (
            id,
            Policy {
                effect,
                records_gel_use,
                records_potion_use: matches!(id, 14..=20 | 601..=603),
            },
        )
    })
    .collect()
}

#[derive(Default)]
struct Storage {
    inventory: BTreeMap<u16, u8>,
    gel: bool,
    scanned: bool,
    location: bool,
    learns_location: bool,
    acquisitions: usize,
}
impl Storage {
    fn new(item: u16, quantity: u8) -> Self {
        Self {
            inventory: BTreeMap::from([(item, quantity)]),
            ..Default::default()
        }
    }

    #[track_caller]
    fn assert_cancelled(&self, battle: &Battle, item: u16, stock: u8) {
        assert!(battle.pending_item().is_none(), "item {item}");
        assert_eq!(self.acquisitions, 0, "item {item}");
        assert_eq!(self.inventory[&item], stock, "item {item}");
        assert_eq!(battle.ledger.items[USER.index()], 0, "item {item}");
    }

    #[track_caller]
    fn assert_spent(&self, item: u16, left: u8) {
        assert_eq!(self.acquisitions, 1, "item {item}");
        if left == 0 {
            assert!(self.inventory.is_empty(), "item {item}");
        } else {
            assert_eq!(self.inventory[&item], left, "item {item}");
        }
    }
}

impl Provider for Storage {
    fn acquire_item(&mut self, request: Release) -> Result<ItemLoan<'_>> {
        self.acquisitions += 1;
        let Entry::Occupied(stack) = self.inventory.entry(request.item) else {
            anyhow::bail!("missing test item stock");
        };
        ItemLoan::new(stack, Some(&mut self.gel))
    }
    fn acquire_scan(&mut self, request: Release) -> Result<ScanLoan<'_>> {
        self.acquisitions += 1;
        let Entry::Occupied(stack) = self.inventory.entry(request.item) else {
            anyhow::bail!("missing test lens stock");
        };
        let item = ItemLoan::new(stack, Some(&mut self.gel))?;
        Ok(ScanLoan::new(
            item,
            &mut self.scanned,
            self.learns_location.then_some(&mut self.location),
        ))
    }
}

fn battle() -> Battle {
    prepared(party_and_foe()).finish().unwrap()
}
fn request(item: u16, target: u8) -> Release {
    Release {
        user: USER,
        target: ActorId(target),
        item,
    }
}
fn step(battle: &mut Battle, storage: &mut Storage) -> BattleFrame {
    let cues = battle.update(BattleInput::default(), storage).unwrap();
    battle.publish(cues)
}
fn before_release(battle: &mut Battle, storage: &mut Storage, request: Release) {
    let acquisitions = storage.acquisitions;
    battle.queue_item(request).unwrap();
    advance(battle, storage, RELEASE_TICKS - 1);
    assert_eq!(storage.acquisitions, acquisitions);
}

// Stop immediately before the release callback to exercise invalidated targets or inventory.
fn stage(battle: &mut Battle, request: Release, quantity: u8) -> Storage {
    let mut storage = Storage::new(request.item, quantity);
    before_release(battle, &mut storage, request);
    storage
}

// A fresh stock transaction must reach its release exactly once. Multi-use
// and invalidation cases retain the provider to check intermediate state.
#[track_caller]
fn consume(battle: &mut Battle, request: Release, quantity: u8) -> (BattleFrame, Storage) {
    let mut storage = stage(battle, request, quantity);
    let frame = step(battle, &mut storage);
    storage.assert_spent(request.item, quantity - 1);
    (frame, storage)
}

#[track_caller]
fn ordinary(battle: &mut Battle, order: Release) -> BattleFrame {
    let mut storage = stage(battle, order, 1);
    let random = battle.random_state();
    let frame = step(battle, &mut storage);
    storage.assert_spent(order.item, 0);
    assert_eq!(storage.gel, matches!(order.item, 1..=6 | 600));
    assert_eq!(battle.random_state(), random);
    assert_eq!(battle.item_cooldown(), 120);
    assert_eq!(battle.ledger.items[order.user.index()], 1);
    assert_eq!(battle.ledger.grade(), -5);
    frame
}

fn set_effect(battle: &mut PreparedBattle, item: u16, effect: Effect) {
    let items = battle.resources.items.as_mut().unwrap();
    Arc::make_mut(&mut items.policies)
        .get_mut(&item)
        .unwrap()
        .effect = effect;
}

fn pause(battle: &mut Battle, storage: &mut Storage) {
    battle
        .update(
            BattleInput {
                paused: true,
                ..Default::default()
            },
            storage,
        )
        .unwrap();
}

fn use_item(battle: &mut Battle, storage: &mut Storage, request: Release) -> BattleFrame {
    before_release(battle, storage, request);
    step(battle, storage)
}

fn advance(battle: &mut Battle, storage: &mut Storage, ticks: u32) {
    for _ in 0..ticks {
        step(battle, storage);
    }
}

#[test]
fn all_ordinary_recoveries_consume_at_full_vitals_and_keep_hp_tp_operands_distinct() {
    for (item, hp, tp) in [
        (0, 0, 21),
        (1, 98, 0),
        (2, 196, 0),
        (3, 0, 10),
        (4, 0, 21),
        (5, 98, 10),
        (6, 196, 21),
        (7, 328, 36),
        (8, 98, 0),
        (9, 0, 10),
    ] {
        let mut battle = battle();
        battle.actors[0].hp = 1;
        battle.actors[0].tp = 0;
        ordinary(&mut battle, request(item, 0));
        assert_eq!(battle.actors[0].hp, (1 + hp).min(328), "{item}");
        assert_eq!(battle.actors[0].tp, tp, "{item}");
    }
    for item in [1, 3, 5, 7, 8, 9] {
        let mut battle = battle();
        battle.actors[0].hp = 328;
        battle.actors[0].tp = 36;
        ordinary(&mut battle, request(item, 0));
        assert_eq!((battle.actors[0].hp, battle.actors[0].tp), (328, 36));
    }
}

fn extend_duration(actor: &mut Actor, extended_duration: bool) {
    actor.conditions = actor.conditions.clone().with_traits(Traits {
        extended_duration,
        ..Default::default()
    });
}

#[test]
fn recovery_modifiers_bind_single_target_or_group_user_and_tp_ignores_ex21() {
    assert_eq!(release::percentage(30, true, true), 18);
    assert_eq!(release::percentage(15, true, true), 9);
    // Single recovery uses the recipient's EX118. Group recovery uses the
    // user's EX118. Each recipient's EX21 still affects only HP.
    for (item, expected) in [(5, (145, 13)), (8, (119, 0)), (9, (1, 10))] {
        let mut battle = battle();
        extend_duration(&mut battle.actors[1], true);
        for actor in &mut battle.actors[..2] {
            actor.hp = 1;
            actor.tp = 0;
            actor.equipment.recovery.boost = true;
        }
        let frame = ordinary(&mut battle, request(item, 1));
        if item != 5 {
            let aided = frame.cues.iter().filter_map(|cue| match cue {
                Cue::AidReceived { actor } => Some(*actor),
                _ => None,
            });
            assert!(aided.eq([PARTNER]), "item {item}");
        }
        let target = &battle.actors[1];
        assert_eq!((target.hp, target.tp), expected, "item {item}");
    }
    let mut weak = actor();
    weak.conditions = crate::tests::base_condition(Condition::Weak);
    for (before, after) in [(200, 200), (150, 164)] {
        weak.hp = before;
        let cue = weak.recover_percent(USER, crate::RecoveryKind::Hp, 30, true);
        assert!(matches!(cue, Cue::Recovered { nominal: 98, .. }));
        assert_eq!(weak.hp, after);
    }
}

#[test]
fn seal_reduces_single_target_and_group_user_recovery_but_elixir_bypasses() {
    // Single recovery uses the recipient's Seal; group recovery uses its user's.
    for (item, sealed, target, hp, tp) in [(5, 1, 1, 50, 36), (8, 0, 1, 50, 32), (7, 0, 0, 328, 36)]
    {
        let mut battle = battle();
        battle.actors[sealed].conditions = Conditions::new(Layers {
            equipment_overlay: Condition::ReduceItemEffect.into(),
            ..Default::default()
        });
        battle.actors[usize::from(target)].hp = 1;
        if item == 8 {
            battle.actors[0].hp = 1;
        } else if item == 7 {
            battle.actors[0].tp = 0;
        }
        ordinary(&mut battle, request(item, target));
        let recipient = &battle.actors[usize::from(target)];
        assert_eq!((recipient.hp, recipient.tp), (hp, tp), "{item}");
        if item == 8 {
            assert_eq!(battle.actors[0].hp, hp);
        }
    }
}

#[test]
fn life_bottle_commits_once_and_recovers_without_waiting_for_a_pose() {
    let mut actors = party_and_foe();
    actors[1].hp = 0;
    actors[1].availability = ActorAvailability::Dead;
    let mut battle = prepared(actors).finish().unwrap();
    let diagnostics = Diagnostics::new(true);
    battle.set_diagnostics(diagnostics.clone());
    let mut storage = stage(&mut battle, request(11, 1), 1);
    let cues = battle.update(BattleInput::default(), &mut storage).unwrap();
    let target = &battle.actors[1];
    assert_eq!((target.hp, target.tp), (98, 36));
    assert!(target.available());
    storage.assert_spent(11, 0);
    assert_eq!(battle.ledger.items[0], 1);
    assert!(battle.pending_item().is_none());
    assert!(!diagnostics.has_errors());
    assert_cue!(
        cues,
        Cue::Recovered {
            kind: Hp,
            actor: PARTNER,
            applied: 98,
            ..
        }
    );
    advance(&mut battle, &mut storage, 15);
    assert!(battle.actor_command_ready(PARTNER));
    assert_eq!(battle.activity(PARTNER), Activity::Idle);
    assert!(!battle.is_diagnostic());
    assert_eq!(storage.acquisitions, 1);
}

#[test]
fn repeated_lens_use_preserves_knowledge_and_reports_discovery_once() {
    for (item, learns_location) in [(37, false), (37, true), (603, false)] {
        let mut battle = battle();
        use crate::Affinity::{Immune, Resistant, Weak};
        battle.actors[2].equipment.affinities[..3].copy_from_slice(&[Weak, Resistant, Immune]);
        let mut storage = Storage::new(item, 2);
        storage.learns_location = learns_location;
        let request = request(item, 2);
        for use_index in 0..2 {
            if use_index != 0 {
                for _ in 0..180 {
                    if battle.can_queue_item(request.user).unwrap()
                        && battle.actor_command_ready(request.user)
                    {
                        break;
                    }
                    step(&mut battle, &mut storage);
                }
                assert!(battle.actor_command_ready(request.user));
                assert_eq!(battle.item_cooldown(), 0);
            }
            before_release(&mut battle, &mut storage, request);
            battle.actors[0].hit_stop = 20;
            let frame = step(&mut battle, &mut storage);
            assert!(storage.scanned);
            assert_eq!(storage.gel, item == 603);
            assert_eq!(battle.ledger.achievements[2].potions, 0);
            assert_eq!(storage.location, learns_location);
            assert!(battle.enemy_scanned(FOE).unwrap());
            let foe = &battle.actors[2];
            assert!(foe.weakness_known && foe.resistance_known);
            assert!(battle.ledger.enemy_was_scanned);
            let notice = Cue::EnemyScanned { actor: FOE };
            assert_eq!(frame.count_cues(|cue| *cue == notice), 1);
            assert_cue!(frame.cues, Cue::ItemReleased { user: USER, target: FOE, effect: Effect::Scan, discovered } if *discovered == (use_index == 0));
        }
        assert!(storage.inventory.is_empty());
        assert_eq!(storage.acquisitions, 2);
        assert_eq!(battle.ledger.items[request.user.index()], 2);
        assert_eq!(battle.ledger.grade(), -10);
    }
}

#[test]
fn unsupported_items_and_ineligible_targets_never_reserve_or_spend() {
    let mut setup = prepared(vec![actor(), enemy()]);
    let mut items = setup.resources.items.take().unwrap();
    let party_binding = items.actors[0];
    items.actors.fill(None);
    let mut disabled = setup.with_items(items.clone()).unwrap().finish().unwrap();
    assert!(!disabled.can_queue_item(USER).unwrap());
    assert!(disabled.queue_item(request(1, 0)).is_err());
    assert!(disabled.pending_item().is_none());
    items.actors[1] = party_binding;
    let mut setup = prepared(vec![actor(), enemy()]);
    setup.resources.items = None;
    assert!(setup.with_items(items).is_err());
    for item in [22, 36, 40, 43, 52, 65535] {
        let mut battle = battle();
        assert!(battle.item_policy(item).is_none());
        assert!(battle.queue_item(request(item, 0)).is_err());
        assert!(battle.pending_item().is_none());
    }
    let mut battle = battle();
    assert!(battle.item_policy(13).is_some());
    assert!(battle.queue_item(request(11, 1)).is_err());
    let mut storage = stage(&mut battle, request(1, 1), 1);
    battle.actors[1].availability = ActorAvailability::Petrified;
    step(&mut battle, &mut storage);
    storage.assert_cancelled(&battle, 1, 1);
    // Runtime behavior comes from the admitted descriptor, not the inventory key.
    let mut remapped = self::battle();
    remapped.actors[0].hp = 1;
    ordinary(&mut remapped, request(600, 0));
    assert_eq!(remapped.actors[0].hp, 83);
}

#[test]
fn hourglass_freezes_opponents_while_party_keeps_running() {
    let mut battle = battle();
    let mut storage = stage(&mut battle, request(39, 0), 1);
    battle.enter_stun(FOE, &mut vec![]);
    let released = step(&mut battle, &mut storage);
    assert_eq!(released.hourglass_remaining, 300);
    let stopped = battle.actors.iter().map(|actor| actor.time_stop);
    assert!(stopped.eq([0, 0, 300]));
    assert!(!battle.is_paused());
    assert!(storage.inventory.is_empty());
    pause(&mut battle, &mut storage);
    assert_eq!(battle.hourglass_remaining(), 300);

    battle.actors[1].hit_stop = 2;
    battle.actors[2].hit_stop = 2;
    advance(&mut battle, &mut storage, 60);
    assert_eq!(battle.activity(USER), Activity::Idle);
    assert_eq!(battle.actors[1].hit_stop, 0);
    assert_eq!(battle.actors[2].hit_stop, 2);
    assert_eq!(battle.activity(FOE), Activity::Stunned);
    assert!(battle.transition().is_none());
    assert_eq!(battle.hourglass_remaining(), 240);
    advance(&mut battle, &mut storage, 240);
    assert_eq!(battle.hourglass_remaining(), 0);
    assert_eq!(battle.actors[2].hit_stop, 1);
    assert_eq!(battle.actors[2].time_stop, 0);
}

#[test]
fn death_clears_its_freeze_and_inactive_actors_still_expire() {
    let mut battle = prepared(vec![actor(), enemy(), enemy(), enemy()])
        .finish()
        .unwrap();
    battle.actors[2].time_stop = 2;
    battle.actors[2].availability = ActorAvailability::Absent;
    battle.actors[3].time_stop = 30;
    battle.actors[3].hp = 0;
    battle.enter_death(ActorId(3), &mut vec![]);
    assert_eq!(battle.actors[3].time_stop, 0);
    assert_eq!(battle.hourglass_remaining(), 2);
    crate::tests::step_idle(&mut battle, 2).unwrap();
    assert_eq!(battle.hourglass_remaining(), 0);
    battle.actors[2].availability = ActorAvailability::Active;
    battle.actors[2].hit_stop = 2;
    battle.idle().unwrap();
    assert_eq!(battle.actors[2].hit_stop, 1);
}

#[test]
fn preflight_faults_cancel_once_without_effect_or_inventory_mutation() {
    for (item, target_id) in [(1, 0), (10, 1), (12, 1), (14, 1), (38, 1), (48, 1)] {
        for paranoid in [false, true] {
            let mut battle = if matches!(item, 10 | 12) {
                cures::stone_battle(1)
            } else {
                battle()
            };
            let diagnostics = Diagnostics::new(paranoid);
            battle.set_diagnostics(diagnostics.clone());
            let mut storage = stage(&mut battle, request(item, target_id), 1);
            storage.inventory.clear();
            battle.actors[2].movement.forward = 1.;
            battle.actors[2].movement.direction = [1., 0., 0.];
            let later_actor_position = battle.actors[2].position;
            let target_index = usize::from(target_id);
            let vitals = |b: &Battle| b.actors.iter().map(|a| (a.hp, a.tp)).collect::<Vec<_>>();
            let before = vitals(&battle);
            let target = battle.actors[target_index].clone();
            let result = battle.update(BattleInput::default(), &mut storage);
            assert_eq!(result.is_err(), paranoid, "item {item}");
            assert!(battle.pending_item().is_none());
            assert_eq!(vitals(&battle), before);
            let after = &battle.actors[target_index];
            assert_eq!(after.conditions, target.conditions);
            assert_eq!(after.availability, target.availability);
            assert_eq!(after.elements.enchantment, target.elements.enchantment);
            assert!(!battle.all_divide_active());
            assert!(storage.inventory.is_empty());
            assert!(!storage.gel);
            assert!(!storage.scanned && !storage.location);
            assert_eq!(battle.ledger.grade(), 0);
            assert_eq!(battle.ledger.items[0], 0);
            assert!(!battle.ledger.party_item_effect_used);
            assert_eq!(battle.item_cooldown(), 0);
            assert_eq!(battle.activity(USER), Activity::Idle);
            assert!(battle.is_diagnostic());
            assert_eq!(diagnostics.entries().len(), 1);
            assert_eq!(storage.acquisitions, 1);
            if paranoid {
                assert!(battle.update(BattleInput::default(), &mut storage).is_err());
            } else {
                assert_ne!(battle.actors[2].position, later_actor_position);
                assert_cue!(not result.unwrap(), Cue::ItemReleased { .. } | Cue::ItemNotice { .. });
                advance(&mut battle, &mut storage, 3);
            }
            assert_eq!(diagnostics.entries().len(), 1);
            assert_eq!(storage.acquisitions, 1);
            assert!(storage.inventory.is_empty());
        }
    }
}

#[test]
fn queued_item_survives_hurt_recovery_and_petrification_but_death_clears_it() {
    let mut battle = battle();
    let gel = request(1, 0);
    let mut storage = Storage::new(1, 1);
    battle.queue_item(gel).unwrap();
    battle.begin_hurt(USER, 10, &mut vec![]);
    step(&mut battle, &mut storage);
    assert_eq!(battle.activity(USER), Activity::Hurt);
    assert_eq!(battle.pending_item(), Some(gel));
    assert_eq!(storage.acquisitions, 0);
    battle.interrupt_actor(USER, &mut vec![]);
    battle.enter_idle(USER);
    assert_eq!(battle.pending_item(), Some(gel));
    step(&mut battle, &mut storage);
    assert_eq!(battle.activity(USER), Activity::Item);
    assert_eq!(storage.acquisitions, 0);
    let interrupted = battle.runtime[0].task().item().unwrap().action;
    let mut cues = vec![];
    battle.begin_hurt(USER, 10, &mut cues);
    assert!(cues.contains(&Cue::Interrupted {
        action: interrupted
    }));
    let frame = step(&mut battle, &mut storage);
    assert_eq!(battle.action_age(interrupted), None);
    let active = frame.actions.iter().map(|(action, _, _)| *action);
    assert!(!active.into_iter().any(|id| id == interrupted));
    assert_eq!(battle.pending_item(), Some(gel));
    battle.enter_idle(USER);
    step(&mut battle, &mut storage);
    let restarted = battle.runtime[0].task().item().unwrap();
    assert_ne!(restarted.action, interrupted);
    assert_eq!(storage.acquisitions, 0);
    battle.actors[0].hp = 0;
    battle.enter_death(USER, &mut vec![]);
    assert!(battle.pending_item().is_none());
    assert_eq!(storage.inventory[&1], 1);

    let mut battle = self::battle();
    battle.queue_item(request(1, 0)).unwrap();
    battle.actors[0].availability = ActorAvailability::Petrified;
    for _ in 0..2 {
        step(&mut battle, &mut storage);
        assert_eq!(battle.pending_item(), Some(gel));
        assert_eq!(battle.activity(USER), Activity::Idle);
        assert_eq!(storage.acquisitions, 0);
        assert_eq!(storage.inventory[&1], 1);
    }
}

#[test]
fn queued_item_takes_priority_over_new_player_actions() {
    let mut candidate = prepared(party_and_foe());
    candidate.actors[2].position = [0., 0., 80.];
    let attack = crate::PreparedAttack {
        recovery: 4,
        ..crate::tests::attack(90)
    };
    let controls = candidate.controls(5., attack);
    candidate.resources.actor_setup[0].control = Some(controls);
    let mut battle = candidate.finish().unwrap();
    let random = battle.random_state();
    let mut storage = Storage::new(1, 1);
    battle.queue_item(request(1, 0)).unwrap();
    let mut command = crate::ControlInput::neutral(USER);
    command.attack.held = true;
    command.attack.pressed = true;
    command.attack.released = false;
    let cues = battle.update(command.into(), &mut storage).unwrap();
    assert_eq!(battle.activity(USER), Activity::Item);
    assert_eq!(battle.random_state(), random);
    let starts = cues
        .iter()
        .filter(|cue| matches!(cue, Cue::Started { actor: USER, .. }));
    assert_eq!(starts.count(), 1);
    assert_cue!(not cues, Cue::Interrupted { .. });
    assert_eq!(storage.acquisitions, 0);
}

#[test]
fn lens_eligibility_is_shared_by_selection_confirmation_and_release() -> Result<()> {
    for inactive_selectable in [false, true] {
        let mut actors = vec![actor(), enemy(), enemy(), enemy()];
        actors[2].hp = 0;
        let mut prepared = prepared(actors);
        let targets = &mut prepared.resources.items.as_mut().unwrap().targets;
        targets[1].excluded = true;
        targets[2].inactive_selectable = inactive_selectable;
        let mut battle = prepared.finish()?;
        let eligibility = [false, false, inactive_selectable, true];
        for (index, eligible) in eligibility.into_iter().enumerate() {
            let target = ActorId(index as u8);
            assert_eq!(
                battle.item_target_eligible(37, target)?,
                eligible,
                "scan target {index}"
            );
        }
        let cycle = |battle: &Battle, current, direction| {
            battle.cycle_item_target(37, USER, ActorId(current), direction)
        };
        for control in [Control::Manual, Control::SemiAuto, Control::Auto] {
            battle.actors[0].control = control;
            let expected = Some(ActorId(if inactive_selectable { 2 } else { 3 }));
            for (current, direction) in [(0, 1), (3, 1), (3, -1)] {
                assert_eq!(cycle(&battle, current, direction)?, expected);
            }
        }
        battle.actors[0].control = Control::SemiAuto;
        assert!(battle.queue_item(request(37, 1)).is_err());
        assert!(battle.pending_item().is_none());
        let mut storage = Storage::new(37, 1);
        if inactive_selectable {
            use_item(&mut battle, &mut storage, request(37, 2));
            assert!(storage.scanned);
            assert_eq!(storage.acquisitions, 1);
        } else {
            assert!(battle.queue_item(request(37, 2)).is_err());
            before_release(&mut battle, &mut storage, request(37, 3));
            battle.actors[3].availability = ActorAvailability::Petrified;
            for direction in [-1, 1] {
                assert_eq!(cycle(&battle, 3, direction)?, None);
            }
            step(&mut battle, &mut storage);
            storage.assert_cancelled(&battle, 37, 1);
            assert!(!storage.scanned);
        }
    }
    Ok(())
}

#[test]
fn item_release_commits_once_and_finishes_without_a_pose() {
    for (pose, quick) in [(Some(20), false), (Some(99), true), (None, false)] {
        let mut candidate = prepared(party_and_foe());
        candidate.resources.items.as_mut().unwrap().actors[0] = Some(ActorDefinition {
            motion: pose.map(item_motion),
            quick,
        });
        let mut battle = candidate.finish().unwrap();
        let diagnostics = Diagnostics::default();
        battle.set_diagnostics(diagnostics.clone());
        let mut storage = stage(&mut battle, request(1, 0), 1);
        assert_eq!(battle.actors[0].hp, 300);
        let frame = step(&mut battle, &mut storage);
        assert_eq!(battle.actors[0].hp, 328);
        storage.assert_spent(1, 0);
        assert_cue!(frame.cues, Cue::Recovered { actor: USER, .. });
        let releases = frame.count_cues(|cue| matches!(cue, Cue::ItemReleased { .. }));
        assert_eq!(releases, 1);
        let mut completed = 0;
        let duration = if quick { QUICK_USE_TICKS } else { USE_TICKS };
        for _ in RELEASE_TICKS..duration {
            let frame = step(&mut battle, &mut storage);
            completed += frame.count_cues(|cue| matches!(cue, Cue::Completed { .. }));
        }
        assert_eq!(completed, 1);
        assert_eq!(battle.activity(USER), Activity::Idle);
        assert_eq!(storage.acquisitions, 1);
        assert!(!battle.is_diagnostic());
        assert!(!diagnostics.has_errors());
    }
}
#[test]
fn gauge_overlimit_and_haste_items_respect_the_recipients_state() {
    let haste = Effect::Haste {
        percent: 20,
        updates: 1800,
    };
    for (effect, unlocked, other_active) in [
        (Effect::UnisonGauge, false, false),
        (Effect::UnisonGauge, true, false),
        (Effect::Overlimit, false, false),
        (Effect::Overlimit, false, true),
        (haste, false, false),
    ] {
        let mut candidate = prepared(party_and_foe())
            .with_unison_gauge(0, unlocked, false)
            .unwrap();
        set_effect(&mut candidate, 600, effect);
        let mut battle = candidate.finish().unwrap();
        if other_active {
            battle.actors[0].overlimit = crate::OverLimit::active(1000).unwrap();
        }
        battle.actors[1].haste = crate::ActionRate::new(100, 1000);
        consume(&mut battle, request(600, 1), 1);
        let recipient = &battle.actors[1];
        match effect {
            Effect::UnisonGauge => {
                let expected = if unlocked { crate::MAX_UNISON_GAUGE } else { 0 };
                assert_eq!(battle.unison_gauge(), expected);
            }
            Effect::Overlimit => {
                let gauge = &recipient.overlimit;
                assert_eq!(gauge.is_active(), !other_active);
                assert_eq!(gauge.charge(), if other_active { 1000 } else { 0 });
                let eligible = battle.item_target_eligible(600, PARTNER).unwrap();
                assert_eq!(eligible, other_active);
            }
            Effect::Haste { .. } => {
                assert_eq!(recipient.haste.remaining(), 1799);
                assert_eq!(recipient.haste.multiplier(), 1.2);
            }
            _ => unreachable!(),
        }
    }
}

#[test]
fn buff_items_refresh_the_recipient_and_spend_once_per_release() {
    for (user, target) in [(1, 0), (0, 0), (0, 1)] {
        let mut battle = battle();
        let request = Release {
            user: ActorId(user),
            target: ActorId(target),
            item: 14,
        };
        let mut storage = Storage::new(request.item, 2);
        for used in 1..=2 {
            let cooldown = battle.item_cooldown();
            pause(&mut battle, &mut storage);
            assert_eq!(battle.item_cooldown(), cooldown);
            while battle.item_cooldown() != 0 {
                step(&mut battle, &mut storage);
            }
            let frame = use_item(&mut battle, &mut storage, request);
            let condition = &battle.actors[request.target.index()].conditions;
            assert_eq!(condition.base(), ConditionSet::of(&[Condition::Flare]));
            assert_eq!(storage.acquisitions, usize::from(used));
            assert_eq!(storage.inventory.get(&14).copied().unwrap_or(0), 2 - used);
            assert_eq!(battle.ledger.items[request.user.index()], used);
            assert!(battle.pending_item().is_none());
            assert_cue!(frame.cues, Cue::ConditionLabel { actor, kind: Applied, .. }
                if *actor == request.target);
        }
    }
}

#[test]
fn bottles_and_quartz_apply_named_effects_and_record_the_recipient() {
    use crate::Element;
    for (item, condition, persistent, element) in [
        (14, Condition::Flare, false, None),
        (18, Condition::PhysicalProtection, true, None),
        (48, Condition::Quartz, false, Some(Element::Ice)),
    ] {
        let mut battle = battle();

        assert!(battle.item_policy(item).is_some());
        assert!(!battle.item_target_eligible(item, FOE).unwrap());
        let frame = ordinary(&mut battle, request(item, 1));
        let target = &battle.actors[1];
        let mut expected = ConditionSet::from(condition);
        if element.is_some() {
            expected = expected.union(Condition::Enchanted.into());
        }
        assert_eq!(target.conditions.base(), expected, "item {item}");
        assert_eq!(target.conditions.remaining(condition).is_none(), persistent);
        assert_eq!(target.elements.enchantment, element, "{item}");
        assert_eq!((target.hp, target.tp), (300, 32));

        assert!(battle.item_target_eligible(item, PARTNER).unwrap());
        assert_cue!(not frame.cues, Cue::Recovered { .. });
    }
}

const BUFF_ITEMS: [(u16, Condition); 3] = [
    (14, Condition::Flare),
    (19, Condition::PhysicalProtection),
    (48, Condition::Quartz),
];

#[test]
fn duration_extension_belongs_to_the_buff_recipient() {
    // The actual recipient carries the shared prepared EX118 trait.
    for (item, condition) in BUFF_ITEMS {
        for user in [false, true] {
            for (recipient, duration) in [(false, 1199), (true, 1499)] {
                let mut battle = battle();
                extend_duration(&mut battle.actors[0], user);
                extend_duration(&mut battle.actors[1], recipient);
                ordinary(&mut battle, request(item, 1));
                let buffs = &battle.actors[1].conditions;
                assert!(buffs.effective().contains(condition));
                let expected = (condition != Condition::PhysicalProtection).then_some(duration);
                assert_eq!(
                    buffs.remaining(condition),
                    expected,
                    "{condition:?}, user={user}, recipient={recipient}"
                );
            }
        }
    }
}

#[test]
fn immune_buff_is_consumed_without_changing_conditions() {
    for (item, condition) in BUFF_ITEMS {
        let mut battle = battle();
        battle.actors[0].conditions = Conditions::new(Layers {
            immunity: ConditionSet::of(&[condition]),
            ..Default::default()
        });
        let frame = ordinary(
            &mut battle,
            Release {
                user: PARTNER,
                ..request(item, 0)
            },
        );
        let target = &battle.actors[0];
        assert!(target.conditions.base().is_empty());
        assert!(target.conditions.active_effects().is_empty());
        assert_eq!(target.elements.enchantment, None);
        assert_cue!(not frame.cues, Cue::ConditionLabel { .. });
        assert_eq!(battle.ledger.items, [0, 1, 0]);
    }
}

#[path = "cure_tests.rs"]
mod cures;

#[test]
fn potion_title_counts_the_recipient_only_after_release() {
    for item in (14..=21).chain([601, 602]) {
        let expected = u8::from(item != 21);
        let mut battle = battle();
        let mut storage = stage(&mut battle, request(item, 1), 1);
        assert_eq!(battle.ledger.achievements[1].potions, 0);
        step(&mut battle, &mut storage);
        assert_eq!(battle.ledger.achievements[0].potions, u8::from(item == 602));
        assert_eq!(battle.ledger.achievements[1].potions, expected);
        assert_eq!(battle.ledger.achievements[2].potions, 0);
        assert_eq!(battle.ledger.items[0], 1);
        advance(&mut battle, &mut storage, 10);
        assert_eq!(battle.ledger.achievements[1].potions, expected);
    }
}
