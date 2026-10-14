use super::*;
use crate::{
    ActionDefinition, ActionKey, Activity, ActorAvailability, Control, Cue, RecoveryBenefit, Side,
};
use crate::{PreparedSpell, SpellOrigin::Caster, tests::scenario::Step::Tick};
use std::sync::Arc;

const ENEMY: ActorId = ActorId(1);
const PLAYER: ActorId = ActorId(0);

fn choice(index: usize, weight: u8) -> EnemyChoice {
    EnemyChoice {
        weight,
        return_to_formation: true,
        guard_chance: 20,
        approach_range: 80.,
        ..crate::tests::enemy_choice(ActionKey(index))
    }
}

fn encounter(
    choices: Vec<EnemyChoice>,
    enemies: usize,
    party: usize,
    difficulty: Difficulty,
) -> PreparedBattle {
    let actions: Vec<_> = choices
        .iter()
        .map(|row| ActionDefinition::attack(crate::tests::attack(30), row.tp))
        .collect();
    let mut decision = crate::tests::enemy_decision(choices);
    decision.difficulty = difficulty;
    let member = (Side::Party, Control::Manual, [0.; 2]);
    let opponents =
        (0..enemies).map(|i| (Side::Enemy, Control::Enemy, [500. + i as f32 * 100., 0.]));
    let lineup = std::iter::once(member)
        .chain(opponents)
        .chain((1..party).map(|_| member));
    let mut prepared = crate::tests::scenario::formation(7, None, lineup);
    prepared.resources.actions = actions.into();
    for setup in &mut prepared.resources.actor_setup[1..1 + enemies] {
        setup.enemy_decision = Some(decision.clone());
    }
    prepared
}

fn prepared(choices: Vec<EnemyChoice>, enemies: usize) -> PreparedBattle {
    encounter(choices, enemies, 1, Difficulty::Normal)
}

fn battle(choices: Vec<EnemyChoice>) -> Result<Battle> {
    prepared(choices, 1).finish()
}

fn two_opponents(choices: Vec<EnemyChoice>) -> Result<Battle> {
    encounter(choices, 1, 2, Difficulty::Normal).finish()
}

impl Battle {
    fn open_scene(
        &mut self,
        actor: ActorId,
        target: ActorId,
        spell: PreparedSpell,
    ) -> Result<crate::ActionId> {
        let scene = self.release_volley(
            Arc::new(spell),
            actor,
            target,
            crate::SpellSlot::Primary,
            None,
            &mut Vec::new(),
        )?;
        Ok(scene.expect("primary spell slot available"))
    }

    fn choices_at(&mut self, rows: impl IntoIterator<Item = (f32, usize)>) -> Result<()> {
        self.check_steps(rows, |battle, &x| {
            battle.actors[ENEMY.index()].position[0] = x;
            Ok(battle.choose_enemy_action(ENEMY)?.expect("enemy choice").0)
        })
    }

    #[track_caller]
    fn expect_choice(&mut self, owner: ActorId, expected: Option<usize>) -> Result<()> {
        let actual = self.choose_enemy_action(owner)?;
        assert_eq!(actual, expected.map(EnemyChoiceId), "enemy {owner:?}");
        Ok(())
    }
}

#[test]
fn allied_recipient_is_distinct_from_the_opponent_used_for_approach() -> Result<()> {
    let heal = crate::tests::heal(30);
    for (policy, target_allies, recipient, benefit, chained) in [
        (TargetPolicy::LowestHp, true, ActorId(2), Some(heal), false),
        (TargetPolicy::SelfTarget, false, ENEMY, Some(heal), false),
        (
            TargetPolicy::NearestIncapacitated,
            true,
            ActorId(2),
            Some(RecoveryBenefit::Resurrect { percent: 30 }),
            false,
        ),
        (TargetPolicy::SelfTarget, true, ENEMY, None, false),
        (TargetPolicy::LowestHp, true, ActorId(2), None, false),
        (TargetPolicy::LowestHp, true, ActorId(2), None, true),
    ] {
        let mut row = choice(0, 1);
        row.target_allies = target_allies;
        row.target_policy = Some(policy);
        let mut prepared = if chained {
            let mut opener = choice(1, 1);
            opener.chain_group = 1;
            opener.followup_chance = 100;
            row.chain_group = 2;
            row.requirements.followup_only = true;
            let mut prepared = prepared(vec![row, opener], 2);
            prepared.attack_mut(1).chain_at = Some(2);
            prepared
        } else {
            prepared(vec![row], 2)
        };
        let mut action = crate::tests::cast(1, 0);
        let cast = crate::tests::cast_mut(&mut action);
        cast.recovery = 1;
        let release = Arc::make_mut(&mut cast.release);
        if benefit.is_some() {
            cast.aim = crate::TechniqueTarget::Ally;
            release.projectiles.clear();
        }
        // An offensive spell can also heal an ally. Its primary aim stays
        // on the opponent even though the row selected a support recipient.
        release.recovery.push(crate::tests::recovery(
            1,
            crate::RecoveryTargets::Target,
            benefit.unwrap_or(crate::tests::heal(20)),
        ));
        prepared.resources.actions.entries[0] = Arc::new(action);
        prepared.resources.actor_setup[2].enemy_decision = None;
        let mut battle = prepared.finish()?;
        battle.actors[1].position = [30., 0., 0.];
        battle.actors[2].hp = 1;
        if policy == TargetPolicy::NearestIncapacitated {
            battle.expect_choice(ENEMY, None)?;
            battle.actors[2].hp = 0;
            battle.actors[2].availability = ActorAvailability::Dead;
        }
        battle.runtime[1].target = ENEMY;
        battle.advance_enemy_ai(ENEMY, &mut Vec::new())?;
        assert_eq!(battle.target(ENEMY), Some(PLAYER));
        let initial_hp = battle.actors[recipient.index()].hp;
        battle.idle_until(40, |battle, _| {
            battle.volleys.values().any(|volley| volley.actor == ENEMY)
        })?;
        let volley = battle
            .volleys
            .values()
            .find(|volley| volley.actor == ENEMY)
            .unwrap();
        assert_eq!(
            volley.target,
            if benefit.is_some() { recipient } else { PLAYER }
        );
        assert_eq!(battle.runtime[1].support_target, recipient);
        if benefit.is_none() {
            // Changing the next order cannot redirect an already released heal.
            battle.runtime[1].support_target = ENEMY;
            crate::tests::step_idle(&mut battle, 2)?;
            assert_eq!(battle.actors[recipient.index()].hp, initial_hp + 20);
        }
    }
    Ok(())
}

