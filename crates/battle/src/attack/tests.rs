use super::*;
use crate::tests::prelude::*;
use crate::{
    ActionDefinition, ActionRequest, ArteScene, EffectAppearance, HitCondition, HitRule, Power,
    ProtectionMode,
    Side::{Enemy, Party},
    SpellSlot::{Primary, Secondary},
    tests::{
        action_request, attack_mut, contact_projectile, fixed_melee, prepared_action, technique,
    },
};
use crate::{
    Activity::{Action, Idle, Recovering, Stunned},
    BattleClock,
    tests::{attack_pose, scenario::Step},
};
use AttackEvent as Event;
use std::iter::repeat_n;

const OWNER: ActorId = ActorId(0);
const TARGET: ActorId = ActorId(1);
const ATTACK: Step = Start(0, 0, 1);

// A row groups the events authored for one tick. Keep source order within
// the row, including multiple launches on the same actor visit.
macro_rules! events {
    ($($tick:expr => [$($event:expr),+ $(,)?]),+ $(,)?) => {
        vec![$($(($tick, Event::from($event))),+),+]
    };
}

const IMPACT: EffectAppearance = EffectAppearance::fixture(1, 7);

impl ActionDefinition {
    pub(crate) fn timeline(end: u16, cost: u16, events: impl Into<Vec<(u16, Event)>>) -> Self {
        let mut attack = PreparedAttack::new(end);
        attack.events = events.into();
        ActionDefinition::attack(attack, cost)
    }
}
fn sound(id: u16) -> Event {
    Event::sound(Some(Sound::Cue(id)))
}
fn forward(speed: f32) -> Event {
    Op::forward(speed).into()
}
fn cutin(scene: ArteScene, hold_ticks: u16) -> Event {
    Event::Cutin {
        scene,
        image: 0,
        duration: 10,
        hold_ticks,
    }
}
impl AttackEvent {
    pub(crate) fn pass_through(enabled: bool) -> Self {
        Self::Command(Op::PassThrough {
            enabled,
            duration: 0,
        })
    }

    pub(crate) fn strike(mut definition: Arc<MeleeDefinition>, duration: u16) -> Self {
        Arc::make_mut(&mut definition).duration = duration;
        Self::Contact(definition)
    }

    pub(crate) fn land(
        settle: Option<u16>,
        effect: Option<EffectAppearance>,
        recovery_pose: Option<AttackPose>,
    ) -> Self {
        Self::Land {
            pose: None,
            effect,
            settle,
            recovery_pose,
        }
    }
}

#[test]
fn steal_bonus_draws_before_the_use_gate_and_only_counts_on_success() -> Result<()> {
    let odds = StealBonusOdds {
        minimum_uses: 7,
        base_percent: 30,
        luck_divisor: 4u16.try_into()?,
        max_count: 5u8.try_into()?,
    };
    // The first roll is 35. Luck of 24 lowers it just below the threshold.
    for (uses, luck, count) in [(6, 24, 0), (7, 23, 0), (7, 24, 5)] {
        let mut random = crate::Random::new(3);
        let mut expected = random;
        expected.next_u16();
        if count > 0 {
            expected.next_u16();
        }
        observe!(steal_bonus_count(odds, uses, luck, &mut random) => count, random => expected);
    }
    Ok(())
}

fn movement_battle(events: Vec<(u16, AttackEvent)>) -> Result<Battle> {
    let action = ActionDefinition::timeline(40, 0, events);
    let mut owner = actor(Party);
    owner.heading = 90.;
    owner.move_and_face([1., 0., 0.]);
    let target = actor(Enemy).at([100., 0., 0.]);
    prepared_action([owner, target], action).finish()
}

fn attack_request(target: ActorId) -> ActionRequest {
    OWNER.request(ActionKey(0), target)
}

fn movement_input(tick: u16) -> Step {
    if tick == 0 { ATTACK } else { Tick }
}

fn scripted(
    actors: impl IntoIterator<Item = impl Into<Actor>>,
    action: ActionDefinition,
) -> Result<Battle> {
    let mut prepared = prepare_actors(actors, 1);
    prepared.resources.actions.insert(action);
    prepared.finish()
}

fn admitted_attack(
    actors: impl IntoIterator<Item = impl Into<Actor>>,
    action: ActionDefinition,
    target: ActorId,
) -> Result<Battle> {
    let mut battle = scripted(actors, action)?;
    battle.start_admitted_action(attack_request(target))?;
    Ok(battle)
}

fn blend_pose() -> AttackPose {
    crate::AttackPose {
        repeat: true,
        ..attack_pose(1, 0, 0.5, 3)
    }
}

fn melee_contact(hit: HitRule, duration: u16) -> AttackEvent {
    Event::strike(fixed_melee(hit, 5., 5.), duration)
}

fn landing_contact(duration: u16) -> AttackEvent {
    melee_contact(
        HitRule {
            arte: true,
            ..crate::tests::fixed_hit(1)
        },
        duration,
    )
}

#[test]
fn mystic_combo_spans_the_gap_only_for_shots_with_contact() -> Result<()> {
    use resonance_content::battle_martial::{ProjectileCondition, ProjectileVariant};

    let shot = Arc::new(contact_projectile(false, false));
    let odds = StealBonusOdds {
        minimum_uses: 0,
        base_percent: 100,
        luck_divisor: NonZeroU16::MIN,
        max_count: std::num::NonZeroU8::MIN,
    };
    let lucky = ProjectileCondition::Luck {
        minimum_uses: 0,
        luck_divisor: NonZeroU16::MIN,
    };
    let hammer = |fallback, variants| {
        Event::HammerProjectile(Arc::new(HammerProjectile {
            fallback,
            variants,
            ring: None,
        }))
    };
    for (pending, definition) in [(true, shot), (false, Arc::default())] {
        let variant = ProjectileVariant {
            when: lucky,
            projectile: definition.clone(),
        };
        for launch in [
            Event::StealBonus {
                projectile: definition.clone(),
                odds,
            },
            Event::ContactBurst {
                definition: definition.clone(),
                appearance: None,
            },
            Event::CycloneContact {
                definition: definition.clone(),
                appearance: IMPACT,
                capture: None,
            },
            Event::projectile(definition.clone()),
            Event::Projectile {
                definition: definition.clone(),
                shot: ProjectileShot {
                    height: Some(0.),
                    ..Default::default()
                },
            },
            hammer(definition, vec![]),
            hammer(Arc::default(), vec![variant]),
        ] {
            let mut battle = movement_battle(events! {
                0 => [Event::MarkCycloneTarget(IMPACT), landing_contact(1)],
                30 => [launch.clone()],
            })?;
            let caps = &mut battle.rules_mut().actor_setup[0].techniques[0].capabilities;
            caps.family = Some(crate::ArteFamily::Finisher);
            caps.requires_overlimit = true;
            battle.actors[0].overlimit = crate::OverLimit::active(100)?;
            battle.actors[1].position[0] = 0.;
            battle.actors[1].body.collider = Some(crate::Collider::sphere(1.));
            let first = battle.play(ATTACK)?;
            assert_eq!(battle.actors[1].reaction.combo_hits, 1);
            assert_eq!(battle.mystic_pending(TARGET), pending);
            // Leave the other target intact to catch a launch using the wrong one.
            let sequence = battle.sequence_mut(&first.actions[0].0).unwrap();
            match launch {
                Event::ContactBurst { .. } => sequence.contact_target = None,
                Event::CycloneContact { .. } => sequence.cyclone_target = None,
                _ => continue,
            }
            assert!(!battle.mystic_pending(TARGET));
        }
    }
    Ok(())
}

