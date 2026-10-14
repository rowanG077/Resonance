use super::*;
use crate::ResourceId;
use crate::conditions::{Condition, ConditionSet};
use std::sync::Arc;

#[path = "diagnostic_tests.rs"]
mod diagnostic_tests;
mod fixtures;
pub(crate) mod scenario;
pub(crate) use fixtures::*;
use scenario::Step::{Interrupt, Pause, Start, Tick, Wait};
pub(crate) use scenario::{check_steps, step_idle};

#[track_caller]
pub(crate) fn assert_close(actual: f32, expected: f32, tolerance: f32) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "expected {expected} ± {tolerance}, got {actual}"
    );
}

#[track_caller]
pub(crate) fn assert_vector_close<const N: usize>(
    actual: [f32; N],
    expected: [f32; N],
    tolerance: f32,
) {
    for (actual, expected) in actual.into_iter().zip(expected) {
        assert_close(actual, expected, tolerance);
    }
}

/// Match a cue on a borrowed slice and include the actual events on failure.
macro_rules! assert_cue {
    (not $cues:expr, $pattern:pat $(if $guard:expr)? $(,)?) => {
        $crate::tests::assert_cue!(@check false, $cues, $pattern $(if $guard)?)
    };
    ($cues:expr, $pattern:pat $(if $guard:expr)? $(,)?) => {
        $crate::tests::assert_cue!(@check true, $cues, $pattern $(if $guard)?)
    };
    (@check $expected:literal, $cues:expr, $pattern:pat $(if $guard:expr)?) => {{
        let cues = &$cues;
        assert_eq!(
            cues.iter().any(|cue| matches!(cue, $pattern $(if $guard)?)),
            $expected,
            "matching {} in {cues:?}",
            stringify!($pattern $(if $guard)?)
        );
    }};
}
pub(crate) use assert_cue;

#[test]
fn equipment_refresh_preserves_live_vitals_and_condition_base() {
    let mut current = actor(Side::Party);
    current.hp = 37;
    current.tp = 9;
    current.species = crate::Species::Human;
    current.combat_adjustments.attack = -50;
    current.equipment.damage.weapon_species = Some(crate::Species::Undead);
    current.equipment.damage.critical_chance_bonus = 1;
    current.conditions = base_condition(Condition::Weak);
    let prepared = prepare_actors(vec![current], 1);
    let id = prepared.actor_ids().next().unwrap();
    let mut battle = prepared.finish().unwrap();
    let mut replacement = actor(Side::Party);
    replacement.equipment.max_hp = 200;
    replacement.equipment.max_tp = 80;
    // A freshly derived gear row has no actor-template species. Only that
    // profile field survives; weapon/EX damage traits must still be rebuilt.
    replacement.equipment.damage.weapon_species = Some(crate::Species::Aquatic);
    replacement.equipment.damage.critical_chance_bonus = 7;
    replacement.conditions = crate::conditions::Conditions::new(crate::conditions::Layers {
        base: battle.actors()[id.index()].conditions.base(),
        intrinsic: ConditionSet::of(&[Condition::Acuity]),
        equipment_overlay: ConditionSet::of(&[Condition::ReduceItemEffect]),
        immunity: ConditionSet::of(&[Condition::Guard]),
    });
    equip(&mut battle, id, replacement).unwrap();
    let live = &battle.actors()[id.index()];
    assert_eq!(
        (
            live.hp,
            live.tp,
            live.equipment.max_hp,
            live.equipment.max_tp
        ),
        (37, 9, 200, 80)
    );
    assert_eq!(live.species, crate::Species::Human);
    assert_eq!(live.combat_adjustments.attack, -50);
    assert_eq!(
        live.equipment.damage.weapon_species,
        Some(crate::Species::Aquatic)
    );
    assert_eq!(live.equipment.damage.critical_chance_bonus, 7);
    assert_eq!(live.conditions.base(), ConditionSet::of(&[Condition::Weak]));
    assert_eq!(
        live.conditions.effective(),
        ConditionSet::of(&[
            Condition::Weak,
            Condition::Acuity,
            Condition::ReduceItemEffect
        ])
    );
    assert_eq!(
        live.conditions.immunity(),
        ConditionSet::of(&[Condition::Guard])
    );
}

