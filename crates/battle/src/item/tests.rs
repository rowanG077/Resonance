use super::*;
use crate::tests::prelude::*;
use crate::tests::{free_run, scenario::Step::Hold};
#[path = "all_divide_tests.rs"]
mod all_divide_tests;
use crate::{BattleFrame, BattleInput, MotionBinding};
use crate::{RecoveryKind::Hp, conditions::ConditionLabel::Applied};

use resonance_content::diagnostics::Diagnostics;
use std::{collections::btree_map::Entry, sync::LazyLock};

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
    let mut actor = crate::tests::actor(Side::Party).controlled(Control::SemiAuto);
    actor.set_test_vitals((300, 328), (32, 36));
    actor
}

fn prepared(actors: Vec<Actor>) -> PreparedBattle {
    let mut battle = crate::tests::prepare_actors(actors, 0x1234_5678);
    for (actor, setup) in battle.actors.iter().zip(&mut battle.resources.actor_setup) {
        setup.item_user = (actor.side == Side::Party).then_some(User {
            motion: Some(item_motion(20)),
            quick: false,
        });
    }
    battle.with_items(POLICIES.clone()).unwrap()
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
    battle.release_enemy_item(owner, target, 11)?;
    let revived = &battle.actors[2];
    assert_eq!(revived.vitals(), (98, 5));
    assert!(revived.available());
    assert_eq!(battle.activity(target), Activity::GettingUp);
    assert_cue!(battle.cues, Cue::Recovered { actor, kind: Hp, applied: 98, .. } if *actor == target);
    let recovered = battle.cues.len();
    battle.release_enemy_item(owner, target, 11)?;
    assert_eq!(
        battle.cues.len(),
        recovered,
        "living recipient must not receive revival twice"
    );
    battle.release_enemy_item(owner, target, 0)?;
    assert_eq!(battle.actors[2].tp, 26);
    battle.release_enemy_item(owner, target, 14)?;
    let buffs = battle.actors[2].conditions.effective();
    assert!(buffs.contains(Condition::Flare));
    battle.release_enemy_item(owner, USER, 39)?;
    let stopped = battle.actors.iter().map(|actor| actor.time_stop);
    assert!(stopped.eq([HOURGLASS_TICKS, 0, 0]));
    assert_eq!(battle.ledger(), &ledger);
    assert_eq!(battle.item_cooldown(), 0);
    assert!(battle.pending_item().is_none());
    assert_cue!(not battle.cues, Cue::ItemNotice { .. });
    use crate::conditions::Buff;
    use Effect::{Grant, Hourglass, Revive};
    let releases = cue_values!(
        battle.cues, Cue::ItemReleased { user, target, effect, discovered }
            => (*user, *target, *effect, *discovered)
    );
    let expected = [
        (target, Revive),
        (target, recover(0, 60, false)),
        (target, Grant { buff: Buff::Flare }),
        (USER, Hourglass),
    ];
    assert!(releases.eq(expected.map(|(to, effect)| (owner, to, effect, false))));
    Ok(())
}

fn recover(hp: u8, tp: u8, party: bool) -> Effect {
    Effect::Recover { hp, tp, party }
}