#[test]
fn speculative_voice_choices_replay_without_spending_combat_rolls() -> Result<()> {
    let options: Arc<[_]> = [Sound::Stream(1), Sound::Stream(2), Sound::Stream(2)].into();
    let voice = Event::VoiceChoice {
        options: options.clone(),
        elemental_change: None,
        short_if_delayed: None,
    };
    let events = (0..16).map(|tick| (tick, voice.clone())).collect();
    let mut battle = movement_battle(events)?;
    let mut silent = movement_battle(Vec::new())?;
    let mut expected = battle.voice_random;
    for tick in 0..16 {
        let mut prediction = battle.clone();
        let take = options[expected.next_u32() as usize % options.len()];
        for state in [&mut prediction, &mut battle] {
            let frame = state.play(movement_input(tick))?;
            assert_cue!(frame.cues, Cue::Voice { sound, action: Some(_), .. } if *sound == take);
        }
        silent.play(movement_input(tick))?;
        assert_eq!(battle.random_state(), silent.random_state());
    }
    Ok(())
}

#[test]
fn authored_offsets_keep_live_root_aim_and_world_origins_distinct() -> Result<()> {
    let mut battle = movement_battle(Vec::new())?;

    battle.actors[1].body.center_offset = [0., 80., 0.];
    let offset = [10., 5., 20.];
    use resonance_content::battle_action::AttackOrigin::*;
    let rotated = true;
    let root = TargetRootOffset { offset, rotated };
    let aim = TargetAimOffset { offset, rotated };
    let world = WorldOffset { offset, rotated };
    let clamped = TargetAimHeight {
        minimum_height: 200.,
    };
    for (position, origin, expected) in [
        ([100., 40., 200.], root, [120., 45., 190.]),
        ([100., 40., 200.], aim, [120., 125., 190.]),
        ([100., 40., 200.], world, [20., 5., -10.]),
        ([150., 40., 200.], root, [170., 45., 190.]),
        ([150., 40., 200.], world, [20., 5., -10.]),
        ([150., 40., 200.], clamped, [150., 200., 200.]),
        ([150., 300., 200.], clamped, [150., 380., 200.]),
    ] {
        battle.actors[1].position = position;
        let actual = resolve_origin(origin, &battle, OWNER, TARGET)?.0;
        assert_vector_close(actual, expected, 0.001);
    }
    Ok(())
}

#[test]
fn action_pause_holds_gameplay_and_resumes_pending_events_once() -> Result<()> {
    let mut battle = movement_battle(vec![
        (1, Event::Command(Op::BattlePause(3))),
        (2, sound(123)),
    ])?;
    battle.play(ATTACK)?;
    let entered = battle.idle()?;
    assert_eq!(battle.timed_hold_remaining(), Some(3));
    let age = battle.runtime[0].task().action().unwrap().age;
    battle.play(Pause)?;
    assert_eq!(battle.timed_hold_remaining(), Some(3));
    let held = (BattleClock::Rescue(OWNER), age, true, true);
    battle.trace(repeat_n((Tick, held), 3), |b, f| {
        let age = b.runtime[0].task().action().unwrap().age;
        (f.clock, age, f.actors == entered.actors, f.cues.is_empty())
    })?;
    assert!(battle.timed_hold_remaining().is_none());
    let resumed = battle.idle()?;
    assert_eq!(resumed.clock, BattleClock::Running);
    assert_cue!(resumed.cues, Cue::Sound { .. });
    assert_cue!(not battle.idle()?.cues, Cue::Sound { .. });
    assert!(movement_battle(vec![(0, Event::Command(Op::BattlePause(0)))]).is_err());
    Ok(())
}

#[test]
fn weighted_action_voice_selects_one_line_and_validates_probability() -> Result<()> {
    use resonance_content::battle_voice::Choice;
    let streams = [Sound::Stream(11), Sound::Stream(22)];
    let cues = [Sound::Cue(10), Sound::Cue(20)];
    let event = |first_chance, sounds: [Sound; 2]| Event::WeightedVoice {
        choice: Choice {
            sounds: sounds.map(Some),
            first_chance,
        },
        priority: VoicePriority::Action,
    };
    for (chance, sounds) in [(0, streams), (50, cues), (100, streams)] {
        let mut battle = movement_battle(vec![(0, event(chance, sounds))])?;
        let before = battle.random_state();
        let frame = battle.play(ATTACK)?;
        assert_eq!(battle.random_state(), before);
        let lines: Vec<_> = frame
            .cues
            .iter()
            .filter(|cue| matches!(cue, Cue::Voice { .. }))
            .collect();
        assert!(matches!(
            lines.as_slice(),
            [Cue::Voice { action: Some(_), sound, priority: VoicePriority::Action, .. }]
            if (*sound == sounds[0] && chance > 0) || (*sound == sounds[1] && chance < 100)
        ));
    }
    assert!(movement_battle(vec![(0, event(101, streams))]).is_err());
    let choice = Choice {
        sounds: [Some(Sound::Stream(11)), None],
        first_chance: 75,
    };
    observe!(choice.select(74) => Some(Sound::Stream(11)), choice.select(75) => None);
    Ok(())
}