#[test]
fn equipment_batch_preflight_keeps_earlier_actor_unpublished_on_late_failure() {
    let prepared = prepare_actors(vec![actor(Side::Party); 2], 1);
    let mut battle = prepared.finish().unwrap();
    let mut changed = actor(Side::Party);
    changed.equipment.max_hp = 200;
    let mut invalid = actor(Side::Party);
    invalid.equipment.max_hp = 0;
    let error = battle
        .replace_equipment_batch(vec![
            replacement(ActorId(0), changed),
            replacement(ActorId(1), invalid),
        ])
        .unwrap_err();
    assert!(error.to_string().contains("invalid battle HP"));
    assert_eq!(battle.actors()[0].equipment.max_hp, 100);
    assert_eq!(battle.actors()[1].side, Side::Party);
}

fn request(actor: u8) -> BattleInput {
    action_request(actor, ActionKey(0), actor).into()
}

fn started(frame: &BattleFrame) -> ActionId {
    frame
        .started_actions(ActorId(0))
        .next()
        .expect("first actor starts an action")
}

#[test]
fn direct_requests_require_owned_roots_before_any_batch_payment_or_execution() {
    let mut prepared = prepared(vec![actor(Side::Party), actor(Side::Enemy)], 1).with_entry();
    Arc::make_mut(&mut prepared.resources.actions.entries[0]).tp_cost = 28;
    let mut battle = prepared.finish().unwrap();
    let mut input = request(0);
    input.actions.extend(request(1).actions);
    let error = battle.step(input).unwrap_err();
    assert!(error.to_string().contains("not assigned to actor 1"));
    for actor in &battle.actors {
        assert_eq!((actor.hp, actor.tp), (50, 40));
    }
    assert_eq!(battle.actors.len(), 2);
    assert_eq!(battle.random_state(), 1);
    assert!(!battle.is_diagnostic());
    assert!(battle.idle().unwrap().actions.is_empty());
    for _ in 1..crate::prepare::ENTRY_PAN_UPDATES {
        let frame = battle.step(request(0)).unwrap();
        assert!(frame.actions.is_empty());
        assert_eq!(frame.actors[0].tp, 40);
    }
    assert_eq!(battle.phase(), crate::BattlePhase::Entry);

    let frame = battle.step(request(0)).unwrap();
    assert_eq!(frame.actors[0].tp, 12);
    assert_eq!(frame.actors[0].hp, 50);
    assert_eq!(frame.actors[1].hp, 50);
    assert_eq!(frame.started_actions(ActorId(0)).count(), 1);
}

#[test]
fn insufficient_tp_and_busy_admission_do_not_repeat_costs() {
    let mut actors = vec![actor(Side::Party); 2];
    actors[1].tp = 27;
    let mut p = prepared(actors, 5);
    Arc::make_mut(&mut p.resources.actions.entries[0]).tp_cost = 28;
    assign_action(&mut p, 1, crate::ActionKey(0));
    let mut battle = p.finish().unwrap();
    let mut input = request(0);
    input.actions.extend(request(0).actions);
    input.actions.extend(request(1).actions);
    let frame = battle.step(input).unwrap();
    assert_eq!(
        &frame.cues[1..],
        &[
            Cue::Rejected {
                actor: ActorId(0),
                reason: Rejection::Busy
            },
            Cue::Rejected {
                actor: ActorId(1),
                reason: Rejection::InsufficientTp
            },
        ]
    );
    assert_eq!((battle.actors()[0].tp, battle.actors()[1].tp), (12, 27));
}

