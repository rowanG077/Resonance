use super::*;
use crate::TechniqueId;
use crate::WeaponSlot;
use crate::{
    ActionDefinition, ActionId, ActionRequest, Battle, BattleInput, Control, Cue, PreparedBattle,
    ResourceId, Side,
};

mod clocks;
mod delay;
mod facing;
mod guard_cancel;
mod items;
mod preparation;
mod spell_charge;
mod targets;

const CAST: crate::ActionKey = crate::ActionKey(0);
const ALTERNATE: crate::ActionKey = crate::ActionKey(1);
const NORMAL: crate::ActionKey = crate::ActionKey(2);
const LEARNED: crate::ActionKey = crate::ActionKey(9);

const CASTER_TP: u16 = 47;

fn battle(control: Control, duration: u16, tp: u16) -> Battle {
    prepared_cast(control, duration, tp).finish().unwrap()
}

fn native_cast(action: &mut ActionDefinition) -> &mut crate::CastingDefinition {
    let crate::ActionExecution::Casting(cast) = &mut action.execution else {
        panic!("expected casting action")
    };
    Arc::make_mut(cast)
}

fn casting_definition(prepared: &mut PreparedBattle) -> &mut crate::CastingDefinition {
    native_cast(Arc::make_mut(&mut prepared.resources.actions.entries[0]))
}

fn casting_technique(action: crate::ActionKey, catalogue: u16) -> crate::PreparedTechnique {
    crate::PreparedTechnique {
        player_range: [0., 1000.],
        ai_range: [0., 1000.],
        capabilities: crate::TechniqueCapabilities {
            target: crate::TechniqueTarget::Enemy,
            uses_weapon_reach: true,
            ..Default::default()
        },
        ..crate::tests::technique(action, catalogue)
    }
}

fn prepared_cast(control: Control, duration: u16, tp: u16) -> PreparedBattle {
    let mut action = crate::tests::cast(u32::from(duration), 7);
    native_cast(&mut action).recovery = 90;
    let mut actor = crate::tests::actor(Side::Party);
    actor.control = control;
    actor.tp = tp;
    actor.equipment.max_tp = 100;
    let mut prepared = PreparedBattle::new(
        vec![
            (actor, Default::default()),
            (crate::tests::actor(Side::Enemy), Default::default()),
        ],
        vec![action].into(),
        1,
    )
    .unwrap();
    prepared.resources.actor_setup[0]
        .techniques
        .push(casting_technique(CAST, 66));
    prepared
}

fn request() -> BattleInput {
    BattleInput::from(ActionRequest {
        actor: ActorId(0),
        action: CAST,
        target: ActorId(1),
    })
}

fn caster_motion(battle: &Battle) -> crate::MainMotionObservation {
    battle
        .models()
        .unwrap()
        .main_motion_observation(ActorId(0))
        .unwrap()
}

#[test]
fn cast_learning_replaces_only_available_commit_selected_spells() -> anyhow::Result<()> {
    let mut table = crate::tests::learning_catalogue(3, &[1, 2]);
    for row in &mut table.rules[1..] {
        row.required_level = 1;
        row.capabilities.spell = true;
    }
    let catalogue = crate::learning::LearningCatalogue::new(Arc::new(table.build()))?;
    let member = catalogue.prepare_member(crate::learning::LearningEntry {
        character: crate::tests::learning_owner(),
        level: 1,
        balance: 0,
        angel_progress: 1,
        current: [TechniqueId(2)].into(),
        counts: [(TechniqueId(2), 49)].into(),
    })?;
    let attempt = crate::learning::LearningAttempt {
        mode: crate::learning::LearningMode::Casting,
        current: Some(TechniqueId(2)),
        airborne: false,
    };
    assert_eq!(
        member.select_after_count(attempt, |_| true, || 0)?,
        Some(TechniqueId(1))
    );
    for (available, requires_overlimit) in [(false, false), (true, false), (true, true)] {
        let mut prepared = prepared_cast(Control::Manual, 1, 7);
        prepared.resources.actor_setup[0].techniques[0].catalogue = TechniqueId(2);
        if available {
            let mut learned = prepared.resources.actions[CAST].as_ref().clone();
            learned.tp_cost = 9;
            let cast = native_cast(&mut learned);
            cast.recovery = 3;
            let spell = Arc::make_mut(&mut cast.release);
            spell.projectiles.clear();
            spell.recovery = vec![crate::SpellRecovery {
                duration: 1,
                effect_placement: Default::default(),
                flash: None,
                at: 0,
                benefits: vec![crate::SpellBenefit::Stat {
                    condition: crate::conditions::Condition::AttackUp,
                    percent: 15,
                    duration: Some(30),
                }],
                targets: crate::RecoveryTargets::Target,
                effect: None,
            }];
            let learned = prepared.resources.actions.insert(learned);
            assert_eq!(learned, ALTERNATE);
            let mut technique = casting_technique(learned, 1);
            technique.capabilities.target = crate::TechniqueTarget::Ally;
            technique.capabilities.requires_overlimit = requires_overlimit;
            prepared.resources.actor_setup[0].techniques.push(technique);
        }
        let mut battle = prepared
            .with_camera(crate::CameraDefinition {
                leader: ActorId(0),
                stage_pitch: 0.,
                auto_zoom: false,
                yaw_limits: None,
            })?
            .with_technique_learning_members(vec![crate::learning::TechniqueLearningMember {
                actor: ActorId(0),
                member: member.clone(),
            }])?
            .finish()?;
        battle.actors[1].overlimit = crate::OverLimit::active(1000)?;
        let parent = battle.step(request())?.actions[0].0;
        battle.step(BattleInput::default())?;
        assert_eq!(battle.casting_remaining(ActorId(0)), Some(0));
        // Select the eligible base spell at the completed chant's actual commit.
        battle.random = crate::state::Random::new(0);
        let expected = if available { ALTERNATE } else { CAST };
        let mut releases = Vec::new();
        let mut residents = 0;
        let mut learning_start = None;
        if available {
            battle.actors[0].overlimit = crate::OverLimit::active(1000)?;
            battle.actors[1].time_stop = 2;
        }
        for tick in 0..180 {
            let frame = battle.step(BattleInput::default())?;
            releases.extend(frame.cues.iter().filter_map(|cue| match cue {
                Cue::Casting {
                    action,
                    phase: CastPhase::Released,
                    ..
                } => Some(*action),
                _ => None,
            }));
            residents += frame
                .cues
                .iter()
                .filter(|cue| matches!(cue, Cue::Released { .. }))
                .count();
            if tick == 0 {
                let sequence = battle.sequence(&parent).unwrap();
                assert_eq!(sequence.action, expected);
                assert_eq!(sequence.definition.tp_cost, if available { 9 } else { 7 });
                assert_eq!(
                    battle.action_recovery_remaining(parent),
                    if available { None } else { Some(90) }
                );
                if available {
                    assert_eq!(battle.actors[0].overlimit.is_active(), !requires_overlimit);
                    learning_start = Some((
                        sequence.age,
                        battle.actors[1].overlimit.remaining(),
                        battle.ledger.elapsed_ticks,
                        frame.camera,
                    ));
                    assert_eq!(battle.timed_hold_remaining(), Some(60));
                }
            }
            if available && tick <= 60 {
                // Learning holds the world after the enemy's first frozen visit.
                assert_eq!(frame.hourglass_actors.contains(ActorId(1)), tick == 0);
                assert_eq!(frame.actors[1].time_stop, 1);
                assert!(releases.is_empty());
                assert_eq!(residents, 0);
                assert!(battle.projectiles.is_empty());
                assert_eq!(
                    battle.actors[0]
                        .conditions
                        .magnitude(crate::conditions::Condition::AttackUp),
                    0
                );
                let (age, enemy_timer, elapsed, camera) = learning_start.unwrap();
                assert_eq!(battle.sequence(&parent).unwrap().age, age);
                assert_eq!(battle.actors[1].overlimit.remaining(), enemy_timer);
                assert_eq!(battle.ledger.elapsed_ticks, elapsed + tick);
                if tick > 0 {
                    assert_eq!(frame.clock, crate::BattleClock::Learning(ActorId(0)));
                }
                if tick == 30 {
                    assert_ne!(frame.camera, camera);
                    let remaining = battle.timed_hold_remaining();
                    battle.frame_command_menu()?;
                    let paused = battle.step(BattleInput {
                        paused: true,
                        ..Default::default()
                    })?;
                    assert_eq!(paused.camera, frame.camera);
                    assert_eq!(battle.timed_hold_remaining(), remaining);
                    assert_eq!(battle.ledger.elapsed_ticks, elapsed + tick);
                }
            }
            if available && tick == 61 {
                assert_eq!(frame.clock, crate::BattleClock::Running);
                assert_eq!(battle.action_recovery_remaining(parent), Some(3));
                assert_eq!(
                    battle.actors[0]
                        .conditions
                        .magnitude(crate::conditions::Condition::AttackUp),
                    15
                );
                assert!(battle.projectiles.is_empty());
                assert_eq!(releases, [ALTERNATE]);
            }
        }
        assert_eq!(releases, [expected]);
        assert_eq!(residents, 1);
        assert_eq!(battle.actors[0].tp, if available { 7 } else { 0 });
        assert_eq!(
            battle.actors[0].casting_state.previous_spell,
            Some(expected)
        );
        assert!(!battle.is_diagnostic());
        assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(2)), Some(50));
        if available {
            assert_eq!(battle.technique_acquisitions().len(), 1);
            assert_eq!(battle.technique_acquisitions()[0].action, ALTERNATE);
            assert_eq!(
                battle.current_techniques(ActorId(0)),
                Some(&[TechniqueId(1), TechniqueId(2)].into())
            );
            assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(1)), Some(0));
        } else {
            assert!(battle.technique_acquisitions().is_empty());
            assert_eq!(
                battle.current_techniques(ActorId(0)),
                Some(&[TechniqueId(2)].into())
            );
            assert_eq!(
                battle.technique_counts(ActorId(0)),
                Some(&[(TechniqueId(2), 50)].into())
            );
        }
    }
    Ok(())
}

