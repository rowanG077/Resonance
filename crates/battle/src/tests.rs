use super::*;
use crate::Side::{Enemy, Party};
use crate::conditions::{Condition, ConditionSet};
use anyhow::Result;
use resonance_content::observe;
use std::sync::Arc;

#[path = "diagnostic_tests.rs"]
mod diagnostic_tests;
mod fixtures;
pub(crate) mod scenario;
pub(crate) use fixtures::*;
use scenario::Step::{Interrupt, Pause, Start, Tick, Wait};
pub(crate) use scenario::check_steps;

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

pub(crate) use resonance_content::{
    assert_member as assert_cue, count_matches as count_cues, matching_values as cue_values,
};

#[test]
fn equipment_refresh_preserves_live_vitals_and_condition_base() -> Result<()> {
    let mut current = actor(Party);
    current.hp = 37;
    current.tp = 9;
    current.species = crate::Species::Human;
    current.combat_adjustments.attack = -50;
    current.equipment.damage.weapon_species = Some(crate::Species::Undead);
    current.equipment.damage.critical_chance_bonus = 1;
    current.conditions = base_condition(Condition::Weak);
    let prepared = prepare_actors([current], 1);
    let id = prepared.actor_ids().next().unwrap();
    let mut battle = prepared.finish()?;
    let mut replacement = actor(Party);
    replacement.equipment.max_hp = 200;
    replacement.equipment.max_tp = 80;
    // A freshly derived gear row has no actor-template species. Only that
    // profile field survives; weapon/EX damage traits must still be rebuilt.
    replacement.equipment.damage.weapon_species = Some(crate::Species::Aquatic);
    replacement.equipment.damage.critical_chance_bonus = 7;
    replacement.conditions = crate::conditions::Conditions::new(crate::conditions::Layers {
        base: battle.actors()[id].conditions.base(),
        intrinsic: ConditionSet::of(&[Condition::Acuity]),
        equipment_overlay: ConditionSet::of(&[Condition::ReduceItemEffect]),
        immunity: ConditionSet::of(&[Condition::Guard]),
    });
    equip(&mut battle, id, replacement)?;
    let live = &battle.actors()[id];
    observe!("equipped fighter";
        (live.hp, live.tp) => (37, 9);
        (live.equipment.max_hp, live.equipment.max_tp) => (200, 80);
        live.species => crate::Species::Human;
        live.combat_adjustments.attack => -50;
        live.equipment.damage.weapon_species => Some(crate::Species::Aquatic);
        live.equipment.damage.critical_chance_bonus => 7;
        live.conditions.base() => ConditionSet::of(&[Condition::Weak]);
        live.conditions.effective() =>
            ConditionSet::of(&[Condition::Weak, Condition::Acuity, Condition::ReduceItemEffect]);
        live.conditions.immunity() => ConditionSet::of(&[Condition::Guard]);
    );
    Ok(())
}

#[test]
fn equipment_batch_preflight_keeps_earlier_actor_unpublished_on_late_failure() -> Result<()> {
    let prepared = prepare_actors([Party; 2], 1);
    let mut battle = prepared.finish()?;
    let mut changed = actor(Party);
    changed.equipment.max_hp = 200;
    let mut invalid = actor(Party);
    invalid.equipment.max_hp = 0;
    let error = battle
        .replace_equipment_batch(vec![
            replacement(ActorId(0), changed),
            replacement(ActorId(1), invalid),
        ])
        .unwrap_err();
    observe!("rejected equipment batch";
        error.to_string().contains("invalid battle HP");
        battle.actors()[0].equipment.max_hp => 100;
        battle.actors()[1].side => Party;
    );
    Ok(())
}

fn commands(actors: impl IntoIterator<Item = u8>) -> BattleInput {
    BattleInput {
        actions: actors
            .into_iter()
            .map(|id| action_request(id, ActionKey(0), id))
            .collect(),
        ..Default::default()
    }
}