resonance_content::scenarios! {
    setup {
        let dash = |duration, max_distance| Op::TraverseTarget {
            duration, clearance: 70., max_distance,
        };
    }

    target_traversal_eases_to_a_capped_endpoint_including_admission(
        (at, duration, limit) in [(0, 1, 200.), (1, 1, 200.), (0, 9, 200.), (16, 9, 200.), (10, 14, 240.)]
    ) {
        for direction in [[1., 0., 0.], [-1., 0., 0.], [0.6, 0., 0.8]] {
            for range in [40_f32, 100., 120., 130., 131., 500., 2000.] {
                let mut battle = movement_battle(events! { at => [dash(duration, limit)] })?;
                let start = [10., 0., 20.];
                let along = |distance| std::array::from_fn(|i| start[i] + direction[i] * distance);
                battle.actors[0].position = start;
                battle.actors[1].position = along(range);
                let distance = (range + 70.).min(limit);
                let mut speeds = Vec::new();
                for tick in 0..=at + duration {
                    // Lift the long pass during windup. A grounded target
                    // must not pull the horizontal traversal down.
                    if duration == 14 && tick == at {
                        let owner = &mut battle.actors[0];
                        owner.set_vertical_motion(12., 0.);
                        owner.movement.gravity = 0.;
                    }
                    battle.play(movement_input(tick))?;
                    let owner = &battle.actors[0];
                    let completed = (tick + 1).saturating_sub(at).min(duration);
                    let t = f32::from(completed) / f32::from(duration);
                    let mut expected = along(distance * t * t * (3. - 2. * t));
                    if duration == 14 && tick >= at {
                        expected[1] = 12.;
                    }
                    assert_vector_close(owner.position, expected, 0.001);
                    if (at..at + duration).contains(&tick) {
                        speeds.push(owner.movement.forward);
                    }
                }
                let within_limit = |speed: f32| match duration {
                    9 => speed <= 34.,
                    14 => speed < 26.,
                    _ => speed <= limit,
                };
                assert!(speeds.iter().all(|&speed| speed > 0. && within_limit(speed)));
                if duration > 1 {
                    let middle = speeds[speeds.len() / 2];
                    assert!(speeds[0] < middle && *speeds.last().unwrap() < middle);
                }
                assert_eq!(battle.actors[0].movement.forward, 0.);
            }
        }
    }

    target_traversal_captures_its_range_at_launch_and_does_not_chase {
        let mut battle = movement_battle(events! { 2 => [dash(9, 200.)] })?;
        battle.play(ATTACK)?;
        battle.idle()?;
        // A target leaving range during the windup must not increase dash speed.
        battle.actors[1].position[0] = 2000.;
        battle.idle()?;
        // Nor may subsequent target motion drag the captured endpoint along.
        battle.actors[1].position[0] = -2000.;
        battle.play(Wait(10))?;
    } => [(battle.actors[0].position[0] - 200.).abs() < 0.001];

    target_traversal_requires_a_positive_finite_travel_limit(
        limit in [0., -1., f32::INFINITY, f32::NAN]
    ) {
        let result = movement_battle(events! { 0 => [dash(9, limit)] });
    } => [result.is_err()];

    target_traversal_expiry_preserves_following_motion_after_hit_stop {
        let mut battle = movement_battle(events! {
            1 => [dash(2, 200.)],
            3 => [forward(5.), Op::Acceleration(2.), Op::Braking(0.25)],
        })?;
        battle.play(ATTACK)?;
        battle.idle()?;
        assert_eq!(battle.actors[0].position[0], 85.);
        battle.actors[0].hit_stop = 3;
        battle.trace([(Wait(3), 85.), (Tick, 170.), (Tick, 175.)], |b, _| {
            b.actors[0].position[0]
        })?;
        let movement = &battle.actors[0].movement;
        observe!(movement.forward => 6.75, movement.acceleration => 2., movement.braking => 0.25);
        battle.idle()?;
    } => [battle.actors[0].position[0] => 181.75];
}

#[test]
fn ordinary_move_keeps_its_admission_hold() -> Result<()> {
    let mut battle = movement_battle(events! { 0 => [forward(5.), Op::Braking(0.)] })?;
    let mut hasted = battle.clone();
    battle.trace([(ATTACK, 0.), (Tick, 5.)], |b, _| b.actors[0].position[0])?;
    hasted.actors[0].haste = crate::ActionRate::new(100, 1);
    hasted.play(ATTACK)?;
    assert_eq!(hasted.actors[0].position, battle.actors[0].position);
    Ok(())
}

#[test]
fn opening_normals_keep_faster_momentum_but_other_forward_rows_assign_speed() -> Result<()> {
    use crate::NormalAttack::*;
    for (normal, links, expected) in [
        (Some(Neutral), 0, 9.),
        (Some(Thrust), 0, 9.),
        (Some(Low), 0, 9.),
        (Some(Rising), 0, 6.),
        (Some(Finisher), 0, 6.),
        (Some(Neutral), 1, 6.),
        (None, 0, 6.),
    ] {
        let mut prepared = crate::companion::tests::prepared()?;
        prepared.actors[2].control = Control::Manual;
        let key = if let Some(normal) = normal {
            ActionKey(normal as usize)
        } else {
            let mut action = prepared.resources.actions.entries[0].clone();
            attack_mut(&mut action).normal = None;
            prepared.resources.actions.insert(action)
        };
        prepared.attack_mut(key.0).events = vec![(0, forward(6.))];
        let mut battle = prepared.finish()?;
        let id = battle.admit(action_request(2, key, 3))?;
        let mut sequence = battle.take_sequence(ActorId(2), id).unwrap();
        battle.actors[2].movement.forward = 9.;
        battle.runtime[2].combo.normal_links = links;
        battle.step_sequence(
            &mut sequence,
            crate::action::Step::Tick,
            &mut crate::item::Unavailable,
        )?;
        assert_eq!(
            battle.actors[2].movement.forward, expected,
            "{normal:?}, links {links}"
        );
    }
    Ok(())
}

#[test]
fn nearby_ally_recovery_uses_recipient_traits_and_excludes_ineligible_actors() -> Result<()> {
    let heal = Event::Command(Op::HealOtherAllies {
        radius: 220.,
        percent: 5,
        tint: None,
    });
    let action = ActionDefinition::timeline(3, 0, [(1, heal)]);
    let mut actors = vec![actor(Party); 5];
    // The boundary is inclusive and range ignores airborne world Y.
    actors[1].position = [220., 800., 0.];
    actors[1].equipment.max_hp = 200;
    actors[1].equip_ex([Ex::Boost, Ex::LuckyRecovery]);
    actors[1].equipment.luck = u16::MAX;
    actors[2].position = [220.01, 0., 0.];
    actors[3].side = Enemy;
    actors[4].mark_dead();
    let mut battle = admitted_attack(actors, action, ActorId(3))?;
    let frame = battle.play(Wait(2))?;
    let hp = battle.actors.iter().map(|actor| actor.hp);
    assert!(hp.eq([50, 62, 50, 50, 0]));
    let recovered = cue_values!(frame.cues,
        Cue::Recovered {actor, nominal, applied, floating: true, ..}
            => (*actor, *nominal, *applied)
    );
    assert!(recovered.eq([(TARGET, 12, 12)]));
    Ok(())
}

#[test]
fn direct_sleep_respects_stun_resistance_and_expires() -> Result<()> {
    let sleep = Event::Command(Op::AfflictOpponents {
        groups: vec![vec![Condition::Sleep]],
        value: 0,
        dispel: false,
    });
    let mut battle = admitted_attack(
        vec![actor(Enemy), actor(Party), actor(Party)],
        ActionDefinition::timeline(3, 0, [(1, sleep)]),
        TARGET,
    )?;
    battle.actors[1].reaction.stun.resistance = 100;
    battle.actors[2].reaction.stun.resistance = 50;
    battle.play(Wait(2))?;
    assert!(!battle.actors[1].conditions.sleeping());
    assert!(battle.actors[2].conditions.sleeping());
    battle.play(Wait(90))?;
    assert!(!battle.actors[2].conditions.sleeping());
    Ok(())
}