#[test]
fn native_sounds_follow_action_pauses_and_interruption_without_consuming_rng() {
    let mut prepared = prepared(vec![actor(Side::Party)], 10);
    let sound = Sound::Cue(60);
    prepared.attack_mut(0).events = [0, 2, 4]
        .map(|at| (at, AttackEvent::sound(Some(sound))))
        .into();
    let mut battle = prepared.finish().unwrap();
    let random = battle.random.state();
    let first = battle.play(Start(0, 0, 0)).unwrap();
    let id = started(&first);
    let sound_at = |position| Cue::Sound {
        actor: ActorId(0),
        sound,
        position,
        priority: 1,
    };
    assert!(first.cues.contains(&sound_at([0.; 3])));
    assert!(battle.play(Pause).unwrap().cues.is_empty());
    battle.actors[0].hit_stop = 2;
    battle
        .trace(std::iter::repeat_n((Tick, 0), 3), |_, frame| {
            frame.cues.len()
        })
        .unwrap();
    battle.actors[0].position = [9., 0., 4.];
    assert_eq!(battle.idle().unwrap().cues, [sound_at([9., 0., 4.])]);
    assert_eq!(battle.random.state(), random);
    let interrupt = (Interrupt(id), vec![Cue::Interrupted { action: id }]);
    battle
        .trace(
            std::iter::once(interrupt).chain(std::iter::repeat_n((Tick, vec![]), 5)),
            |_, frame| frame.cues.clone(),
        )
        .unwrap();
}

#[test]
fn boosted_recovery_reports_full_amount_without_signed_narrowing() {
    let mut recipient = actor(Side::Party);
    recipient.equipment.max_hp = 100_000;
    recipient.hp = 50_000;
    recipient.equipment.recovery.boost = true;
    let mut battle = prepare_actors(vec![recipient], 1).finish().unwrap();
    let mut cues = vec![];
    battle.recover(ActorId(0), 40, true, &mut cues).unwrap();
    assert!(matches!(
        cues.as_slice(),
        [Cue::Recovered {
            nominal: 48_000,
            applied: 48_000,
            ..
        }]
    ));
    assert_eq!(battle.actors()[0].hp, 98_000);
}

#[test]
fn recognition_keeps_stepping_until_the_owner_finishes_once() {
    let mut enemy = actor(Side::Enemy);
    enemy.hp = 0;
    let mut battle = prepared(vec![actor(Side::Party), enemy], 8)
        .finish()
        .unwrap();
    let frame = battle.step(request(0)).unwrap();
    assert_eq!(frame.recognized_result, Some(BattleResult::Victory));
    assert!(frame.outcome.is_none());
    assert!(battle.idle().is_ok());
    let frame = battle.finish_result().unwrap();
    assert_eq!(frame.outcome.unwrap().result, BattleResult::Victory);
    assert!(frame.actions.is_empty());
    assert!(battle.finish_result().is_err());
    assert!(battle.idle().is_err());
}

#[test]
fn invalid_external_input_is_atomic_and_does_not_fault_the_running_battle() {
    let mut battle = prepared(vec![actor(Side::Party)], 3).finish().unwrap();
    let mut input = request(0);
    input
        .actions
        .push(action_request(0, crate::ActionKey(1234), 0));
    assert!(battle.step(input).is_err());
    assert_eq!(battle.actors()[0].tp, 40);
    assert_eq!(battle.idle().unwrap().update, 1);
}

#[test]
fn petrified_actors_cannot_begin_an_action_or_pay_its_cost() {
    let mut caster = actor(Side::Party);
    caster.availability = crate::ActorAvailability::Petrified;
    let mut battle = prepared(
        // A living ally keeps this an admission test rather than all-party defeat.
        vec![caster, actor(Side::Party), actor(Side::Enemy)],
        1,
    )
    .finish()
    .unwrap();
    assert_eq!(
        battle.step(request(0)).unwrap().cues,
        [Cue::Rejected {
            actor: ActorId(0),
            reason: Rejection::Petrified
        }]
    );
    assert_eq!((battle.actors()[0].hp, battle.actors()[0].tp), (50, 40));
}

fn projectile_battle(
    actors: Vec<Actor>,
    owner: usize,
    end_at: u16,
    projectile: ProjectileDefinition,
    at: u16,
) -> Battle {
    let mut prepared = prepare_actors(actors, 1);
    let mut action = action(end_at);
    attack_mut(&mut action).events = vec![(at, AttackEvent::Projectile(Arc::new(projectile)))];
    let key = prepared.resources.actions.insert(action);
    assign_action(&mut prepared, owner, key);
    prepared.finish().unwrap()
}