pub(crate) fn rejected(actor: u8, reason: Rejection) -> Cue {
    Cue::Rejected {
        actor: ActorId(actor),
        reason,
    }
}

// Failures before battle entry leave the entire input untouched. During combat,
// admission instead rejects individual commands after earlier ones have paid.
crate::tests::scenario::commands! {
    direct_requests_require_owned_roots_before_any_batch_payment_or_execution(
        battle = prepared_action([Party, Enemy], ActionDefinition::timeline(1, 28, []))
            .with_entry().finish()?
    ) {
        { let error = battle.step(commands([0, 1])).unwrap_err(); } => [
            error.to_string().contains("not assigned to actor 1"),
            battle.actors.len() => 2,
            battle.actors.iter().all(|actor| (actor.hp, actor.tp) == (50, 40)),
            battle.random_state() => 1,
            !battle.is_diagnostic(),
            battle.idle()?.actions.is_empty(),
        ];
        {
            let pan = 1..crate::prepare::ENTRY_PAN_UPDATES;
            battle.trace(pan.map(|_| (Start(0, 0, 0), (true, 40))), |_, frame| {
                (frame.actions.is_empty(), frame.actors[0].tp)
            })?;
        } => [battle.phase() => BattlePhase::Entry];
        Start(0, 0, 0) -> frame => [
            frame.actors[0].tp => 12,
            (frame.actors[0].hp, frame.actors[1].hp) => (50, 50),
            frame.started_actions(ActorId(0)).count() => 1,
        ];
    }

    insufficient_tp_and_busy_admission_do_not_repeat_costs(
        battle = {
            let mut ally = actor(Party);
            ally.tp = 27;
            let cost = ActionDefinition::timeline(5, 28, []);
            let mut entry = prepared_action([actor(Party), ally], cost);
            assign_action(&mut entry, 1, ActionKey(0));
            entry.finish()?
        }
    ) {
        commands([0, 0, 1]) -> frame => [
            &frame.cues[1..] => &[
                rejected(0, Rejection::Busy), rejected(1, Rejection::InsufficientTp)
            ],
            (battle.actors()[0].tp, battle.actors()[1].tp) => (12, 27),
        ];
    }

    invalid_external_input_is_atomic_and_does_not_fault_the_running_battle(
        battle = prepared([Party], 3).finish()?
    ) {
        {
            let mut input = commands([0]);
            input.actions.push(action_request(0, ActionKey(1234), 0));
        } => [battle.step(input).is_err(), battle.actors()[0].tp => 40, battle.idle()?.update => 1];
    }

    petrified_actors_cannot_begin_an_action_or_pay_its_cost(
        battle = {
            // A living ally keeps the party in combat.
            let mut caster = actor(Party);
            caster.availability = ActorAvailability::Petrified;
            prepared([caster, actor(Party), actor(Enemy)], 1).finish()?
        }
    ) {
        Start(0, 0, 0) -> frame => [
            frame.cues => [rejected(0, Rejection::Petrified)],
            (battle.actors()[0].hp, battle.actors()[0].tp) => (50, 40),
        ];
    }
}

#[test]
fn native_sounds_follow_action_pauses_and_interruption_without_consuming_rng() -> Result<()> {
    let sound = Sound::Cue(60);
    let sounds = [0, 2, 4].map(|at| (at, AttackEvent::sound(Some(sound))));
    let mut battle =
        prepared_action([Party], ActionDefinition::timeline(10, 0, sounds)).finish()?;
    let random = battle.random.state();
    let first = battle.play(Start(0, 0, 0))?;
    let id = first.first_start(ActorId(0));
    let sound_at = |position| Cue::Sound {
        actor: ActorId(0),
        sound,
        position,
        priority: 1,
    };
    assert!(first.cues.contains(&sound_at([0.; 3])));
    assert!(battle.play(Pause)?.cues.is_empty());
    battle.actors[0].hit_stop = 2;
    battle.trace(std::iter::repeat_n((Tick, 0), 3), |_, frame| {
        frame.cues.len()
    })?;
    battle.actors[0].position = [9., 0., 4.];
    observe!(battle.idle()?.cues => [sound_at([9., 0., 4.])], battle.random.state() => random);
    let interrupt = (Interrupt(id), vec![Cue::Interrupted { action: id }]);
    battle.trace(
        std::iter::once(interrupt).chain(std::iter::repeat_n((Tick, vec![]), 5)),
        |_, frame| frame.cues.clone(),
    )?;
    Ok(())
}