// All tests use this admitted inventory. Overrides clone only the policy table.
static POLICIES: LazyLock<Arc<BTreeMap<u16, Policy>>> = LazyLock::new(|| {
    use crate::{
        Element::*,
        conditions::{Buff::*, Cure as Scope},
    };
    use Effect::*;
    let mut policies = BTreeMap::new();
    let mut add = |id, effect| {
        let policy = Policy {
            effect,
            records_gel_use: matches!(id, 1..=6 | 600 | 603),
            records_potion_use: matches!(id, 14..=20 | 601..=603),
        };
        assert!(policies.insert(id, policy).is_none());
    };
    for (item, hp, tp) in [
        (0, 0, 60),
        (1, 30, 0),
        (2, 60, 0),
        (3, 0, 30),
        (4, 0, 60),
        (5, 30, 30),
        (6, 60, 60),
        (8, 30, 0),
        (9, 0, 30),
        (600, 25, 0),
        (602, 25, 0),
    ] {
        add(item, recover(hp, tp, matches!(item, 8 | 9 | 602)));
    }
    add(7, FullRecovery);
    add(11, Effect::Revive);
    for (item, scope) in [
        (10, Scope::Physical),
        (12, Scope::All),
        (13, Scope::AntiMagic),
    ] {
        add(item, Cure { scope });
    }
    for (ids, buff) in [
        (&[14, 15, 601][..], Flare),
        (&[16], Guard),
        (&[17], Acuity),
        (&[18, 19], PhysicalAilmentGuard),
        (&[20, 21], MagicalAilmentGuard),
    ] {
        for &id in ids {
            add(id, Grant { buff });
        }
    }
    for (id, element) in (44..=51).zip([Water, Wind, Fire, Earth, Ice, Lightning, Darkness, Light])
    {
        add(
            id,
            Grant {
                buff: Quartz(element),
            },
        );
    }
    add(37, Scan);
    add(38, AllDivide);
    add(39, Hourglass);
    add(603, Scan);
    Arc::new(policies)
});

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
        assert_eq!(battle.ledger.achievements[USER].items, 0, "item {item}");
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
    fn acquire_item(&mut self, request: Release, scan: bool) -> Result<ItemLoan<'_>> {
        self.acquisitions += 1;
        let Entry::Occupied(stack) = self.inventory.entry(request.item) else {
            anyhow::bail!("missing test item stock");
        };
        let scanned = &mut self.scanned;
        let location = self.learns_location.then_some(&mut self.location);
        ItemLoan::new(stack, &mut self.gel, move || {
            scan && record_scan(scanned, location)
        })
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
impl Storage {
    fn tick(&mut self, battle: &mut Battle) -> BattleFrame {
        let cues = battle.update(BattleInput::default(), self).unwrap();
        battle.publish(cues)
    }

    fn advance(&mut self, battle: &mut Battle, ticks: u32) {
        for _ in 0..ticks {
            self.tick(battle);
        }
    }

    fn pause(&mut self, battle: &mut Battle) {
        let paused = BattleInput {
            paused: true,
            ..Default::default()
        };
        battle.update(paused, self).unwrap();
    }

    #[track_caller]
    fn queue(&mut self, battle: &mut Battle, order: Release) {
        let before = self.acquisitions;
        battle.queue_item(order).unwrap();
        self.advance(battle, RELEASE_TICKS - 1);
        assert_eq!(self.acquisitions, before, "{order:?} spent before release");
    }

    fn release(&mut self, battle: &mut Battle, order: Release) -> BattleFrame {
        self.queue(battle, order);
        self.tick(battle)
    }
}

// Stop immediately before the release callback to exercise invalidated targets or inventory.
fn stage(battle: &mut Battle, request: Release, quantity: u8) -> Storage {
    let mut storage = Storage::new(request.item, quantity);
    storage.queue(battle, request);
    storage
}

// A fresh stock transaction must reach its release exactly once. Multi-use
// and invalidation cases retain the provider to check intermediate state.
#[track_caller]
fn consume(battle: &mut Battle, request: Release, quantity: u8) -> (BattleFrame, Storage) {
    let mut storage = Storage::new(request.item, quantity);
    let frame = storage.release(battle, request);
    storage.assert_spent(request.item, quantity - 1);
    (frame, storage)
}

#[track_caller]
fn ordinary(battle: &mut Battle, order: Release) -> BattleFrame {
    let mut storage = stage(battle, order, 1);
    let random = battle.random_state();
    let frame = storage.tick(battle);
    storage.assert_spent(order.item, 0);
    assert_eq!(storage.gel, matches!(order.item, 1..=6 | 600));
    assert_eq!(battle.random_state(), random);
    assert_eq!(battle.item_cooldown(), 120);
    assert_eq!(battle.ledger.achievements[order.user].items, 1);
    assert_eq!(battle.ledger.grade(), -5);
    frame
}

fn set_effect(battle: &mut PreparedBattle, item: u16, effect: Effect) {
    let items = battle.resources.items.as_mut().unwrap();
    Arc::make_mut(items).get_mut(&item).unwrap().effect = effect;
}