#[test]
fn opponent_affliction_respects_protection_and_immunity() -> Result<()> {
    use crate::conditions::{ConditionLabel, ConditionSet, Conditions, Cure, Layers};
    use Condition::{AttackDown, DefenseUp, Flare, Paralysis, PhysicalProtection, PoisonSevere};
    let afflict = |physical, magical| {
        Event::Command(Op::AfflictOpponents {
            groups: vec![vec![physical], vec![magical]],
            value: -20,
            dispel: true,
        })
    };
    let events = events! {
        1 => [afflict(PoisonSevere, AttackDown)],
        2 => [afflict(Paralysis, AttackDown)],
    };
    let action = ActionDefinition::timeline(3, 0, events);
    let mut protected = actor(Party).with_ex([Ex::AilmentResistance]);
    protected.conditions = Conditions::new(Layers {
        base: ConditionSet::of(&[PhysicalProtection, DefenseUp, Flare]),
        immunity: AttackDown.into(),
        ..Default::default()
    });
    let mut dead = actor(Party);
    dead.mark_dead();
    let mut guarded = actor(Party);
    guarded.equipment.ex = [Ex::PhysicalAilmentGuard, Ex::MagicalAilmentGuard].into();
    let mut battle = admitted_attack(
        vec![actor(Enemy), protected, actor(Party), dead, guarded],
        action,
        TARGET,
    )?;
    battle.idle()?;
    assert!(battle.actors[1].conditions.base().contains(Flare));
    let mut expected = battle.random;
    // Six group choices, four chances outside S. Guard, one physical resistance.
    for _ in 0..11 {
        expected.next_u16();
    }
    let frame = battle.idle()?;
    assert_eq!(battle.random.state(), expected.state());
    for (actor, expected) in [
        (0, &[][..]),
        (1, &[PhysicalProtection, DefenseUp]),
        (2, &[PoisonSevere, AttackDown]),
        (3, &[]),
        (4, &[]),
    ] {
        assert_eq!(
            battle.actors[actor].conditions.base(),
            ConditionSet::of(expected),
            "actor {actor}"
        );
    }
    assert_eq!(battle.actors[2].conditions.magnitude(AttackDown), -20);
    assert_cue!(
        frame.cues,
        Cue::ConditionLabel {
            actor: ActorId(4),
            kind: ConditionLabel::ExSkillEffect,
            ..
        }
    );
    let target = &mut battle.actors[2];
    // The target's first poison visit follows the attacker's turn.
    assert_eq!(target.conditions.periodic_effects()[0].remaining, 360);
    target.conditions.cure(Cure::Physical);
    assert!(!target.conditions.needs_cure(Cure::Physical));
    // The hidden clock counts down, rearms, and approaches the next pulse.
    for _ in 0..360 + 1 + 29 {
        assert!(!target.advance_conditions(true));
    }
    assert_eq!(target.conditions.periodic_effects()[0].remaining, 331);
    target
        .conditions
        .apply_hit(crate::damage::certain_condition(PoisonSevere));
    assert!(target.advance_conditions(true));
    assert_eq!(target.conditions.periodic_effects()[0].remaining, 330);
    battle.idle()?;
    let target = &mut battle.actors[2];
    for _ in 0..=1800 {
        target.advance_conditions(true);
    }
    assert!(target.conditions.base().contains(Paralysis));
    assert!(target.conditions.base().contains(AttackDown));
    Ok(())
}

#[test]
fn self_stun_replaces_the_action_and_counts_its_entry_visit() -> Result<()> {
    let announce = Event::Voice {
        sound: Sound::Cue(809),
        priority: VoicePriority::Announcement,
    };
    let action = ActionDefinition::timeline(
        30,
        0,
        [(0, announce), (0, Event::Command(Op::Stun)), (0, sound(1))],
    );
    let mut battle = admitted_attack([Enemy, Party], action, TARGET)?;
    let frame = battle.idle()?;
    assert_eq!(battle.activity(OWNER), Stunned);
    assert_cue!(
        frame.cues,
        Cue::Voice {
            priority: VoicePriority::Announcement,
            ..
        }
    );
    assert_cue!(not frame.cues, Cue::Sound { sound: Sound::Cue(1), .. });
    battle.trace(repeat_n((Tick, Stunned), 180), |b, _| b.activity(OWNER))?;
    battle.trace(
        [(Tick, (Recovering, false)), (Tick, (Idle, true))],
        |b, _| (b.activity(OWNER), b.actor_command_ready(OWNER)),
    )
}

fn direct_release(slot: crate::SpellSlot, aim: crate::TechniqueTarget) -> AttackEvent {
    Event::ReleaseSpell {
        definition: Arc::new(crate::tests::volley()),
        aim,
        slot,
        effect: Some(IMPACT),
        tint: Default::default(),
        sound: Some(Sound::Cue(123)),
    }
}

#[test]
fn direct_spell_slots_keep_their_aim_and_outlive_a_single_paid_action() -> Result<()> {
    use crate::TechniqueTarget::{Ally, Enemy as Opponent, SelfTarget};
    let ally = ActorId(2);
    for (target, aim, expected) in [
        (TARGET, Ally, ally),
        (TARGET, SelfTarget, OWNER),
        (TARGET, Opponent, TARGET),
        (ally, Opponent, TARGET),
    ] {
        // Both occupied slots are requested again on the second update.
        let releases = [Primary, Secondary].map(|slot| direct_release(slot, aim));
        let events: Vec<_> = (0..=1)
            .flat_map(|at| releases.clone().map(|e| (at, e)))
            .collect();
        let action = ActionDefinition::timeline(2, 7, events);
        let mut owner = actor(Enemy);
        owner.set_test_tp(50, 50);
        let mut battle = scripted([owner, actor(Party), actor(Enemy)], action)?;
        battle.runtime[OWNER].support_target = ally;
        battle.start_admitted_action(attack_request(target))?;
        let mut cues = Vec::new();
        battle.visit([Wait(40)], |b, frame| {
            assert_eq!(frame.actors[OWNER].tp, 43);
            assert_eq!(frame.release_count(), if frame.update == 1 { 2 } else { 0 });
            if frame.update == 6 {
                assert_eq!(b.activity(OWNER), Idle);
                assert_eq!(b.volleys.len(), 2);
                assert!(b.volleys.values().all(|spell| spell.target == expected));
            }
            cues.extend(frame.cues);
        })?;
        let slots = cue_values!(cues, Cue::Released {actor, slot, ..} => (*actor, *slot));
        let effects = cue_values!(cues, Cue::Effect(effect) => (effect.appearance, effect.target));
        observe!(format_args!("aim {aim:?} target {target:?}");
            slots.collect::<Vec<_>>() => [(OWNER, Primary), (OWNER, Secondary)];
            effects.collect::<Vec<_>>() => [(IMPACT, expected); 2];
            count_cues!(cues, Cue::ProjectileStarted { .. }) => 6;
            count_cues!(cues, Cue::Sound { sound: Sound::Cue(123), .. }) => 2;
            count_cues!(cues, Cue::Casting { .. }) => 0;
            battle.volleys.is_empty();
        );
    }
    Ok(())
}