#[test]
fn enemy_approach_releases_at_the_authored_upper_distance() -> Result<()> {
    let approach = |minimum, maximum| EnemyChoice {
        approach_minimum: minimum,
        approach_range: maximum,
        ..choice(0, 1)
    };
    for (minimum, maximum, valid) in [
        (200., 150., true),
        (500., 500., true),
        (4000., 0., true),
        (0., 0., true),
        (-1., 100., false),
        (0., -1., false),
        (f32::NAN, 1., false),
        (0., f32::INFINITY, false),
    ] {
        assert_eq!(
            battle(vec![approach(minimum, maximum)]).is_ok(),
            valid,
            "{minimum}..{maximum}"
        );
    }
    for minimum in [4000., 0.] {
        let mut row = approach(minimum, 0.);
        // Lightning Blade requires 22 TP but Kratos only pays 8.
        row.tp = 22;
        let mut prepared = prepared(vec![row], 1);
        Arc::make_mut(&mut prepared.resources.actions.entries[0]).tp_cost = 8;
        let mut battle = prepared.finish()?;
        battle.actors[1].tp = 21;
        battle.expect_choice(ENEMY, None)?;
        battle.actors[1].tp = 22;
        battle.actors[1].movement.turning_disabled = true;
        battle.actors[1].heading = 30.;
        let position = battle.actors[1].position;
        let tp = battle.actors[1].tp;
        battle.advance_enemy_ai(ENEMY, &mut Vec::new())?;
        assert!(battle.approach_within_range(ENEMY.index()));
        // Selection remains pending for its first visit, even without turning.
        let visits = [
            (Tick, (Activity::Approaching, tp, 0)),
            (Tick, (Activity::Action, tp - 8, 1)),
        ];
        battle.trace(visits, |battle, frame| {
            let enemy = &battle.actors[1];
            assert_eq!((enemy.position, enemy.heading), (position, 30.));
            (
                battle.activity(ENEMY),
                enemy.tp,
                frame.started_actions(ENEMY).count(),
            )
        })?;
    }
    let mut row = choice(0, 1);
    row.approach_range = 200.;
    let mut battle = battle(vec![row])?;
    let radii = battle.actors[0].body_radius() + battle.actors[1].body_radius();
    battle.actors[1].position[0] = radii + 201.;
    battle.actors[1].heading = -90.;
    battle.actors[1].movement.direction = [-1., 0., 0.];
    battle.advance_enemy_ai(ENEMY, &mut Vec::new())?;
    assert!(!battle.approach_within_range(ENEMY.index()));

    battle.idle_until(300, |_, frame| {
        frame.started_actions(ENEMY).next().is_some()
    })?;
    assert!(battle.body_gap(ENEMY, PLAYER) <= 200.);
    assert_eq!(battle.activity(ENEMY), Activity::Action);
    Ok(())
}