fn incantation(cue: &Cue) -> Option<CastPhase> {
    use CastPhase::{FallbackIncantation, Incantation, SelfIncantation};
    match *cue {
        Cue::Casting {
            phase: phase @ (Incantation | SelfIncantation | FallbackIncantation { .. }),
            ..
        } => Some(phase),
        _ => None,
    }
}

#[test]
fn incantations_follow_the_remaining_cast_clock_and_skip_short_casts() {
    use CastPhase::{FallbackIncantation, Incantation};
    for (duration, accelerated, fallback, expected) in [
        (40, false, None, &[(31, Incantation)][..]),
        (40, true, None, &[(11, Incantation)]),
        (5, false, None, &[]),
        (
            10,
            false,
            Some(4),
            &[(1, Incantation), (7, FallbackIncantation { retry: true })],
        ),
        (
            5,
            false,
            Some(4),
            &[(2, FallbackIncantation { retry: false })],
        ),
        (3, false, Some(4), &[]),
    ] {
        let mut prepared = prepared_cast(Control::Auto, duration, CASTER_TP);
        let cast = casting_definition(&mut prepared);
        cast.incantation_lead = Some(10);
        cast.fallback_incantation_lead = fallback;
        prepared.actors[0].equipment.casting.angel_song = accelerated;
        let mut battle = prepared.finish().unwrap();
        let started = battle.step(request()).unwrap();
        assert!(started.cues.iter().find_map(incantation).is_none());
        let mut spoken = Vec::new();
        for update in 1..=50 {
            let paused = battle
                .step(BattleInput {
                    paused: true,
                    ..Default::default()
                })
                .unwrap();
            assert!(paused.cues.iter().find_map(incantation).is_none());
            let frame = battle.step(BattleInput::default()).unwrap();
            spoken.extend(
                frame
                    .cues
                    .iter()
                    .filter_map(incantation)
                    .map(|phase| (update, phase)),
            );
        }
        assert_eq!(spoken, expected);
    }
}