#[test]
fn prepared_attack_pays_once_and_owns_only_unreleased_projectiles() {
    let prepare = |wave| {
        let mut owner = actor(Side::Party);
        owner.equipment.normal_guard = true;
        let attack = PreparedAttack {
            chain_at: Some(5),
            recovery: 2,
            events: vec![
                (0, AttackEvent::Notice { duration: 10 }),
                (3, AttackEvent::Projectile(Arc::new(wave))),
            ],
            ..attack(6)
        };
        let mut prepared = prepared_action(vec![owner], ActionDefinition::attack(attack, 4));
        prepared.resources.actor_setup[0].techniques[0].catalogue = TechniqueId(100);
        prepared
    };
    let mut wave = projectile_definition();
    wave.birth = None;
    wave.velocity[0] = f32::NAN;
    assert!(prepare(wave.clone()).finish().is_err());
    wave.velocity[0] = 0.;

    // Cancel before release, interrupt a released wave, then finish normally.
    for interrupt_at in [Some(1), Some(5), None] {
        let mut battle = prepare(wave.clone()).finish().unwrap();
        let first = battle.step(request(0)).unwrap();
        let id = started(&first);
        assert_eq!(first.actors[0].tp, 36);
        assert_ne!(
            first.actors[0].reaction.protection.mode,
            ProtectionMode::Armor
        );
        assert_cue!(
            first.cues,
            Cue::Notice {
                action: ActionKey(0),
                ..
            }
        );
        let age = battle.action_age(id);
        assert!(battle.step_paused().unwrap().projectiles.is_empty());
        assert_eq!(battle.action_age(id), age);
        let mut emissions = 0;
        let mut recovered = false;
        let mut completed = false;
        for tick in 1..12 {
            let step = if interrupt_at == Some(tick) {
                Interrupt(id)
            } else {
                Tick
            };
            let frame = battle.play(step).unwrap();
            emissions += frame.count_cues(
                |cue| matches!(cue, Cue::ProjectileStarted { action, .. } if *action == id),
            );
            completed |= frame.cues.contains(&Cue::Completed { action: id });
            recovered |= frame.actors[0].activity == Activity::Recovering;
            if interrupt_at == Some(5) && tick >= 5 {
                assert_eq!(
                    frame.projectiles.len(),
                    1,
                    "released wave survives its owner action"
                );
            }
            assert_eq!(frame.actors[0].tp, 36);
        }
        assert_eq!(emissions, usize::from(interrupt_at != Some(1)));
        assert_eq!(completed, interrupt_at.is_none());
        assert_eq!(recovered, interrupt_at.is_none());
        assert_eq!(battle.action_age(id), None);
        assert_eq!(battle.activity(ActorId(0)), Activity::Idle);
    }
}

fn clash_battle(
    party: ProjectileDefinition,
    enemy: ProjectileDefinition,
    enemy_position: [f32; 3],
) -> Battle {
    let mut actors = vec![actor(Side::Enemy), actor(Side::Party)];
    actors[0].position = enemy_position;
    let mut battle = prepare_actors(actors, 1).finish().unwrap();
    for (projectile, owner, target) in [
        (party, ActorId(1), ActorId(0)),
        (enemy, ActorId(0), ActorId(1)),
    ] {
        battle
            .emit(
                Arc::new(projectile),
                ActionId(1),
                owner,
                target,
                battle.actors[owner.index()].position,
            )
            .unwrap();
    }
    battle.idle().unwrap();
    battle
}

fn clashes(frame: &BattleFrame) -> Vec<(ProjectileId, ProjectileId, [f32; 3])> {
    frame
        .cues
        .iter()
        .filter_map(|c| match c {
            Cue::ProjectileClashed {
                projectile,
                other: ContactSource::Projectile(other),
                position,
            } => Some((*projectile, *other, *position)),
            _ => None,
        })
        .collect()
}