#[test]
fn approach_alignment_survives_action_entry() -> Result<()> {
    let mut battle = battle(vec![choice(0, 1)])?;
    let enemy = &mut battle.actors[1];
    enemy.position = [30., 0., 0.];
    enemy.heading = 0.;
    enemy.movement.direction = [0., 0., 1.];
    battle.advance_enemy_ai(ENEMY, &mut Vec::new())?;
    battle.idle_until(8, |battle, _| battle.activity(ENEMY) == Activity::Action)?;
    assert_eq!(battle.activity(ENEMY), Activity::Action);
    assert_eq!(battle.actors[1].movement.direction, [-1., 0., 0.]);
    assert!((battle.actors[1].heading + 90.).abs() < 0.001);
    battle.idle()?;
    assert!((battle.actors[1].heading + 90.).abs() < 0.001);
    for (physical_arte, casting) in [(false, false), (true, false), (false, true)] {
        let mut row = choice(0, 1);
        row.physical_arte = physical_arte;
        let mut prepared = prepared(vec![row], 1);
        if casting {
            prepared.resources.actions.entries[0] = Arc::new(crate::tests::cast(60, 0));
        }
        let mut subject = prepared.finish()?;
        subject.actors[1].heading = -90.;
        subject.actors[1].movement.direction = [-1., 0., 0.];
        subject.advance_enemy_ai(ENEMY, &mut Vec::new())?;
        let mut admitted = false;
        for _ in 0..300 {
            let position = subject.actors[1].position[0];
            let forward = subject.actors[1].movement.forward;
            subject.idle()?;
            if matches!(
                subject.activity(ENEMY),
                Activity::Action | Activity::Casting { .. }
            ) {
                assert!(forward > 0.);
                let expected = if physical_arte || casting {
                    position - forward
                } else {
                    position
                };
                assert_eq!(subject.actors[1].position[0], expected);
                admitted = true;
                break;
            }
        }
        assert!(admitted);
    }
    Ok(())
}

#[test]
fn enemy_profile_overrides_preserve_explicit_cast_times_and_survive_healing() -> Result<()> {
    let mut prepared = prepared(vec![choice(0, 1)], 1);
    // Botta's Ground Dasher has its own duration, independent of his profile.
    let mut action = crate::tests::cast(150, 0);
    let cast = crate::tests::cast_mut(&mut action);
    cast.profile_ticks = 60;
    cast.spell_ticks = 260;
    prepared.resources.actions.entries[0] = Arc::new(action);
    prepared.actors[1].equipment.max_hp = 4200;
    prepared.actors[1].hp = 1092;
    let decision = prepared.resources.enemy_mut(1);
    decision.difficulty = Difficulty::Hard;
    decision.cast_override = Some(resonance_content::battle_action::EnemyCastOverride {
        minimum_difficulty: 1,
        allies_remaining: 1,
        base_ticks: 0,
    });
    decision.walk_override = Some(resonance_content::battle_action::EnemyWalkOverride {
        hp_percent: 25,
        speed: 2.83,
        motion_alias: (1, 45),
    });
    let mut battle = prepared.finish()?;
    battle.advance_enemy_ai(ENEMY, &mut Vec::new())?;
    battle.actors[1].movement.forward = 2.;
    assert!(battle.runtime[1].task().approach().is_some());

    // Integer HP percent crosses 26 → 25 at 1091. The next update
    // starts accelerating and healing preserves the higher walk limit.
    battle.check_steps(
        [
            (None, 2.),
            (Some(1091), 2.),
            (None, 2.5),
            (None, 2.83),
            (Some(4200), 2.83),
        ],
        |battle, &hp| {
            if let Some(hp) = hp {
                battle.actors[1].hp = hp;
            }
            battle.idle()?;
            assert_eq!(battle.runtime[1].enemy_cast_base_ticks, Some(0));
            Ok(battle.actors[1].movement.forward)
        },
    )?;
    assert!(battle.runtime[1].task().approach().is_some());
    // Over Limit still halves the live profile base, which is now zero.
    battle.actors[1].overlimit = crate::OverLimit::active(100)?;
    battle.actors[1].position = [30., 0., 0.];
    battle.idle_until(40, |battle, _| battle.casting_remaining(ENEMY).is_some())?;
    assert_eq!(battle.casting_remaining(ENEMY), Some(150));
    Ok(())
}