#[test]
fn casting_advances_through_local_hit_stop_but_menu_holds_the_cast() {
    let has_phase = |frame: &crate::BattleFrame, phase| {
        frame.cues.iter().any(|cue| {
            matches!(cue,
            Cue::Casting { phase: actual, .. } if *actual == phase)
        })
    };
    let mut prepared = prepared_cast(Control::Auto, 20, CASTER_TP);
    casting_definition(&mut prepared).chant = [0, 5, 12]
        .map(|at| {
            (
                at,
                crate::AttackPose {
                    motion: crate::MotionBinding {
                        model: ResourceId(7),
                        clip: at,
                    },
                    start: 0.,
                    end: None,
                    rate: 0.5,
                    blend: 2,
                    repeat: at == 12,
                },
            )
        })
        .into();
    let mut battle = prepared.finish().unwrap();
    battle.actors[0].hit_stop = 20;
    let started = battle.step(request()).unwrap();
    assert!(has_phase(&started, CastPhase::Started));
    assert!(!has_phase(&started, CastPhase::Chanting));
    assert!(
        started
            .model_requests
            .iter()
            .any(|request| matches!(request,
        crate::ModelRequest::Play { motion, .. } if motion.clip == 0))
    );
    let mut poses = vec![0];
    let mut pulses = Vec::new();
    let initial = cast_remaining(&battle);
    for update in 1..=2 {
        let frame = battle.step(BattleInput::default()).unwrap();
        if has_phase(&frame, CastPhase::Chanting) {
            pulses.push(update);
        }
    }
    assert!(cast_remaining(&battle) < initial);
    assert!(battle.actors[0].hit_stop > 0);
    let remaining = cast_remaining(&battle);
    for _ in 0..5 {
        let frame = battle
            .step(BattleInput {
                paused: true,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(cast_remaining(&battle), remaining);
        assert_eq!(frame.actors[0].tp, 47);
        assert!(frame.model_requests.is_empty());
        assert!(
            !frame
                .cues
                .iter()
                .any(|cue| matches!(cue, Cue::Casting { .. }))
        );
    }
    let mut releases = 0;
    for update in 3..223 {
        let frame = battle.step(BattleInput::default()).unwrap();
        for request in &frame.model_requests {
            if let crate::ModelRequest::Play { motion, .. } = request {
                poses.push(update);
                assert_eq!(u32::from(motion.clip), update);
            }
        }
        if has_phase(&frame, CastPhase::Chanting) {
            pulses.push(update);
        }
        assert!(!has_phase(&frame, CastPhase::Started));
        releases += frame
            .cues
            .iter()
            .filter(|cue| matches!(cue, Cue::Released { .. }))
            .count();
    }
    assert_eq!(releases, 1);
    assert_eq!(pulses, [1, 9, 17]);
    assert_eq!(poses, [0, 5, 12]);
    assert_eq!(battle.actors[0].tp, 40);
    let mut ordinary = prepared_cast(Control::Auto, 1000, CASTER_TP)
        .finish()
        .unwrap();
    let mut hasted = prepared_cast(Control::Auto, 1000, CASTER_TP)
        .finish()
        .unwrap();
    hasted.actors[0].haste = crate::ActionRate::new(20, 1800);
    ordinary.step(request()).unwrap();
    hasted.step(request()).unwrap();
    for _ in 0..20 {
        let normal = ordinary.step(BattleInput::default()).unwrap();
        let fast = hasted.step(BattleInput::default()).unwrap();
        assert_eq!(
            has_phase(&normal, CastPhase::Chanting),
            has_phase(&fast, CastPhase::Chanting)
        );
    }
    assert_eq!(cast_remaining(&ordinary) - cast_remaining(&hasted), 4);
    assert_eq!(hasted.actors[0].haste.remaining(), 1779);
}

fn start_cast(battle: &mut Battle) -> ActionId {
    let mut cues = Vec::new();
    battle
        .start(
            ActionRequest {
                actor: ActorId(0),
                action: CAST,
                target: ActorId(1),
            },
            &mut cues,
        )
        .expect("casting admission");
    match cues.as_slice() {
        [Cue::Started { action, .. }] => *action,
        _ => panic!("casting fixture rejected: {cues:?}"),
    }
}

fn cast_remaining(battle: &Battle) -> u32 {
    battle.casting_remaining(ActorId(0)).expect("live cast")
}

#[test]
fn release_survives_forgetting_then_interruption_and_counts_and_pays_once() -> anyhow::Result<()> {
    {
        let prepared = delay::controlled_prepared(Control::Manual, 2, CASTER_TP);

        let mut battle = prepared
            .with_technique_learning_members(vec![crate::tests::counted_techniques(
                ActorId(0),
                &[66],
                &[(66, 49)],
            )])?
            .finish()?;
        let mut frame = battle.step(request())?;
        assert!(matches!(
            battle.activity(ActorId(0)),
            crate::Activity::Casting { .. }
        ));
        battle.forget_technique(ActorId(0), CAST)?;
        assert_eq!(
            battle.technique_is_current(ActorId(0), TechniqueId(66)),
            Some(false)
        );
        let mut releases = 0;
        for _ in 0..200 {
            releases += frame
                .cues
                .iter()
                .filter(|cue| matches!(cue, Cue::Released { .. }))
                .count();
            if releases > 0 {
                break;
            }
            frame = battle.step(BattleInput::default())?;
        }
        assert_eq!(releases, 1);
        assert_eq!(battle.actors[0].tp, 40);
        assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(66)), Some(50));
        battle.step(BattleInput {
            interrupt: vec![ActionId(1)],
            ..Default::default()
        })?;
        assert!(battle.spell_active(ActorId(0), crate::SpellSlot::Primary));
        battle.actors[0].equipment.casting.reducer = true;
        assert_eq!(
            battle.action_quote(ActorId(0), CAST),
            5,
            "a released spell keeps its repeat discount after caster interruption"
        );
        for _ in 0..120 {
            let frame = battle.step(BattleInput::default())?;
            releases += frame
                .cues
                .iter()
                .filter(|cue| matches!(cue, Cue::Released { .. }))
                .count();
        }
        assert_eq!(releases, 1);
        assert_eq!(battle.actors[0].tp, 40);
        assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(66)), Some(50));
        assert!(!battle.spell_active(ActorId(0), crate::SpellSlot::Primary));
    }
    Ok(())
}

#[test]
fn interruption_before_release_does_not_pay_or_record_a_use() -> anyhow::Result<()> {
    let prepared = prepared_cast(Control::Manual, 50, CASTER_TP);
    let mut battle = prepared
        .with_technique_learning_members(vec![crate::tests::counted_techniques(
            ActorId(0),
            &[66],
            &[(66, 49)],
        )])?
        .finish()?;
    battle.step(request())?;
    crate::tests::step_idle(&mut battle, 5)?;
    battle.step(BattleInput {
        interrupt: vec![ActionId(1)],
        ..Default::default()
    })?;
    for _ in 0..100 {
        let frame = battle.step(BattleInput::default())?;
        assert!(
            !frame
                .cues
                .iter()
                .any(|cue| matches!(cue, Cue::Released { .. }))
        );
    }
    assert_eq!(battle.actors[0].tp, 47);
    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(66)), Some(49));
    Ok(())
}

#[test]
fn battle_event_clears_released_spells_and_return_cancels_the_held_cast() -> anyhow::Result<()> {
    for released in [false, true] {
        let mut battle = battle(Control::Manual, if released { 2 } else { 60 }, CASTER_TP);
        let formation: Vec<_> = battle.actors.iter().map(|actor| actor.position).collect();
        battle.step(request())?;
        if released {
            for _ in 0..200 {
                if !battle.projectiles.is_empty() {
                    break;
                }
                battle.step(BattleInput::default())?;
            }
            assert!(!battle.volleys.is_empty());
            assert!(!battle.projectiles.is_empty());
        } else {
            for _ in 0..20 {
                if battle.casting_remaining(ActorId(0)).is_some() {
                    break;
                }
                battle.step(BattleInput::default())?;
            }
            assert!(battle.casting_remaining(ActorId(0)).is_some());
        }
        let actor_action = battle.runtime[0].task().action().map(|(id, _)| *id);
        let pending_spells: Vec<_> = battle.volleys.keys().copied().collect();
        let pending_projectiles: Vec<_> = battle.projectiles.keys().copied().collect();
        let hp = battle.actors[1].hp;
        let tp = battle.actors[0].tp;
        battle.step(BattleInput {
            paused: true,
            ..Default::default()
        })?;
        let cues = battle.clear_event_effects()?;
        assert!(cues.contains(&Cue::ClearEffects));
        for action in pending_spells {
            assert!(cues.contains(&Cue::Interrupted { action }));
        }
        for projectile in pending_projectiles {
            assert!(cues.contains(&Cue::ProjectileExpired { projectile }));
        }
        assert!(battle.volleys.is_empty());
        assert!(battle.projectiles.is_empty());
        assert_eq!(
            battle.runtime[0].task().action().map(|(id, _)| *id),
            actor_action
        );
        for _ in 0..30 {
            battle.step(BattleInput {
                paused: true,
                ..Default::default()
            })?;
        }
        battle.resume_event_combat(&formation)?;
        assert!(battle.runtime[0].task().action().is_none());
        assert!(battle.casting_remaining(ActorId(0)).is_none());
        assert!(!battle.spell_active(ActorId(0), crate::SpellSlot::Primary));
        for _ in 0..120 {
            let frame = battle.step(BattleInput::default())?;
            assert!(frame.projectiles.is_empty());
            assert!(
                !frame
                    .cues
                    .iter()
                    .any(|cue| matches!(cue, Cue::Released { .. }))
            );
        }
        assert_eq!(battle.actors[1].hp, hp);
        assert_eq!(battle.actors[0].tp, tp);
    }
    Ok(())
}

#[test]
fn recovery_pauses_with_the_menu_and_expires() -> anyhow::Result<()> {
    let mut battle = battle(Control::Auto, 5, CASTER_TP);
    battle.step(request())?;
    for _ in 0..100 {
        battle.step(BattleInput::default())?;
        if battle.action_recovery_remaining(ActionId(1)).is_some() {
            break;
        }
    }
    let remaining = battle
        .action_recovery_remaining(ActionId(1))
        .expect("cast entered recovery");
    for _ in 0..8 {
        battle.step(BattleInput {
            paused: true,
            ..Default::default()
        })?;
        assert_eq!(
            battle.action_recovery_remaining(ActionId(1)),
            Some(remaining)
        );
    }
    crate::tests::step_idle(&mut battle, remaining + 1)?;
    assert_eq!(battle.action_recovery_remaining(ActionId(1)), None);
    Ok(())
}