#[test]
fn opposing_projectiles_disarm_together_before_actor_hits() {
    for (party_clashes, enemy_clashes, artwork) in [
        (true, false, false),
        (false, true, false),
        (true, true, true),
    ] {
        let mut party = contact_projectile(party_clashes, true);
        let mut enemy = contact_projectile(enemy_clashes, false);
        party.lifetime = Some(4);
        enemy.lifetime = Some(4);
        if artwork {
            party.effects.clash = Some(EffectAppearance {
                resource: ResourceId(19),
                member: 11,
            });
            enemy.effects.clash = party.effects.clash;
        }
        let mut battle = clash_battle(party, enemy, [0.; 3]);
        for actor in &mut battle.actors {
            actor.body.collider = Some(crate::Collider::sphere(1.));
        }
        let frame = battle.idle().unwrap();
        assert_eq!(clashes(&frame).len(), 1);

        assert_eq!(battle.random_state(), 1);
        assert!(hits(&frame).is_empty());
        assert!(
            frame
                .projectiles
                .iter()
                .all(|p| p.disarmed && !p.contact_active)
        );
        assert!(
            battle
                .projectiles
                .values()
                .all(|p| !p.can_hit(ActorId(0)) && !p.can_hit(ActorId(1)))
        );
        let paused = battle.step_paused().unwrap();
        assert_eq!(paused.projectiles, frame.projectiles);
        for _ in 0..6 {
            let frame = battle.idle().unwrap();
            assert!(clashes(&frame).is_empty() && hits(&frame).is_empty());
        }
        assert!(battle.projectiles.is_empty());
        assert!(battle.actors.iter().all(|actor| actor.hp == 50));
    }
}

#[test]
fn clashes_require_overlapping_volumes_and_active_contact_windows() {
    for (height, enabled) in [(8., true), (12., true), (8., false)] {
        let mut party = contact_projectile(enabled, true);
        party.effects.clash = Some(EffectAppearance {
            resource: ResourceId(19),
            member: 11,
        });
        party.contact.as_mut().unwrap().offset = [0., height, 0.];
        let mut enemy = contact_projectile(false, true);
        enemy.active = Some([2, 3]);
        let mut battle = clash_battle(party, enemy, [0.; 3]);
        let hits = usize::from(enabled && height < 10.);
        battle
            .trace([(Tick, 0), (Tick, hits)], |_, frame| clashes(frame).len())
            .unwrap();
    }
}

#[test]
fn all_projectile_contacts_remain_eligible_after_many_newer_submissions() {
    let mut battle = prepare_actors(vec![actor(Side::Party), actor(Side::Enemy)], 1)
        .finish()
        .unwrap();
    let party = Arc::new(contact_projectile(false, true));
    let enemy = Arc::new(contact_projectile(true, true));
    // The last submitted contact overlaps after forty newer contacts miss.
    for x in std::iter::once(0.).chain(std::iter::repeat_n(100., 40)) {
        battle
            .emit(
                party.clone(),
                ActionId(1),
                ActorId(0),
                ActorId(1),
                [x, 0., 0.],
            )
            .unwrap();
    }
    battle
        .emit(enemy, ActionId(2), ActorId(1), ActorId(0), [0.; 3])
        .unwrap();
    let frame = battle.play(Wait(2)).unwrap();
    assert_eq!(
        clashes(&frame),
        [(ProjectileId(42), ProjectileId(1), [0.; 3])]
    );
}

#[test]
fn invalid_contact_parameters_fail_preparation_and_overflow_faults_the_battle() {
    let valid = contact_projectile(true, true);
    for value in [f32::NAN, f32::INFINITY, -1.] {
        let mut definition = valid.clone();
        definition.contact.as_mut().unwrap().radius = value;
        assert!(definition.validate().is_err());
    }
    let mut party = valid;
    party.contact.as_mut().unwrap().radius_growth = f32::MAX;
    let mut battle = clash_battle(party, contact_projectile(false, true), [0.; 3]);
    assert_eq!(
        battle.idle().unwrap_err().to_string(),
        "projectile contact growth overflow"
    );
    assert!(battle.idle().is_err());
}