#[test]
fn boosted_recovery_reports_full_amount_without_signed_narrowing() -> Result<()> {
    let mut recipient = actor(Party);
    recipient.equipment.max_hp = 100_000;
    recipient.hp = 50_000;
    recipient.equipment.recovery.boost = true;
    let mut battle = prepare_actors([recipient], 1).finish()?;
    let mut cues = vec![];
    battle.recover(ActorId(0), 40, true, &mut cues)?;
    assert!(matches!(
        cues.as_slice(),
        [Cue::Recovered {
            nominal: 48_000,
            applied: 48_000,
            ..
        }]
    ));
    assert_eq!(battle.actors()[0].hp, 98_000);
    Ok(())
}

#[test]
fn recognition_keeps_stepping_until_the_owner_finishes_once() -> Result<()> {
    let mut enemy = actor(Enemy);
    enemy.hp = 0;
    let mut battle = prepared([actor(Party), enemy], 8).finish()?;
    let frame = battle.play(Start(0, 0, 0))?;
    assert_eq!(frame.recognized_result, Some(BattleResult::Victory));
    assert!(frame.outcome.is_none());
    assert!(battle.idle().is_ok());
    let frame = battle.finish_result()?;
    assert_eq!(frame.outcome.unwrap().result, BattleResult::Victory);
    assert!(frame.actions.is_empty());
    assert!(battle.finish_result().is_err());
    assert!(battle.idle().is_err());
    Ok(())
}

/// All launches share one prepared definition and remain owned by the action until release.
fn projectile_battle<const N: usize>(
    actors: impl IntoIterator<Item = Actor>,
    owner: u8,
    end: u16,
    projectile: ProjectileDefinition,
    ticks: [u16; N],
) -> Result<Battle> {
    let wave = AttackEvent::Projectile(Arc::new(projectile));
    let events = ticks.map(|tick| (tick, wave.clone()));
    let mut setup = prepare_actors(actors, 1);
    setup.bind_action(ActorId(owner), ActionDefinition::timeline(end, 0, events));
    setup.finish()
}

impl ProjectileDefinition {
    fn volume(&mut self) -> &mut ProjectileContact {
        self.contact.as_mut().expect("projectile contact fixture")
    }
}