#[test]
fn airborne_entry_is_selected_once_without_repaying() -> Result<()> {
    for airborne in [false, true] {
        let variant = |sound, chain| {
            let events = events! {
                0 => [self::sound(sound)],
                1 => [self::sound(sound + 10)],
            };
            let mut action = ActionDefinition::timeline(12, 7, events);
            let attack = attack_mut(&mut action);
            if chain {
                attack.chain_at = Some(3);
                attack.chain_retry_at = Some(7);
                attack.combo_input_until = Some(10);
            }

            action
        };
        let mut entry = variant(1, false);
        attack_mut(&mut entry).entry = Some(AttackEntry {
            condition: EntryCondition::Airborne,
            alternate: variant(2, true).track(),
        });
        let mut owner = actor(Party);
        owner.position[1] = if airborne { 100. } else { 0. };
        let mut battle = admitted_attack(vec![owner, actor(Enemy)], entry, TARGET)?;
        let chosen = if airborne { 2 } else { 1 };
        let combo = airborne.then_some(crate::control::ComboWindow {
            opens_at: 3,
            retry_at: Some(7),
            ends_at: 12,
            closed_input_ticks: 2,
        });
        for sound in [chosen, chosen + 10] {
            let frame = battle.idle()?;
            assert_eq!(frame.sounds(), [sound]);
            assert_eq!(battle.actors[0].tp, 33);
            assert_eq!(battle.sequences().next().unwrap().combo, combo);
            // A changed height cannot replace the already selected action.
            battle.actors[0].position[1] = if airborne { 0. } else { 100. };
        }
    }
    Ok(())
}

#[test]
fn grave_blade_selects_once_after_payment_and_wind_uses_the_common_clock() -> Result<()> {
    use crate::Element::Earth;
    for (minimum, uses, element, grave) in [
        (200, 198, Some(Earth), false),
        (200, 199, Some(Earth), true),
        (200, 200, None, false),
        (17, 16, Some(Earth), true),
    ] {
        let wind = Event::Command(Op::SecondaryWind {
            enabled: true,
            duration: 2,
        });
        let variant = |id| {
            ActionDefinition::timeline(
                12,
                16,
                events! {
                    1 => [sound(id), wind.clone()],
                },
            )
        };
        let mut alternate = technique(ActionKey(1), 5);
        alternate.element = Some(Earth);
        let mut owner = actor(Party);
        owner.equipment.base_element = element;
        owner.tp = 15;
        let mut prepared = prepare_actors(vec![owner, actor(Enemy)], 1);
        prepared.resources.actions = vec![variant(1), variant(2)].into();
        prepared.resources.actor_setup[0].techniques = vec![technique(ActionKey(0), 4), alternate];
        let mut battle = prepared
            .with_elemental_variants([(TechniqueId(4), Earth, TechniqueId(5), minimum)])?
            .trained(OWNER, &[4], &[(4, uses), (5, 0)])?
            .finish()?;
        battle.play(ATTACK)?;
        assert_eq!(battle.technique_uses(OWNER, TechniqueId(4)), Some(uses));
        assert_eq!(battle.actors[0].tp, 15);
        battle.actors[0].tp = 40;
        battle.play(ATTACK)?;
        let selected = battle.sequences().next().unwrap().action;
        assert_eq!(selected, ActionKey(usize::from(grave)));
        // Changing equipment after admission cannot replace the selected variant.
        battle.actors[0].equipment.base_element = (!grave).then_some(Earth);
        let frame = battle.idle().unwrap();
        assert_eq!(frame.sounds(), [if grave { 2 } else { 1 }]);
        assert_eq!(battle.actors[0].secondary_wind.force[1], 0.2);
        let wind = battle.actors[0].secondary_wind;
        battle.play(Pause).unwrap();
        assert_eq!(battle.actors[0].secondary_wind, wind);
        battle.actors[0].hit_stop = 3;
        battle.trace(
            [0.2, 0.2, 0.].map(|force| (Tick, (false, force))),
            |b, f| {
                let sound = f.has_cue(|cue| matches!(cue, Cue::Sound { .. }));
                (sound, b.actors[0].secondary_wind.force[1])
            },
        )?;
        assert_eq!(battle.technique_uses(OWNER, TechniqueId(4)), Some(uses + 1));
        assert_eq!(battle.actors[0].tp, 24);
    }
    Ok(())
}

#[test]
fn hit_wait_preserves_event_spacing_pause_and_miss_deadline() -> Result<()> {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Contact {
        Miss,
        Ordinary,
        PreviousPose,
        Survives,
        Armored,
        Guarded,
        GuardBreak,
    }
    use Contact::*;
    for (effective, contact, continues, remaining_hp) in [
        (false, Miss, false, 50),
        (false, Ordinary, true, 49),
        (false, PreviousPose, false, 49),
        (true, Miss, false, 50),
        (true, Ordinary, true, 49),
        (true, PreviousPose, true, 49),
        (true, Survives, true, 1),
        (true, Armored, false, 49),
        (true, Guarded, false, 49),
        (true, GuardBreak, false, 49),
    ] {
        let mut target = actor_with_collider(Enemy, 1.);
        if contact == Survives {
            target.hp = 1;
        }
        let previous_pose = contact == PreviousPose;
        target.position[0] = if previous_pose { 0. } else { 1000. };
        let mut rule = crate::tests::fixed_hit(1);
        rule.prevents_defeat = contact == Survives;
        rule.breaks_guard = contact == GuardBreak;
        let mut definition = crate::tests::action(8);
        let attack = attack_mut(&mut definition);
        attack.recovery = 2;
        let wait_at = if previous_pose { 4 } else { 1 };
        let wait = if effective {
            Event::Command(Op::WaitForEffectiveHit { deadline: 6 })
        } else {
            Event::WaitForHit {
                deadline: 6,
                recovery: None,
            }
        };
        attack.events = events! {
            0 => [melee_contact(rule, 6)],
            wait_at => [wait, sound(1)],
            wait_at + 2 => [sound(2)],
        };
        if previous_pose {
            attack.events.insert(1, (1, Event::Pose(blend_pose())));
        } else {
            attack.events.push((7, forward(10.)));
        }
        let mut battle = prepared_action([actor(Party), target], definition).finish()?;
        let action = battle.play(ATTACK)?.first_start(OWNER);
        if previous_pose {
            battle.actors[1].position[0] = 1000.;
        }
        let cues = battle.record([Wait(3)])?;
        assert_cue!(not cues, Cue::Sound { .. });
        assert_eq!(battle.action_age(action), Some(4));
        battle.trace(repeat_n((Pause, Some(4)), 3), |b, _| b.action_age(action))?;
        let last_contact_position = battle.actors[0].position;
        battle.actors[0].position[0] += 100.;
        if contact != Miss && !previous_pose {
            // A waiting window keeps its last geometry while the owner moves.
            battle.actors[1].position = last_contact_position;
        }
        let target = &mut battle.actors[1];
        if contact == Armored {
            target.reaction.armor.threshold = 1;
        }
        if matches!(contact, Guarded | GuardBreak) {
            target.guard.active = true;
            target.guard.break_pressure = 10;
            target.facing_direction = [0., 0., -1.];
        }
        let mut sounds = Vec::new();
        battle.idle_until(30, |b, frame| {
            for id in frame.sounds().into_iter().filter(|id| matches!(id, 1 | 2)) {
                sounds.push((id, b.action_age(action).unwrap()));
            }
            b.activity(OWNER) == Recovering
        })?;
        let expected = match (continues, previous_pose) {
            (true, true) => vec![(1, 5), (2, 7)],
            (true, false) => vec![(1, 6), (2, 8)],
            _ => Vec::new(),
        };
        observe!(format_args!("{contact:?}, effective={effective}");
            battle.action_age(action) => Some(if continues { 8 } else { 6 });
            sounds => expected;
            battle.actors[1].hp => remaining_hp;
            battle.actors[0].movement.forward => 0.;
        );
    }
    Ok(())
}