#[test]
fn projectile_hits_first_eligible_actor_and_can_hit_another_target_before_retiring() {
    let mut actors = vec![
        actor(Side::Party),
        actor(Side::Enemy),
        actor(Side::Party),
        actor(Side::Enemy),
    ];
    actors[0].body.scale = 2.;
    for actor in &mut actors[1..] {
        actor.body = Body {
            scale: 0.5,
            collider: Some(Collider::sphere(2.)),
            ..Default::default()
        };
    }
    let mut projectile = contact_projectile(false, false);
    projectile.contact.as_mut().unwrap().shape = HitShape::Box;
    projectile.contact.as_mut().unwrap().height = 1.;
    projectile.active = Some([1, 2]);
    let mut battle = projectile_battle(actors, 0, 0, projectile, 0);
    let first = battle.step(request(0)).unwrap();
    assert!(hits(&first).is_empty());
    let frame = battle.idle().unwrap();
    assert_eq!(hits(&frame), [(ProjectileId(1), ActorId(1))]);
    assert_eq!(frame.actors[1].hp, 49);
    assert_eq!(frame.actors[3].hp, 50);
    let paused = battle.step_paused().unwrap();
    assert!(hits(&paused).is_empty());
    assert_eq!(paused.update, frame.update);
    battle.actors[1].body.collider = None;
    let frame = battle.idle().unwrap();
    assert_eq!(hits(&frame), [(ProjectileId(1), ActorId(3))]);
    assert_eq!(frame.actors[3].hp, 49);
    assert!(hits(&battle.idle().unwrap()).is_empty());
}

#[test]
fn contact_height_grows_before_the_actor_geometry_phase() {
    let mut party = contact_projectile(false, true);
    let contact = party.contact.as_mut().unwrap();
    contact.shape = HitShape::Cylinder;
    contact.height = 0.;
    contact.height_growth = 1.;
    let mut battle = clash_battle(party, contact_projectile(false, true), [20., 0., 0.]);
    battle.actors[0].position = [0., 2., 0.];
    battle.actors[0].body.collider = Some(crate::Collider::sphere(0.));
    let frame = battle.idle().unwrap();
    assert_eq!(hits(&frame), [(ProjectileId(1), ActorId(0))]);
}

fn hits(frame: &BattleFrame) -> Vec<(ProjectileId, ActorId)> {
    frame
        .cues
        .iter()
        .filter_map(|cue| match cue {
            Cue::Hit {
                source: ContactSource::Projectile(projectile),
                actor,
                ..
            } => Some((*projectile, *actor)),
            _ => None,
        })
        .collect()
}

fn firing_battle(actors: Vec<Actor>, projectile: ProjectileDefinition) -> Battle {
    let prepared = prepared(actors, 30);

    let mut battle = prepared.finish().unwrap();
    battle.start(request(0).actions[0], &mut vec![]).unwrap();
    battle
        .emit(
            Arc::new(projectile),
            ActionId(1),
            ActorId(0),
            ActorId(1),
            battle.actors[0].position,
        )
        .unwrap();
    battle.idle().unwrap();
    battle
}

#[test]
fn projectile_cooldowns_and_repeat_limits_bound_hits_and_hold_during_pause() {
    for timed in [false, true] {
        let mut projectile = contact_projectile(false, true);
        let contact = projectile.contact.as_mut().unwrap();
        contact.cooldown = 3;
        contact.repeat_limit = 2;
        let mut battle = firing_battle(
            vec![actor(Side::Party), actor_with_collider(Side::Enemy, 1.)],
            projectile,
        );
        assert_eq!(hits(&battle.idle().unwrap()).len(), 1);
        let random = battle.random_state();
        if timed {
            battle.request_timed_hold(4, None);
        }
        let hold = if timed { Tick } else { Pause };
        let count_hits = |_: &Battle, frame: &BattleFrame| hits(frame).len();
        battle
            .trace(std::iter::repeat_n((hold, 0), 4), count_hits)
            .unwrap();
        assert_eq!(battle.random_state(), random);
        battle
            .trace(
                (2..=10).map(|age| (Tick, usize::from(age == 4))),
                count_hits,
            )
            .unwrap();
        assert_eq!(battle.actors[1].hp, 48);
    }
}

#[test]
fn dead_and_petrified_targets_are_skipped() {
    let mut dead = actor_with_collider(Side::Enemy, 1.);
    dead.hp = 0;
    let mut stone = actor_with_collider(Side::Enemy, 1.);
    stone.availability = crate::ActorAvailability::Petrified;
    let mut battle = firing_battle(
        vec![
            actor(Side::Party),
            dead,
            stone,
            actor_with_collider(Side::Enemy, 1.),
        ],
        contact_projectile(false, true),
    );
    let only_live_target = vec![(ProjectileId(1), ActorId(3))];
    battle
        .trace([(Tick, only_live_target), (Tick, vec![])], |_, frame| {
            hits(frame)
        })
        .unwrap();
}