#[test]
fn enemy_followup_attempts_once_and_starts_the_next_group_on_the_next_update() -> Result<()> {
    for (chance, group, disabled, chains, hasted) in [
        (100, 2, false, true, false),
        (100, 2, false, true, true),
        (0, 2, false, false, false),
        (100, 1, false, false, false),
        (100, 3, false, false, false),
        (100, 2, true, false, false),
    ] {
        let mut first = choice(0, 1);
        first.chain_group = 1;
        first.followup_chance = chance;
        first.requirements.priority = true;
        let mut next = choice(1, 1);
        next.chain_group = group;
        let mut prepared = prepared(vec![first, next], 1);
        if disabled {
            prepared
                .resources
                .enemy_mut(1)
                .disabled_choices
                .push(EnemyChoiceId(1));
        }
        prepared.actors[1].movement.turning_disabled = true;
        // Recorded handoff: action time 40 + blend 4 + two held visits.
        let (checkpoint, handoff) = if hasted {
            prepared.actors[1].haste = crate::ActionRate::new(100, 1);
            (1, 1)
        } else {
            (44, 47)
        };
        for (index, definition) in prepared.resources.actions.entries.iter_mut().enumerate() {
            Arc::make_mut(definition).execution =
                crate::ActionExecution::Attack(crate::PreparedAttack {
                    chain_at: (index == 0).then_some(checkpoint),
                    recovery: 30,
                    events: vec![(0, crate::AttackEvent::Armor(if index == 0 { 1 } else { 7 }))],
                    ..crate::PreparedAttack::new(49)
                });
        }
        let mut battle = prepared.finish()?;
        battle.start_admitted_action(
            crate::tests::action_request(1, ActionKey(0), 0),
            &mut Vec::new(),
        )?;
        for tick in 1..=handoff {
            if tick == 20 {
                battle.actors[1].hit_stop = 2;
            }
            if chains && tick == handoff {
                let mut blocked = battle.clone();
                let scene = blocked.allocate_action_id()?;
                blocked.begin_action_scene(scene, PLAYER, 30);
                let rng = blocked.random_state();
                blocked.idle()?;
                assert_eq!(blocked.random_state(), rng);
                assert_eq!(blocked.runtime[1].enemy_choice, Some(EnemyChoiceId(0)));
                assert_eq!(blocked.actors[1].attack_power, 100);
                assert!(blocked.runtime[1].task().action().is_some());
            }
            let frame = battle.idle()?;
            let started = frame.has_cue(|cue| {
                matches!(
                    cue,
                    Cue::Started {
                        definition: Some(ActionKey(1)),
                        ..
                    }
                )
            });
            assert_eq!(
                started,
                chains && tick == handoff,
                "chance={chance}, group={group}, tick={tick}"
            );
        }
        assert_eq!(battle.actors[1].reaction.armor.threshold, 1);
        assert_eq!(battle.actors[1].attack_power, if chains { 85 } else { 100 });
        // A failed roll or missing group never retries the consumed window.
        battle.prepared.enemy_mut(1).choices[0].followup_chance = 100;
        let frame = battle.idle()?;
        crate::tests::assert_cue!(not frame.cues, Cue::Started { .. });
        assert_eq!(
            battle.actors[1].reaction.armor.threshold,
            if chains { 7 } else { 1 }
        );
        assert_eq!(battle.activity(ENEMY), Activity::Action);
    }
    Ok(())
}

#[test]
fn guarding_targets_and_followup_only_actions_gate_ordinary_selection() -> Result<()> {
    let mut counter = choice(0, 1);
    counter.requirements.priority = true;
    counter.requirements.target_guarding = true;
    let mut followup = choice(1, 255);
    followup.requirements.priority = true;
    followup.requirements.followup_only = true;
    let mut battle = two_opponents(vec![counter, followup, choice(2, 1)])?;
    battle.expect_choice(ENEMY, Some(2))?;
    battle.actors[0].guard.active = true;
    battle.expect_choice(ENEMY, Some(0))?;
    // The former target still guards, but the new nearest opponent is idle.
    battle.actors[2].position[0] = 400.;
    battle.expect_choice(ENEMY, Some(2))?;
    assert_eq!(battle.target(ENEMY), Some(ActorId(2)));
    Ok(())
}

#[test]
fn spread_probes_each_row_before_weighting_and_retargets_after_selection() -> Result<()> {
    let mut rows: Vec<_> = (0..4).map(|i| choice(i, 1)).collect();
    for row in &mut rows {
        row.target_policy = Some(TargetPolicy::Spread);
    }
    rows[0].range = [0, 100];
    rows[2].requirements.target_guarding = true;
    let mut battle = two_opponents(rows)?;
    battle.actors[0].guard.active = true;
    battle.set_decision_target(ENEMY, PLAYER)?;
    // Row 0 is out of range and row 2 probes the idle opponent. Draw
    // five selects the second eligible row, then draw six selects its target.
    battle.random = crate::Random::new(40);
    let mut expected = battle.random;
    for _ in 0..6 {
        expected.next_u16();
    }
    battle.expect_choice(ENEMY, Some(3))?;
    assert_eq!(battle.target(ENEMY), Some(ActorId(2)));
    assert_eq!(battle.random, expected);
    Ok(())
}

#[test]
fn hit_followups_exclude_blocks_and_armor_and_reset_on_next_action() -> Result<()> {
    use crate::{GuardResult as G, HitProtection as P};
    let mut next = choice(1, 1);
    next.requirements.followup_only = true;
    next.requirements.followup_requires_hit = true;
    let mut battle = battle(vec![choice(0, 1), next])?;
    let blocked = G::Blocked {
        first: true,
        special: false,
    };
    for (guard, protection, hp_change, defeated, eligible) in [
        (G::None, P::None, -1, false, true),
        (blocked, P::None, -1, false, false),
        (G::None, P::Armored, -1, false, false),
        (G::None, P::None, 1, false, false),
        (G::None, P::Armored, -1, true, true),
    ] {
        battle.record_enemy_action(ENEMY, ActionKey(0));
        battle.record_enemy_contact(
            ENEMY,
            crate::HitResult {
                hp_change,
                guard,
                protection,
                ..crate::damage::damage_result(1)
            },
            defeated,
        );
        let roster = battle.target_roster();
        let hit = battle.runtime[1].enemy_effective_hit;
        let mut check =
            |mode| battle.enemy_choice_eligibility(ENEMY, EnemyChoiceId(1), mode, &roster);
        assert_eq!(
            check(ChoiceMode::Followup { hit })? == ChoiceEligibility::Eligible,
            eligible
        );
        assert!(check(ChoiceMode::Opening)? == ChoiceEligibility::Unavailable);
        battle.record_enemy_action(ENEMY, ActionKey(1));
        assert!(!battle.runtime[1].enemy_effective_hit);
    }
    Ok(())
}