scenarios! {
    all_ordinary_recoveries_consume_at_full_vitals_and_keep_hp_tp_operands_distinct(
        b = battle(); (item, hp, tp) in [
            (0, 0, 21), (1, 98, 0), (2, 196, 0), (3, 0, 10), (4, 0, 21),
            (5, 98, 10), (6, 196, 21), (7, 328, 36), (8, 98, 0), (9, 0, 10),
        ]
    ) {
        {
            b.actors[USER].set_test_vitals((1, 328), (0, 36));
            ordinary(b, request(item, 0));
        } => [b.actors[USER].vitals() => ((1 + hp).min(328), tp)];
        {
            let mut full = battle();
            full.actors[USER].set_test_vitals((328, 328), (36, 36));
            ordinary(&mut full, request(item, 0));
        } => [full.actors[USER].vitals() => (328, 36)];
    }
}

fn extend_duration(actor: &mut Actor, extended_duration: bool) {
    actor
        .equipment
        .ex
        .set(Ex::ExtendedConditions, extended_duration);
}

#[test]
fn recovery_modifiers_bind_single_target_or_group_user_and_tp_ignores_ex21() {
    observe!(release::percentage(30, true, true) => 18, release::percentage(15, true, true) => 9);
    // Single recovery uses the recipient's EX118. Group recovery uses the
    // user's EX118. Each recipient's EX21 still affects only HP.
    for (item, expected) in [(5, (145, 13)), (8, (119, 0)), (9, (1, 10))] {
        let mut battle = battle();
        extend_duration(&mut battle.actors[1], true);
        for actor in &mut battle.actors[..2] {
            actor.hp = 1;
            actor.tp = 0;
            actor.equip_ex([Ex::Boost]);
        }
        let frame = ordinary(&mut battle, request(item, 1));
        if item != 5 {
            let aided = cue_values!(frame.cues, Cue::AidReceived { actor } => *actor);
            assert!(aided.eq([PARTNER]), "item {item}");
        }
        assert_eq!(battle.actors[PARTNER].vitals(), expected, "item {item}");
    }
    let mut weak = actor();
    weak.conditions = crate::tests::base_condition(Condition::Weak);
    for (before, after) in [(200, 200), (150, 164)] {
        weak.hp = before;
        let cue = weak.recover_percent(USER, crate::RecoveryKind::Hp, 30, true);
        observe!(matches!(cue, Cue::Recovered { nominal: 98, .. }), weak.hp => after);
    }
}

scenarios! {
    seal_reduces_single_target_and_group_user_recovery_but_elixir_bypasses(
        b = battle(); (item, sealed, target, hp, tp) in [
            (5, PARTNER, 1, 50, 36), (8, USER, 1, 50, 32), (7, USER, 0, 328, 36),
        ]
    ) {
        {
            b.actors[sealed].conditions = Conditions::equipped(Condition::ReduceItemEffect.into());
            b.actors[ActorId(target)].hp = 1;
            if item == 8 {
                b.actors[USER].hp = 1;
            } else if item == 7 {
                b.actors[USER].tp = 0;
            }
            ordinary(b, request(item, target));
        } => [b.actors[ActorId(target)].vitals() => (hp, tp), item != 8 || b.actors[USER].hp == hp];
    }
    life_bottle_commits_once_and_recovers_without_waiting_for_a_pose(
        @owned mut actors = party_and_foe()
    ) {
        {
            actors[1].mark_dead();
            let mut b = prepared(actors).finish()?;
            let diagnostics = Diagnostics::new(true);
            b.set_diagnostics(diagnostics.clone());
            let mut storage = stage(&mut b, request(11, 1), 1);
            let cues = b.update(BattleInput::default(), &mut storage)?;
            storage.assert_spent(11, 0);
            assert_cue!(cues, Cue::Recovered { kind: Hp, actor: PARTNER, applied: 98, .. });
        } => [
            b.actors[PARTNER].vitals() => (98, 36), b.actors[PARTNER].available(),
            b.ledger.achievements[0].items => 1, b.pending_item().is_none(), !diagnostics.has_errors(),
        ];
        { storage.advance(&mut b, 15); } => [
            b.actor_command_ready(PARTNER), b.activity(PARTNER) => Activity::Idle,
            !b.is_diagnostic(), storage.acquisitions => 1,
        ];
    }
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
                    storage.tick(&mut battle);
                }
                observe!(battle.actor_command_ready(request.user), battle.item_cooldown() => 0);
            }
            storage.queue(&mut battle, request);
            battle.actors[0].hit_stop = 20;
            let frame = storage.tick(&mut battle);
            assert!(storage.scanned);
            assert_eq!(storage.gel, item == 603);
            assert_eq!(battle.ledger.achievements[2].potions, 0);
            assert_eq!(storage.location, learns_location);
            assert!(battle.enemy_scanned(FOE).unwrap());
            let foe = &battle.actors[2];
            assert!(foe.weakness_known && foe.resistance_known);
            assert!(frame.actors[FOE].scanned);
            let notice = Cue::EnemyScanned { actor: FOE };
            assert_eq!(frame.count_cues(|cue| *cue == notice), 1);
            assert_cue!(frame.cues, Cue::ItemReleased {
                user: USER, target: FOE, effect: Effect::Scan, discovered
            } if *discovered == (use_index == 0));
        }
        assert!(storage.inventory.is_empty());
        assert_eq!(storage.acquisitions, 2);
        assert_eq!(battle.ledger.achievements[request.user].items, 2);
        assert_eq!(battle.ledger.grade(), -10);
    }
}