#[test]
fn results_interrupt_a_martial_sequence_between_projectile_releases() -> anyhow::Result<()> {
    let projectile = Arc::new(projectile_definition());
    let mut setup = prepared(
        vec![actor(Side::Party), actor_with_collider(Side::Enemy, 1.)],
        60,
    );
    setup.attack_mut(0).events = vec![
        (1, AttackEvent::Projectile(projectile.clone())),
        (3, AttackEvent::Projectile(projectile)),
    ];
    let mut battle = setup.finish()?;
    let action = started(&battle.step(request(0))?);
    battle.enter_death(ActorId(1), &mut Vec::new());
    assert_eq!(battle.recognize_result(), Some(BattleResult::Victory));
    battle.begin_transition(crate::TransitionKind::FadeOut, [255; 3], 255)?;
    let white = battle.idle()?;
    assert_eq!(white.projectiles.len(), 1);
    assert!(!battle.advance_victory_fade()?);
    assert_eq!(battle.transition().unwrap().alpha, 255);
    assert_eq!(battle.phase(), crate::BattlePhase::Ending);

    battle.idle()?;
    assert!(battle.advance_victory_fade()?);
    assert_eq!(
        battle.retire_combat()?,
        [Cue::Interrupted { action }, Cue::CombatRetired]
    );
    assert!(battle.snapshot().victory_results_active);
    let next = battle.idle()?;
    assert!(next.actions.is_empty() && next.projectiles.is_empty());
    assert!(!next.has_cue(|cue| matches!(cue, Cue::ProjectileStarted { .. })));
    assert!(battle.reset_result_actor(ActorId(0))?.is_empty());
    assert!(battle.retire_combat().is_err());
    Ok(())
}

#[test]
fn death_cancels_pending_attack_events_before_their_next_emission_and_delivers_one_outcome() {
    let mut projectile = contact_projectile(false, true);
    projectile.contact.as_mut().unwrap().hit.power = Power::Fixed(100);
    let mut battle = projectile_battle(
        vec![actor(Side::Party), actor_with_collider(Side::Enemy, 1.)],
        1,
        30,
        projectile.clone(),
        3,
    );
    battle.step(request(1)).unwrap();
    battle
        .emit(
            Arc::new(projectile),
            ActionId(77),
            ActorId(0),
            ActorId(1),
            [0.; 3],
        )
        .unwrap();
    battle.idle().unwrap();
    let frame = battle.idle().unwrap();
    assert_eq!(hits(&frame), [(ProjectileId(1), ActorId(1))]);
    assert!(frame.cues.contains(&Cue::Interrupted {
        action: ActionId(1)
    }));
    assert!(!frame.has_cue(|c| matches!(c, Cue::ProjectileStarted { .. })));
    assert!(frame.outcome.is_none());
    assert_eq!(frame.recognized_result, None);
    let frame = battle.idle().unwrap();
    assert_eq!(frame.recognized_result, Some(BattleResult::Victory));
    assert!(frame.outcome.is_none());
    battle.retire_combat().unwrap();
    let frame = battle.finish_result().unwrap();
    let outcome = frame.outcome.unwrap();
    assert_eq!(outcome.result, BattleResult::Victory);
    assert_eq!(battle.actors()[1].hp, 0);
    assert!(battle.owns_outcome(&outcome));
    assert!(frame.actions.is_empty() && frame.projectiles.is_empty());
    assert!(battle.idle().is_err());
}