#[test]
fn prepared_attack_pays_once_and_owns_only_unreleased_projectiles() -> Result<()> {
    let prepare = |wave| {
        let mut owner = actor(Party);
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
        let mut prepared = prepared_action([owner], ActionDefinition::attack(attack, 4));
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
        let mut battle = prepare(wave.clone()).finish()?;
        let first = battle.play(Start(0, 0, 0))?;
        let id = first.first_start(ActorId(0));
        let owner = &first.actors[0];
        assert_eq!(owner.tp, 36);
        assert_ne!(owner.reaction.protection.mode, ProtectionMode::Armor);
        assert_cue!(
            first.cues,
            Cue::Notice {
                action: ActionKey(0),
                ..
            }
        );
        let age = battle.action_age(id);
        observe!(battle.play(Pause)?.projectiles.is_empty(), battle.action_age(id) => age);
        let mut emissions = 0;
        let mut recovered = false;
        let mut completed = false;
        for tick in 1..12 {
            let step = if interrupt_at == Some(tick) {
                Interrupt(id)
            } else {
                Tick
            };
            let frame = battle.play(step)?;
            emissions +=
                count_cues!(frame.cues, Cue::ProjectileStarted { action, .. } if *action == id);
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
        observe!(format_args!("interrupt at {interrupt_at:?}");
            emissions => usize::from(interrupt_at != Some(1));
            completed => interrupt_at.is_none();
            recovered => interrupt_at.is_none();
            battle.action_age(id) => None;
            battle.activity(ActorId(0)) => Activity::Idle;
        );
    }
    Ok(())
}

const CLASH: EffectAppearance = EffectAppearance::fixture(19, 11);

/// Emit directly from the first two roster slots to isolate projectile resolution.
pub(crate) fn fire(
    battle: &mut Battle,
    projectile: impl Into<Arc<ProjectileDefinition>>,
    action: u64,
    owner: u8,
    position: [f32; 3],
) -> Result<ProjectileId> {
    battle.emit(
        projectile.into(),
        ActionId(action),
        ActorId(owner),
        ActorId(1 - owner),
        position,
    )
}

fn clash_battle(
    party: ProjectileDefinition,
    enemy: ProjectileDefinition,
    enemy_position: [f32; 3],
) -> Result<Battle> {
    let actors = [actor(Enemy).at(enemy_position), actor(Party)];
    let mut battle = prepare_actors(actors, 1).finish()?;
    fire(&mut battle, party, 1, 1, [0.; 3])?;
    fire(&mut battle, enemy, 1, 0, enemy_position)?;
    battle.idle()?;
    Ok(battle)
}

fn clashes(frame: &BattleFrame) -> Vec<(ProjectileId, ProjectileId, [f32; 3])> {
    cue_values!(frame.cues, Cue::ProjectileClashed {
        projectile, other: ContactSource::Projectile(other), position,
    } => (*projectile, *other, *position))
    .collect()
}

#[test]
fn opposing_projectiles_disarm_together_before_actor_hits() -> Result<()> {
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
            party.effects.clash = Some(CLASH);
            enemy.effects.clash = party.effects.clash;
        }
        let mut battle = clash_battle(party, enemy, [0.; 3])?;
        for actor in &mut battle.actors {
            actor.body.collider = Some(Collider::sphere(1.));
        }
        let frame = battle.idle()?;
        observe!(format_args!("clash with art {artwork}");
            clashes(&frame).len() => 1;
            battle.random_state() => 1;
            hits(&frame).is_empty();
            frame.projectiles.iter().all(|p| p.disarmed && !p.contact_active);
            battle.projectiles.values().all(|p| !p.can_hit(ActorId(0)) && !p.can_hit(ActorId(1)));
        );
        let paused = battle.play(Pause)?;
        assert_eq!(paused.projectiles, frame.projectiles);
        for _ in 0..6 {
            let frame = battle.idle()?;
            assert!(clashes(&frame).is_empty() && hits(&frame).is_empty());
        }
        assert!(battle.projectiles.is_empty());
        assert!(battle.actors.iter().all(|actor| actor.hp == 50));
    }
    Ok(())
}

#[test]
fn clashes_require_overlapping_volumes_and_active_contact_windows() -> Result<()> {
    for (height, enabled) in [(8., true), (12., true), (8., false)] {
        let mut party = contact_projectile(enabled, true);
        party.effects.clash = Some(CLASH);
        party.volume().offset = [0., height, 0.];
        let mut enemy = contact_projectile(false, true);
        enemy.active = Some([2, 3]);
        let mut battle = clash_battle(party, enemy, [0.; 3])?;
        let hits = usize::from(enabled && height < 10.);
        battle.trace([(Tick, 0), (Tick, hits)], |_, frame| clashes(frame).len())?;
    }
    Ok(())
}

#[test]
fn all_projectile_contacts_remain_eligible_after_many_newer_submissions() -> Result<()> {
    let mut battle = prepare_actors([Party, Enemy], 1).finish()?;
    let party = Arc::new(contact_projectile(false, true));
    let enemy = Arc::new(contact_projectile(true, true));
    // The last submitted contact overlaps after forty newer contacts miss.
    for x in std::iter::once(0.).chain(std::iter::repeat_n(100., 40)) {
        fire(&mut battle, party.clone(), 1, 0, [x, 0., 0.])?;
    }
    fire(&mut battle, enemy, 2, 1, [0.; 3])?;
    let frame = battle.play(Wait(2))?;
    assert_eq!(
        clashes(&frame),
        [(ProjectileId(42), ProjectileId(1), [0.; 3])]
    );
    Ok(())
}