#[test]
fn enemy_count_limit_opens_after_allies_are_defeated() -> Result<()> {
    let mut limited = choice(0, 1);
    limited.requirements.priority = true;
    limited.requirements.max_enemies = Some(2);
    let mut battle = prepared(vec![limited, choice(1, 1)], 3).finish()?;
    battle.check_steps(
        [
            ((2, None), 1),
            ((2, Some(3)), 0),
            ((1, None), 1),
            ((1, Some(2)), 0),
        ],
        |battle, &(limit, defeated)| {
            if let Some(index) = defeated {
                battle.actors[index as usize].availability = ActorAvailability::Dead;
            }
            battle.prepared.enemy_mut(1).choices[0]
                .requirements
                .max_enemies = Some(limit);
            Ok(battle.choose_enemy_action(ENEMY)?.unwrap().0)
        },
    )?;
    let owner = battle.prepared.enemy_mut(1);
    owner.enemy_id = EnemyId(70_000);
    owner.choices[0].requirements.max_enemies = None;
    owner.choices[0].requirements.predicates =
        vec![resonance_content::battle_action::EnemyPredicate::AllyAbsent(70_000)];
    battle.prepared.enemy_mut(2).enemy_id = EnemyId(70_000);
    battle.actors[2].availability = ActorAvailability::Active;
    battle.expect_choice(ENEMY, Some(1))?;
    battle.actors[2].availability = ActorAvailability::Dead;
    battle.expect_choice(ENEMY, Some(0))?;
    Ok(())
}

#[test]
fn living_departure_keeps_weighted_admission_and_excludes_only_departing_rewards() -> Result<()> {
    use resonance_content::battle_action::EnemyPredicate;
    let mut departure = choice(1, 100);
    departure.requirements.predicates = vec![EnemyPredicate::AllyAbsent(30)];
    let mut prepared = prepared(vec![choice(0, 100), departure], 3);
    Arc::make_mut(&mut prepared.resources.actions.entries[1]).execution =
        crate::ActionExecution::LeaveArena;
    for (index, setup) in prepared
        .resources
        .actor_setup
        .iter_mut()
        .enumerate()
        .skip(1)
    {
        let decision = setup.enemy_decision.as_mut().unwrap();
        decision.enemy_id = if index == 3 { EnemyId(30) } else { EnemyId(31) };
        decision.walk_speed = 1.8;
        decision.turn_ticks = 20;
        decision.choices[1].approach_range = 0.;
        prepared.actors[index].hp = prepared.actors[index].equipment.max_hp;
    }
    prepared.actors[1].position = [897., 0., 0.];
    prepared.actors[2].position = [870., 0., 0.];
    prepared.actors[3].position = [1000., 0., 0.];
    let mut battle = prepared.with_arena_boundary().finish()?;
    battle.expect_choice(ENEMY, Some(0))?;
    battle.actors[3].hp = 0;
    battle.actors[3].availability = ActorAvailability::Dead;
    let mut selected = std::collections::BTreeSet::new();
    for _ in 0..32 {
        selected.insert(battle.choose_enemy_action(ENEMY)?.unwrap());
    }
    assert_eq!(selected, [EnemyChoiceId(0), EnemyChoiceId(1)].into());

    // Select departures for this lifecycle check; the weighted competition above stays intact.
    for owner in [ENEMY, ActorId(2)] {
        battle.prepared.enemy_mut(owner.index()).choices[0].weight = 0;
        battle.advance_enemy_ai(owner, &mut Vec::new())?;
        assert_eq!(battle.activity(owner), Activity::Escaping);
        assert_eq!(battle.actors[owner.index()].movement.forward, 0.);
    }
    battle.trace([(Tick, 897.), (Tick, 897.5)], |battle, _| {
        battle.actors[1].position[0]
    })?;
    assert_eq!(battle.actors[1].heading, 18.);
    battle.trace(
        [
            (Tick, ActorAvailability::Active),
            (Tick, ActorAvailability::Absent),
        ],
        |b, _| b.actors[1].availability,
    )?;
    assert!(battle.actors[2].available());
    assert_eq!(battle.recognize_result(), None);
    assert!(!battle.ledger.reward_eligible(ENEMY));
    assert!(battle.ledger.reward_eligible(ActorId(2)));

    battle.idle_until(20, |battle, _| !battle.actors[2].available())?;
    assert_eq!(battle.actors[2].availability, ActorAvailability::Absent);
    assert_eq!(
        battle.recognize_result(),
        Some(crate::BattleResult::Victory)
    );
    assert!(battle.ledger.reward_eligible(ActorId(3)));
    for owner in [ENEMY, ActorId(2)] {
        let actor = &battle.actors[owner.index()];
        assert_eq!(actor.hp, actor.equipment.max_hp);
        assert!(!battle.ledger.reward_eligible(owner));
    }
    Ok(())
}