#[test]
fn surviving_projectile_inherits_the_live_owners_element_at_contact() {
    for (element, expected) in [
        (HitElement::Inherited, Affinity::Absorb),
        (HitElement::Neutral, Affinity::Normal),
        (HitElement::Element(Element::Lightning), Affinity::Weak),
    ] {
        let mut owner = actor(Side::Party);
        owner.equipment.base_element = Some(Element::Fire);
        let mut target = actor_with_collider(Side::Enemy, 1.);
        target.equipment.affinities[Element::Fire as usize + 1] = Affinity::Immune;
        target.equipment.affinities[Element::Water as usize + 1] = Affinity::Absorb;
        target.equipment.affinities[Element::Lightning as usize + 1] = Affinity::Weak;
        let mut projectile = contact_projectile(false, true);
        projectile.contact.as_mut().unwrap().hit.element = element;
        let mut battle = firing_battle(vec![owner, target], projectile);
        battle.actors[0].elements.enchantment = Some(Element::Water);
        let frame = battle.step_interrupt(ActionId(1)).unwrap();
        let result = frame.hits_on(ActorId(1)).next().expect("target hit");
        assert_eq!(result.affinity, expected);
        assert_eq!(result.hp_change > 0, expected == Affinity::Absorb);
    }
}

#[test]
fn guard_uses_post_acceleration_velocity_and_preserves_ordinary_projectile_retirement() {
    for (acceleration, expected_guard, hp) in [
        (
            0.3,
            GuardResult::Blocked {
                first: true,
                special: false,
            },
            45,
        ),
        (0.4, GuardResult::Broken, 30),
    ] {
        let mut target = actor_with_collider(Side::Enemy, 1.);
        target.guard = Guard {
            active: true,
            break_pressure: 10,
            reduction: 75,
            ..Default::default()
        };
        let mut projectile = contact_projectile(false, false);
        projectile.acceleration = [0., 0., acceleration];
        let hit = &mut projectile.contact.as_mut().unwrap().hit;
        hit.power = Power::Fixed(20);
        hit.guard.pressure = 1;
        let mut battle = firing_battle(vec![actor(Side::Party), target], projectile);
        let paused = battle.step_paused().unwrap();
        assert_eq!(
            (paused.actors[1].hp, paused.actors[1].guard.pressure),
            (50, 0)
        );
        assert_eq!(battle.random_state(), 1);
        let frame = battle.idle().unwrap();
        let result = frame.hits_on(ActorId(1)).next().expect("target hit");
        assert_eq!(result.guard, expected_guard);
        assert_eq!(frame.actors[1].hp, hp);
        assert!(!frame.projectiles[0].disarmed);
        // A guard result does not itself deflect/disarm an ordinary projectile.
        let frame = battle.idle().unwrap();
        assert_eq!(frame.projectiles.len(), 1);
        assert!(frame.projectiles[0].contact_active);
        assert!(!frame.projectiles[0].disarmed);
        assert!(hits(&frame).is_empty());
        assert!(battle.idle().unwrap().projectiles.is_empty());
    }
}

#[test]
fn contact_ex_equipment_rebuild_is_repeatable_and_preserves_live_hurt() {
    let mut current = actor(Side::Party);
    current.reaction.combo_hits = 11;
    current.equipment.normal_combo_limit = 4;
    let prepared = prepare_actors(vec![current], 1);
    let mut battle = prepared.finish().unwrap();
    battle.begin_hurt(ActorId(0), 42, &mut vec![]);
    let random = battle.random_state();
    for enabled in [true, true, false, true] {
        let before = battle.actors[0].clone();
        let mut replacement = actor(Side::Party);
        replacement.equipment.contact = ContactTraits {
            technique_balance: -100,
            endure: enabled,
            hard_hit: enabled,
            air_brake: enabled,
            prolong: enabled,
        };
        replacement.equipment.normal_combo_limit = if enabled { 4 } else { 3 };
        let mut expected = before;
        expected.equipment.contact = replacement.equipment.contact;
        expected.equipment.normal_combo_limit = replacement.equipment.normal_combo_limit;
        equip(&mut battle, ActorId(0), replacement).unwrap();
        assert_eq!(battle.actors[0], expected);
        assert_eq!(battle.random_state(), random);
    }
}

fn replacement(actor: ActorId, new: Actor) -> EquipmentReplacement {
    EquipmentReplacement {
        actor,
        attributes: new.equipment,
        conditions: new.conditions,
        equipment: None,
    }
}

/// Build the equipment-only transaction used by component fixtures.
pub(crate) fn equip(battle: &mut Battle, actor: ActorId, new: Actor) -> anyhow::Result<()> {
    battle.replace_equipment_batch(vec![replacement(actor, new)])
}