#[test]
fn unsupported_items_and_ineligible_targets_never_reserve_or_spend() {
    let mut setup = prepared(vec![actor(), enemy()]);
    let party_binding = setup.resources.actor_setup[USER].item_user.take();
    let mut disabled = setup.finish().unwrap();
    assert!(!disabled.can_queue_item(USER).unwrap());
    assert!(disabled.queue_item(request(1, 0)).is_err());
    assert!(disabled.pending_item().is_none());
    let mut setup = prepared(vec![actor(), enemy()]);
    setup.resources.items = None;
    setup.resources.actor_setup[1].item_user = party_binding;
    assert!(setup.with_items(POLICIES.clone()).is_err());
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
    storage.tick(&mut battle);
    storage.assert_cancelled(&battle, 1, 1);
    // Runtime behavior comes from the admitted descriptor, not the inventory key.
    let mut remapped = self::battle();
    remapped.actors[0].hp = 1;
    ordinary(&mut remapped, request(600, 0));
    assert_eq!(remapped.actors[0].hp, 83);
}

scenarios! {
    hourglass_freezes_opponents_while_party_keeps_running(b = battle()) {
        {
            let mut storage = stage(b, request(39, 0), 1);
            b.enter_stun(FOE);
            let release = storage.tick(b);
        } => [
            release.hourglass_remaining => 300, !b.is_paused(), storage.inventory.is_empty(),
            b.actors.iter().map(|actor| actor.time_stop).eq([0, 0, 300]),
        ];
        { storage.pause(b); } => [b.hourglass_remaining() => 300];
        {
            b.actors[PARTNER].hit_stop = 2;
            b.actors[FOE].hit_stop = 2;
            storage.advance(b, 60);
        } => [
            b.activity(USER) => Activity::Idle, b.actors[PARTNER].hit_stop => 0,
            b.actors[FOE].hit_stop => 2, b.activity(FOE) => Activity::Stunned,
            b.transition().is_none(), b.hourglass_remaining() => 240,
        ];
        { storage.advance(b, 240); } => [
            b.hourglass_remaining() => 0, b.actors[FOE].hit_stop => 1, b.actors[FOE].time_stop => 0,
        ];
    }
    death_clears_its_freeze_and_inactive_actors_still_expire(
        b = prepared(vec![actor(), enemy(), enemy(), enemy()]).finish()?
    ) {
        {
            b.actors[2].time_stop = 2;
            b.actors[2].availability = ActorAvailability::Absent;
            b.actors[3].time_stop = 30;
            b.actors[3].hp = 0;
            b.enter_death(ActorId(3));
        } => [b.actors[3].time_stop => 0, b.hourglass_remaining() => 2];
        { b.play(Wait(2))?; } => [b.hourglass_remaining() => 0];
        {
            b.actors[2].availability = ActorAvailability::Active;
            b.actors[2].hit_stop = 2;
            b.idle()?;
        } => [b.actors[2].hit_stop => 1];
    }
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
            let vitals = |b: &Battle| b.actors.iter().map(Actor::vitals).collect::<Vec<_>>();
            let before = vitals(&battle);
            let target = battle.actors[target_index].clone();
            let result = battle.update(BattleInput::default(), &mut storage);
            let after = &battle.actors[target_index];
            let fault = format!("item {item}, paranoid={paranoid}");
            observe!(fault;
                result.is_err() => paranoid; battle.pending_item().is_none();
                vitals(&battle) => before; after.conditions => target.conditions;
                after.availability => target.availability;
                after.elements.enchantment => target.elements.enchantment;
                !battle.all_divide_active(); !storage.gel; !storage.scanned && !storage.location;
                battle.ledger.grade() => 0; battle.ledger.items() => [0; 3];
                battle.item_cooldown() => 0;
                battle.activity(USER) => Activity::Idle; battle.is_diagnostic();
            );
            let assert_cancelled = |s: &Storage| {
                observe!(fault;
                    diagnostics.entries().len() => 1; s.acquisitions => 1; s.inventory.is_empty();
                )
            };
            assert_cancelled(&storage);
            if paranoid {
                assert!(battle.update(BattleInput::default(), &mut storage).is_err());
            } else {
                assert_ne!(battle.actors[2].position, later_actor_position);
                assert_cue!(not result.unwrap(), Cue::ItemReleased { .. } | Cue::ItemNotice { .. });
                storage.advance(&mut battle, 3);
            }
            assert_cancelled(&storage);
        }
    }
}

