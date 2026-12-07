use super::*;
use crate::tests::scenario::Step::Wait;
use crate::tests::{assert_cue, cast, cast_mut, heal, recovery};
use crate::{
    ActionDefinition, ActionKey, Activity, ActorAvailability, Control, Cue, RecoveryBenefit, Side,
};
use crate::{OverLimit, Rejection};
use crate::{PreparedSpell, SpellOrigin::Caster, tests::scenario::Step::Tick};
use resonance_content::{battle_action::EnemyPredicate::*, observe, scenarios};
use std::sync::Arc;

const ENEMY: ActorId = ActorId(1);
const PLAYER: ActorId = ActorId(0);
const REAR: ActorId = ActorId(3);
const FIRST: EnemyChoiceId = EnemyChoiceId(0);
const SECOND: EnemyChoiceId = EnemyChoiceId(1);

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

fn priority(enemies: usize, configure: impl FnOnce(&mut EnemyRequirements<u32>)) -> Result<Battle> {
    let mut first = choice(0, 1);
    first.requirements.priority = true;
    configure(&mut first.requirements);
    prepared(vec![first, choice(1, 1)], enemies).finish()
}

impl Battle {
    fn choose(&mut self) -> Result<Option<EnemyChoiceId>> {
        self.choose_enemy_action(ENEMY)
    }