#[test]
fn enemy_finisher_rechecks_overlimit_and_waits_for_an_opening_spell() -> Result<()> {
    let action = ActionKey(1);
    let request = crate::tests::action_request(ENEMY.0, action, 0);
    let mut finisher = choice(action.0, 1);
    finisher.requirements.priority = true;
    finisher.requirements.overlimit_finisher = true;
    let mut battle = battle(vec![choice(0, 1), finisher])?;
    battle.expect_choice(ENEMY, Some(0))?;
    battle.actors[1].overlimit = crate::OverLimit::active(100)?;
    battle.expect_choice(ENEMY, Some(1))?;
    battle.end_overlimit(ENEMY)?;
    assert_eq!(
        battle.action_rejection(request)?,
        Some(crate::Rejection::Unavailable)
    );
    battle.actors[1].overlimit = crate::OverLimit::active(100)?;

    let mut spell = PreparedSpell::new(Caster, 8);
    spell.transition_ticks = 3;
    spell.reservation = Some(resonance_content::battle_scene::SpellReservation {
        party_protection: 2,
        release_at: 1,
    });
    battle.open_scene(PLAYER, ENEMY, spell)?;
    // Actors resume one visit before the opening volley claims the scene.
    crate::tests::step_idle(&mut battle, 4)?;
    assert!(battle.command_admission_allowed());
    assert_eq!(battle.scene_owners().next(), None);
    battle.expect_choice(ENEMY, Some(0))?;
    let frame = battle.step(request.into())?;
    assert!(frame.cues.contains(&Cue::Rejected {
        actor: ENEMY,
        reason: crate::Rejection::Unavailable,
    }));
    assert!(battle.actors[1].overlimit.is_active());
    assert_eq!(battle.scene_owners().next(), Some(PLAYER));
    crate::tests::step_idle(&mut battle, 2)?;
    battle.expect_choice(ENEMY, Some(1))?;
    battle.runtime[1].enemy_choice = Some(EnemyChoiceId(0));
    battle.step(request.into())?;
    assert_eq!(
        battle.runtime[1].last_executed_enemy_row,
        Some(EnemyChoiceId(1))
    );
    assert!(!battle.actors[1].overlimit.is_active());
    Ok(())
}

#[test]
fn ambiguous_direct_action_requires_an_explicit_enemy_choice() -> Result<()> {
    let request = crate::tests::action_request(1, ActionKey(0), 0);
    let mut finisher = choice(request.action.0, 1);
    finisher.requirements.overlimit_finisher = true;
    let mut initial = battle(vec![choice(request.action.0, 1), finisher])?;
    initial.actors[1].overlimit = crate::OverLimit::active(100)?;
    initial.runtime[1].enemy_choice = None;
    assert_eq!(
        initial.action_rejection(request)?,
        Some(crate::Rejection::Unavailable)
    );
    for row in 0..2 {
        let mut selected = initial.clone();
        selected.runtime[1].enemy_choice = Some(EnemyChoiceId(row));
        selected.step(request.into())?;
        assert_eq!(
            selected.runtime[1].last_executed_enemy_row,
            Some(EnemyChoiceId(row))
        );
        assert_eq!(selected.actors[1].overlimit.is_active(), row == 0);
    }
    Ok(())
}

#[test]
fn rear_finisher_remembers_the_executed_row_after_overlimit_refills() -> Result<()> {
    let enemy = ActorId(3);
    let mut finisher = choice(1, 1);
    finisher.requirements.once_per_battle = true;
    finisher.requirements.overlimit_finisher = true;
    let mut setup = prepared(vec![choice(0, 1), finisher], 3);
    setup.resources.enemy_mut(3).back_row = vec![(EnemyChoiceId(1), 100)];
    let mut battle = setup.finish()?;
    battle.record_enemy_action(enemy, ActionKey(0));
    battle.actors[3].overlimit = crate::OverLimit::active(100)?;
    battle.expect_choice(enemy, Some(1))?;
    assert!(battle.record_enemy_action(enemy, ActionKey(1)));
    battle.end_overlimit(enemy)?;
    battle.actors[3].overlimit = crate::OverLimit::active(100)?;
    battle.expect_choice(enemy, None)?;
    Ok(())
}

#[test]
fn once_per_battle_is_consumed_on_start_and_survives_interruption() -> Result<()> {
    let mut first = choice(0, 1);
    first.requirements.priority = true;
    first.requirements.once_per_battle = true;
    let mut battle = battle(vec![first, choice(1, 1)])?;
    battle.advance_enemy_ai(ENEMY, &mut Vec::new())?;
    assert_eq!(battle.activity(ENEMY), Activity::Approaching);
    battle.cancel_approach(1);
    battle.expect_choice(ENEMY, Some(0))?;
    battle.start_admitted_action(
        crate::tests::action_request(1, ActionKey(0), 0),
        &mut Vec::new(),
    )?;
    battle.interrupt_actor(ENEMY, &mut Vec::new());
    battle.expect_choice(ENEMY, Some(1))?;
    Ok(())
}