fn overflowing_contact() -> Result<Battle> {
    let mut party = contact_projectile(true, true);
    party.volume().growth[0] = f32::MAX;
    clash_battle(party, contact_projectile(false, true), [0.; 3])
}

#[test]
fn invalid_contact_parameters_fail_preparation_and_overflow_faults_the_battle() -> Result<()> {
    let valid = contact_projectile(true, true);
    for value in [f32::NAN, f32::INFINITY, -1.] {
        let mut definition = valid.clone();
        definition.volume().radius = value;
        assert!(definition.validate().is_err());
    }
    let mut battle = overflowing_contact()?;
    observe!("contact overflow";
        battle.idle().unwrap_err().to_string() => "projectile contact growth overflow";
        battle.idle().is_err();
    );
    Ok(())
}

#[test]
fn projectile_hits_first_eligible_actor_and_can_hit_another_target_before_retiring() -> Result<()> {
    let mut actors = [Party, Enemy, Party, Enemy].map(actor);
    actors[0].body.scale = 2.;
    for actor in &mut actors[1..] {
        actor.body.scale = 0.5;
        actor.body.collider = Some(Collider::sphere(2.));
    }
    let mut projectile = contact_projectile(false, false);
    let volume = projectile.volume();
    volume.shape = HitShape::Box;
    volume.height = 1.;
    projectile.active = Some([1, 2]);
    let mut battle = projectile_battle(actors, 0, 0, projectile, [0])?;
    let first = battle.play(Start(0, 0, 0))?;
    assert!(hits(&first).is_empty());
    let frame = battle.idle()?;
    assert_eq!(hits(&frame), [(ProjectileId(1), ActorId(1))]);
    assert_eq!(frame.actors[1].hp, 49);
    assert_eq!(frame.actors[3].hp, 50);
    let paused = battle.play(Pause)?;
    observe!(hits(&paused).is_empty(), paused.update => frame.update);
    battle.actors[1].body.collider = None;
    let frame = battle.idle()?;
    assert_eq!(hits(&frame), [(ProjectileId(1), ActorId(3))]);
    assert_eq!(frame.actors[3].hp, 49);
    assert!(hits(&battle.idle()?).is_empty());
    Ok(())
}

#[test]
fn contact_height_grows_before_the_actor_geometry_phase() -> Result<()> {
    let mut party = contact_projectile(false, true);
    let contact = party.volume();
    contact.shape = HitShape::Cylinder;
    contact.height = 0.;
    contact.growth[1] = 1.;
    let mut battle = clash_battle(party, contact_projectile(false, true), [20., 0., 0.])?;
    battle.actors[0].position = [0., 2., 0.];
    battle.actors[0].body.collider = Some(Collider::sphere(0.));
    let frame = battle.idle()?;
    assert_eq!(hits(&frame), [(ProjectileId(1), ActorId(0))]);
    Ok(())
}

fn hits(frame: &BattleFrame) -> Vec<(ProjectileId, ActorId)> {
    cue_values!(frame.cues,
        Cue::Hit { source: ContactSource::Projectile(shot), actor, .. } => (*shot, *actor)
    )
    .collect()
}

fn firing_battle<const N: usize>(
    actors: [Actor; N],
    projectile: ProjectileDefinition,
) -> Result<Battle> {
    let mut battle = prepared(actors, 30).finish()?;
    battle.start(action_request(0, ActionKey(0), 0), &mut vec![])?;
    let position = battle.actors[0].position;
    fire(&mut battle, projectile, 1, 0, position)?;
    battle.idle()?;
    Ok(battle)
}

fn target() -> Actor {
    actor_with_collider(Enemy, 1.)
}

