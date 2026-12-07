use super::*;
use crate::conditions::{
    Condition::{PhysicalBarrier, ShortStun, Sleep, Stun as Stunned},
    ConditionSet, Conditions, Layers,
};
use crate::damage::{certain_condition, damage_result};
use crate::tests::scenario::Step::{Tick, Wait};
use crate::tests::{self, count_cues, prepare_actors, prepared};
use crate::{
    ActionId, Activity, Affinity, BattleInput, GuardResult, HitRule, Power,
    Side::{self, Enemy, Party},
};
use anyhow::Result;
use resonance_content::{observe, scenarios};
use std::sync::Arc;

const VICTIM: ActorId = ActorId(1);

fn actor(side: Side) -> Actor {
    tests::actor_with_collider(side, 1.)
}

fn battle() -> Battle {
    let mut prepared = prepared([Party, Enemy].map(actor), 120);
    prepared.resources.actor_setup[0] = Default::default();
    tests::assign_action(&mut prepared, 1, crate::ActionKey(0));
    prepared.finish().unwrap()
}

fn melee() -> HitRule {
    HitRule {
        overlimit_pause: true,
        power: Power::Fixed(8),
        stun_chance: 100,
        hitstun: 20,
        ..tests::hit()
    }
}

fn contact(battle: &mut Battle, rule: HitRule) -> Result<Vec<Cue>> {
    battle.resolve_test_melee(ActorId(0), ActionId(999), rule, 2.)
}

fn sleep_hit() -> HitRule {
    let mut rule = melee();
    rule.kind = crate::DamageKind::Magic;
    rule.stun_chance = 0;
    rule.condition = Some(certain_condition(Sleep));
    rule
}

scenarios! {
    sleep_interrupts_commands_until_the_condition_expires_or_is_cured(
        b = battle(); cure in [false, true]
    ) {
        {
            let request = tests::action_request(1, crate::ActionKey(0), 1);
            let action = b.step(request.into())?.actions[0].0;
            b.actors[VICTIM].reaction.stun.resistance = 50;
            let cues = contact(b, sleep_hit())?;
        } => [
            cues.contains(&Cue::Interrupted { action }), b.activity(VICTIM) => Activity::Sleeping,
            b.action_rejection(request)? => Some(crate::Rejection::Busy),
            b.actors[VICTIM].conditions.remaining(Sleep) => Some(90),
            b.frame(vec![], None).actors[VICTIM].stun_remaining => 0,
        ];
        {
            if cure {
                b.apply_cure(VICTIM, crate::conditions::Cure::Physical, &mut vec![]);
            } else {
                b.play(Wait(90))?;
                assert_eq!(b.activity(VICTIM), Activity::Sleeping);
                b.idle()?;
            }
        } => [!b.actors[VICTIM].conditions.sleeping()];
        { b.idle()?; } => [b.actor_command_ready(VICTIM)];
    }
    repeated_hits_can_refresh_sleep_but_only_damaging_hits_wake(b = battle()) {
        {
            let mut shot = tests::contact_projectile(false, true);
            shot.lifetime = Some(32);
            let rule = shot.contact.as_mut().unwrap();
            rule.hit = HitRule { cooldown: 10, ..sleep_hit() };
            rule.repeat_limit = 3;
            tests::fire(b, shot, 1, 0, [0.; 3])?;
            let remaining = |b: &Battle| b.actors[VICTIM].conditions.remaining(Sleep);
            b.trace(
                [(Wait(2), (42, Some(180))), (Wait(10), (34, Some(180))),
                 (Wait(10), (26, Some(180))), (Wait(10), (26, Some(170)))],
                |b, _| (b.actors[VICTIM].hp, remaining(b)),
            )?;
            b.actors[VICTIM].equipment.affinities[0] = Affinity::Immune;
            contact(b, melee())?;
        } => [remaining(b) => Some(170)];
        {
            b.actors[VICTIM].equipment.affinities[0] = Affinity::Normal;
            contact(b, HitRule { stun_chance: 0, ..melee() })?;
        } => [b.activity(VICTIM) => Activity::Hurt, !b.actors[VICTIM].conditions.sleeping()];
    }
    stun_immunity_and_physical_protection_block_sleep(
        b = battle(); (immunity, base, resistance) in [
            (Sleep.into(), ConditionSet::EMPTY, 0), (Stunned.into(), ConditionSet::EMPTY, 0),
            (ConditionSet::EMPTY, PhysicalBarrier.into(), 0),
            (ConditionSet::EMPTY, ConditionSet::EMPTY, 100),
        ]
    ) {
        {
            let target = &mut b.actors[VICTIM];
            target.conditions = Conditions::new(Layers { immunity, base, ..Default::default() });
            target.reaction.stun.resistance = resistance;
            contact(b, sleep_hit())?;
        } => [b.activity(VICTIM) => Activity::Hurt, !b.actors[VICTIM].conditions.sleeping()];
    }
}