#[test]
fn expanded_choice_tables_keep_wide_weights_and_validate_back_row_indices() -> Result<()> {
    let mut candidate = prepared((0..300).map(|index| choice(index, 255)).collect(), 3);
    candidate.resources.enemy_mut(3).back_row = (0..5)
        .map(|row| (EnemyChoiceId(row), if row == 4 { 255 } else { 0 }))
        .collect();
    let mut battle = candidate.finish()?;
    for _ in 0..16 {
        assert!(
            battle
                .choose_enemy_action(ENEMY)?
                .is_some_and(|index| index.0 < 300)
        );
    }
    battle.expect_choice(ActorId(3), Some(4))?;
    battle
        .prepared
        .enemy_mut(3)
        .disabled_choices
        .push(EnemyChoiceId(4));
    battle.expect_choice(ActorId(3), None)?;
    // A disabled rear action still contributes to the cumulative threshold.
    battle
        .prepared
        .enemy_mut(3)
        .back_row
        .push((EnemyChoiceId(5), 0));
    let mut expected = battle.random;
    expected.next_u16();
    battle.expect_choice(ActorId(3), Some(5))?;
    assert_eq!(battle.random, expected);
    let mut invalid = prepared(vec![choice(0, 1)], 1);
    invalid.resources.enemy_mut(1).back_row = vec![(EnemyChoiceId(1), 1)];
    assert!(invalid.finish().is_err());
    Ok(())
}

#[test]
fn enemy_range_choices_use_current_geometry_at_entry_and_after_movement() -> Result<()> {
    let mut nearby = choice(0, 1);
    nearby.range = [0, 100];
    let mut distant = choice(1, 1);
    distant.range = [101, 1000];
    let mut battle = battle(vec![nearby, distant])?;
    assert_eq!(
        battle.runtime[1].enemy_choice,
        Some(EnemyChoiceId(1)),
        "entry uses the real initial gap"
    );
    battle.choices_at([(50., 0), (500., 1), (1400., 0)])
}

#[test]
fn basic_attack_fallback_moves_into_range_and_respects_requirements() -> Result<()> {
    let mut basic = choice(0, 1);
    basic.range = [0, 100];
    basic.tp = 1;
    let mut battle = battle(vec![basic])?;
    battle.actors[1].tp = 0;
    battle.expect_choice(ENEMY, None)?;
    battle.actors[1].tp = 1;
    battle
        .prepared
        .enemy_mut(1)
        .disabled_choices
        .push(EnemyChoiceId(0));
    battle.expect_choice(ENEMY, None)?;
    battle.prepared.enemy_mut(1).disabled_choices.clear();
    battle.advance_enemy_ai(ENEMY, &mut vec![])?;
    assert_eq!(battle.activity(ENEMY), Activity::Approaching);
    battle.idle_until(400, |_, frame| {
        frame.actions.iter().any(|(_, actor, _)| *actor == ENEMY)
    })?;
    assert!(battle.body_gap(ENEMY, PLAYER) <= 100.);
    Ok(())
}

#[test]
fn combined_formations_scale_engagement_without_restricting_nearby_enemies() -> Result<()> {
    for (difficulty, party_count, allowance) in [
        (Difficulty::Normal, 1, 2),
        (Difficulty::Normal, 2, 3),
        (Difficulty::Normal, 4, 3),
        (Difficulty::Hard, 4, 3),
        (Difficulty::Mania, 4, 8),
    ] {
        for formations in 1..=3 {
            let mut battle = encounter(vec![choice(0, 1)], 25, party_count, difficulty)
                .with_formation_count(formations)?
                .finish()?;
            if party_count == 2 {
                battle.actors[26].availability = ActorAvailability::Dead;
                battle.actors[26].hp = 0;
            }
            let active = allowance * formations;
            for index in 1..=25 {
                assert_eq!(
                    battle.choose_enemy_action(ActorId(index))?,
                    (usize::from(index) <= active).then_some(EnemyChoiceId(0)),
                    "difficulty={difficulty:?}, party={party_count}, formations={formations}, actor={index}"
                );
            }
            // Keep the rear enemy behind all its allies while bringing a
            // party member exactly to the engagement boundary.
            let party = if party_count == 2 { 26 } else { 0 };
            battle.actors[party].position = [battle.actors[25].position[0], 0., 300.];
            battle.expect_choice(ActorId(25), Some(0))?;
        }
    }
    Ok(())
}

#[test]
fn waiting_enemy_completes_a_taunt_without_artwork_or_party_rewards() -> Result<()> {
    let mut battle = prepared(vec![choice(0, 1)], 3).finish()?;
    battle.prepared.unison_available = true;
    battle.idle()?;
    assert_eq!(battle.activity(ActorId(3)), Activity::Taunting);
    battle.idle_until(120, |battle, _| battle.actor_command_ready(ActorId(3)))?;
    assert!(battle.actor_command_ready(ActorId(3)));
    assert_eq!(battle.unison_gauge(), 0);
    Ok(())
}