#[test]
fn unaffordable_cast_is_rejected_at_admission() {
    let mut battle = battle(Control::Manual, 1, 6);
    let frame = battle.step(request()).unwrap();
    assert!(frame.cues.contains(&Cue::Rejected {
        actor: ActorId(0),
        reason: crate::Rejection::InsufficientTp
    }));
    assert!(frame.actions.is_empty());
    assert_eq!(battle.actors[0].tp, 6);
}

#[test]
fn spell_admission_and_payment_share_repeat_and_physical_modifiers() {
    for (reducer, previous, cost) in [
        (false, Some(CAST), 7),
        (true, Some(ALTERNATE), 7),
        (true, Some(CAST), 5),
    ] {
        let mut prepared = prepared_cast(Control::Manual, 2, cost);
        prepared.actors[0].equipment.casting.reducer = reducer;
        prepared.actors[0].casting_state.previous_spell = previous;
        prepared.actors[0].equipment.damage.physical_arte_boost = true;
        let mut battle = prepared.finish().unwrap();
        let random = battle.random.state();
        assert_eq!(battle.action_quote(ActorId(0), CAST), u32::from(cost));
        assert_eq!(battle.random.state(), random);
        let started = battle.step(request()).unwrap();
        assert!(
            started
                .cues
                .iter()
                .any(|cue| matches!(cue, Cue::Started { .. }))
        );
        let mut releases = 0;
        for _ in 0..140 {
            let frame = battle.step(BattleInput::default()).unwrap();
            releases += frame
                .cues
                .iter()
                .filter(|cue| matches!(cue, Cue::Released { .. }))
                .count();
        }
        assert_eq!(releases, 1);
        assert_eq!(battle.actors[0].tp, 0);
    }
}

#[test]
fn zero_hp_revival_waits_for_cast_pose_completion() -> anyhow::Result<()> {
    let mut prepared = prepared_cast(Control::Manual, 1, CASTER_TP);
    let spell = Arc::make_mut(&mut casting_definition(&mut prepared).release);
    spell.projectiles.clear();
    spell.origin = crate::SpellOrigin::Target;
    spell.duration = 1;
    spell.recovery = vec![crate::SpellRecovery {
        duration: 1,
        effect_placement: Default::default(),
        flash: None,
        at: 1,
        benefits: vec![crate::SpellBenefit::Resurrect(0)],
        targets: crate::RecoveryTargets::Target,
        effect: None,
    }];
    prepared.resources.actor_setup[0].techniques[0]
        .capabilities
        .target = crate::TechniqueTarget::Ally;
    prepared.actors[1].side = Side::Party;
    prepared.actors[1].hp = 0;
    let mut actors: Vec<_> = prepared
        .actors
        .into_iter()
        .zip(prepared.resources.actor_setup)
        .collect();
    actors.push((crate::tests::actor(Side::Enemy), Default::default()));
    let mut battle = PreparedBattle::new(actors, prepared.resources.actions, 1)?.finish()?;
    let cast_frames = 15.;
    let mut model = crate::tests::model_definition(7, [(0, 1.), (1, cast_frames)]);
    model.reactions.chant = Some(0);
    model.reactions.chant_rate = 0.5;
    model.reactions.cast = Some(1);
    battle.set_models(crate::tests::models(
        battle.actors(),
        [Some(Arc::new(model)), None, None],
    )?);
    battle.step(request())?;
    battle.step(BattleInput::default())?;
    let paid = battle.step(BattleInput::default())?;
    assert_eq!(paid.actors[0].tp, CASTER_TP - 7);
    assert!(
        !paid
            .cues
            .iter()
            .any(|cue| matches!(cue, Cue::Released { .. }))
    );
    assert!(!battle.actors[1].available());
    // Blend updates precede the half-frame release animation.
    for _ in 0..4 + (cast_frames * 2.) as u32 {
        let frame = battle.step(BattleInput::default())?;
        assert!(
            !frame
                .cues
                .iter()
                .any(|cue| matches!(cue, Cue::Released { .. }))
        );
        assert_eq!(frame.actors[0].tp, CASTER_TP - 7);
        assert!(!battle.actors[1].available());
    }
    let release = battle.step(BattleInput::default())?;
    assert!(
        release
            .cues
            .iter()
            .any(|cue| matches!(cue, Cue::Released { .. }))
    );
    assert!(!battle.actors[1].available());
    let next = battle.step(BattleInput::default())?;
    assert_eq!(next.actors[0].tp, CASTER_TP - 7);
    assert!(battle.actors[1].available());
    assert_eq!(battle.actors[1].hp, 0);
    let pose = caster_motion(&battle);
    assert_eq!(pose.clip, 1);
    assert_eq!(pose.frame, pose.end);
    Ok(())
}

#[test]
fn simultaneous_casts_pay_in_turn_as_scene_reservations_end() -> Result<()> {
    let mut prepared = prepared_cast(Control::Manual, 1, CASTER_TP);
    crate::tests::assign_action(&mut prepared, 1, CAST);
    let spell = Arc::make_mut(&mut casting_definition(&mut prepared).release);
    spell.projectiles.remove(0);
    spell.transition_ticks = 2;
    spell.caster_protection =
        Some(resonance_content::battle_scene::CasterProtection::Transition(3));
    spell.reservation = Some(resonance_content::battle_scene::SpellReservation {
        party_protection: 2,
        release_at: 1,
    });
    let mut battle = prepared.finish()?;
    let mut input = request();
    input.actions.push(ActionRequest {
        actor: ActorId(1),
        action: CAST,
        target: ActorId(0),
    });
    let tp = battle.actors[1].tp;
    battle.step(input)?;
    battle.step(BattleInput::default())?;
    // First release, two transition ticks, initialization, then active ticks 0 and 1.
    for _ in 0..6 {
        let frame = battle.step(BattleInput::default())?;
        assert_eq!(frame.actors[0].tp, CASTER_TP - 7);
        assert_eq!(frame.actors[1].tp, tp);
        assert_eq!(battle.casting_remaining(ActorId(1)), Some(0));
    }
    let frame = battle.step(BattleInput::default())?;
    assert_eq!(frame.actors[1].tp, tp - 7);
    assert!(frame.cues.iter().any(|cue| matches!(
        cue,
        Cue::Casting {
            actor: ActorId(1),
            phase: CastPhase::SceneOpening,
            ..
        }
    )));
    Ok(())
}