#[test]
fn projectile_cooldowns_and_repeat_limits_bound_hits_and_hold_during_pause() -> Result<()> {
    for timed in [false, true] {
        let mut projectile = contact_projectile(false, true);
        let contact = projectile.volume();
        contact.hit.cooldown = 3;
        contact.repeat_limit = 2;
        let mut battle = firing_battle([actor(Party), target()], projectile)?;
        assert_eq!(hits(&battle.idle()?).len(), 1);
        let random = battle.random_state();
        if timed {
            battle.request_timed_hold(4, None);
        }
        let hold = if timed { Tick } else { Pause };
        let count_hits = |_: &Battle, frame: &BattleFrame| hits(frame).len();
        battle.trace(std::iter::repeat_n((hold, 0), 4), count_hits)?;
        assert_eq!(battle.random_state(), random);
        battle.trace(
            (2..=10).map(|age| (Tick, usize::from(age == 4))),
            count_hits,
        )?;
        assert_eq!(battle.actors[1].hp, 48);
    }
    Ok(())
}

#[test]
fn dead_and_petrified_targets_are_skipped() -> Result<()> {
    let mut dead = target();
    dead.hp = 0;
    let mut stone = target();
    stone.availability = ActorAvailability::Petrified;
    let mut battle = firing_battle(
        [actor(Party), dead, stone, target()],
        contact_projectile(false, true),
    )?;
    let only_live_target = vec![(ProjectileId(1), ActorId(3))];
    battle.trace([(Tick, only_live_target), (Tick, vec![])], |_, frame| {
        hits(frame)
    })?;
    Ok(())
}

#[test]
fn results_interrupt_a_martial_sequence_between_projectile_releases() -> anyhow::Result<()> {
    let mut battle = projectile_battle(
        [actor(Party), target()],
        0,
        60,
        projectile_definition(),
        [1, 3],
    )?;
    let action = battle.play(Start(0, 0, 0))?.first_start(ActorId(0));
    battle.enter_death(ActorId(1), &mut Vec::new());
    assert_eq!(battle.recognize_result(), Some(BattleResult::Victory));
    battle.begin_transition(crate::TransitionKind::FadeOut, [255; 3], 255)?;
    let white = battle.idle()?;
    assert_eq!(white.projectiles.len(), 1);
    assert!(!battle.advance_victory_fade()?);
    assert_eq!(battle.transition().unwrap().alpha, 255);
    assert_eq!(battle.phase(), crate::BattlePhase::Ending);

    battle.idle()?;
    observe!("retiring projectiles";
        battle.advance_victory_fade()?;
        battle.retire_combat()? => [Cue::Interrupted { action }, Cue::CombatRetired];
        battle.snapshot().victory_results_active;
    );
    let next = battle.idle()?;
    assert!(next.actions.is_empty() && next.projectiles.is_empty());
    assert_cue!(not next.cues, Cue::ProjectileStarted { .. });
    assert!(battle.reset_result_actor(ActorId(0))?.is_empty());
    assert!(battle.retire_combat().is_err());
    Ok(())
}

#[test]
fn death_cancels_pending_attack_events_before_their_next_emission_and_delivers_one_outcome()
-> Result<()> {
    let mut projectile = contact_projectile(false, true);
    projectile.volume().hit.power = Power::Fixed(100);
    let mut battle = projectile_battle([actor(Party), target()], 1, 30, projectile.clone(), [3])?;
    battle.play(Start(1, 0, 1))?;
    fire(&mut battle, projectile, 77, 0, [0.; 3])?;
    let frame = battle.play(Wait(2))?;
    assert_eq!(hits(&frame), [(ProjectileId(1), ActorId(1))]);
    assert_cue!(
        frame.cues,
        Cue::Interrupted {
            action: ActionId(1)
        }
    );
    assert_cue!(not frame.cues, Cue::ProjectileStarted { .. });
    observe!(frame.outcome.is_none(), frame.recognized_result => None);
    let frame = battle.idle()?;
    observe!(frame.recognized_result => Some(BattleResult::Victory), frame.outcome.is_none());
    battle.retire_combat()?;
    let frame = battle.finish_result()?;
    let outcome = frame.outcome.unwrap();
    assert_eq!(outcome.result, BattleResult::Victory);
    assert_eq!(battle.actors()[1].hp, 0);
    assert!(battle.owns_outcome(&outcome));
    assert!(frame.actions.is_empty() && frame.projectiles.is_empty());
    assert!(battle.idle().is_err());
    Ok(())
}