scenarios! {
    setup {
        let gel = request(1, 0);
        let mut storage = Storage::new(gel.item, 1);
    }
    queued_item_survives_hurt_recovery_and_petrification_but_death_clears_it {
        let mut b = battle();
        b.queue_item(gel)?;
        let pending = |b: &Battle, storage: &Storage, activity| {
            observe!(format_args!("{activity:?}");
                b.activity(USER) => activity; b.pending_item() => Some(gel);
                storage.acquisitions => 0; storage.inventory[&gel.item] => 1;
            );
        };
        b.begin_hurt(USER, 10);
        storage.tick(&mut b);
        pending(&b, &storage, Activity::Hurt);
        b.interrupt_actor(USER);
        b.enter_idle(USER);
        assert_eq!(b.pending_item(), Some(gel));
        storage.tick(&mut b);
        pending(&b, &storage, Activity::Item);
        let action = b.runtime[USER].task().item().unwrap().action;
        b.begin_hurt(USER, 10);
        assert!(b.cues.contains(&Cue::Interrupted { action }));
        let frame = storage.tick(&mut b);
        assert_eq!(b.action_age(action), None);
        assert!(!frame.actions.iter().any(|row| row.0 == action));
        assert_eq!(b.pending_item(), Some(gel));
        b.enter_idle(USER);
        storage.tick(&mut b);
        assert_ne!(b.runtime[USER].task().item().unwrap().action, action);
        assert_eq!(storage.acquisitions, 0);
        b.actors[0].hp = 0;
        b.enter_death(USER);
        assert!(b.pending_item().is_none());
        assert_eq!(storage.inventory[&1], 1);

        let mut b = battle();
        b.queue_item(gel)?;
        b.actors[0].availability = ActorAvailability::Petrified;
        for _ in 0..2 {
            storage.tick(&mut b);
            pending(&b, &storage, Activity::Idle);
        }
    }

    queued_item_ends_free_run_and_restores_manual_aim {
        let mut candidate = prepared(party_and_foe());
        candidate.actors[USER].control = Control::Manual;
        candidate.actors[FOE].position = [80., 0., 0.];
        let controls = candidate.controls(5., crate::tests::attack(90));
        candidate.resources.actor_setup[USER].control = Some(controls);
        let mut b = candidate.finish()?;
        b.play(Hold(free_run(USER, [0, 70]), 6))?;
        let position = b.actors[USER].position;
        let toward = b.direction_to(USER, FOE);
        b.queue_item(gel)?;
        storage.advance(&mut b, USE_TICKS);
        assert_eq!(b.activity(USER), Activity::Idle);
        assert_vector_close(b.actors[USER].facing_direction, toward, 0.001);
        let mut attack = crate::ControlInput::neutral(USER);
        attack.attack = crate::tests::button(true);
        b.play(attack)?;
        b.until_activity(USER, Activity::Action, 15)?;
    } => [
        position[2] < 0., b.actors[USER].position => position,
        b.actors[USER].facing_direction => toward,
    ];

    queued_item_takes_priority_over_new_player_actions {
        let mut candidate = prepared(party_and_foe());
        candidate.actors[2].position = [0., 0., 80.];
        let attack = crate::PreparedAttack { recovery: 4, ..crate::tests::attack(90) };
        let controls = candidate.controls(5., attack);
        candidate.resources.actor_setup[0].control = Some(controls);
        let mut b = candidate.finish()?;
        let random = b.random_state();
        b.queue_item(gel)?;
        let mut command = crate::ControlInput::neutral(USER);
        command.attack.held = true;
        command.attack.pressed = true;
        command.attack.released = false;
        let cues = b.update(command.into(), &mut storage)?;
        assert_cue!(not cues, Cue::Interrupted { .. });
    } => [
        b.activity(USER) => Activity::Item, b.random_state() => random,
        count_cues!(cues, Cue::Started { actor: USER, .. }) => 1, storage.acquisitions => 0,
    ];
}