    fn advance_enemy(&mut self) -> Result<()> {
        self.advance_enemy_ai(ENEMY, &mut Vec::new())
    }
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
            battle.actors[ENEMY].position[0] = x;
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

fn allied_spell(
    policy: TargetPolicy,
    allies: bool,
    benefit: Option<RecoveryBenefit>,
    chained: bool,
) -> Result<Battle> {
    let mut row = choice(0, 1);
    row.target_allies = allies;
    row.target_policy = Some(policy);
    let mut p = if chained {
        let mut opener = choice(1, 1);
        opener.chain_group = 1;
        opener.followup_chance = 100;
        row.chain_group = 2;
        row.requirements.followup_only = true;
        let mut p = prepared(vec![row, opener], 2);
        p.attack_mut(1).chain_at = Some(2);
        p
    } else {
        prepared(vec![row], 2)
    };
    let mut action = cast(1, 0);
    let cast = cast_mut(&mut action);
    cast.recovery = 1;
    let release = Arc::make_mut(&mut cast.release);
    if benefit.is_some() {
        cast.aim = crate::TechniqueTarget::Ally;
        release.projectiles.clear();
    }
    // A damaging spell still heals the support recipient chosen by its row.
    release.recovery.push(recovery(
        1,
        crate::RecoveryTargets::Target,
        benefit.unwrap_or(heal(20)),
    ));
    *p.action_mut(0) = action;
    p.resources.actor_setup[2].enemy_decision = None;
    p.finish()
}

const ALLY: ActorId = ActorId(2);
use TargetPolicy::{LowestHp, NearestIncapacitated, SelfTarget};

scenarios! {
    allied_recipient_is_distinct_from_the_opponent_used_for_approach(
        b = allied_spell(policy, allies, benefit, chained)?;
        (policy, allies, recipient, benefit, chained) in [
            (LowestHp, true, ALLY, Some(heal(30)), false),
            (SelfTarget, false, ENEMY, Some(heal(30)), false),
            (NearestIncapacitated, true, ALLY, Some(RecoveryBenefit::Resurrect { percent: 30 }), false),
            (SelfTarget, true, ENEMY, None, false),
            (LowestHp, true, ALLY, None, false),
            (LowestHp, true, ALLY, None, true),
        ]
    ) {
        {
            b.actors[ENEMY].position = [30., 0., 0.];
            b.actors[ALLY].hp = 1;
            if policy == NearestIncapacitated {
                b.expect_choice(ENEMY, None)?;
                b.actors[ALLY].hp = 0;
                b.actors[ALLY].availability = ActorAvailability::Dead;
            }
            b.runtime[ENEMY].target = ENEMY;
            b.advance_enemy()?;
        } => [b.target(ENEMY) => Some(PLAYER)];
        {
            let hp = b.actors[recipient].hp;
            let target = |b: &Battle| b.volleys.values().find(|v| v.actor == ENEMY).map(|v| v.target);
            b.idle_until(40, |b, _| target(b).is_some())?;
        } => [
            target(b) => Some(if benefit.is_some() { recipient } else { PLAYER }),
            b.runtime[ENEMY].support_target => recipient,
        ];
        {
            if benefit.is_some() { continue; }
            // Changing the next order cannot redirect an already released heal.
            b.runtime[ENEMY].support_target = ENEMY;
            b.play(Wait(2))?;
        } => [b.actors[recipient].hp => hp + 20];
    }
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
        prepared.action_mut(0).tp_cost = 8;
        let mut battle = prepared.finish()?;
        battle.actors[ENEMY].tp = 21;
        battle.expect_choice(ENEMY, None)?;
        battle.actors[ENEMY].tp = 22;
        battle.actors[ENEMY].movement.turning_disabled = true;
        battle.actors[ENEMY].heading = 30.;
        let position = battle.actors[ENEMY].position;
        let tp = battle.actors[ENEMY].tp;
        battle.advance_enemy()?;
        assert!(battle.approach_within_range(ENEMY.index()));
        // Selection remains pending for its first visit, even without turning.
        let visits = [
            (Tick, (Activity::Approaching, tp, 0)),
            (Tick, (Activity::Action, tp - 8, 1)),
        ];
        battle.trace(visits, |battle, frame| {
            let enemy = &battle.actors[ENEMY];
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
    let radii = battle.actors[PLAYER].body_radius() + battle.actors[ENEMY].body_radius();
    battle.actors[ENEMY].position[0] = radii + 201.;
    battle.actors[ENEMY].heading = -90.;
    battle.actors[ENEMY].movement.direction = [-1., 0., 0.];
    battle.advance_enemy()?;
    assert!(!battle.approach_within_range(ENEMY.index()));

    battle.idle_until(300, |_, frame| {
        frame.started_actions(ENEMY).next().is_some()
    })?;
    observe!(battle.body_gap(ENEMY, PLAYER) <= 200., battle.activity(ENEMY) => Activity::Action);
    Ok(())
}

scenarios! {
    approach_alignment_survives_action_entry(b = battle(vec![choice(0, 1)])?) {
        {
            let enemy = &mut b.actors[ENEMY];
            enemy.position = [30., 0., 0.];
            enemy.heading = 0.;
            enemy.movement.direction = [0., 0., 1.];
            b.advance_enemy()?;
            b.until_activity(ENEMY, Activity::Action, 8)?;
        } => [
            b.activity(ENEMY) => Activity::Action,
            b.actors[ENEMY].movement.direction => [-1., 0., 0.],
            (b.actors[ENEMY].heading + 90.).abs() < 0.001,
        ];
        {
            b.idle()?;
            for (physical, casting) in [(false, false), (true, false), (false, true)] {
                let row = EnemyChoice { physical_arte: physical, ..choice(0, 1) };
                let mut p = prepared(vec![row], 1);
                if casting { *p.action_mut(0) = cast(60, 0); }
                let mut subject = p.finish()?;
                subject.actors[ENEMY].heading = -90.;
                subject.actors[ENEMY].movement.direction = [-1., 0., 0.];
                subject.advance_enemy()?;
                let mut x = 0.;
                let mut speed = 0.;
                subject.drive_until(300, |b, _| {
                    let a = &b.actors[ENEMY];
                    x = a.position[0];
                    speed = a.movement.forward;
                    Default::default()
                }, |b, _| matches!(b.activity(ENEMY), Activity::Action | Activity::Casting { .. }))?;
                assert!(speed > 0.);
                let expected = if physical || casting { x - speed } else { x };
                assert_eq!(subject.actors[ENEMY].position[0], expected);
            }
        } => [(b.actors[ENEMY].heading + 90.).abs() < 0.001];
    }
    enemy_profile_overrides_preserve_explicit_cast_times_and_survive_healing(
        @owned mut p = prepared(vec![choice(0, 1)], 1)
    ) {
        {
            use resonance_content::battle_action::{EnemyCastOverride, EnemyWalkOverride};
            // Botta's Ground Dasher has its own duration, independent of his profile.
            let mut action = cast(150, 0);
            let cast = cast_mut(&mut action);
            cast.profile_ticks = 60;
            cast.spell_ticks = 260;
            *p.action_mut(0) = action;
            p.actors[ENEMY].equipment.max_hp = 4200;
            p.actors[ENEMY].hp = 1092;
            let profile = p.resources.enemy_mut(1);
            profile.difficulty = Difficulty::Hard;
            profile.cast_override = Some(EnemyCastOverride {
                minimum_difficulty: 1, allies_remaining: 1, base_ticks: 0,
            });
            profile.walk_override = Some(EnemyWalkOverride {
                hp_percent: 25, speed: 2.83, motion_alias: (1, 45),
            });
            let mut b = p.finish()?;
            b.advance_enemy()?;
            b.actors[ENEMY].movement.forward = 2.;
        } => [b.runtime[ENEMY].task().approach().is_some()];
        {
            // HP crosses 26 → 25 percent at 1091. Acceleration starts next visit.
            let speeds = [(None, 2.), (Some(1091), 2.), (None, 2.5), (None, 2.83), (Some(4200), 2.83)];
            b.check_steps(speeds, |b, &hp| {
                if let Some(hp) = hp { b.actors[ENEMY].hp = hp; }
                b.idle()?;
                assert_eq!(b.runtime[ENEMY].enemy_cast_base_ticks, Some(0));
                Ok(b.actors[ENEMY].movement.forward)
            })?;
        } => [b.runtime[ENEMY].task().approach().is_some()];
        {
            // Over Limit halves the live profile base, which is now zero.
            b.actors[ENEMY].overlimit = OverLimit::active(100)?;
            b.actors[ENEMY].position = [30., 0., 0.];
            b.idle_until(40, |b, _| b.casting_remaining(ENEMY).is_some())?;
        } => [b.casting_remaining(ENEMY) => Some(150)];
    }
    enemy_followup_attempts_once_and_starts_the_next_group_on_the_next_update(
        @owned mut first = choice(0, 1);
        (chance, group, disabled, chains, hasted) in [
            (100, 2, false, true, false), (100, 2, false, true, true),
            (0, 2, false, false, false), (100, 1, false, false, false),
            (100, 3, false, false, false), (100, 2, true, false, false),
        ]
    ) {
        {
            first.chain_group = 1;
            first.followup_chance = chance;
            first.requirements.priority = true;
            let next = EnemyChoice { chain_group: group, ..choice(1, 1) };
            let mut p = prepared(vec![first, next], 1);
            if disabled { p.resources.enemy_mut(1).disabled_choices.push(SECOND); }
            p.actors[ENEMY].movement.turning_disabled = true;
            // Recorded handoff at action time 40 + blend 4 + two held visits.
            let (checkpoint, handoff) = if hasted {
                p.actors[ENEMY].haste = crate::ActionRate::new(100, 1);
                (1, 1)
            } else {
                (44, 47)
            };
            for (i, armor) in [1, 7].into_iter().enumerate() {
                *p.attack_mut(i) = crate::PreparedAttack {
                    chain_at: (i == 0).then_some(checkpoint), recovery: 30,
                    events: vec![(0, crate::AttackEvent::Armor(armor))],
                    ..crate::PreparedAttack::new(49)
                };
            }
            let mut b = p.finish()?;
            b.start_admitted_action(ENEMY.request(ActionKey(0), PLAYER), &mut vec![])?;
            for tick in 1..=handoff {
                if tick == 20 { b.actors[ENEMY].hit_stop = 2; }
                let expected = chains && tick == handoff;
                if expected {
                    let mut blocked = b.clone();
                    let scene = blocked.allocate_action_id()?;
                    blocked.begin_action_scene(scene, PLAYER, 30);
                    let rng = blocked.random_state();
                    blocked.idle()?;
                    observe!(
                        blocked.random_state() => rng, blocked.runtime[ENEMY].enemy_choice => Some(FIRST),
                        blocked.actors[ENEMY].attack_power => 100, blocked.actor_sequence(ENEMY).is_some()
                    );
                }
                let started = b.idle()?.has_cue(|cue| matches!(cue,
                    Cue::Started { definition: Some(ActionKey(1)), .. }
                ));
                assert_eq!(started, expected, "tick {tick}");
            }
        } => [
            b.actors[ENEMY].reaction.armor.threshold => 1,
            b.actors[ENEMY].attack_power => if chains { 85 } else { 100 },
        ];
        {
            // A failed roll or missing group never retries the consumed window.
            b.prepared.enemy_mut(1).choices[0].followup_chance = 100;
            let frame = b.idle()?;
            assert_cue!(not frame.cues, Cue::Started { .. });
        } => [
            b.actors[ENEMY].reaction.armor.threshold => if chains { 7 } else { 1 },
            b.activity(ENEMY) => Activity::Action,
        ];
    }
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
    battle.actors[PLAYER].guard.active = true;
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
    battle.actors[PLAYER].guard.active = true;
    battle.set_decision_target(ENEMY, PLAYER)?;
    // Row 0 is out of range and row 2 probes the idle opponent. Draw
    // five selects the second eligible row, then draw six selects its target.
    battle.random = crate::Random::new(40);
    let mut expected = battle.random;
    for _ in 0..6 {
        expected.next_u16();
    }
    battle.expect_choice(ENEMY, Some(3))?;
    observe!(battle.target(ENEMY) => Some(ActorId(2)), battle.random => expected);
    Ok(())
}

#[test]
fn hit_followups_exclude_blocks_and_armor_and_reset_on_next_action() -> Result<()> {
    use crate::{GuardResult as G, HitProtection as P};
    let mut next = choice(1, 1);
    next.requirements.followup_only = true;
    next.requirements.followup_requires_hit = true;
    let mut b = battle(vec![choice(0, 1), next])?;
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
        b.record_enemy_action(ENEMY, ActionKey(0));
        let result = crate::HitResult {
            hp_change,
            guard,
            protection,
            ..crate::damage::damage_result(1)
        };
        b.record_enemy_contact(ENEMY, result, defeated);
        let roster = b.target_roster();
        let hit = b.runtime[ENEMY].enemy_effective_hit;
        let pool = TargetPool::new(&roster, ENEMY)?;
        let mut check = |mode| {
            b.sample_decision(|b, r| {
                let profile = b.enemy_decision(ENEMY).unwrap();
                b.enemy_choice_eligibility(profile, pool, SECOND, mode, r)
            })
        };
        observe!(check(Followup { hit }) == Eligible => eligible, check(Opening) == Unavailable);
        b.record_enemy_action(ENEMY, ActionKey(1));
        assert!(!b.runtime[ENEMY].enemy_effective_hit);
    }
    Ok(())
}

scenarios! {
    enemy_count_limit_opens_after_allies_are_defeated(b = priority(3, |r| r.max_enemies = Some(2))?) {
        {
            let rows = [((2, None), 1), ((2, Some(REAR)), 0), ((1, None), 1), ((1, Some(ALLY)), 0)];
            b.check_steps(rows, |b, &(limit, defeated)| {
                if let Some(id) = defeated { b.actors[id].availability = ActorAvailability::Dead; }
                b.prepared.enemy_mut(1).choices[0].requirements.max_enemies = Some(limit);
                Ok(b.choose()?.unwrap().0)
            })?;
            let owner = b.prepared.enemy_mut(1);
            owner.enemy_id = EnemyId(70_000);
            owner.choices[0].requirements.max_enemies = None;
            owner.choices[0].requirements.predicates = vec![AllyAbsent(70_000)];
            b.prepared.enemy_mut(2).enemy_id = EnemyId(70_000);
            b.actors[ALLY].availability = ActorAvailability::Active;
        } => [b.choose()? => Some(SECOND)];
        { b.actors[ALLY].availability = ActorAvailability::Dead; } => [b.choose()? => Some(FIRST)];
    }
    living_departure_keeps_weighted_admission_and_excludes_only_departing_rewards(
        @owned mut departure = choice(1, 100)
    ) {
        {
            use ActorAvailability::{Absent, Active, Dead};
            departure.requirements.predicates = vec![AllyAbsent(30)];
            let mut p = prepared(vec![choice(0, 100), departure], 3);
            p.action_mut(1).execution = crate::ActionExecution::LeaveArena;
            for (actor, x) in [(ENEMY, 897.), (ALLY, 870.), (REAR, 1000.)] {
                let decision = p.resources.enemy_mut(actor.index());
                decision.enemy_id = EnemyId(if actor == REAR { 30 } else { 31 });
                decision.walk_speed = 1.8;
                decision.turn_ticks = 20;
                decision.choices[1].approach_range = 0.;
                p.actors[actor].hp = p.actors[actor].equipment.max_hp;
                p.actors[actor].position = [x, 0., 0.];
            }
            let mut b = p.with_arena_boundary().finish()?;
        } => [b.choose()? => Some(FIRST)];
        {
            b.actors[REAR].hp = 0;
            b.actors[REAR].availability = Dead;
            let mut selected = std::collections::BTreeSet::new();
            for _ in 0..32 { selected.insert(b.choose()?.unwrap()); }
        } => [selected => [FIRST, SECOND].into()];
        {
            // Force departure only after verifying the weighted competition.
            for owner in [ENEMY, ALLY] {
                b.prepared.enemy_mut(owner.index()).choices[0].weight = 0;
                b.advance_enemy_ai(owner, &mut Vec::new())?;
                assert_eq!(b.activity(owner), Activity::Escaping);
                assert_eq!(b.actors[owner].movement.forward, 0.);
            }
            b.trace([(Tick, 897.), (Tick, 897.5)], |b, _| b.actors[ENEMY].position[0])?;
        } => [b.actors[ENEMY].heading => 18.];
        {
            b.trace([(Tick, Active), (Tick, Absent)], |b, _| b.actors[ENEMY].availability)?;
        } => [
            b.actors[ALLY].available(), b.recognize_result() => None,
            !b.ledger.reward_eligible(ENEMY), b.ledger.reward_eligible(ALLY),
        ];
        {
            b.idle_until(20, |b, _| !b.actors[ALLY].available())?;
        } => [
            b.actors[ALLY].availability => Absent,
            b.recognize_result() => Some(crate::BattleResult::Victory),
            b.ledger.reward_eligible(REAR),
            [ENEMY, ALLY].into_iter().all(|id| {
                b.actors[id].hp == b.actors[id].equipment.max_hp && !b.ledger.reward_eligible(id)
            }),
        ];
    }
}

fn finisher(action: usize) -> EnemyChoice {
    let mut row = choice(action, 1);
    row.requirements.overlimit_finisher = true;
    row
}

fn priority_finisher() -> Result<Battle> {
    let mut row = finisher(1);
    row.requirements.priority = true;
    battle(vec![choice(0, 1), row])
}

fn rear_finisher() -> Result<Battle> {
    let mut row = finisher(1);
    row.requirements.once_per_battle = true;
    let mut setup = prepared(vec![choice(0, 1), row], 3);
    setup.resources.enemy_mut(3).back_row = vec![(SECOND, 100)];
    setup.finish()
}

crate::tests::scenario::commands! {
    enemy_finisher_rechecks_overlimit_and_waits_for_an_opening_spell(b = priority_finisher()?) {
        {
            let request = ENEMY.request(ActionKey(1), PLAYER);
            b.expect_choice(ENEMY, Some(0))?;
            b.actors[ENEMY].overlimit = OverLimit::active(100)?;
            b.expect_choice(ENEMY, Some(1))?;
            b.end_overlimit(ENEMY)?;
        } => [b.action_rejection(request)? => Some(Rejection::Unavailable)];
        {
            b.actors[ENEMY].overlimit = OverLimit::active(100)?;
            let mut spell = PreparedSpell::new(Caster, 8);
            spell.transition_ticks = 3;
            spell.reservation = Some(resonance_content::battle_scene::SpellReservation {
                party_protection: 2, release_at: 1,
            });
            b.open_scene(PLAYER, ENEMY, spell)?;
            // Actors resume one visit before the opening volley claims the scene.
        } Wait(4) => [b.command_admission_allowed(), b.scene_owners().next() => None];
        {
            b.expect_choice(ENEMY, Some(0))?;
        } request -> frame => [
            frame.cues.contains(&Cue::Rejected { actor: ENEMY, reason: Rejection::Unavailable }),
            b.actors[ENEMY].overlimit.is_active(), b.scene_owners().next() => Some(PLAYER),
        ];
        {
            b.play(Wait(2))?;
            b.expect_choice(ENEMY, Some(1))?;
            b.runtime[ENEMY].enemy_choice = Some(FIRST);
        } request => [
            b.runtime[ENEMY].last_executed_enemy_row => Some(SECOND),
            !b.actors[ENEMY].overlimit.is_active(),
        ];
    }
    ambiguous_direct_action_requires_an_explicit_enemy_choice(
        b = battle(vec![choice(0, 1), finisher(0)])?; row in [FIRST, SECOND]
    ) {
        {
            let request = ENEMY.request(ActionKey(0), PLAYER);
            b.actors[ENEMY].overlimit = OverLimit::active(100)?;
            b.runtime[ENEMY].enemy_choice = None;
        } => [b.action_rejection(request)? => Some(Rejection::Unavailable)];
        {
            b.runtime[ENEMY].enemy_choice = Some(row);
        } request => [
            b.runtime[ENEMY].last_executed_enemy_row => Some(row),
            b.actors[ENEMY].overlimit.is_active() => (row == FIRST),
        ];
    }

    rear_finisher_remembers_the_executed_row_after_overlimit_refills(b = rear_finisher()?) {
        {
            b.record_enemy_action(REAR, ActionKey(0));
            b.actors[REAR].overlimit = OverLimit::active(100)?;
            b.expect_choice(REAR, Some(1))?;
        } => [b.record_enemy_action(REAR, ActionKey(1))];
        {
            b.end_overlimit(REAR)?;
            b.actors[REAR].overlimit = OverLimit::active(100)?;
        } => [b.choose_enemy_action(REAR)? => None];
    }
}

scenarios! {
    once_per_battle_is_consumed_on_start_and_survives_interruption(
        b = priority(1, |r| r.once_per_battle = true)?
    ) {
        { b.advance_enemy()?; } => [b.activity(ENEMY) => Activity::Approaching];
        { b.cancel_approach(1); } => [b.choose()? => Some(FIRST)];
        {
            b.start_admitted_action(ENEMY.request(ActionKey(0), PLAYER), &mut vec![])?;
            b.interrupt_actor(ENEMY, &mut vec![]);
        } => [b.choose()? => Some(SECOND)];
    }

    expanded_choice_tables_keep_wide_weights_and_validate_back_row_indices(
        @owned mut wide = prepared((0..300).map(|i| choice(i, 255)).collect(), 3)
    ) {
        {
            wide.resources.enemy_mut(3).back_row = (0..5)
                .map(|row| (EnemyChoiceId(row), if row == 4 { 255 } else { 0 }))
                .collect();
            let mut b = wide.finish()?;
            for _ in 0..16 {
                assert!(b.choose()?.is_some_and(|index| index.0 < 300));
            }
        } => [b.choose_enemy_action(REAR)? => Some(EnemyChoiceId(4))];
        { b.prepared.enemy_mut(3).disabled_choices.push(EnemyChoiceId(4)); } =>
            [b.choose_enemy_action(REAR)? => None];
        {
            // A disabled rear action still contributes to the cumulative threshold.
            b.prepared.enemy_mut(3).back_row.push((EnemyChoiceId(5), 0));
            let mut expected = b.random;
            expected.next_u16();
        } => [b.choose_enemy_action(REAR)? => Some(EnemyChoiceId(5)), b.random => expected];
        {
            let mut invalid = prepared(vec![choice(0, 1)], 1);
            invalid.resources.enemy_mut(1).back_row = vec![(SECOND, 1)];
        } => [invalid.finish().is_err()];
    }

    basic_attack_fallback_moves_into_range_and_respects_requirements(
        b = battle(vec![EnemyChoice { range: [0, 100], tp: 1, ..choice(0, 1) }])?
    ) {
        { b.actors[ENEMY].tp = 0; } => [b.choose()? => None];
        {
            b.actors[ENEMY].tp = 1;
            b.prepared.enemy_mut(1).disabled_choices.push(FIRST);
        } => [b.choose()? => None];
        {
            b.prepared.enemy_mut(1).disabled_choices.clear();
            b.advance_enemy()?;
        } => [b.activity(ENEMY) => Activity::Approaching];
        {
            b.idle_until(400, |_, frame| frame.actions.iter().any(|(_, id, _)| *id == ENEMY))?;
        } => [b.body_gap(ENEMY, PLAYER) <= 100.];
    }
}

#[test]
fn enemy_range_choices_use_current_geometry_at_entry_and_after_movement() -> Result<()> {
    let at = |i, range| EnemyChoice {
        range,
        ..choice(i, 1)
    };
    let mut battle = battle(vec![at(0, [0, 100]), at(1, [101, 1000])])?;
    assert_eq!(battle.runtime[ENEMY].enemy_choice, Some(SECOND));
    battle.choices_at([(50., 0), (500., 1), (1400., 0)])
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
                    "difficulty={difficulty:?}, party={party_count}, \
                     formations={formations}, actor={index}"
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

scenarios! {
    waiting_enemy_completes_a_taunt_without_artwork_or_party_rewards(
        b = prepared(vec![choice(0, 1)], 3).finish()?
    ) {
        {
            b.prepared.unison_available = true;
            b.idle()?;
        } => [b.activity(REAR) => Activity::Taunting];
        { b.idle_until(120, |b, _| b.actor_command_ready(REAR))?; } =>
            [b.actor_command_ready(REAR), b.unison_gauge() => 0];
    }

    weighted_choices_exclude_unaffordable_and_unmet_requirements(@owned mut hard = choice(1, 100)) {
        {
            hard.requirements.difficulty = 2..=2;
            let costly = EnemyChoice { tp: 40, ..choice(0, 100) };
            let mut b = battle(vec![costly, hard, choice(2, 1)])?;
            b.actors[ENEMY].tp = 0;
            for _ in 0..10 {
                b.expect_choice(ENEMY, Some(2))?;
            }
        } => [
            b.runtime[ENEMY].enemy_choice => Some(EnemyChoiceId(2)),
            b.actors[ENEMY].guard.enemy_chance => 20, b.target(ENEMY) => Some(PLAYER),
            b.actors[ENEMY].movement.target_direction => [-1., 0., 0.],
        ];
        {
            // The row may omit a TP requirement while the shared arte still costs TP.
            b.prepared.enemy_mut(1).choices[0].tp = 0;
        } => [b.choose()? => Some(EnemyChoiceId(2))];
        { b.actors[PLAYER].availability = ActorAvailability::Dead; } =>
            [b.choose()? => None, b.runtime[ENEMY].enemy_choice => None];
    }

    priority_requires_eligibility_and_no_eligible_choice_waits(
        b = priority(1, |r| r.hp_percent = Some(25))?
    ) {
        {} => [b.choose()? => Some(SECOND)];
        { b.actors[ENEMY].hp = 1; } => [b.choose()? => Some(FIRST)];
        { b.prepared.enemy_mut(1).disabled_choices.push(FIRST); } => [b.choose()? => Some(SECOND)];
        {
            b.actors[ENEMY].tp = 0;
            for row in &mut b.prepared.enemy_mut(1).choices {
                row.tp = 1;
            }
        } => [b.choose()? => None];
    }

    nonrepeat_tracks_executed_rows_and_shared_predicates_observe_live_roster(
        b = priority(1, |r| r.predicates = vec![
            DoNotRepeat,
            OriginDistance { minimum: Some(500), maximum: Some(600) },
            OpponentCount { minimum: Some(1), maximum: Some(1) },
        ])?
    ) {
        // Reconsidering an approach does not consume the repeat restriction.
        {} => [b.choose()? => Some(FIRST), b.choose()? => Some(FIRST)];
        { b.record_enemy_action(ENEMY, ActionKey(0)); } => [b.choose()? => Some(SECOND)];
        {
            b.record_enemy_action(ENEMY, ActionKey(1));
            b.choices_at([(600., 0), (601., 1), (499., 1)])?;
            b.actors[ENEMY].position[0] = 500.;
            b.actors[PLAYER].availability = ActorAvailability::Dead;
        } => [b.choose()? => None];
    }

    ally_and_scene_requirements_follow_live_participants_and_released_scene_lifetimes(
        b = priority(2, |r| r.predicates = vec![AlliesAtLeast(2), SceneAvailable])?
    ) {
        {} => [b.choose()? => Some(FIRST)];
        { b.actors[2].availability = ActorAvailability::Absent; } => [b.choose()? => Some(SECOND)];
        {
            b.actors[2].availability = ActorAvailability::Active;
            let released = b.open_scene(ActorId(2), PLAYER, PreparedSpell::new(Caster, 3))?;
        } => [b.choose()? => Some(FIRST)];
        {
            // Allocation lasts through the complete scene, beyond its transition.
            let volley = b.volleys.get_mut(&released).unwrap();
            Arc::make_mut(&mut volley.definition).transition_ticks = 1;
            volley.age = 2;
        } => [b.choose()? => Some(SECOND)];
        {
            // A caster's death does not dispose its already released scene.
            b.prepared.enemy_mut(1).choices[0].requirements.predicates[0] = AlliesAtLeast(1);
            b.actors[2].availability = ActorAvailability::Dead;
        } => [b.choose()? => Some(SECOND)];
        { b.volleys.remove(&released); } => [b.choose()? => Some(FIRST)];
        {
            let mut opposite = PreparedSpell::new(Caster, 3);
            opposite.transition_ticks = 1;
            b.open_scene(PLAYER, ENEMY, opposite)?;
        } => [b.choose()? => Some(FIRST)];
    }
}