#[test]
fn ground_projectiles_choose_distinct_living_targets_at_release() -> Result<()> {
    for living in [1, 3] {
        let mut owner = actor(Party).at([1000., 0., 0.]);
        owner.heading = -90.;
        let mut actors = vec![owner];
        for index in 0..4 {
            let mut target = actor(Enemy).controlled(Control::Manual);
            target.position = [-300. - 200. * index as f32, 0., 0.];
            if index >= living {
                target.mark_dead();
            }
            actors.push(target);
        }
        let mut projectile = contact_projectile(false, true);
        projectile.contact = None;
        projectile.lifetime = Some(2);
        let projectile = Arc::new(projectile);
        let shots = Event::GroundProjectiles {
            definitions: [projectile.clone(), projectile],
            retreat: 225.,
        };
        let definition = ActionDefinition::timeline(4, 0, [(2, shots)]);
        let mut battle = prepared_action(actors, definition).finish()?;
        let opening = battle.play(ATTACK)?;
        let action = opening.first_start(OWNER);
        assert!(opening.projectiles.is_empty());
        for (index, target) in battle.actors.iter_mut().enumerate().skip(1) {
            target.position = [-500. * index as f32, 40., 100. * index as f32];
        }
        let mut targets = std::collections::BTreeSet::new();
        battle.visit([Wait(10)], |_, frame| {
            for shot in frame.launches(action) {
                let target = shot.target.index();
                assert!((1..=living).contains(&target) && targets.insert(target));
                let at = target as f32;
                assert_eq!(shot.heading, -90.);
                assert_vector_close(shot.position, [225. - 500. * at, 0., 100. * at], 0.0001);
            }
        })?;
        assert_eq!(targets.len(), living.min(2));
        assert!(battle.projectiles.is_empty());
    }
    Ok(())
}

#[test]
fn cyclone_contacts_use_the_prior_center_in_both_roster_orders() -> Result<()> {
    for (owner, target) in [(OWNER, TARGET), (TARGET, OWNER)] {
        let mut projectile = contact_projectile(false, true);
        projectile.contact = None;
        projectile.clamp_ground = false;
        projectile.lifetime = Some(1);
        let contact = Event::CycloneContact {
            definition: Arc::new(projectile),
            appearance: IMPACT,
            capture: None,
        };
        let action = ActionDefinition::timeline(
            8,
            0,
            events! {
                0 => [Event::MarkCycloneTarget(IMPACT)],
                2 => [contact.clone()],
                4 => [contact],
            },
        );
        let mut actors = vec![actor(Party); 2];
        let enemy = &mut actors[target];
        enemy.side = Enemy;
        enemy.control = Control::Manual;
        enemy.position = [100., 40., 300.];
        enemy.body.center_offset = [0., 80., 0.];
        let mut battle = scripted(actors, action)?;
        let action = battle.admit(owner.request(ActionKey(0), target))?;
        for tick in 0..6 {
            // Publish distinct centers on consecutive updates, so using the
            // live recipient or a cache refreshed earlier in roster order fails.
            battle.actors[target].position =
                [200. + 100. * tick as f32, 50. + 10. * tick as f32, 300.];
            if tick == 2 {
                let age = battle.action_age(action);
                let geometry = battle
                    .runtime
                    .iter()
                    .map(|r| r.geometry)
                    .collect::<Vec<_>>();
                let paused = battle.play(Pause)?;
                assert_eq!(battle.action_age(action), age);
                assert!(battle.runtime.iter().map(|r| r.geometry).eq(geometry));
                assert_cue!(not paused.cues, Cue::ProjectileStarted { .. });
            }
            let center = [100. + 100. * tick as f32, 120. + 10. * tick as f32, 300.];
            let expected = matches!(tick, 2 | 4).then_some(center);
            let frame = battle.idle()?;
            let effects = cue_values!(frame.cues, Cue::InitializedEffect(effect)
                if effect.follow == Some(crate::EffectFollow::Center(target)) => effect.origin);
            observe!(format_args!("cyclone tick {tick}, actor {owner:?}");
                frame.launches(action).map(|p| p.position).collect::<Vec<_>>() => expected.as_slice();
                effects.collect::<Vec<_>>() => expected.as_slice();
            );
        }
    }
    Ok(())
}

#[test]
fn contact_burst_requires_hit_and_samples_moved_victim_once() -> Result<()> {
    for (connects, with_impact) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut victim = actor_with_collider(Enemy, 1.).controlled(Control::Manual);
        victim.position[0] = if connects { 0. } else { 1000. };
        let mut selected = actor(Enemy).controlled(Control::Manual);
        selected.position[0] = 500.;
        let mut projectile = crate::ProjectileDefinition {
            lifetime: Some(2),
            clamp_ground: true,
            ..Default::default()
        };
        let hit = crate::tests::fixed_hit(1);
        let launch = if with_impact {
            Event::ContactBurst {
                definition: Arc::new(projectile),
                appearance: Some(IMPACT),
            }
        } else {
            projectile.motion.origin = crate::ProjectileOrigin::ContactFloor;
            Event::projectile(Arc::new(projectile))
        };
        let definition =
            ActionDefinition::timeline(4, 0, [(0, melee_contact(hit, 1)), (2, launch)]);
        let mut battle = prepared_action([actor(Party), victim, selected], definition).finish()?;
        let action = battle.play(Start(0, 0, 2))?.first_start(OWNER);
        assert_eq!(
            battle.sequence(&action).unwrap().contact_target,
            connects.then_some(TARGET)
        );
        // Use the moved victim, not the opening impact or selected target.
        battle.actors[1].position = [120., 40., 25.];
        let mut cues = Vec::new();
        battle.visit([Wait(20)], |_, frame| {
            for projectile in frame.projectiles {
                assert_eq!(projectile.position, [120., 0., 25.]);
            }
            cues.extend(frame.cues);
        })?;
        let effects = cue_values!(cues, Cue::InitializedEffect(effect) => effect);
        let expected =
            (connects && with_impact).then(|| IMPACT.at(OWNER, TARGET, [120., 0., 25.], 0.));
        assert!(effects.eq(expected.iter()));
        assert_eq!(
            count_cues!(cues, Cue::ProjectileStarted { .. }),
            usize::from(connects)
        );
    }
    Ok(())
}

