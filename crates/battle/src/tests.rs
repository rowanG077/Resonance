/// Common battle setup and observations. Expected values stay with the individual cases.
pub(crate) mod prelude {
    pub(crate) use crate::prelude::*;
    pub(crate) use crate::tests::{
        actor, actor_with_collider, assert_close, assert_cue, assert_vector_close, count_cues,
        cue_values, model_definition, prepare_actors,
        scenario::Step::{Interrupt, Pause, Start, Tick, Wait},
    };
    pub(crate) use crate::{
        ActorAvailability, PreparedBattle,
        conditions::{Condition, ConditionSet, Conditions},
    };
    pub(crate) use resonance_content::{observe, scenarios};
}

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
pub(crate) use scenario::check_steps;
use scenario::{
    Step::{Interrupt, Pause, Start, Tick, Wait},
    commands,
};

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
fn refreshing_equipment_replaces_only_the_profile_and_preserves_live_clocks() -> Result<()> {
    let owner = ActorId(0);
    let mut current = actor(Party);
    current.hp = 37;
    current.tp = 9;
    current.species = Species::Human;
    current.combat_adjustments.attack = -50;
    current.equipment.damage.weapon_species = Some(Species::Undead);
    current.equipment.damage.critical_chance_bonus = 1;
    current.conditions = base_condition(Condition::Weak);
    current.reaction.combo_hits = 11;
    current.equipment.normal_combo_limit = 4;
    let mut b = prepare_actors([current], 1).finish()?;
    b.begin_hurt(owner, 42);
    b.actors[0].overlimit = OverLimit::active(5)?;
    b.actors[0].control_ex_state = ControlExState {
        charge: ChargeLevel::Strong,
        charge_remaining: 111,
        charge_hold: 7,
        guard_hold: 179,
        guard_ready: false,
        counter_active: true,
        double_jump_used: true,
    };
    let clocks = CommonRecoveryState {
        idle_updates: 119,
        self_cure_updates: 299,
        last_hit_updates: 1,
        last_hit_recovery: 9,
        last_hit_damage: 19,
    };
    b.runtime[0].recovery = clocks;
    b.play(Pause)?;
    assert_eq!(b.runtime[0].recovery, clocks);
    let random = b.random_state();
    let mut expected = b.actors[0].clone();
    // Fresh gear has no actor-template species, movement or active combat state.
    let mut gear = actor(Party);
    gear.equipment.max_hp = 200;
    gear.equipment.max_tp = 80;
    gear.equipment.damage.weapon_species = Some(Species::Aquatic);
    gear.equipment.damage.critical_chance_bonus = 7;
    gear.conditions = conditions::Conditions::new(conditions::Layers {
        base: expected.conditions.base(),
        intrinsic: Condition::Acuity.into(),
        equipment_overlay: Condition::ReduceItemEffect.into(),
        immunity: Condition::Guard.into(),
    });
    for enabled in [true, true, false, true] {
        gear.equipment.technique_balance = -100;
        gear.equipment.normal_combo_limit = if enabled { 4 } else { 3 };
        for effect in [
            Ex::Endure,
            Ex::HardHit,
            Ex::AirBrake,
            Ex::Prolong,
            Ex::Charge,
            Ex::Rebound,
            Ex::IdleTp,
        ] {
            gear.equipment.ex.set(effect, enabled);
        }
        expected.equipment = gear.equipment.clone();
        expected.conditions = gear.conditions.clone();
        equip(&mut b, owner, gear.clone())?;
        let live = &b.actors[owner];
        observe!("equipment commit";
            live => &expected;
            b.activity(owner) => Activity::Hurt;
            b.runtime[0].recovery => clocks;
            b.random_state() => random;
            live.conditions.effective() =>
                ConditionSet::of(&[Condition::Weak, Condition::Acuity, Condition::ReduceItemEffect]);
            live.conditions.immunity() => Condition::Guard.into();
        );
    }
    b.contact_overlimit(owner, true);
    assert_eq!(b.actors[owner].overlimit, OverLimit::default());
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

#[test]
fn command_batches_validate_every_request_before_individual_admission() -> Result<()> {
    use Rejection::{Busy, InsufficientTp, Petrified};
    let cost = ActionDefinition::timeline(5, 28, []);
    let mut setup = prepared_action([Party, Enemy, Party, Party], cost);
    setup.actors[2].tp = 27;
    setup.actors[3].availability = ActorAvailability::Petrified;
    for ally in [2, 3] {
        assign_action(&mut setup, ally, ActionKey(0));
    }
    let mut b = setup.with_entry().finish()?;
    let original = b.snapshot();
    let error = b.step(commands([0, 1])).unwrap_err();
    observe!(error.to_string().contains("not assigned to actor 1"),
        b.snapshot().actors => original.actors, b.random_state() => 1,
        !b.is_diagnostic(), b.idle()?.actions.is_empty());
    let pan = 1..crate::prepare::ENTRY_PAN_UPDATES;
    b.trace(pan.map(|_| (Start(0, 0, 0), (true, 40))), |_, frame| {
        (frame.actions.is_empty(), frame.actors[0].tp)
    })?;
    assert_eq!(b.phase(), BattlePhase::Entry);

    // One bad key rolls back the whole sample. A valid sample may pay for the
    // first request while rejecting the next three.
    let mut invalid = commands([0]);
    invalid.actions.push(action_request(0, ActionKey(1234), 0));
    let before = b.snapshot();
    assert!(b.step(invalid.clone()).is_err());
    assert_eq!(b.snapshot().actors, before.actors);
    let frame = b.step(commands([0, 0, 2, 3]))?;
    observe!(frame.update => before.update + 1,
        frame.started_actions(ActorId(0)).count() => 1,
        &frame.cues[1..] => &[rejected(0, Busy), rejected(2, InsufficientTp), rejected(3, Petrified)],
        frame.actors.iter().map(|a| (a.hp, a.tp)).collect::<Vec<_>>() =>
            [(50, 12), (50, 40), (50, 27), (50, 40)],
        !b.is_diagnostic());
    assert_eq!(b.phase(), BattlePhase::Combat);
    assert!(b.step(invalid).is_err());
    assert_eq!(b.idle()?.update, frame.update + 1);
    Ok(())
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
    let cues = battle.timeline([Interrupt(id), Wait(5)], Some)?;
    assert_eq!(cues, [(1, Cue::Interrupted { action: id })]);
    Ok(())
}

#[test]
fn boosted_recovery_reports_full_amount_without_signed_narrowing() -> Result<()> {
    let mut recipient = actor(Party);
    recipient.set_test_hp(50_000, 100_000);
    recipient.equip_ex([Ex::Boost]);
    let mut battle = prepare_actors([recipient], 1).finish()?;
    battle.recover(ActorId(0), 40, true)?;
    assert!(matches!(
        battle.cues.as_slice(),
        [Cue::Recovered {
            nominal: 48_000,
            applied: 48_000,
            ..
        }]
    ));
    assert_eq!(battle.actors()[0].hp, 98_000);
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
    let wave = AttackEvent::projectile(Arc::new(projectile));
    let events = ticks.map(|tick| (tick, wave.clone()));
    let mut setup = prepare_actors(actors, 1);
    setup.bind_action(ActorId(owner), ActionDefinition::timeline(end, 0, events));
    setup.finish()
}

impl ProjectileDefinition {
    pub(crate) fn volume(&mut self) -> &mut ProjectileContact {
        self.contact.as_mut().expect("projectile contact fixture")
    }
}

#[test]
fn prepared_attack_pays_once_and_owns_only_unreleased_projectiles() -> Result<()> {
    let prepare = |wave| {
        let owner = actor(Party).with_ex([Ex::NormalGuard]);
        let attack = PreparedAttack {
            chain_at: Some(5),
            recovery: 2,
            events: vec![
                (0, AttackEvent::Notice { duration: 10 }),
                (3, AttackEvent::projectile(Arc::new(wave))),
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
        assert_cue!(first.cues, Cue::Notice { action, .. } if *action == ActionKey(0));
        let age = battle.action_age(id);
        observe!(battle.play(Pause)?.projectiles.is_empty(), battle.action_age(id) => age);
        let released = interrupt_at != Some(1);
        let finishes = interrupt_at.is_none();
        // Completion still publishes the last recovering pose. Ordinary
        // controls resume on the following update.
        for tick in 1..12 {
            let frame = battle.play(if interrupt_at == Some(tick) {
                Interrupt(id)
            } else {
                Tick
            })?;
            observe!(format_args!("interrupt at {interrupt_at:?}, tick {tick}");
                frame.launches(id).count() => usize::from(released && tick == 3);
                frame.projectiles.len() => usize::from(released && tick >= 3);
                frame.cues.contains(&Cue::Interrupted { action: id }) => interrupt_at == Some(tick);
                frame.cues.contains(&Cue::Completed { action: id }) => finishes && tick == 9;
                frame.actors[0].activity == Activity::Recovering => finishes && (6..=9).contains(&tick);
                frame.actors[0].tp => 36;
            );
        }
        observe!(battle.action_age(id) => None, battle.activity(ActorId(0)) => Activity::Idle);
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

commands! {
    opposing_projectiles_disarm_together_before_actor_hits(
        b = {
            let mut party = contact_projectile(party_clashes, true);
            let mut enemy = contact_projectile(enemy_clashes, false);
            for shot in [&mut party, &mut enemy] {
                shot.lifetime = Some(4);
                shot.effects.clash = artwork.then_some(CLASH);
            }
            clash_battle(party, enemy, [0.; 3])?
        };
        (party_clashes, enemy_clashes, artwork) in [
            (true, false, false), (false, true, false), (true, true, true),
        ]
    ) {
        {
            for actor in &mut b.actors {
                actor.body.collider = Some(Collider::sphere(1.));
            }
        } Tick -> impact => [
            clashes(&impact).len() => 1, b.random_state() => 1, hits(&impact).is_empty(),
            impact.projectiles.iter().all(|p| p.disarmed && !p.contact_active),
            b.projectiles.values().all(|p| !p.can_hit(ActorId(0)) && !p.can_hit(ActorId(1))),
        ];
        Pause -> held => [held.projectiles => impact.projectiles];
        {
            b.trace(std::iter::repeat_n((Tick, (0, 0)), 6), |_, f| (clashes(f).len(), hits(f).len()))?;
        } => [b.projectiles.is_empty(), b.actors.iter().all(|actor| actor.hp == 50)];
    }

    clashes_require_overlapping_volumes_and_active_contact_windows(
        b = {
            let mut party = contact_projectile(enabled, true);
            party.effects.clash = Some(CLASH);
            party.volume().offset = [0., height, 0.];
            let mut enemy = contact_projectile(false, true);
            enemy.active = Some([2, 3]);
            clash_battle(party, enemy, [0.; 3])?
        };
        (height, enabled, count) in [(8., true, 1), (12., true, 0), (8., false, 0)]
    ) {
        Tick -> before => [clashes(&before).len() => 0];
        Tick -> active => [clashes(&active).len() => count];
    }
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

commands! {
    projectile_hits_eligible_opponents_in_roster_order_until_retirement(
        b = {
            let mut actors = [actor(Party), target(), target(), target()];
            let mut wave = contact_projectile(false, skip);
            if skip {
                actors[1].hp = 0;
                actors[2].availability = ActorAvailability::Petrified;
            } else {
                actors[0].body.scale = 2.;
                actors[2].side = Party;
                for actor in &mut actors[1..] {
                    actor.body.scale = 0.5;
                    actor.body.collider = Some(Collider::sphere(2.));
                }
                wave.volume().shape = HitShape::Box;
                wave.volume().height = 1.;
                wave.active = Some([1, 2]);
            }
            projectile_battle(actors, 0, 0, wave, [0])?
        };
        (skip, first, second, last_hp) in [
            (false, ActorId(1), Some(ActorId(3)), 50), (true, ActorId(3), None, 49)
        ]
    ) {
        Start(0, 0, 0) -> launch => [hits(&launch).is_empty()];
        Tick -> contact => [
            hits(&contact) => [(ProjectileId(1), first)], contact.actors[first].hp => 49,
            contact.actors[2].hp => 50, contact.actors[3].hp => last_hp,
        ];
        Pause -> paused => [hits(&paused).is_empty(), paused.update => contact.update];
        { b.actors[1].body.collider = None; } Tick -> next => [
            hits(&next) => second.map(|actor| (ProjectileId(1), actor)).as_slice(),
            b.actors[3].hp => 49,
        ];
        Tick -> retired => [hits(&retired).is_empty()];
    }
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

fn target() -> Actor {
    actor_with_collider(Enemy, 1.)
}

/// Fire at the same two-slot roster in each impact case. The test adjusts
/// contact geometry or actor traits before the first admission visit.
fn firing_battle(
    survives_contact: bool,
    configure: impl FnOnce(&mut Actor, &mut Actor, &mut ProjectileDefinition),
) -> Result<Battle> {
    let (mut source, mut victim) = (actor(Party), target());
    let mut projectile = contact_projectile(false, survives_contact);
    configure(&mut source, &mut victim, &mut projectile);
    let mut b = projectile_battle([source, victim], 0, 30, projectile, [0])?;
    b.play(Start(0, 0, 0))?;
    Ok(b)
}

commands! {
    projectile_cooldowns_and_repeat_limits_bound_hits_and_hold_during_pause(
        b = firing_battle(true, |_, _, wave| {
            let contact = wave.volume();
            contact.hit.cooldown = 3;
            contact.repeat_limit = 2;
        })?;
        hold in [Tick, Pause]
    ) {
        Tick -> first => [hits(&first).len() => 1];
        {
            let random = b.random_state();
            if matches!(hold, Tick) { b.request_timed_hold(4, None); }
            let count_hits = |_: &Battle, frame: &BattleFrame| hits(frame).len();
            b.trace(std::iter::repeat_n((hold, 0), 4), count_hits)?;
        } => [b.random_state() => random];
        {
            b.trace((2..=10).map(|age| (Tick, usize::from(age == 4))), count_hits)?;
        } => [b.actors[1].hp => 48];
    }

    surviving_projectile_inherits_the_live_owners_element_at_contact(
        b = firing_battle(true, |owner, target, wave| {
            owner.equipment.base_element = Some(Element::Fire);
            target.equipment.affinities[Element::Fire as usize + 1] = Affinity::Immune;
            target.equipment.affinities[Element::Water as usize + 1] = Affinity::Absorb;
            target.equipment.affinities[Element::Lightning as usize + 1] = Affinity::Weak;
            wave.volume().hit.element = element;
        })?;
        (element, expected, healed) in [
            (HitElement::Inherited, Affinity::Absorb, true),
            (HitElement::Neutral, Affinity::Normal, false),
            (HitElement::Element(Element::Lightning), Affinity::Weak, false),
        ]
    ) {
        { b.actors[0].elements.enchantment = Some(Element::Water); }
        Interrupt(ActionId(1)) -> frame => [
            frame.first_hit(ActorId(1)).affinity => expected,
            frame.first_hit(ActorId(1)).hp_change > 0 => healed,
        ];
    }

    guard_uses_post_acceleration_velocity_and_preserves_ordinary_projectile_retirement(
        b[ActorId(1)] = firing_battle(false, |_, target, wave| {
            target.guard = Guard {
                active: true, break_pressure: 10, reduction: 75, ..Default::default()
            };
            wave.acceleration = [0., 0., acceleration];
            let hit = &mut wave.volume().hit;
            hit.power = Power::Fixed(20);
            hit.guard_pressure = 1;
        })?;
        (acceleration, expected, hp) in [
            (0.3, GuardResult::Blocked { first: true, special: false }, 45),
            (0.4, GuardResult::Broken, 30),
        ]
    ) {
        Pause -> _paused[guard] => [(guard.hp, guard.guard.pressure, b.random_state()) => (50, 0, 1)];
        Tick -> impact[target] => [
            impact.first_hit(ActorId(1)).guard => expected, target.hp => hp,
            !impact.projectiles[0].disarmed,
        ];
        // A guard result does not itself deflect or disarm an ordinary projectile.
        Tick -> after => [
            matches!(after.projectiles.as_slice(), [shot] if shot.contact_active && !shot.disarmed),
            hits(&after).is_empty(),
        ];
        Tick -> expired => [expired.projectiles.is_empty()];
    }
}

fn finish_victory(b: &mut Battle) -> Result<BattleFrame> {
    let frame = b.finish_result()?;
    assert_eq!(
        frame.outcome.as_ref().unwrap().result,
        BattleResult::Victory
    );
    assert!(frame.actions.is_empty());
    assert!(b.finish_result().is_err());
    assert!(b.idle().is_err());
    Ok(frame)
}

commands! {
    results_interrupt_a_martial_sequence_between_projectile_releases(
        b = projectile_battle([actor(Party), target()], 0, 60, projectile_definition(), [1, 3])?
    ) {
        {
            let action = b.play(Start(0, 0, 0))?.first_start(ActorId(0));
            b.enter_death(ActorId(1));
        } => [b.recognize_result() => Some(BattleResult::Victory)];
        {
            // Recognition does not stop updates. Only finishing the result closes the battle.
            let mut live = b.clone();
            live.idle()?;
            finish_victory(&mut live)?;
            b.begin_transition(crate::TransitionKind::FadeOut, [255; 3], 255)?;
        } Tick -> white => [
            white.projectiles.len() => 1, !b.advance_victory_fade()?,
            b.transition().unwrap().alpha => 255, b.phase() => BattlePhase::Ending,
        ];
        Tick => [
            b.advance_victory_fade()?,
            b.retire_combat()? => [Cue::Interrupted { action }, Cue::CombatRetired],
            b.snapshot().victory_results_active,
        ];
        Tick -> next => [
            next.actions.is_empty(), next.projectiles.is_empty(),
            !next.has_cue(|cue| matches!(cue, Cue::ProjectileStarted { .. })),
            b.reset_result_actor(ActorId(0))?.is_empty(), b.retire_combat().is_err(),
        ];
    }

    death_cancels_pending_attack_events_before_their_next_emission_and_delivers_one_outcome(
        b = {
            let mut wave = contact_projectile(false, true);
            wave.volume().hit.power = Power::Fixed(100);
            let mut battle = projectile_battle([actor(Party), target()], 1, 30, wave.clone(), [3])?;
            battle.play(Start(1, 0, 1))?;
            fire(&mut battle, wave, 77, 0, [0.; 3])?;
            battle
        }
    ) {
        Wait(2) -> lethal => [
            hits(&lethal) => [(ProjectileId(1), ActorId(1))],
            lethal.cues.contains(&Cue::Interrupted { action: ActionId(1) }),
            !lethal.has_cue(|cue| matches!(cue, Cue::ProjectileStarted { .. })),
            lethal.outcome.is_none(), lethal.recognized_result => None,
        ];
        Tick -> recognized => [
            recognized.recognized_result => Some(BattleResult::Victory), recognized.outcome.is_none(),
        ];
        {
            b.retire_combat()?;
            let frame = finish_victory(b)?;
        } => [
            b.actors()[1].hp => 0, b.owns_outcome(frame.outcome.as_ref().unwrap()),
            frame.projectiles.is_empty(),
        ];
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