#[test]
fn surviving_projectile_inherits_the_live_owners_element_at_contact() -> Result<()> {
    for (element, expected) in [
        (HitElement::Inherited, Affinity::Absorb),
        (HitElement::Neutral, Affinity::Normal),
        (HitElement::Element(Element::Lightning), Affinity::Weak),
    ] {
        let mut owner = actor(Party);
        owner.equipment.base_element = Some(Element::Fire);
        let mut target = target();
        target.equipment.affinities[Element::Fire as usize + 1] = Affinity::Immune;
        target.equipment.affinities[Element::Water as usize + 1] = Affinity::Absorb;
        target.equipment.affinities[Element::Lightning as usize + 1] = Affinity::Weak;
        let mut projectile = contact_projectile(false, true);
        projectile.volume().hit.element = element;
        let mut battle = firing_battle([owner, target], projectile)?;
        battle.actors[0].elements.enchantment = Some(Element::Water);
        let frame = battle.play(Interrupt(ActionId(1)))?;
        let result = frame.first_hit(ActorId(1));
        observe!(result.affinity => expected, result.hp_change > 0 => expected == Affinity::Absorb);
    }
    Ok(())
}

#[test]
fn guard_uses_post_acceleration_velocity_and_preserves_ordinary_projectile_retirement() -> Result<()>
{
    let block = GuardResult::Blocked {
        first: true,
        special: false,
    };
    for (acceleration, expected_guard, hp) in [(0.3, block, 45), (0.4, GuardResult::Broken, 30)] {
        let mut target = target();
        target.guard = Guard {
            active: true,
            break_pressure: 10,
            reduction: 75,
            ..Default::default()
        };
        let mut projectile = contact_projectile(false, false);
        projectile.acceleration = [0., 0., acceleration];
        let hit = &mut projectile.volume().hit;
        hit.power = Power::Fixed(20);
        hit.guard_pressure = 1;
        let mut battle = firing_battle([actor(Party), target], projectile)?;
        let paused = battle.play(Pause)?;
        let guard = &paused.actors[1];
        assert_eq!(
            (guard.hp, guard.guard.pressure, battle.random_state()),
            (50, 0, 1)
        );
        let impact = battle.idle()?;
        let target = ActorId(1);
        observe!(format_args!("incoming acceleration {acceleration}");
            impact.first_hit(target).guard => expected_guard;
            impact.actors[target].hp => hp;
            !impact.projectiles[0].disarmed;
        );
        // A guard result does not itself deflect or disarm an ordinary projectile.
        let frame = battle.idle()?;
        let [shot] = frame.projectiles.as_slice() else {
            panic!("expected one live shot")
        };
        assert!(shot.contact_active && !shot.disarmed && hits(&frame).is_empty());
        assert!(battle.idle()?.projectiles.is_empty());
    }
    Ok(())
}

#[test]
fn contact_ex_equipment_rebuild_is_repeatable_and_preserves_live_hurt() -> Result<()> {
    let mut current = actor(Party);
    current.reaction.combo_hits = 11;
    current.equipment.normal_combo_limit = 4;
    let prepared = prepare_actors([current], 1);
    let mut battle = prepared.finish()?;
    battle.begin_hurt(ActorId(0), 42, &mut vec![]);
    let random = battle.random_state();
    for enabled in [true, true, false, true] {
        let before = battle.actors[0].clone();
        let mut replacement = actor(Party);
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
        equip(&mut battle, ActorId(0), replacement)?;
        observe!(battle.actors[0] => expected, battle.random_state() => random);
    }
    Ok(())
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