#[test]
fn release_opening_keeps_scene_timing_and_respects_interruption() -> anyhow::Result<()> {
    use resonance_content::animation::{Channel, Interpolation, Track};

    for (has_opening, interrupt_at, long_release, has_release) in [
        (true, None, false, true),
        (true, Some(10), false, true),
        (true, Some(40), false, true),
        (false, None, false, true),
        (false, None, true, true),
        (false, None, false, false),
        (false, Some(10), false, false),
    ] {
        let mut prepared = prepared_cast(Control::Manual, 1, CASTER_TP);
        let cast = casting_definition(&mut prepared);
        cast.hide_primary_weapons = true;
        let opening = crate::AttackPose {
            motion: crate::MotionBinding {
                model: ResourceId(7),
                clip: 13,
            },
            start: 0.,
            end: None,
            rate: 0.5,
            repeat: false,
            blend: 4,
        };
        let release_pose = crate::AttackPose {
            motion: crate::MotionBinding {
                model: ResourceId(7),
                clip: 12,
            },
            repeat: long_release,
            ..opening
        };
        let release_at = if long_release || !has_release { 0 } else { 26 };
        cast.release_pose = CastReleasePose::Scene {
            opening: has_opening.then_some(opening),
            release: has_release.then_some(release_pose),
            release_loop_start: 0.,
            at: release_at,
        };
        let release = Arc::make_mut(&mut cast.release);
        release.origin = crate::SpellOrigin::SceneFixed { position: [0.; 3] };
        release.transition_ticks = 60;
        release.duration = 70;
        release.projectiles.truncate(1);
        release.projectiles[0].at = 62;
        let mut battle = prepared.finish()?;
        let release_frames = if long_release { 60. } else { 15. };
        let mut model = crate::tests::model_definition(
            7,
            [
                (0, if has_release { 1. } else { 100. }),
                (12, release_frames),
                (13, 1.),
            ],
        );
        model.reactions.chant = Some(0);
        model.reactions.chant_rate = 0.5;
        model.reactions.cast = Some(12);
        for slot in 0..3 {
            model.weapons.push(Arc::new(crate::WeaponDefinition::new(
                WeaponSlot(slot),
                0,
                vec![crate::WeaponLayerDefinition {
                    resource: ResourceId(20 + u32::from(slot)),
                    skeleton: model.skeleton.clone(),
                    motions: Default::default(),
                    playback: crate::WeaponPlayback::Rigid,
                    secondary_motion: vec![],
                    texture_animation: None,
                }],
                vec![],
            )?));
        }
        Arc::make_mut(model.motions.get_mut(&12).unwrap())
            .tracks
            .push(Track {
                bone: 0,
                nodes: vec![std::sync::Arc::new(
                    resonance_content::animation::NodeTrack {
                        visibility: None,
                        bind: resonance_content::animation::Transform::default(),
                        translation: Some(Channel {
                            times: (vec![0., 15.])
                                .into_iter()
                                .map(|frame| frame / 30.)
                                .collect(),
                            interpolation: Interpolation::Linear,
                            values: vec![[0.; 3], [15., 0., 0.]],
                        }),
                        rotation: None,
                        scale: None,
                    },
                )],
            });
        model.weapons.push(Arc::new(crate::WeaponDefinition::body(
            None,
            vec![crate::WeaponLayerDefinition {
                resource: ResourceId(23),
                skeleton: model.skeleton.clone(),
                motions: model
                    .motions
                    .iter()
                    .map(|(&clip, motion)| (clip + 40, motion.clone()))
                    .collect(),
                playback: crate::WeaponPlayback::Body {
                    offset: 40,
                    initial: crate::Playback {
                        clip: 40,
                        ..model.initial
                    },
                },
                secondary_motion: vec![],
                texture_animation: None,
            }],
        )?));
        battle.set_models(crate::tests::models(
            battle.actors(),
            [
                Some(Arc::new(model)),
                Some(Arc::new(crate::tests::model_definition(8, [(0, 100.)]))),
            ],
        )?);
        let mut chanting = battle.step(request())?;
        battle.actors[0].overlimit = crate::OverLimit::active(1000)?;
        let clock = chanting.clock;
        battle.advance_models(&mut chanting, clock, clock == crate::BattleClock::Running)?;
        assert!(
            chanting
                .weapons
                .iter()
                .all(|weapon| weapon.visible == (!weapon.slot.is_some_and(WeaponSlot::is_primary)))
        );
        battle.step(BattleInput::default())?;
        let paid = battle.step(BattleInput::default())?;
        assert_eq!(paid.actors[0].overlimit.remaining(), 998);
        let (resident, parent) = paid
            .cues
            .iter()
            .find_map(|cue| match cue {
                Cue::Released {
                    action,
                    parent: Some(parent),
                    ..
                } => Some((*action, *parent)),
                _ => None,
            })
            .expect("payment must release the scene immediately");
        assert_eq!(paid.actors[0].tp, CASTER_TP - 7);
        let opening_clip = if long_release {
            12
        } else if has_opening {
            13
        } else {
            0
        };
        assert!(paid.cues.contains(&Cue::Casting {
            source: Some(parent),
            actor: ActorId(0),
            action: CAST,
            phase: CastPhase::SceneOpening,
        }));
        assert_eq!(caster_motion(&battle).clip, opening_clip);
        assert_eq!(battle.volleys[&resident].age, 1);
        let held = battle.step(BattleInput {
            paused: true,
            ..Default::default()
        })?;
        assert!(held.cues.is_empty());
        assert_eq!(battle.volleys[&resident].age, 1);
        let enemy_frame = battle
            .models()
            .unwrap()
            .main_motion_observation(ActorId(1))
            .unwrap()
            .frame;
        let mut interrupted_frame = None;
        let mut births = 0;
        let mut previous_cast_blend = 0.;
        for elapsed in 1..=62 {
            if interrupt_at == Some(elapsed) {
                // Use the same ownership cancellation as reactions; gameplay input waits
                // for scene framing, whereas this check must survive any lost parent.
                interrupted_frame = Some(caster_motion(&battle).frame);
                battle.interrupt_actor(ActorId(0), &mut Vec::new());
                battle.enter_idle(ActorId(0));
            }
            let previous_cast_frame = caster_motion(&battle).frame;
            let mut frame = battle.step(BattleInput::default())?;
            assert_eq!(
                frame.cues.contains(&Cue::Casting {
                    source: Some(parent),
                    actor: ActorId(0),
                    action: CAST,
                    phase: CastPhase::Released,
                }),
                elapsed == 61 && !long_release && interrupt_at.is_none(),
            );
            assert_eq!(
                frame.model_requests.contains(&crate::ModelRequest::Play {
                    actor: ActorId(0),
                    motion: release_pose.motion,
                    pose: release_pose.playback(),
                }),
                has_release && elapsed == release_at && interrupt_at.is_none_or(|at| at > elapsed)
            );
            // The host consumes published pose requests while scene framing holds
            // other actors; there is no contact-sampling advance in this phase.
            let clock = frame.clock;
            battle.advance_models(&mut frame, clock, clock == crate::BattleClock::Running)?;
            assert!(frame.weapons.iter().all(|weapon| {
                weapon.visible
                    == (!weapon.slot.is_some_and(WeaponSlot::is_primary)
                        || interrupted_frame.is_some())
            }));
            let pose = caster_motion(&battle);
            if elapsed <= 60 {
                assert_eq!(frame.models[1].frame, enemy_frame);
                if let Some(held_frame) = interrupted_frame {
                    assert_eq!(pose.frame, held_frame);
                } else if !has_release {
                    assert_eq!(pose.clip, 0);
                    assert!(
                        pose.frame > previous_cast_frame
                            || frame.models[0].blend_weight > previous_cast_blend,
                        "an unchanged cast pose must advance its blend or clip"
                    );
                } else if elapsed == 10 && has_opening {
                    assert!(pose.frame > 0., "the scene opening must animate");
                } else if elapsed == 27 {
                    assert!(frame.models[0].blend_weight > 0.);
                } else if elapsed == 40 || elapsed == 60 {
                    assert!(pose.frame > 0.);
                    assert!(frame.models[0].bones[0][3][0] > 0.);
                    // The host can republish a frame without advancing it twice.
                    battle.advance_models(&mut frame, clock, false)?;
                    assert_eq!(caster_motion(&battle).frame, pose.frame);
                }
            }
            previous_cast_blend = frame.models[0].blend_weight;
            let secondary = frame
                .weapons
                .iter()
                .find(|weapon| weapon.slot.is_none())
                .unwrap();
            assert_eq!(secondary.clip, Some(pose.clip + 40));
            assert_eq!(secondary.frame, pose.frame);
            births += frame
                .cues
                .iter()
                .filter(|cue| matches!(cue, Cue::ProjectileStarted { .. }))
                .count();
            assert_eq!(frame.actors[0].tp, CASTER_TP - 7);
            if !has_release || interrupt_at.is_some_and(|at| at < 26) {
                assert_ne!(caster_motion(&battle).clip, 12);
            } else {
                assert_eq!(
                    caster_motion(&battle).clip,
                    if elapsed < release_at {
                        opening_clip
                    } else {
                        12
                    }
                );
                if elapsed <= 60 && interrupted_frame.is_none() {
                    assert!(matches!(
                        &battle.sequence(&parent).unwrap().execution,
                        crate::action::Execution::Casting(_)
                    ));
                }
            }
            assert_eq!(births, usize::from(elapsed == 62));
        }
        assert!(battle.spell_active(ActorId(0), crate::SpellSlot::Primary));
        if long_release {
            let mut recovered = false;
            for _ in 0..130 {
                let previous = caster_motion(&battle);
                let mut frame = battle.step(BattleInput::default())?;
                let clock = frame.clock;
                battle.advance_models(&mut frame, clock, clock == crate::BattleClock::Running)?;
                if !matches!(
                    &battle.sequence(&parent).unwrap().execution,
                    crate::action::Execution::Casting(_)
                ) {
                    assert_eq!(previous.frame, release_frames);
                    assert!(frame.cues.contains(&Cue::Casting {
                        source: Some(parent),
                        actor: ActorId(0),
                        action: CAST,
                        phase: CastPhase::Released,
                    }));
                    recovered = true;
                    break;
                }
            }
            assert!(
                recovered,
                "a looping release must enter recovery after its first cycle"
            );
            assert!(!battle.spell_active(ActorId(0), crate::SpellSlot::Primary));
        }
        // Returning to idle restores held equipment even while the scene survives.
        battle.enter_idle(ActorId(0));
        let mut idle = battle.step(BattleInput::default())?;
        let clock = idle.clock;
        battle.advance_models(&mut idle, clock, clock == crate::BattleClock::Running)?;
        assert!(idle.weapons.iter().all(|weapon| weapon.visible));
    }
    Ok(())
}