#[test]
fn stun_chance_respects_immunity_resistance_bonuses_and_guarding() -> Result<()> {
    let hit = damage_result(8);
    let mut owner = actor(Party);
    let mut target = actor(Enemy);
    // Immunity is checked after the roll. Suppression and guarding skip it entirely.
    let check_draw = |owner: &Actor, target: &Actor, chance, hit, outcome| -> Result<()> {
        let mut random = crate::state::Random::new(1);
        let stunned = roll(owner, target, chance, hit, |_| Ok(random.next_u16()))?;
        assert_eq!(
            (stunned, random.state() != 1),
            outcome,
            "chance {chance}, {hit:?}"
        );
        Ok(())
    };
    target.conditions = Conditions::immune_to(Stunned);
    for chance in [0, 100] {
        check_draw(&owner, &target, chance, hit, (false, true))?;
    }
    target.conditions = Default::default();
    target.reaction.stun.resistance = 255;
    owner.equipment.stun_ex_bonus = true;
    assert_eq!(chance_percent(&owner, &target, 0), 5);
    owner.reaction.stun.chance_bonus = 100;
    target.reaction.stun.resistance = 0;
    let sample = |expected, value| {
        move |chance: u16| {
            assert_eq!(chance, expected);
            Ok(value)
        }
    };
    assert!(roll(&owner, &target, 0, hit, sample(105, 0))?);
    let guard = GuardResult::FIRST_BLOCK;
    target.time_stop = u16::MAX;
    check_draw(&owner, &target, 100, hit, (false, false))?;
    target.time_stop = 0;
    for result in [
        HitResult {
            protection: crate::HitProtection::Armored,
            ..hit
        },
        HitResult {
            affinity: Affinity::Absorb,
            ..hit
        },
        HitResult { guard, ..hit },
    ] {
        check_draw(&owner, &target, 100, result, (false, false))?;
    }
    let broken = HitResult {
        guard: GuardResult::Broken,
        ..hit
    };
    check_draw(&owner, &target, 100, broken, (true, true))?;
    assert!(roll(&owner, &target, 10, hit, |_| anyhow::bail!("missing draw")).is_err());
    owner.reaction.stun.chance_bonus = 0;
    owner.equipment.stun_ex_bonus = false;
    for (value, expected) in [(3403, true), (30906, true), (47559, false)] {
        assert_eq!(
            roll(&owner, &target, 10, hit, sample(10, value))?,
            expected,
            "roll {value}"
        );
    }
    check_draw(&owner, &target, 0, hit, (false, true))?;
    Ok(())
}

#[track_caller]
fn once<T: PartialEq + std::fmt::Debug>(
    expected: T,
    mut draw: impl FnMut() -> Result<T>,
) -> Result<()> {
    assert_eq!(draw()?, expected);
    assert!(draw().is_err(), "duplicate draw");
    Ok(())
}