#[test]
fn direct_defeat_preserves_hp_and_released_projectile_contacts() {
    for (rewards, defeat_first) in [(true, false), (false, false), (true, true), (false, true)] {
        let owner = actor(Enemy);
        let owner_hp = owner.hp;
        let target = actor_with_collider(Party, 1.);
        let target_hp = target.hp;
        let survivor = actor(Enemy).at([1000., 0., 0.]);
        let mut projectile = contact_projectile(false, true);
        projectile.lifetime = Some(6);
        projectile.active = Some([2, 3]);
        let contact = projectile.volume();
        contact.radius = 100.;
        contact.hit.power = Power::Fixed(1);
        let mut events = events! {
            1 => [Event::projectile(Arc::new(projectile)), Op::Defeat { rewards }],
            2 => [sound(1)],
        };
        if defeat_first {
            events.swap(0, 1);
        }
        let mut action = ActionDefinition::timeline(4, 0, events);
        attack_mut(&mut action).recovery = 2;
        let mut battle = prepared_action(vec![owner, target, survivor], action)
            .finish()
            .unwrap();
        battle.set_decision_target(TARGET, OWNER).unwrap();
        battle.play(ATTACK).unwrap();
        let mut defeats = 0;
        for _ in 0..8 {
            let was_available = battle.actors[0].available();
            let frame = battle.idle().unwrap();
            let defeated = was_available && !battle.actors[0].available();
            if defeated {
                defeats += 1;
                assert_eq!(frame.projectiles.len(), 1);
                assert!(frame.actions.is_empty());
                assert_eq!(battle.actors[1].hp, target_hp);
                assert_eq!(battle.target(TARGET), Some(ActorId(2)));
            }
            assert_cue!(not frame.cues, Cue::Sound { .. } | Cue::Defeated { .. });
        }
        assert_eq!(defeats, 1);
        assert_eq!(battle.actors[0].hp, owner_hp);
        assert!(!battle.actors[0].available());
        assert_eq!(battle.actors[1].hp, target_hp - 1);
        assert_eq!(battle.ledger.reward_eligible(OWNER), rewards);
        assert!(battle.ledger.reward_eligible(TARGET));
    }
}

// Both dive tracks reach the floor at age eleven. One is already past its
// nominal end, the other still has a landing window and trailing feedback.
fn dive_to_floor(
    attack: PreparedAttack,
    aim: ActorId,
    cutin_at: Option<u32>,
) -> Result<(Battle, ActionId)> {
    let owner = actor(Party).at([0., 2000., 0.]).with_ex([Ex::AerialArte]);
    let target = actor_with_collider(Enemy, 1.).at([1000., 0., 0.]);
    let mut setup = prepared_action([owner, target], ActionDefinition::attack(attack, 8));
    let row = setup.resources.technique_mut(0, ActionKey(0));
    row.capabilities.aerial = true;
    let mut battle = setup
        .with_camera(crate::CameraDefinition::fixture(true))?
        .finish()?;
    let action = battle.step(attack_request(aim).into())?.first_start(OWNER);
    for age in 1..=10 {
        assert_eq!(battle.action_age(action), Some(age));
        let frame = battle.idle()?;
        let portrait = cutin_at == Some(age);
        let cutins = cue_values!(frame.cues, Cue::Cutin { action, .. } => *action);
        observe!(format_args!("dive age {age}");
            battle.activity(OWNER) => Action;
            battle.actors[TARGET].hp => 50;
            frame.camera_fov_degrees => cutin_at.filter(|&at| (at..at + 2).contains(&age)).map(|_| 30.);
            cutins.collect::<Vec<_>>() => portrait.then_some(action).as_slice();
            frame.sounds() => portrait.then_some(1).as_slice();
        );
    }
    battle.actors[OWNER].position[1] = 0.;
    Ok((battle, action))
}

fn finish_dive(battle: &mut Battle, action: ActionId) -> Result<()> {
    // The completion cue precedes ordinary command admission by one visit.
    for elapsed in 1..=10 {
        let frame = battle.idle()?;
        observe!(format_args!("recovery tick {elapsed}");
            battle.actors[OWNER].tp => 32;
            battle.actors[TARGET].hp => 49;
            battle.action_recovery_remaining(action) => 3u32.checked_sub(elapsed);
            count_cues!(frame.cues, Cue::Completed { action: id } if *id == action) => usize::from(elapsed == 4);
            battle.actor_command_ready(OWNER) => elapsed > 4;
            battle.activity(OWNER) => if elapsed > 4 { Idle } else { Recovering };
        );
    }
    Ok(())
}

#[test]
fn landing_and_contacts_delay_recovery_but_trailing_feedback_does_not() -> Result<()> {
    let mut attack = PreparedAttack::new(0);
    attack.recovery = 3;
    attack.events = events! {
        0 => [Event::land(None, None, None), landing_contact(3)],
        u16::MAX => [sound(1), Event::pass_through(false)],
    };
    let (mut battle, action) = dive_to_floor(attack, OWNER, None)?;
    battle.trace([(Pause, Action), (Tick, Action), (Tick, Action)], |b, _| {
        assert_eq!(b.actors[TARGET].hp, 50);
        b.activity(OWNER)
    })?;
    // Landing may happen after end_at, but the full strike window still runs.
    battle.actors[TARGET].position = [0.; 3];
    battle.idle()?;
    observe!(battle.actors[TARGET].hp => 49, battle.activity(OWNER) => Recovering);
    finish_dive(&mut battle, action)
}