#[test]
fn resident_cast_pays_once_then_waits_for_its_release_pose_endpoint() -> anyhow::Result<()> {
    for (clip_frames, recovery_frames) in
        [(3., None), (15., None), (3., Some(6.)), (15., Some(22.))]
    {
        let mut battle = battle(Control::Manual, 1, CASTER_TP);
        let mut model = crate::tests::model_definition(
            7,
            [(0, 1.), (1, clip_frames)]
                .into_iter()
                .chain(recovery_frames.map(|frames| (2, frames))),
        );
        model.idle_motions = [Some(0); 2];
        model.reactions.chant = Some(0);
        model.reactions.chant_rate = 0.5;
        model.reactions.cast = Some(1);
        model.reactions.cast_recovery = recovery_frames.map(|_| 2);
        battle.set_models(crate::tests::models(
            battle.actors(),
            [Some(Arc::new(model)), None],
        )?);
        let released = |frame: &crate::BattleFrame| {
            frame
                .cues
                .iter()
                .any(|cue| matches!(cue, Cue::Released { .. }))
        };
        let chanting = battle.step(request())?;
        assert!(!chanting.actors[0].cast_releasing);
        let chanting = battle.step(BattleInput::default())?;
        assert!(!chanting.actors[0].cast_releasing);
        assert!(!battle.ledger.achievements[0].attacked_or_hit);
        let paid = battle.step(BattleInput::default())?;
        assert_eq!(paid.actors[0].tp, CASTER_TP - 7);
        assert!(paid.actors[0].cast_releasing);
        assert!(battle.ledger.achievements[0].attacked_or_hit);
        assert_eq!(battle.ledger.achievements[0].released_elements, 0);
        assert_eq!(
            paid.actors[0].activity,
            crate::Activity::Casting { held: false }
        );
        assert!(!released(&paid));
        let announcement = Cue::Casting {
            source: Some(paid.actions[0].0),
            actor: ActorId(0),
            action: CAST,
            phase: CastPhase::Released,
        };
        assert!(!paid.cues.contains(&announcement));
        assert_eq!(caster_motion(&battle).clip, 1);
        assert_eq!(caster_motion(&battle).frame, 0.);
        battle.actors[0].haste = crate::ActionRate::new(100, 1800);
        let held = battle.step(BattleInput {
            paused: true,
            ..Default::default()
        })?;
        assert!(!released(&held));
        assert!(held.actors[0].cast_releasing);
        assert_eq!(caster_motion(&battle).frame, 0.);

        // The start frame and four blend updates precede the half-frame clock.
        // A shorter clip must shorten release too; no spell-specific delay is used.
        for _ in 0..4 + (clip_frames * 2.) as u32 {
            let frame = battle.step(BattleInput::default())?;
            assert!(!released(&frame));
            assert!(!frame.cues.contains(&announcement));
            assert!(!battle.spell_active(ActorId(0), crate::SpellSlot::Primary));
            assert_eq!(frame.actors[0].tp, CASTER_TP - 7);
        }
        assert_eq!(caster_motion(&battle).frame, clip_frames);
        assert!(!caster_motion(&battle).finished);
        let release = battle.step(BattleInput::default())?;
        assert!(released(&release));
        assert_ne!(battle.ledger.achievements[0].released_elements, 0);
        assert!(release.cues.contains(&announcement));
        assert!(release.actors[0].cast_releasing);
        assert!(battle.spell_active(ActorId(0), crate::SpellSlot::Primary));
        assert_eq!(release.actors[0].tp, CASTER_TP - 7);
        assert_eq!(caster_motion(&battle).clip, 1);
        battle.actors[0].haste = Default::default();
        let next = battle.step(BattleInput::default())?;
        assert!(!released(&next));
        assert_eq!(next.actors[0].tp, CASTER_TP - 7);
        assert!(next.actors[0].cast_releasing);
        assert_eq!(next.actors[0].activity, crate::Activity::Recovering);
        assert_eq!(caster_motion(&battle).frame, clip_frames);
        assert_eq!(
            caster_motion(&battle).clip,
            1,
            "recovery retains the completed cast pose"
        );
        let ActionExecution::Casting(cast) = &battle.prepared.actions[CAST].execution else {
            unreachable!()
        };
        let mut closing_frames = vec![];
        for _ in 0..cast.recovery {
            let frame = battle.step(BattleInput::default())?;
            assert_eq!(frame.actors[0].tp, CASTER_TP - 7);
            if frame.actors[0].activity == crate::Activity::Recovering {
                let motion = caster_motion(&battle);
                match motion.clip {
                    1 => assert!(closing_frames.is_empty()),
                    2 => closing_frames.push(motion.frame),
                    clip => panic!("unexpected cast recovery clip {clip}"),
                }
            }
        }
        if let Some(frames) = recovery_frames {
            assert_eq!(closing_frames.first(), Some(&0.));
            assert_eq!(closing_frames.last(), Some(&frames));
            assert!(closing_frames.windows(2).all(|pair| pair[0] <= pair[1]));
        } else {
            assert!(closing_frames.is_empty());
        }
        let idle = battle.step(BattleInput::default())?;
        assert!(!idle.actors[0].cast_releasing);
        assert_eq!(caster_motion(&battle).clip, 0);
    }
    for (control, duration, clip_frames, rate, blend, stored, loop_start, authored) in [
        (Control::Auto, 40u16, 14., 0.5, 4, false, None, false),
        (Control::Auto, 45, 38., 0.5, 4, false, Some(15.), false),
        (Control::Enemy, 40, 14., 0.5, 4, false, None, false),
        (Control::Enemy, 40, 7., 1., 2, false, None, false),
        (Control::Enemy, 40, 14., 0.5, 4, true, None, false),
        (Control::Enemy, 40, 7., 1., 2, true, None, false),
        (Control::Enemy, 45, 38., 0.5, 4, false, None, false),
        (Control::Enemy, 45, 38., 0.5, 4, false, Some(15.), false),
        (Control::Enemy, 1, 7., 1., 2, false, None, false),
        (Control::Manual, 40, 14., 0.5, 4, false, None, true),
        (Control::Enemy, 40, 14., 0.5, 4, false, None, true),
    ] {
        let mut prepared = prepared_cast(control, duration, CASTER_TP);
        if control == Control::Enemy {
            prepared.actors[0].side = Side::Enemy;
            prepared.actors[1].side = Side::Party;
            prepared.resources.actor_setup[0].techniques.clear();
            crate::tests::assign_action(&mut prepared, 0, CAST);
        }
        let pose = crate::AttackPose {
            motion: crate::MotionBinding {
                model: ResourceId(7),
                clip: 1,
            },
            start: 4. * rate,
            end: None,
            rate,
            blend,
            repeat: loop_start.is_some(),
        };
        let cast = casting_definition(&mut prepared);
        cast.release_voice = authored.then_some(crate::Sound::Cue(0));
        cast.release_pose = if authored {
            CastReleasePose::Authored(Some(pose))
        } else {
            CastReleasePose::Anticipated {
                release: Some(pose),
                release_loop_start: loop_start.unwrap_or(0.),
            }
        };
        if stored {
            let release = Arc::make_mut(&mut cast.release);
            release.origin = crate::SpellOrigin::SceneFixed { position: [0.; 3] };
            release.transition_ticks = 60;
            release.duration = 70;
            release.projectiles.truncate(1);
            release.projectiles[0].at = 62;
        }
        let mut battle = prepared.finish()?;
        let mut model = crate::tests::model_definition(7, [(0, 1.), (1, clip_frames)]);
        model.idle_motions = [Some(0); 2];
        model.reactions.chant = Some(0);
        model.reactions.chant_rate = 0.5;
        model.reactions.cast = (!authored).then_some(1);
        battle.set_models(crate::tests::models(
            battle.actors(),
            [Some(Arc::new(model)), None],
        )?);
        battle.step(request())?;
        let lead = (clip_frames / rate) as u16 + u16::from(blend);
        let anticipated = !authored && (control == Control::Auto || stored);
        let pose_start = if anticipated {
            duration.saturating_sub(lead) + 1
        } else {
            duration + 1
        };
        let pose_frame = if anticipated || authored {
            pose.start
        } else {
            0.
        };
        let pose_blend = if anticipated || authored {
            blend
        } else {
            crate::Pose::default().blend
        };
        let pose_finished =
            pose_start + u16::from(pose_blend) + ((clip_frames - pose_frame) / rate) as u16 + 1;
        let release_clock = if stored {
            duration + 1
        } else {
            (duration + 2).max(pose_finished)
        };
        for clock in 1..=release_clock {
            let frame = battle.step(BattleInput::default())?;
            let motion = caster_motion(&battle);
            assert_eq!(
                frame.actors[0].tp,
                if clock <= duration {
                    CASTER_TP
                } else {
                    CASTER_TP - 7
                }
            );
            assert_eq!(
                motion.clip,
                if clock < pose_start { 0 } else { 1 },
                "control={control:?}, authored={authored}, duration={duration}, clock={clock}, pose_start={pose_start}, stored={stored}, remaining={:?}, cues={:?}, requests={:?}",
                battle.casting_remaining(ActorId(0)),
                frame.cues,
                frame.model_requests
            );
            if clock == pose_start {
                assert_eq!(motion.frame, pose_frame);
            }
            assert_eq!(
                frame
                    .cues
                    .iter()
                    .any(|cue| matches!(cue, Cue::Released { .. })),
                clock == release_clock
            );
            assert_eq!(
                frame
                    .cues
                    .iter()
                    .filter(|cue| matches!(
                        cue,
                        Cue::Voice {
                            sound: crate::Sound::Cue(0),
                            ..
                        }
                    ))
                    .count(),
                usize::from(authored && clock == release_clock)
            );
            if clock == duration + 1 {
                assert!(frame.actors[0].cast_releasing);
                if anticipated && duration >= lead {
                    assert_eq!(motion.frame, clip_frames);
                }
            }
            if clock == release_clock && !stored {
                assert!(motion.finished);
                assert_eq!(
                    motion.frame,
                    loop_start.map_or(clip_frames, |start| start + rate)
                );
            }
        }
    }
    Ok(())
}