#[test]
fn lens_eligibility_is_shared_by_selection_confirmation_and_release() -> Result<()> {
    for inactive_selectable in [false, true] {
        let mut actors = vec![actor(), enemy(), enemy(), enemy()];
        actors[2].hp = 0;
        let mut prepared = prepared(actors);
        let targets = &mut prepared.resources.actor_setup;
        targets[1].item_target_excluded = true;
        targets[2].inactive_item_target = inactive_selectable;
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
            storage.release(&mut battle, request(37, 2));
            observe!(storage.scanned, storage.acquisitions => 1);
        } else {
            assert!(battle.queue_item(request(37, 2)).is_err());
            storage.queue(&mut battle, request(37, 3));
            battle.actors[3].availability = ActorAvailability::Petrified;
            for direction in [-1, 1] {
                assert_eq!(cycle(&battle, 3, direction)?, None);
            }
            storage.tick(&mut battle);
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
        candidate.resources.actor_setup[0].item_user = Some(User {
            motion: pose.map(item_motion),
            quick,
        });
        let mut battle = candidate.finish().unwrap();
        let diagnostics = Diagnostics::default();
        battle.set_diagnostics(diagnostics.clone());
        let mut storage = stage(&mut battle, request(1, 0), 1);
        assert_eq!(battle.actors[0].hp, 300);
        let frame = storage.tick(&mut battle);
        assert_eq!(battle.actors[0].hp, 328);
        storage.assert_spent(1, 0);
        assert_cue!(frame.cues, Cue::Recovered { actor: USER, .. });
        assert_eq!(count_cues!(frame.cues, Cue::ItemReleased { .. }), 1);
        let mut completed = 0;
        let duration = if quick { QUICK_USE_TICKS } else { USE_TICKS };
        for _ in RELEASE_TICKS..duration {
            let frame = storage.tick(&mut battle);
            completed += count_cues!(frame.cues, Cue::Completed { .. });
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
        duration: 1800,
    };
    for (effect, unlocked, other_active) in [
        (Effect::UnisonGauge, false, false),
        (Effect::UnisonGauge, true, false),
        (Effect::OverLimit, false, false),
        (Effect::OverLimit, false, true),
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
            Effect::OverLimit => {
                let gauge = &recipient.overlimit;
                assert_eq!(gauge.is_active(), !other_active);
                assert_eq!(gauge.charge(), if other_active { 1000 } else { 0 });
                let eligible = battle.item_target_eligible(600, PARTNER).unwrap();
                assert_eq!(eligible, other_active);
            }
            Effect::Haste { .. } => {
                observe!(recipient.haste.remaining() => 1799, recipient.haste.multiplier() => 1.2);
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
            storage.pause(&mut battle);
            assert_eq!(battle.item_cooldown(), cooldown);
            while battle.item_cooldown() != 0 {
                storage.tick(&mut battle);
            }
            let frame = storage.release(&mut battle, request);
            observe!(
                battle.actors[request.target].conditions.base() => Condition::Flare.into(),
                storage.acquisitions => usize::from(used),
                storage.inventory.get(&14).copied().unwrap_or(0) => 2 - used,
                battle.ledger.achievements[request.user].items => used,
                battle.pending_item().is_none(),
            );
            assert_cue!(frame.cues, Cue::ConditionLabel { actor, kind: Applied, .. }
                if *actor == request.target);
        }
    }
}

scenarios! {
    bottles_and_quartz_apply_named_effects_and_record_the_recipient(
        b = battle(); (item, condition, persistent, element) in [
            (14, Condition::Flare, false, None),
            (18, Condition::PhysicalProtection, true, None),
            (48, Condition::Quartz, false, Some(crate::Element::Ice)),
        ]
    ) {
        {} => [b.item_policy(item).is_some(), !b.item_target_eligible(item, FOE)?];
        {
            let frame = ordinary(b, request(item, 1));
            let target = &b.actors[PARTNER];
            let mut expected = ConditionSet::from(condition);
            if element.is_some() {
                expected.insert(Condition::Enchanted);
            }
            assert_cue!(not frame.cues, Cue::Recovered { .. });
        } => [
            target.conditions.base() => expected, target.conditions.remaining(condition).is_none() => persistent,
            target.elements.enchantment => element, target.vitals() => (300, 32),
            b.item_target_eligible(item, PARTNER)?,
        ];
    }
}

const BUFF_ITEMS: [(u16, Condition); 3] = [
    (14, Condition::Flare),
    (19, Condition::PhysicalProtection),
    (48, Condition::Quartz),
];

scenarios! {
    // The recipient's prepared EX118 determines duration, regardless of the user.
    duration_extension_belongs_to_the_buff_recipient(
        b = battle();
        ((item, condition), user, recipient, duration) in BUFF_ITEMS.into_iter().flat_map(|buff| [
            (buff, false, false, 1199), (buff, false, true, 1499),
            (buff, true, false, 1199), (buff, true, true, 1499),
        ])
    ) {
        {
            extend_duration(&mut b.actors[USER], user);
            extend_duration(&mut b.actors[PARTNER], recipient);
            ordinary(b, request(item, 1));
            let buffs = &b.actors[PARTNER].conditions;
            let expected = (condition != Condition::PhysicalProtection).then_some(duration);
        } => [buffs.effective().contains(condition), buffs.remaining(condition) => expected];
    }
}

#[path = "cure_tests.rs"]
mod cures;

scenarios! {
    immune_buff_is_consumed_without_changing_conditions(
        b = battle(); (item, condition) in BUFF_ITEMS
    ) {
        {
            b.actors[USER].conditions = Conditions::immune_to(condition);
            let frame = ordinary(b, Release { user: PARTNER, ..request(item, 0) });
            let target = &b.actors[USER];
            assert_cue!(not frame.cues, Cue::ConditionLabel { .. });
        } => [
            target.conditions.base().is_empty(), target.conditions.active_effects().is_empty(),
            target.elements.enchantment => None, b.ledger.items() => [0, 1, 0],
        ];
    }
    potion_title_counts_the_recipient_only_after_release(
        b = battle(); item in (14..=21).chain([601, 602])
    ) {
        {
            let expected = u8::from(item != 21);
            let mut storage = stage(b, request(item, 1), 1);
            let counts = |b: &Battle| [USER, PARTNER, FOE].map(|id| b.ledger.achievements[id].potions);
        } => [counts(b)[1] => 0];
        { storage.tick(b); } => [
            counts(b) => [u8::from(item == 602), expected, 0], b.ledger.achievements[0].items => 1,
        ];
        { storage.advance(b, 10); } => [counts(b)[1] => expected];
    }
}