#[test]
fn early_landing_only_applies_pending_armor_cleanup_on_recovery() -> Result<()> {
    use ProtectionMode::{Armor, Escape, None as Unprotected};
    for settle in [0, 4] {
        for (protection, before, cleanup, after) in [
            (Op::ReactionArmor(90), Armor, true, Unprotected),
            (Op::ReactionArmor(90), Armor, false, Armor),
            (Op::TransitionProtection(90), Escape, true, Escape),
        ] {
            let mut events = events! {
                0 => [protection],
                2 => [Event::land(Some(settle), None, None)],
                12 => [sound(1), cutin(ArteScene::Skill(7), 2)],
            };
            if cleanup {
                events.push((12, Op::ReactionArmor(0).into()));
            }
            let mut battle = movement_battle(events)?;
            battle.play(ATTACK)?;
            for age in 1..=2 + settle {
                let frame = battle.idle()?;
                assert_cue!(not frame.cues, Cue::Sound { .. } | Cue::Cutin { .. });
                assert_eq!(
                    battle.actors[0].reaction.protection.mode,
                    if age < 2 + settle { before } else { after }
                );
            }
            assert!(battle.timed_hold_remaining().is_none());
        }
    }
    Ok(())
}

#[test]
fn terminal_landing_keeps_action_age_and_settles_before_recovery() -> Result<()> {
    let landing_effect = EffectAppearance::fixture(7, 3);
    let mut attack = PreparedAttack::new(8);
    attack.recovery = 3;
    attack.chain_at = Some(6);
    attack.chain_retry_at = Some(7);
    attack.combo_input_until = Some(6);
    let wait = Event::WaitForLandingChain { settle: 4 };
    let landing = Event::land(Some(4), Some(landing_effect), Some(blend_pose()));
    let portrait = cutin(ArteScene::Form { arte: 7, owner: 0 }, 0);
    attack.events = events! {
        0 => [Op::ReactionArmor(90), Event::pass_through(true), landing_contact(14)],
        2 => [wait, landing],
        5 => [sound(1), crate::tests::camera_shot(2, 30.), portrait],
        12 => [sound(2), Op::ReactionArmor(0)],
        13 => [Event::pass_through(false)],
    };
    let (mut battle, action) = dive_to_floor(attack, TARGET, Some(5))?;
    let landed_age = battle.action_age(action).unwrap();
    let dive = battle.sequence(&action).unwrap();
    assert!(dive.accepts_combo_input());
    assert!(dive.combo.unwrap().opens_at > landed_age);
    assert!(dive.melee.is_some());
    assert!(battle.bypasses_body_collision(OWNER));
    battle.actors[0].movement.vertical = 0.;
    for elapsed in 0..4 {
        if elapsed == 1 {
            battle.actors[1].position = battle.actors[0].position;
        }
        assert_eq!(battle.action_age(action), Some(landed_age + elapsed));
        battle.play(Pause)?;
        assert_eq!(battle.action_age(action), Some(landed_age + elapsed));
        let frame = battle.idle()?;
        assert_cue!(not frame.cues, Cue::Cutin { .. });
        let landing = battle.sequence(&action).unwrap();
        let window = landing.player_combo_window().unwrap();
        let effects =
            count_cues!(frame.cues, Cue::InitializedEffect(e) if e.appearance == landing_effect);
        let mode = battle.actors[0].reaction.protection.mode;
        let age = landed_age + elapsed;
        observe!(format_args!("landing tick {elapsed}, age {age}");
            frame.sounds() => (age == 12).then_some(2).as_slice();
            window.opens_at => landed_age + 2;
            window.retry_at => Some(landed_age + 3);
            window.ends_at => landed_age + 4;
            landing.accepts_combo_input() => elapsed < 2;
            effects => usize::from(elapsed == 0);
            battle.activity(OWNER) => Action;
            landing.melee.is_some() => elapsed < 2;
            battle.actors[1].hp => if elapsed == 0 { 50 } else { 49 };
            mode == ProtectionMode::Armor => age < 12;
            battle.bypasses_body_collision(OWNER) => age < 13;
        );
    }
    let frame = battle.idle()?;
    resonance_content::assert_member!(frame.model_requests,
        crate::ModelRequest::Play {
            actor: OWNER, motion: MotionBinding { model: ResourceId(1), clip: 0 }, pose,
        } if pose.repeat && pose.blend == 3);
    observe!("recovery";
        battle.action_age(action) => Some(landed_age + 4);
        battle.sequence(&action).unwrap().player_combo_window().is_none();
        battle.action_recovery_remaining(action) => Some(3);
        battle.actors[0].tp => 32;
    );
    finish_dive(&mut battle, action)
}

#[test]
fn late_contact_applies_the_condition_to_the_hit_target_and_recovers_once() -> Result<()> {
    let owner = actor(Party);

    let mut enemy = actor_with_collider(Enemy, 1.).at([1000., 0., 0.]);
    enemy.equipment.luck = 0;
    let hit = HitRule {
        arte: true,
        condition: Some(HitCondition {
            condition: resonance_content::battle_action::Condition::DefenseDown,
            chance: 100,
            value: -10,
        }),
        ..crate::tests::fixed_hit(1)
    };
    let stronger = HitRule {
        power: Power::Fixed(2),
        ..hit
    };
    let mut attack = PreparedAttack::new(24);
    attack.recovery = 2;
    let mut definition = fixed_melee(stronger, 10., 5.);
    Arc::make_mut(&mut definition).duration = 4;
    attack.events = events! {
        8 => [melee_contact(hit, 13)],
        20 => [Event::ContinueContact(definition)],
    };
    let action = ActionDefinition::attack(attack, 4);
    let mut battle = prepared_action([owner, enemy.clone(), enemy], action).finish()?;
    battle.play(Start(0, 0, 2))?;
    battle.play(Wait(17))?;
    let debuff = Condition::DefenseDown;
    assert!(
        battle
            .actors
            .iter()
            .all(|actor| !actor.conditions.effective().contains(debuff))
    );
    // A different enemy enters the active hit volume after the windup.
    battle.actors[1].position = [0.; 3];

    let contact = battle.idle()?;
    assert_cue!(contact.cues, Cue::Hit { actor: TARGET, .. });
    let first = &battle.actors[1].conditions;
    assert_eq!(first.magnitude(debuff), -10);
    assert!(!battle.actors[2].conditions.effective().contains(debuff));
    let duration = first.remaining(debuff).unwrap();
    let action = contact.actions[0].0;
    let mut completions = 0;
    let mut continued_hits = Vec::new();
    for _ in 0..40 {
        // The first victim stays in reach. A second enters only after the
        // original window would expire, inside the enlarged volume.
        battle.actors[1].position = [0.; 3];
        if battle.action_age(action).is_some_and(|age| age >= 22) {
            battle.actors[2].position = [8., 0., 0.];
        }
        let frame = battle.idle()?;
        continued_hits.extend(cue_values!(frame.cues,
            Cue::Hit { actor, result, .. } => (*actor, result.hp_change)));
        completions += count_cues!(frame.cues, Cue::Completed { .. });
    }
    assert_eq!(continued_hits, [(ActorId(2), -2)]);
    assert_eq!(completions, 1);
    assert_eq!(battle.actors[0].tp, 36);
    assert_eq!(battle.activity(OWNER), Idle);
    assert!(battle.actors[1].conditions.remaining(debuff).unwrap() < duration);
    Ok(())
}