#[test]
fn trained_cast_replacement_releases_once_and_pays_for_the_selected_spell() -> anyhow::Result<()> {
    const SONG: u16 = 57;
    const JUDGMENT: u16 = 58;
    const REPLACEMENT: u16 = 251;
    for (uses, tp, seed, ready_at, replaces) in [
        ([50, 50], 100, 0, 0, true),
        ([49, 50], 100, 0, 0, false),
        ([50, 49], 100, 0, 0, false),
        ([50, 50], 99, 0, 0, false),
        ([50, 50], 100, 1, 0, false),
        ([50, 50], 100, 0, 2, false),
    ] {
        let mut prepared = prepared_cast(Control::Manual, 1, tp);
        prepared.random_seed = seed;
        let mut replacement = prepared.resources.actions[CAST].as_ref().clone();
        replacement.tp_cost = 100;
        assert_eq!(prepared.resources.actions.insert(replacement), ALTERNATE);
        prepared.resources.actions.insert(crate::tests::cast(1, 7));
        let setup = &mut prepared.resources.actor_setup[0];
        setup.techniques = vec![
            casting_technique(CAST, SONG),
            casting_technique(ALTERNATE, REPLACEMENT),
            casting_technique(NORMAL, JUDGMENT),
        ];
        setup.techniques[0].capabilities.target = crate::TechniqueTarget::SelfTarget;
        setup.cast_replacements.push(crate::CastReplacement {
            input: CAST,
            output: ALTERNATE,
            required_uses: vec![(TechniqueId(SONG), 50), (TechniqueId(JUDGMENT), 50)],
            trigger: crate::CastReplacementTrigger::Chance { one_in: 16 },
        });
        let mut battle = prepared
            .with_technique_learning_members(vec![crate::tests::counted_techniques(
                ActorId(0),
                &[SONG, JUDGMENT],
                &[(SONG, uses[0]), (JUDGMENT, uses[1]), (REPLACEMENT, 0)],
            )])?
            .finish()?;
        battle.finisher_ready_at = ready_at;
        let mut input = request();
        input.actions[0].target = ActorId(0);
        let mut frame = battle.step(input)?;
        let selected = if replaces { ALTERNATE } else { CAST };
        let mut announcements = Vec::new();
        let mut releases = Vec::new();
        for _ in 0..140 {
            for cue in &frame.cues {
                match cue {
                    Cue::Casting {
                        action,
                        phase: CastPhase::Started,
                        ..
                    } => announcements.push(*action),
                    Cue::Released { action, .. } => releases.push(*action),
                    _ => {}
                }
            }
            frame = battle.step(BattleInput::default())?;
        }
        assert_eq!(announcements, [selected]);
        assert_eq!(releases.len(), 1);
        assert_eq!(battle.actors()[0].tp, tp - if replaces { 100 } else { 7 });
        assert_eq!(
            battle.technique_is_current(ActorId(0), TechniqueId(REPLACEMENT)),
            Some(false)
        );
        assert_eq!(
            battle.technique_uses(
                ActorId(0),
                if replaces {
                    TechniqueId(REPLACEMENT)
                } else {
                    TechniqueId(SONG)
                }
            ),
            Some(if replaces { 1 } else { uses[0] + 1 })
        );
    }
    Ok(())
}