scenarios! {
    recorded_random_inputs_require_matching_admission_and_each_draw_exactly_once(b = battle()) {
        {
            use crate::{HammerRing, HitCondition, ProjectileScatter};
            use crate::random_inputs::{
                Ailment, Contact, Critical, CriticalRole, HammerRingLaunch, Key, RecordedInputs,
                Scatter, Stun, Velocity,
            };
            let key = Key {
                clock: 2, owner: ActorId(0), target: VICTIM, action: 1, contact: Contact::Projectile(1),
            };
            let distribution = ProjectileScatter {
                position_range: 4, position_step: 35., lateral_range: 40, lateral_step: 0.1,
            };
            let scatter = Scatter { key, values: [55693, 23658, 13173], distribution };
            let ring = HammerRing {
                count: 10, angle_step: 0.6, speed: 4., speed_jitter: 0.05,
                lift: 7., lift_jitter: 0.1, jitter_range: 50,
            };
            let condition = HitCondition {
                condition: crate::conditions::Condition::Curse, chance: 50, value: 0,
            };
            let ailments = [(false, 4343), (true, 65000)];
            let criticals = [(CriticalRole::Chance, 58405), (CriticalRole::Roll, 3204)];
            let stun = Stun { key, value: 3403, chance_percent: 10 };
            let recording = |scatter, stun| RecordedInputs { scatter, stun, ..Default::default() };
            let recorded = RecordedInputs {
                hammer_ring: vec![HammerRingLaunch {
                    key, index: 2, values: [44012, 6446, 53151], distribution: ring,
                }],
                velocity: vec![Velocity { key, axis: 1, amplitude: 2., value: 33995 }],
                ailments: Some(ailments.map(|(resistance, value)| Ailment {
                    key, condition, resistance, value,
                }).into()),
                criticals: Some(criticals.map(|(role, value)| Critical { key, role, value }).into()),
                ..recording(vec![scatter.clone()], vec![stun.clone()])
            };
            b.next_action = 7;
            b.install_random_inputs(10, recorded)?;
        } => [b.finish_random_inputs().is_err()];
        {
            b.ledger.elapsed_ticks = 10;
            let mut admit = |id| b.verify_random_input_admission(key.owner, ActionId(id));
            assert!(admit(2).is_err());
            admit(7)?;
        } => [b.finish_random_inputs().is_err()];
        {
            let inputs = b.random_inputs.as_mut().unwrap();
            let actual = Key { clock: 12, action: 9, ..key };
            // Neither a different caster nor a different parent grants access.
            inputs.released(VICTIM, Some(ActionId(7)), ActionId(8));
            inputs.released(key.owner, Some(ActionId(6)), ActionId(9));
            for action in [8, 9] {
                assert!(inputs.stun(Key { action, ..actual }, 10).is_err());
            }
            inputs.released(key.owner, Some(ActionId(7)), ActionId(9));
        } => [
            inputs.stun(Key { clock: 11, ..actual }, 10).is_err(),
            inputs.stun(Key { contact: Contact::Projectile(2), ..actual }, 10).is_err(),
            inputs.stun(actual, 11).is_err(),
        ];
        {
            once(3403, || inputs.stun(actual, 10))?;
            let wrong_range = ProjectileScatter { position_range: 5, ..distribution };
        } => [inputs.scatter(actual, wrong_range).is_err()];
        {
            once(scatter.values, || inputs.scatter(actual, distribution))?;
            let wrong_count = HammerRing { count: 9, ..ring };
        } => [inputs.hammer_ring(actual, 1, ring).is_err(),
              inputs.hammer_ring(actual, 2, wrong_count).is_err()];
        {
            once([44012, 6446, 53151], || inputs.hammer_ring(actual, 2, ring))?;
            let parent = Key { action: 7, ..actual };
        } => [
            inputs.velocity(actual, 0, 2.).is_err(), inputs.velocity(actual, 1, 3.).is_err(),
            inputs.velocity(parent, 1, 2.)? => 33995, inputs.velocity(actual, 1, 2.).is_err(),
            inputs.ailment(actual, Some(condition), true).is_err(),
            inputs.critical(actual, CriticalRole::Roll).is_err(),
        ];
        {
            for (role, value) in criticals {
                let inputs = b.random_inputs.as_mut().unwrap();
                once(Some(value), || inputs.critical(actual, role))?;
                assert!(b.finish_random_inputs().is_err());
            }
            let inputs = b.random_inputs.as_mut().unwrap();
            let wrong_chance = HitCondition { chance: 49, ..condition };
        } => [inputs.ailment(actual, None, false).is_err(),
              inputs.ailment(actual, Some(wrong_chance), false).is_err()];
        {
            for (resistance, value) in ailments {
                assert!(b.finish_random_inputs().is_err());
                let inputs = b.random_inputs.as_mut().unwrap();
                once(Some(value), || inputs.ailment(actual, Some(condition), resistance))?;
            }
            b.finish_random_inputs()?;

            let mut attached = battle();
            let body = Key { contact: Contact::Attached, ..key };
            let row = Stun { key: body, ..stun.clone() };
            attached.install_random_inputs(10, recording(vec![], vec![row]))?;
            attached.ledger.elapsed_ticks = 10;
            attached.verify_random_input_admission(key.owner, ActionId(1))?;
            let inputs = attached.random_inputs.as_mut().unwrap();
        } => [
            inputs.stun(actual, 10).is_err(), inputs.stun(Key { clock: 12, ..body }, 10)? => 3403,
        ];
        {
            attached.finish_random_inputs()?;
            let misplaced = Scatter { key: body, ..scatter.clone() };
            let duplicate = recording(vec![scatter.clone(), scatter], vec![stun]);
        } => [battle().install_random_inputs(10, recording(vec![misplaced], vec![])).is_err(),
              battle().install_random_inputs(10, duplicate).is_err()];
    }
}