#[test]
fn weighted_choices_exclude_unaffordable_and_unmet_requirements() -> Result<()> {
    let mut costly = choice(0, 100);
    costly.tp = 40;
    let mut hard = choice(1, 100);
    hard.requirements.difficulty = 2..=2;
    let mut battle = battle(vec![costly, hard, choice(2, 1)])?;
    battle.actors[1].tp = 0;
    for _ in 0..10 {
        battle.expect_choice(ENEMY, Some(2))?;
    }
    assert_eq!(battle.runtime[1].enemy_choice, Some(EnemyChoiceId(2)));
    assert_eq!(battle.actors[1].guard.enemy_chance, 20);
    assert_eq!(battle.target(ENEMY), Some(PLAYER));
    assert_eq!(battle.actors[1].movement.target_direction, [-1., 0., 0.]);
    // A row can omit a separate TP requirement while its shared arte still costs TP.
    battle.prepared.enemy_mut(1).choices[0].tp = 0;
    battle.expect_choice(ENEMY, Some(2))?;
    battle.actors[0].availability = ActorAvailability::Dead;
    battle.expect_choice(ENEMY, None)?;
    assert_eq!(battle.runtime[1].enemy_choice, None);
    Ok(())
}

#[test]
fn priority_requires_eligibility_and_no_eligible_choice_waits() -> Result<()> {
    let mut priority = choice(0, 1);
    priority.requirements.priority = true;
    priority.requirements.hp_percent = Some(25);
    let mut battle = battle(vec![priority, choice(1, 1)])?;
    battle.expect_choice(ENEMY, Some(1))?;
    battle.actors[1].hp = 1;
    battle.expect_choice(ENEMY, Some(0))?;
    battle
        .prepared
        .enemy_mut(1)
        .disabled_choices
        .push(EnemyChoiceId(0));
    battle.expect_choice(ENEMY, Some(1))?;
    battle.actors[1].tp = 0;
    let prepared = &mut battle.prepared;
    for row in &mut prepared.enemy_mut(1).choices {
        row.tp = 1;
    }
    battle.expect_choice(ENEMY, None)?;
    Ok(())
}

#[test]
fn nonrepeat_tracks_executed_rows_and_shared_predicates_observe_live_roster() -> Result<()> {
    use resonance_content::battle_action::EnemyPredicate;
    let mut primary = choice(0, 1);
    primary.requirements.priority = true;
    primary.requirements.predicates = vec![
        EnemyPredicate::DoNotRepeat,
        EnemyPredicate::OriginDistance {
            minimum: Some(500),
            maximum: Some(600),
        },
        EnemyPredicate::OpponentCount {
            minimum: Some(1),
            maximum: Some(1),
        },
    ];
    let mut battle = battle(vec![primary, choice(1, 1)])?;
    // Reconsidering an approach does not consume the repeat restriction.
    battle.expect_choice(ENEMY, Some(0))?;
    battle.expect_choice(ENEMY, Some(0))?;
    battle.record_enemy_action(ENEMY, ActionKey(0));
    battle.expect_choice(ENEMY, Some(1))?;
    battle.record_enemy_action(ENEMY, ActionKey(1));
    battle.choices_at([(600., 0), (601., 1), (499., 1)])?;
    battle.actors[1].position[0] = 500.;
    battle.actors[0].availability = ActorAvailability::Dead;
    battle.expect_choice(ENEMY, None)?;
    Ok(())
}

#[test]
fn ally_and_scene_requirements_follow_live_participants_and_released_scene_lifetimes() -> Result<()>
{
    use resonance_content::battle_action::EnemyPredicate;
    let mut primary = choice(0, 1);
    primary.requirements.priority = true;
    primary.requirements.predicates = vec![
        EnemyPredicate::AlliesAtLeast(2),
        EnemyPredicate::SceneAvailable,
    ];
    let mut battle = prepared(vec![primary, choice(1, 1)], 2).finish()?;
    battle.expect_choice(ENEMY, Some(0))?;
    battle.actors[2].availability = ActorAvailability::Absent;
    battle.expect_choice(ENEMY, Some(1))?;
    battle.actors[2].availability = ActorAvailability::Active;
    let released = battle.open_scene(ActorId(2), PLAYER, PreparedSpell::new(Caster, 3))?;
    battle.expect_choice(ENEMY, Some(0))?;
    // Allocation lasts through the complete scene, beyond its transition.
    let volley = battle.volleys.get_mut(&released).unwrap();
    Arc::make_mut(&mut volley.definition).transition_ticks = 1;
    volley.age = 2;
    battle.expect_choice(ENEMY, Some(1))?;
    battle.prepared.enemy_mut(1).choices[0]
        .requirements
        .predicates[0] = EnemyPredicate::AlliesAtLeast(1);
    battle.actors[2].availability = ActorAvailability::Dead;
    // A caster's death does not dispose its already released scene.
    battle.expect_choice(ENEMY, Some(1))?;
    battle.volleys.remove(&released);
    battle.expect_choice(ENEMY, Some(0))?;
    let mut opposite_scene = PreparedSpell::new(Caster, 3);
    opposite_scene.transition_ticks = 1;
    battle.open_scene(PLAYER, ENEMY, opposite_scene)?;
    battle.expect_choice(ENEMY, Some(0))?;
    Ok(())
}