#[test]
fn ineligible_cast_finisher_skips_the_chance_roll() -> Result<()> {
    let mut prepared = delay::controlled_prepared(Control::Manual, 1, CASTER_TP);
    let setup = &mut prepared.resources.actor_setup[0];
    let output = &mut setup.techniques[1].capabilities;
    output.family = Some(crate::ArteFamily::Finisher);
    output.requires_overlimit = true;
    output.hp_below_percent = Some(50);
    setup.cast_replacements.push(CastReplacement {
        input: CAST,
        output: ALTERNATE,
        required_uses: vec![(TechniqueId(66), 50)],
        trigger: CastReplacementTrigger::Chance { one_in: 1 },
    });
    let mut battle = prepared
        .with_technique_learning_members(vec![crate::tests::counted_techniques(
            ActorId(0),
            &[66],
            &[(65, 0), (66, 50)],
        )])?
        .finish()?;
    let (_, mut sequence) = battle.allocate_sequence(CAST, ActorId(0), ActorId(1))?;
    let random = battle.random_state();
    battle.actors[0].hp = 49;
    assert!(battle.replace_cast(&mut sequence).is_none());
    battle.actors[0].overlimit = crate::OverLimit::active(1000)?;
    battle.actors[0].hp = 50;
    assert!(battle.replace_cast(&mut sequence).is_none());
    assert_eq!(sequence.action, CAST);
    assert_eq!(battle.random_state(), random);
    battle.actors[0].hp = 49;
    assert!(battle.replace_cast(&mut sequence).is_some());
    assert_eq!(sequence.action, ALTERNATE);
    Ok(())
}

#[test]
fn shared_finisher_spends_overlimit_only_for_the_selected_rule() -> Result<()> {
    for (command, uses, remains_active) in
        [(CAST, 50, true), (CAST, 49, false), (ALTERNATE, 50, true)]
    {
        let mut prepared = delay::controlled_prepared(Control::Manual, 1, CASTER_TP);
        prepared.actors[0].overlimit = crate::OverLimit::active(1000)?;
        let setup = &mut prepared.resources.actor_setup[0];
        setup.techniques[1].capabilities.family = Some(crate::ArteFamily::Finisher);
        // Both rules choose the same learned spell. At 50 uses the chance rule wins.
        for (minimum, trigger) in [
            (50, CastReplacementTrigger::Chance { one_in: 1 }),
            (49, CastReplacementTrigger::SpendOverlimit),
        ] {
            setup.cast_replacements.push(CastReplacement {
                input: CAST,
                output: ALTERNATE,
                required_uses: vec![(TechniqueId(66), minimum)],
                trigger,
            });
        }
        let mut battle = prepared
            .with_technique_learning_members(vec![crate::tests::counted_techniques(
                ActorId(0),
                &[65, 66],
                &[(65, 0), (66, uses)],
            )])?
            .finish()?;
        let mut input = request();
        input.actions[0].action = command;
        battle.step(input)?;
        battle.step(BattleInput::default())?;
        assert!(battle.actors[0].overlimit.is_active());
        let frame = battle.step(BattleInput::default())?;
        assert!(frame.cues.iter().any(|cue| matches!(
            cue,
            Cue::Casting {
                action: ALTERNATE,
                phase: CastPhase::Released,
                ..
            }
        )));
        assert_eq!(battle.actors[0].overlimit.is_active(), remains_active);
    }
    Ok(())
}

#[test]
fn overlimit_cast_replacement_requires_training_tp_and_active_overlimit() -> anyhow::Result<()> {
    const INDIGNATION: u16 = 80;
    const REPLACEMENT: u16 = 248;
    for (uses, tp, active, gated_input, replaces) in [
        (50, 100, true, false, true),
        (50, 100, true, true, true),
        (49, 100, true, true, false),
        (49, 100, true, false, false),
        (50, 99, true, false, false),
        (50, 100, false, false, false),
    ] {
        let mut prepared = delay::controlled_prepared(Control::Auto, 1, tp);
        Arc::make_mut(&mut prepared.resources.actions.entries[ALTERNATE.0]).tp_cost = 100;
        let setup = &mut prepared.resources.actor_setup[0];
        setup.techniques = vec![
            casting_technique(CAST, INDIGNATION),
            casting_technique(ALTERNATE, REPLACEMENT),
        ];
        setup.techniques[0].capabilities.requires_overlimit = gated_input;
        setup.techniques[1].capabilities.family = Some(crate::ArteFamily::Finisher);
        // A higher training threshold must leave later rules for this input eligible.
        for minimum in [100, 50] {
            setup.cast_replacements.push(crate::CastReplacement {
                input: CAST,
                output: ALTERNATE,
                required_uses: vec![(TechniqueId(INDIGNATION), minimum)],
                trigger: crate::CastReplacementTrigger::SpendOverlimit,
            });
        }
        if active {
            prepared.actors[0].overlimit = crate::OverLimit::active(1000)?;
        }
        let mut battle = prepared
            .with_technique_learning_members(vec![crate::tests::counted_techniques(
                ActorId(0),
                &[INDIGNATION],
                &[(INDIGNATION, uses), (REPLACEMENT, 0)],
            )])?
            .finish()?;
        assert!(battle.queue_technique_target(ActorId(0), CAST, ActorId(1))?);
        let mut frame = battle.step(request())?;
        assert_eq!(battle.runtime[0].combo.history.finisher, replaces);
        assert_eq!(
            battle.actors[0].overlimit.is_active(),
            active && (replaces || !gated_input)
        );
        // An interruption here must leave the learned command available to retry.
        assert_eq!(battle.pending_technique(ActorId(0)), Some(CAST));
        let mut selected = Vec::new();
        for _ in 0..140 {
            selected.extend(frame.cues.iter().filter_map(|cue| match cue {
                Cue::Casting {
                    action,
                    phase: CastPhase::Started,
                    ..
                } => Some(*action),
                _ => None,
            }));
            frame = battle.step(BattleInput::default())?;
        }
        assert_eq!(selected, [if replaces { ALTERNATE } else { CAST }]);
        assert_eq!(battle.pending_technique(ActorId(0)), None);
        assert_eq!(battle.actors()[0].tp, tp - if replaces { 100 } else { 7 });
        assert_eq!(
            battle.actors[0].overlimit.is_active(),
            active && !replaces && !gated_input
        );
    }
    Ok(())
}