fn presentation(b: &mut Battle) -> Result<crate::Effects> {
    let mut model = tests::model_definition(7, [(0, 10.), (1, 10.), (2, 10.)]);
    model.reactions.hurt = [Some(1); 2];
    model.reactions.stunned = Some(2);
    model.idle_motions[0] = Some(0);
    b.set_models(tests::models(b.actors(), [None, Some(Arc::new(model))])?);
    let birds = (
        crate::ResourceId(77),
        Arc::new(tests::particle_definition(19)),
    );
    let head = crate::HeadAnchor {
        bone: 0,
        offset: [0., 1., 0.],
    };
    Ok(crate::Effects::new(vec![], None, 1, Default::default())?
        .with_stun_particle(Some(birds))?
        .with_head_anchors(vec![head; 2]))
}

#[test]
fn stun_interrupts_work_and_recovers_without_resuming_it() -> Result<()> {
    for (height, lift) in [(0., 0.), (0., 5.), (1., 0.)] {
        let mut b = battle();
        let mut effects = presentation(&mut b)?;
        let action = b.play(tests::scenario::Step::Start(1, 0, 1))?.actions[0].0;
        b.actors[VICTIM].position[1] = height;
        let mut rule = melee();
        rule.recoil.impulse[1] = lift;
        rule.launch = lift != 0.;
        let cues = contact(&mut b, rule)?;
        observe!("interruption";
            count_cues!(cues, Cue::Interrupted { action: id } if *id == action) => 1;
            b.activity(VICTIM) => Activity::Stunned;
        );
        let mut frame = b.publish(cues);
        b.advance_models(&mut frame, crate::BattleClock::Running, true)?;
        effects.advance(&frame, false)?;
        observe!("impact"; frame.models[0].clip => 1, "keeps hurt pose"; effects.frames().is_empty(););

        // Choose the stun pose before movement. A landing frame still shows hurt.
        let mut selected_stun = false;
        for _ in 0..4 {
            let grounded = b.actors[VICTIM].position[1] == 0.;
            let frame = b.model_step(Tick, true)?;
            effects.advance(&frame, false)?;
            observe!("airborne or landed";
                effects.frames().len() => 1;
                effects.frames()[0].member => 19;
                frame.models[0].clip => if grounded { 2 } else { 1 };
            );
            if grounded {
                selected_stun = true;
                assert!(
                    lift == 0. || frame.actors[VICTIM].position[1] > 0.,
                    "launch still moves upward"
                );
                break;
            }
        }
        assert!(selected_stun, "landed actor selects its stun pose");
        let hp = b.actors[VICTIM].hp;
        let mut animated = false;
        for _ in 0..DURATION + 10 {
            let frame = b.model_step(Tick, true)?;
            effects.advance(&frame, false)?;
            animated |= frame.models[0].clip == 2 && frame.models[0].frame > 0.;
            assert_eq!(
                frame.actors[VICTIM].hp, hp,
                "interrupted healing must not resume"
            );
            if frame.actors[VICTIM].activity == Activity::Recovering {
                observe!("recovery";
                    !b.actor_command_ready(VICTIM);
                    frame.models[0].clip => 2, "retains outgoing pose";
                    effects.frames().is_empty(), "clears stun birds";
                );
                break;
            }
        }
        assert!(animated, "continuing stun does not restart its animation");
        assert_eq!(b.activity(VICTIM), Activity::Recovering);
        let mut frame = b.idle()?;
        assert!(b.actor_command_ready(VICTIM));
        b.advance_models(&mut frame, crate::BattleClock::Running, true)?;
        effects.advance(&frame, false)?;
        assert_eq!(
            frame.models[0].clip, 0,
            "idle starts on the following update"
        );
    }
    Ok(())
}

#[test]
fn stun_recovery_and_chirps_follow_the_active_countdown() {
    fn recovery(control: Control, short: bool, struggle: bool) -> (u32, Vec<u32>) {
        let mut target = actor(Party);
        target.control = control;
        target.position = [24., 0., -10.];
        if short {
            target.conditions = Conditions::immune_to(ShortStun);
        }
        let mut prepared = prepare_actors([target, actor(Enemy)], 0);
        let normals =
            tests::normal_controls(&mut prepared.resources.actions, tests::attack(1), [0., 1.]);
        prepared.resources.actor_setup[0].control = Some(Arc::new(crate::ControlDefinition {
            normals,
            walk_speed: 1.,
            run_speed: 1.,
            turn_ticks: 1,
            motions: None,
        }));
        let sound = crate::Sound::Cue(321);
        let mut battle = prepared.with_stun_sound(Some(sound)).finish().unwrap();
        battle.enter_stun(ActorId(0), &mut vec![]);
        let input = |paused, struggle| BattleInput {
            paused,
            controllers: vec![crate::ControlInput {
                horizontal_pressed: i8::from(struggle),
                ..crate::ControlInput::neutral(ActorId(0))
            }],
            ..Default::default()
        };
        let chirp = Cue::sound(ActorId(0), sound, battle.actors[0].audio_position(), 1);
        let mut heard = Vec::new();
        for elapsed in 1..=DURATION + 1 {
            // A single struggle at 161 skips the chirp at 160.
            let frame = battle
                .step(input(false, struggle && elapsed == 20))
                .unwrap();
            let remaining = frame.actors[0].stun_remaining;
            for cue in frame.cues {
                if matches!(cue, Cue::Sound { .. }) {
                    assert_eq!(cue, chirp);
                    heard.push(remaining);
                }
            }
            if remaining == 80 {
                let paused = battle.step(input(true, true)).unwrap();
                assert_eq!(paused.actors[0].stun_remaining, remaining);
                assert!(!paused.cues.contains(&chirp));
            }
            if frame.actors[0].activity == Activity::Idle {
                return (elapsed, heard);
            }
        }
        panic!("stun did not recover");
    }
    let ordinary = &[160, 120, 80, 40][..];
    for (control, short, struggle, ticks, chirps) in [
        (Control::Manual, false, false, 181, ordinary),
        (Control::Manual, true, false, 91, &[80, 40]),
        (Control::SemiAuto, false, true, 179, &[120, 80, 40]),
        (Control::Auto, false, true, 181, ordinary),
    ] {
        let (elapsed, heard) = recovery(control, short, struggle);
        observe!(format_args!("{control:?}, short={short}, struggle={struggle}");
            elapsed => ticks; heard => chirps;
        );
    }
}

#[test]
fn stun_recovers_without_body_artwork() -> Result<()> {
    let mut battle = prepare_actors([Party, Enemy].map(actor), 1).finish()?;
    battle.set_diagnostics(Default::default());
    contact(&mut battle, melee())?;
    assert_eq!(battle.activity(ActorId(1)), Activity::Stunned);
    battle.trace_actor(
        VICTIM,
        [
            (Wait(DURATION - 1), (Activity::Stunned, 1, 42)),
            (Tick, (Activity::Recovering, 0, 42)),
        ],
        |target| (target.activity, target.stun_remaining, target.hp),
    )?;
    assert!(!battle.actor_command_ready(VICTIM));
    battle.idle()?;
    assert!(battle.actor_command_ready(VICTIM));
    assert!(!battle.is_diagnostic());
    battle.recognize_escape(true)?;
    battle.recognize_result();
    assert!(battle.finish_result()?.outcome.is_some());
    Ok(())
}
