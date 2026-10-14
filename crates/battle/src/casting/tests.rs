use super::*;
use crate::{
    ActionId, ActionRate, Activity, AttackPose, BattleClock, BattleFrame, BattleInput, Control,
    ControlInput, ModelDefinition, ModelRequest, OverLimit, PreparedBattle, PreparedTechnique,
    RecoveryBenefit, RecoveryTargets, ResourceId, Side, Sound, SpellSlot, TechniqueId,
    TechniqueTarget, WeaponSlot,
    tests::{
        action_request, assert_cue, assign_action, attack_pose, cast_mut, counted_techniques, heal,
        model_definition, models, recovery, step_idle,
    },
};

use crate::{
    Activity::{Approaching, Guarding, Idle, Recovering},
    Control::{Auto, Manual, SemiAuto},
    tests::{
        self,
        scenario::Step::{self, Hold, Input, Interrupt, Pause, Start, Tick, Wait},
    },
};
use std::iter::repeat_n;

mod clocks;
mod delay;
mod elemental;
mod facing;
mod guard_cancel;
mod items;
mod preparation;
mod spell_charge;
mod targets;

const CAST: ActionKey = ActionKey(0);
const ALTERNATE: ActionKey = ActionKey(1);
const NORMAL: ActionKey = ActionKey(2);
const LEARNED: ActionKey = ActionKey(9);

const CASTER_TP: u16 = 47;

const CASTER: ActorId = ActorId(0);
const BASE_TECHNIQUE: TechniqueId = TechniqueId(66);
const PAID_TP: u16 = CASTER_TP - 7;
const TARGET: ActorId = ActorId(1);
const UNAFFORDABLE: Cue = Cue::Rejected {
    actor: CASTER,
    reason: crate::Rejection::InsufficientTp,
};
const BEGIN: Step = Start(CASTER.0, CAST.0, TARGET.0);

#[track_caller]
fn assert_cast_use(battle: &Battle, tp: u16, count: u16) {
    assert_eq!(battle.actors[0].tp, tp);
    assert_eq!(battle.technique_uses(CASTER, BASE_TECHNIQUE), Some(count));
}

impl BattleFrame {
    fn casting_cues(&self) -> impl Iterator<Item = (ActorId, ActionKey, CastPhase)> + '_ {
        self.cues.iter().filter_map(|cue| match *cue {
            Cue::Casting {
                actor,
                action,
                phase,
                ..
            } => Some((actor, action, phase)),
            _ => None,
        })
    }

    fn casting_actions(&self, phase: CastPhase) -> impl Iterator<Item = ActionKey> + '_ {
        self.casting_cues()
            .filter_map(move |(_, action, current)| (current == phase).then_some(action))
    }

    fn announced(&self, actor: ActorId, phase: CastPhase) -> bool {
        self.casting_cues()
            .any(|(owner, _, current)| (owner, current) == (actor, phase))
    }

    fn cast_source(&self) -> (ActionId, ActionId) {
        self.cues
            .iter()
            .find_map(|cue| match cue {
                Cue::Released {
                    action,
                    parent: Some(parent),
                    ..
                } => Some((*action, *parent)),
                _ => None,
            })
            .expect("released scene with parent")
    }

    fn release_count(&self) -> usize {
        self.count_cues(|cue| matches!(cue, Cue::Released { .. }))
    }
    fn has_phase(&self, phase: CastPhase) -> bool {
        self.casting_actions(phase).next().is_some()
    }
}
impl Battle {
    fn expect_no_release(&mut self, ticks: usize) -> Result<()> {
        self.trace(repeat_n((Tick, 0), ticks), |_, f| f.release_count())
    }
    fn cast_in_progress(&self, parent: ActionId) -> bool {
        matches!(
            self.sequence(&parent).unwrap().execution,
            crate::action::Execution::Casting(_)
        )
    }

    fn primary_active(&self) -> bool {
        self.spell_active(CASTER, SpellSlot::Primary)
    }
}

fn release_definition(prepared: &mut PreparedBattle) -> &mut crate::PreparedSpell {
    Arc::make_mut(&mut casting_definition(prepared).release)
}

fn cast_announcement(source: ActionId, phase: CastPhase) -> Cue {
    Cue::Casting {
        source: Some(source),
        actor: CASTER,
        action: CAST,
        phase,
    }
}

fn caster_model(
    motions: impl IntoIterator<Item = (u16, f32)>,
    cast: Option<u16>,
) -> ModelDefinition {
    let mut model = model_definition(7, motions);
    model.reactions.chant = Some(0);
    model.reactions.chant_rate = 0.5;
    model.reactions.cast = cast;
    model
}
fn install_caster(battle: &mut Battle, model: ModelDefinition) -> Result<()> {
    let mut bodies = vec![None; battle.actors.len()];
    bodies[0] = Some(Arc::new(model));
    battle.set_models(models(battle.actors(), bodies)?);
    Ok(())
}

fn battle(control: Control, duration: u16, tp: u16) -> Battle {
    prepared_cast(control, duration, tp).finish().unwrap()
}

fn casting_definition(prepared: &mut PreparedBattle) -> &mut crate::CastingDefinition {
    cast_mut(Arc::make_mut(&mut prepared.resources.actions.entries[0]))
}

fn scene_release(cast: &mut crate::CastingDefinition) {
    let release = Arc::make_mut(&mut cast.release);
    release.origin = crate::SpellOrigin::SceneFixed { position: [0.; 3] };
    release.transition_ticks = 60;
    release.duration = 70;
    release.projectiles.truncate(1);
    release.projectiles[0].at = 62;
}

fn casting_technique(action: ActionKey, catalogue: u16) -> PreparedTechnique {
    PreparedTechnique {
        player_range: [0., 1000.],
        ai_range: [0., 1000.],
        capabilities: crate::TechniqueCapabilities {
            target: TechniqueTarget::Enemy,
            spell: true,
            ..Default::default()
        },
        ..tests::technique(action, catalogue)
    }
}

fn prepared_cast(control: Control, duration: u16, tp: u16) -> PreparedBattle {
    let mut action = tests::cast(u32::from(duration), 7);
    cast_mut(&mut action).recovery = 90;
    let mut actor = tests::actor(Side::Party);
    actor.control = control;
    actor.tp = tp;
    actor.equipment.max_tp = 100;
    let mut prepared = tests::prepare_actors(vec![actor, tests::actor(Side::Enemy)], 1);
    assert_eq!(prepared.resources.actions.insert(action), CAST);
    prepared.resources.actor_setup[0]
        .techniques
        .push(casting_technique(CAST, 66));
    prepared
}

fn with_extra_enemy(prepared: PreparedBattle) -> Result<Battle> {
    let mut actors: Vec<_> = prepared
        .actors
        .into_iter()
        .zip(prepared.resources.actor_setup)
        .collect();
    actors.push((tests::actor(Side::Enemy), Default::default()));
    PreparedBattle::new(actors, prepared.resources.actions, 1)?.finish()
}

fn action_input(actor: ActorId, action: ActionKey, target: ActorId) -> BattleInput {
    action_request(actor.0, action, target.0).into()
}

fn held(actor: ActorId, guard: bool, technique: bool) -> BattleInput {
    let mut input = ControlInput::neutral(actor);
    input.guard.held = guard;
    input.technique.held = technique;
    input.into()
}

fn request() -> BattleInput {
    action_input(CASTER, CAST, TARGET)
}

fn caster_motion(battle: &Battle) -> crate::MainMotionObservation {
    battle
        .models()
        .unwrap()
        .main_motion_observation(CASTER)
        .unwrap()
}

#[test]
fn cast_learning_replaces_only_available_commit_selected_spells() -> Result<()> {
    let mut table = tests::learning_catalogue(3, &[1, 2]);
    for row in &mut table.rules[1..] {
        row.required_level = 1;
        row.capabilities.spell = true;
    }
    let learner = table.member(CASTER, &[2], &[(2, 49)])?;
    let attempt = crate::learning::LearningAttempt {
        mode: crate::learning::LearningMode::Casting,
        current: Some(TechniqueId(2)),
        airborne: false,
    };
    assert_eq!(
        learner.member.select_after_count(attempt, |_| true, || 0)?,
        Some(TechniqueId(1))
    );
    for (available, requires_overlimit) in [(false, false), (true, false), (true, true)] {
        let mut prepared = prepared_cast(Manual, 1, 7);
        prepared.resources.actor_setup[0].techniques[0].catalogue = TechniqueId(2);
        if available {
            let mut learned = prepared.resources.actions[CAST].as_ref().clone();
            learned.tp_cost = 9;
            let cast = cast_mut(&mut learned);
            cast.recovery = 3;
            let spell = Arc::make_mut(&mut cast.release);
            spell.projectiles.clear();
            spell.recovery = vec![recovery(
                0,
                RecoveryTargets::Target,
                RecoveryBenefit::Stat {
                    condition: Condition::AttackUp,
                    percent: 15,
                    duration: Some(30),
                },
            )];
            let learned = prepared.resources.actions.insert(learned);
            assert_eq!(learned, ALTERNATE);
            let mut technique = casting_technique(learned, 1);
            technique.capabilities.target = TechniqueTarget::Ally;
            technique.capabilities.requires_overlimit = requires_overlimit;
            prepared.resources.actor_setup[0].techniques.push(technique);
        }
        let mut battle = prepared
            .with_camera(crate::CameraDefinition {
                leader: CASTER,
                stage_pitch: 0.,
                auto_zoom: false,
                yaw_limits: None,
            })?
            .with_technique_learning_members(vec![learner.clone()])?
            .finish()?;
        battle.actors[1].overlimit = OverLimit::active(1000)?;
        let parent = battle.play(BEGIN)?.actions[0].0;
        battle.idle()?;
        assert_eq!(battle.casting_remaining(CASTER), Some(0));
        // Select the eligible base spell at the completed chant's actual commit.
        battle.random = crate::state::Random::new(0);
        let (expected, cost, recovery) = if available {
            (ALTERNATE, 9, None)
        } else {
            (CAST, 7, Some(90))
        };
        let attack_up = |b: &Battle| b.actors[0].conditions.magnitude(Condition::AttackUp);
        let mut releases = vec![];
        let mut residents = 0;
        let mut learning_start = None;
        if available {
            battle.actors[0].overlimit = OverLimit::active(1000)?;
            battle.actors[1].time_stop = 2;
        }
        for tick in 0..180 {
            let frame = battle.idle()?;
            releases.extend(frame.casting_actions(CastPhase::Released));
            residents += frame.release_count();
            if tick == 0 {
                let sequence = battle.sequence(&parent).unwrap();
                assert_eq!(sequence.action, expected);
                assert_eq!(sequence.definition.tp_cost, cost);
                assert_eq!(battle.action_recovery_remaining(parent), recovery);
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
                assert_eq!(frame.hourglass_actors.contains(TARGET), tick == 0);
                assert_eq!(frame.actors[1].time_stop, 1);
                assert!(releases.is_empty());
                assert_eq!(residents, 0);
                assert!(battle.projectiles.is_empty());
                assert_eq!(attack_up(&battle), 0);
                let (age, enemy_timer, elapsed, camera) = learning_start.unwrap();
                assert_eq!(battle.sequence(&parent).unwrap().age, age);
                assert_eq!(battle.actors[1].overlimit.remaining(), enemy_timer);
                assert_eq!(battle.ledger.elapsed_ticks, elapsed + tick);
                if tick > 0 {
                    assert_eq!(frame.clock, BattleClock::Learning(CASTER));
                }
                if tick == 30 {
                    assert_ne!(frame.camera, camera);
                    let remaining = battle.timed_hold_remaining();
                    battle.frame_command_menu()?;
                    let paused = battle.step_paused()?;
                    assert_eq!(paused.camera, frame.camera);
                    assert_eq!(battle.timed_hold_remaining(), remaining);
                    assert_eq!(battle.ledger.elapsed_ticks, elapsed + tick);
                }
            }
            if available && tick == 61 {
                assert_eq!(frame.clock, BattleClock::Running);
                assert_eq!(battle.action_recovery_remaining(parent), Some(3));
                assert_eq!(attack_up(&battle), 15);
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
        assert_eq!(battle.technique_uses(CASTER, TechniqueId(2)), Some(50));
        let learned = battle.technique_acquisitions();
        let current = battle.current_techniques(CASTER);
        let base = TechniqueId(2);
        let next = TechniqueId(1);
        if available {
            assert_eq!(learned.len(), 1);
            assert_eq!(learned[0].action, ALTERNATE);
            assert_eq!(current, Some(&[next, base].into()));
            assert_eq!(battle.technique_uses(CASTER, next), Some(0));
        } else {
            assert!(learned.is_empty());
            assert_eq!(current, Some(&[base].into()));
            assert_eq!(battle.technique_counts(CASTER), Some(&[(base, 50)].into()));
        }
    }
    Ok(())
}

fn incantations(frame: &BattleFrame) -> impl Iterator<Item = CastPhase> + '_ {
    use CastPhase::{FallbackIncantation, Incantation, SelfIncantation};
    frame
        .casting_cues()
        .filter_map(|(_, _, phase)| match phase {
            Incantation | SelfIncantation | FallbackIncantation { .. } => Some(phase),
            _ => None,
        })
}

#[test]
fn incantations_follow_the_remaining_cast_clock_and_skip_short_casts() {
    use CastPhase::{FallbackIncantation, Incantation};
    let retry = FallbackIncantation { retry: true };
    let fallback = FallbackIncantation { retry: false };
    for (duration, accelerated, fallback, expected) in [
        (40, false, None, &[(31, Incantation)][..]),
        (40, true, None, &[(11, Incantation)]),
        (5, false, None, &[]),
        (10, false, Some(4), &[(1, Incantation), (7, retry)]),
        (5, false, Some(4), &[(2, fallback)]),
        (3, false, Some(4), &[]),
    ] {
        let mut prepared = prepared_cast(Auto, duration, CASTER_TP);
        let cast = casting_definition(&mut prepared);
        cast.incantation_lead = Some(10);
        cast.fallback_incantation_lead = fallback;
        prepared.actors[0].equipment.casting.angel_song = accelerated;
        let mut battle = prepared.finish().unwrap();
        let started = battle.play(BEGIN).unwrap();
        assert!(incantations(&started).next().is_none());
        let mut spoken = Vec::new();
        for update in 1..=50 {
            let paused = battle.step_paused().unwrap();
            assert!(incantations(&paused).next().is_none());
            let frame = battle.idle().unwrap();
            spoken.extend(incantations(&frame).map(|phase| (update, phase)));
        }
        assert_eq!(spoken, expected);
    }
}

#[test]
fn casting_advances_through_local_hit_stop_but_menu_holds_the_cast() {
    let mut prepared = prepared_cast(Auto, 20, CASTER_TP);
    casting_definition(&mut prepared).chant = [0, 5, 12]
        .map(|at| {
            (
                at,
                AttackPose {
                    repeat: at == 12,
                    ..attack_pose(7, at, 0.5, 2)
                },
            )
        })
        .into();
    let mut battle = prepared.finish().unwrap();
    battle.actors[0].hit_stop = 20;
    let started = battle.play(BEGIN).unwrap();
    assert!(started.has_phase(CastPhase::Started));
    assert!(!started.has_phase(CastPhase::Chanting));
    let start_pose = started
        .model_requests
        .iter()
        .any(|request| matches!(request, ModelRequest::Play { motion, .. } if motion.clip == 0));
    assert!(start_pose);
    let mut poses = vec![0];
    let mut pulses = Vec::new();
    let initial = cast_remaining(&battle);
    let mut releases = 0;
    for update in 1..223 {
        if update == 3 {
            let remaining = cast_remaining(&battle);
            assert!(remaining < initial);
            assert!(battle.actors[0].hit_stop > 0);
            let expected = (remaining, 47, true, false);
            battle
                .trace(repeat_n((Pause, expected), 5), |b, f| {
                    let cast = f.casting_cues().next().is_some();
                    (
                        cast_remaining(b),
                        f.actors[0].tp,
                        f.model_requests.is_empty(),
                        cast,
                    )
                })
                .unwrap();
        }
        let frame = battle.idle().unwrap();
        if frame.has_phase(CastPhase::Chanting) {
            pulses.push(update);
        }
        if update <= 2 {
            continue;
        }
        for request in &frame.model_requests {
            if let ModelRequest::Play { motion, .. } = request {
                poses.push(update);
                assert_eq!(u32::from(motion.clip), update);
            }
        }
        assert!(!frame.has_phase(CastPhase::Started));
        releases += frame.release_count();
    }
    assert_eq!(releases, 1);
    assert_eq!(pulses, [1, 9, 17]);
    assert_eq!(poses, [0, 5, 12]);
    assert_eq!(battle.actors[0].tp, 40);
    let mut ordinary = self::battle(Auto, 1000, CASTER_TP);
    let mut hasted = self::battle(Auto, 1000, CASTER_TP);
    hasted.actors[0].haste = ActionRate::new(20, 1800);
    ordinary.step(request()).unwrap();
    hasted.step(request()).unwrap();
    for _ in 0..20 {
        let normal = ordinary.idle().unwrap();
        let fast = hasted.idle().unwrap();
        assert_eq!(
            normal.has_phase(CastPhase::Chanting),
            fast.has_phase(CastPhase::Chanting)
        );
    }
    assert_eq!(cast_remaining(&ordinary) - cast_remaining(&hasted), 4);
    assert_eq!(hasted.actors[0].haste.remaining(), 1779);
}

fn start_cast(battle: &mut Battle) -> ActionId {
    let mut cues = Vec::new();
    battle
        .start(action_request(0, CAST, 1), &mut cues)
        .expect("casting admission");
    match cues.as_slice() {
        [Cue::Started { action, .. }] => *action,
        _ => panic!("casting fixture rejected: {cues:?}"),
    }
}

fn cast_remaining(battle: &Battle) -> u32 {
    battle.casting_remaining(CASTER).expect("live cast")
}

#[test]
fn release_survives_forgetting_then_interruption_and_counts_and_pays_once() -> Result<()> {
    let prepared = delay::controlled_prepared(Manual, 2, CASTER_TP);
    let mut battle = prepared.trained(CASTER, &[66], &[(66, 49)])?.finish()?;
    let first = battle.play(BEGIN)?;
    assert!(matches!(battle.activity(CASTER), Activity::Casting { .. }));
    battle.forget_technique(CASTER, CAST)?;
    assert_eq!(
        battle.technique_is_current(CASTER, BASE_TECHNIQUE),
        Some(false)
    );
    let frame = if first.release_count() > 0 {
        first
    } else {
        battle.idle_until(199, |_, frame| frame.release_count() > 0)?
    };
    assert_eq!(frame.release_count(), 1);
    assert_cast_use(&battle, 40, 50);
    battle.step_interrupt(ActionId(1))?;
    assert!(battle.primary_active());
    battle.actors[0].equipment.casting.reducer = true;
    assert_eq!(
        battle.action_quote(CASTER, CAST),
        5,
        "a released spell keeps its repeat discount after caster interruption"
    );
    battle.expect_no_release(120)?;
    assert_cast_use(&battle, 40, 50);
    assert!(!battle.primary_active());
    Ok(())
}

#[test]
fn interruption_before_release_does_not_pay_or_record_a_use() -> Result<()> {
    let prepared = prepared_cast(Manual, 50, CASTER_TP);
    let mut battle = prepared.trained(CASTER, &[66], &[(66, 49)])?.finish()?;
    battle.play(BEGIN)?;
    battle.play(Wait(5))?;
    battle.play(Interrupt(ActionId(1)))?;
    battle.expect_no_release(100)?;
    assert_cast_use(&battle, 47, 49);
    Ok(())
}

#[test]
fn battle_event_clears_released_spells_and_return_cancels_the_held_cast() -> Result<()> {
    for released in [false, true] {
        let mut battle = battle(Manual, if released { 2 } else { 60 }, CASTER_TP);
        let formation: Vec<_> = battle.actors.iter().map(|actor| actor.position).collect();
        battle.play(BEGIN)?;
        let ready = |battle: &Battle| {
            if released {
                !battle.projectiles.is_empty()
            } else {
                battle.casting_remaining(CASTER).is_some()
            }
        };
        if !ready(&battle) {
            battle.idle_until(if released { 200 } else { 20 }, |battle, _| ready(battle))?;
        }
        if released {
            assert!(!battle.volleys.is_empty());
        }
        assert!(ready(&battle));
        let actor_action = battle.runtime[0].task().action().map(|(id, _)| *id);
        let pending_spells: Vec<_> = battle.volleys.keys().copied().collect();
        let pending_projectiles: Vec<_> = battle.projectiles.keys().copied().collect();
        let hp = battle.actors[1].hp;
        let tp = battle.actors[0].tp;
        battle.step_paused()?;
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
            battle.step_paused()?;
        }
        battle.resume_event_combat(&formation)?;
        assert!(battle.runtime[0].task().action().is_none());
        assert!(battle.casting_remaining(CASTER).is_none());
        assert!(!battle.primary_active());
        battle.trace(repeat_n((Tick, (true, 0)), 120), |_, f| {
            (f.projectiles.is_empty(), f.release_count())
        })?;
        assert_eq!(battle.actors[1].hp, hp);
        assert_eq!(battle.actors[0].tp, tp);
    }
    Ok(())
}

#[test]
fn recovery_pauses_with_the_menu_and_expires() -> Result<()> {
    let mut battle = battle(Auto, 5, CASTER_TP);
    battle.play(BEGIN)?;
    let remaining = |b: &Battle| b.action_recovery_remaining(ActionId(1));
    battle.idle_until(100, |b, _| remaining(b).is_some())?;
    let recovery = remaining(&battle).expect("cast entered recovery");
    let checks = repeat_n((Pause, Some(recovery)), 8).chain([(Wait(recovery + 1), None)]);
    battle.trace(checks, |b, _| remaining(b))?;
    Ok(())
}

#[test]
fn unaffordable_cast_is_rejected_at_admission() {
    let mut battle = battle(Manual, 1, 6);
    let frame = battle.play(BEGIN).unwrap();
    assert!(frame.cues.contains(&UNAFFORDABLE));
    assert!(frame.actions.is_empty());
    assert_eq!(battle.actors[0].tp, 6);
}

fn assert_cast_release(battle: &mut Battle, first: BattleFrame, expected: ActionKey) -> Result<()> {
    use CastPhase::{Released, Started};
    let mut phases = vec![];
    let mut releases = 0;
    let mut observe = |frame: &BattleFrame| {
        phases.extend(
            frame
                .casting_cues()
                .filter_map(|(_, action, phase)| match phase {
                    Started | Released => Some((phase, action)),
                    _ => None,
                }),
        );
        releases += frame.release_count();
    };
    observe(&first);
    for _ in 0..140 {
        observe(&battle.idle()?);
    }
    assert_eq!(phases, [(Started, expected), (Released, expected)]);
    assert_eq!(releases, 1);
    Ok(())
}

#[test]
fn spell_admission_and_payment_share_repeat_and_physical_modifiers() -> Result<()> {
    for (reducer, previous, cost) in [
        (false, Some(CAST), 7),
        (true, Some(ALTERNATE), 7),
        (true, Some(CAST), 5),
    ] {
        let mut prepared = prepared_cast(Manual, 2, cost);
        prepared.actors[0].equipment.casting.reducer = reducer;
        prepared.actors[0].casting_state.previous_spell = previous;
        prepared.actors[0].equipment.damage.physical_arte_boost = true;
        let mut battle = prepared.finish()?;
        let random = battle.random.state();
        assert_eq!(battle.action_quote(CASTER, CAST), u32::from(cost));
        assert_eq!(battle.random.state(), random);
        let started = battle.play(BEGIN)?;
        assert_cue!(started.cues, Cue::Started { .. });
        assert_cast_release(&mut battle, started, CAST)?;
        assert_eq!(battle.actors[0].tp, 0);
    }
    Ok(())
}

#[test]
fn zero_hp_revival_waits_for_cast_pose_completion() -> Result<()> {
    let mut prepared = prepared_cast(Manual, 1, CASTER_TP);
    let spell = release_definition(&mut prepared);
    spell.projectiles.clear();
    spell.origin = crate::SpellOrigin::Target;
    spell.duration = 1;
    spell.recovery = vec![recovery(
        1,
        RecoveryTargets::Target,
        RecoveryBenefit::Resurrect { percent: 0 },
    )];
    let technique = prepared.resources.technique_mut(0, CAST);
    technique.capabilities.target = TechniqueTarget::Ally;
    prepared.actors[1].side = Side::Party;
    prepared.actors[1].hp = 0;
    let mut battle = with_extra_enemy(prepared)?;
    let cast_frames = 15.;
    install_caster(
        &mut battle,
        caster_model([(0, 1.), (1, cast_frames)], Some(1)),
    )?;
    battle.play(BEGIN)?;
    battle.idle()?;
    // Payment, then four blend updates and the half-frame release clip.
    let delay = 1 + 4 + (cast_frames * 2.) as usize;
    battle.trace(repeat_n((Tick, (PAID_TP, 0, false)), delay), |b, f| {
        (f.actors[0].tp, f.release_count(), b.actors[1].available())
    })?;
    let release = battle.idle()?;
    assert!(release.release_count() > 0);
    assert!(!battle.actors[1].available());
    let next = battle.idle()?;
    assert_eq!(next.actors[0].tp, PAID_TP);
    assert!(battle.actors[1].available());
    assert_eq!(battle.actors[1].hp, 0);
    let pose = caster_motion(&battle);
    assert_eq!(pose.clip, 1);
    assert_eq!(pose.frame, pose.end);
    Ok(())
}

#[test]
fn simultaneous_casts_pay_in_turn_as_scene_reservations_end() -> Result<()> {
    let mut prepared = prepared_cast(Manual, 1, CASTER_TP);
    assign_action(&mut prepared, 1, CAST);
    let spell = release_definition(&mut prepared);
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
    input.actions.push(action_request(1, CAST, 0));
    let tp = battle.actors[1].tp;
    battle.step(input)?;
    battle.idle()?;
    // First release, two transition ticks, initialization, then active ticks 0 and 1.
    battle.trace(repeat_n((Tick, (PAID_TP, tp, Some(0))), 6), |b, f| {
        (f.actors[0].tp, f.actors[1].tp, b.casting_remaining(TARGET))
    })?;
    let frame = battle.idle()?;
    assert_eq!(frame.actors[1].tp, tp - 7);
    assert!(frame.announced(TARGET, CastPhase::SceneOpening));
    Ok(())
}

fn scene_models(battle: &mut Battle, has_release: bool, release_frames: f32) -> Result<()> {
    use crate::{WeaponDefinition, WeaponLayerDefinition, WeaponPlayback};
    use resonance_content::animation::{Channel, Interpolation, NodeTrack, Track};
    let chant_frames = if has_release { 1. } else { 100. };
    let mut model = caster_model(
        [(0, chant_frames), (12, release_frames), (13, 1.)],
        Some(12),
    );
    let node = NodeTrack {
        visibility: None,
        bind: Default::default(),
        rotation: None,
        scale: None,
        translation: Some(Channel {
            times: vec![0., 0.5],
            interpolation: Interpolation::Linear,
            values: vec![[0.; 3], [15., 0., 0.]],
        }),
    };
    Arc::make_mut(model.motions.get_mut(&12).unwrap())
        .tracks
        .push(Track {
            bone: 0,
            nodes: vec![Arc::new(node)],
        });
    let layer = |resource, playback, motions| WeaponLayerDefinition {
        resource: ResourceId(resource),
        skeleton: model.skeleton.clone(),
        motions,
        playback,
        secondary_motion: vec![],
        texture_animation: None,
    };
    for slot in 0..3 {
        let rigid = layer(
            20 + u32::from(slot),
            WeaponPlayback::Rigid,
            Default::default(),
        );
        model.weapons.push(Arc::new(WeaponDefinition::new(
            WeaponSlot(slot),
            0,
            vec![rigid],
            vec![],
        )?));
    }
    let body = WeaponPlayback::Body {
        offset: 40,
        initial: crate::Playback {
            clip: 40,
            ..model.initial
        },
    };
    let motions = model
        .motions
        .iter()
        .map(|(&clip, motion)| (clip + 40, motion.clone()))
        .collect();
    let secondary = layer(23, body, motions);
    model
        .weapons
        .push(Arc::new(WeaponDefinition::body(None, vec![secondary])?));
    let bodies = [model, model_definition(8, [(0, 100.)])].map(|model| Some(Arc::new(model)));
    battle.set_models(models(battle.actors(), bodies)?);
    Ok(())
}

fn show_cast(battle: &mut Battle, frame: &mut BattleFrame, show_primary: bool) -> Result<()> {
    let clock = frame.clock;
    battle.advance_models(frame, clock, clock == BattleClock::Running)?;
    for weapon in &frame.weapons {
        assert_eq!(
            weapon.visible,
            show_primary || !weapon.slot.is_some_and(WeaponSlot::is_primary),
            "slot {:?}, clock {clock:?}",
            weapon.slot
        );
    }
    Ok(())
}

#[test]
fn release_opening_keeps_scene_timing_and_respects_interruption() -> Result<()> {
    for (has_opening, interrupt_at, long_release, has_release) in [
        (true, None, false, true),
        (true, Some(10), false, true),
        (true, Some(40), false, true),
        (false, None, false, true),
        (false, None, true, true),
        (false, None, false, false),
        (false, Some(10), false, false),
    ] {
        let mut prepared = prepared_cast(Manual, 1, CASTER_TP);
        let cast = casting_definition(&mut prepared);
        cast.hide_primary_weapons = true;
        let opening = attack_pose(7, 13, 0.5, 4);
        let release_pose = AttackPose {
            repeat: long_release,
            ..attack_pose(7, 12, 0.5, 4)
        };
        let release_at = if long_release || !has_release { 0 } else { 26 };
        cast.release_pose = CastReleasePose::Scene {
            opening: has_opening.then_some(opening),
            release: has_release.then_some(release_pose),
            release_loop_start: 0.,
            at: release_at,
        };
        scene_release(cast);
        let mut battle = prepared.finish()?;
        let release_frames = if long_release { 60. } else { 15. };
        scene_models(&mut battle, has_release, release_frames)?;
        let mut chanting = battle.play(BEGIN)?;
        battle.actors[0].overlimit = OverLimit::active(1000)?;
        show_cast(&mut battle, &mut chanting, false)?;
        battle.idle()?;
        let paid = battle.idle()?;
        assert_eq!(paid.actors[0].overlimit.remaining(), 998);
        let (resident, parent) = paid.cast_source();
        assert_eq!(paid.actors[0].tp, PAID_TP);
        let opening_clip = match (long_release, has_opening) {
            (true, _) => 12,
            (_, true) => 13,
            _ => 0,
        };
        let opening = cast_announcement(parent, CastPhase::SceneOpening);
        assert!(paid.cues.contains(&opening));
        let announced = cast_announcement(parent, CastPhase::Released);
        let play = ModelRequest::Play {
            actor: CASTER,
            motion: release_pose.motion,
            pose: release_pose.playback(),
        };
        assert_eq!(caster_motion(&battle).clip, opening_clip);
        assert_eq!(battle.volleys[&resident].age, 1);
        let held = battle.step_paused()?;
        assert!(held.cues.is_empty());
        assert_eq!(battle.volleys[&resident].age, 1);
        let enemy_frame = battle
            .models()
            .unwrap()
            .main_motion_observation(TARGET)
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
                battle.interrupt_actor(CASTER, &mut Vec::new());
                battle.enter_idle(CASTER);
            }
            let previous_cast_frame = caster_motion(&battle).frame;
            let mut frame = battle.idle()?;
            assert_eq!(
                frame.cues.contains(&announced),
                elapsed == 61 && !long_release && interrupt_at.is_none()
            );
            let reaches_pose =
                has_release && elapsed == release_at && interrupt_at.is_none_or(|at| at > elapsed);
            assert_eq!(frame.model_requests.contains(&play), reaches_pose);
            // The host consumes published pose requests while scene framing holds
            // other actors; there is no contact-sampling advance in this phase.
            let clock = frame.clock;
            show_cast(&mut battle, &mut frame, interrupted_frame.is_some())?;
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
                .expect("secondary layer");
            assert_eq!(secondary.clip, Some(pose.clip + 40));
            assert_eq!(secondary.frame, pose.frame);
            births += frame.count_cues(|cue| matches!(cue, Cue::ProjectileStarted { .. }));
            assert_eq!(frame.actors[0].tp, PAID_TP);
            if !has_release || interrupt_at.is_some_and(|at| at < 26) {
                assert_ne!(caster_motion(&battle).clip, 12);
            } else {
                let clip = if elapsed < release_at {
                    opening_clip
                } else {
                    12
                };
                assert_eq!(pose.clip, clip);
                if elapsed <= 60 && interrupted_frame.is_none() {
                    assert!(battle.cast_in_progress(parent));
                }
            }
            assert_eq!(births, usize::from(elapsed == 62));
        }
        assert!(battle.primary_active());
        if long_release {
            let mut recovered = false;
            for _ in 0..130 {
                let previous = caster_motion(&battle);
                let mut frame = battle.idle()?;
                let clock = frame.clock;
                battle.advance_models(&mut frame, clock, clock == BattleClock::Running)?;
                if !battle.cast_in_progress(parent) {
                    assert_eq!(previous.frame, release_frames);
                    assert!(frame.cues.contains(&announced));
                    recovered = true;
                    break;
                }
            }
            assert!(
                recovered,
                "a looping release must enter recovery after its first cycle"
            );
            assert!(!battle.primary_active());
        }
        // Returning to idle restores held equipment even while the scene survives.
        battle.enter_idle(CASTER);
        let mut idle = battle.idle()?;
        show_cast(&mut battle, &mut idle, true)?;
    }
    Ok(())
}

#[test]
fn resident_cast_pays_once_then_waits_for_its_release_pose_endpoint() -> Result<()> {
    for (clip_frames, recovery_frames) in
        [(3., None), (15., None), (3., Some(6.)), (15., Some(22.))]
    {
        let mut battle = battle(Manual, 1, CASTER_TP);
        let clips = [(0, 1.), (1, clip_frames)]
            .into_iter()
            .chain(recovery_frames.map(|frames| (2, frames)));
        let mut model = caster_model(clips, Some(1));
        model.idle_motions = [Some(0); 2];
        model.reactions.cast_recovery = recovery_frames.map(|_| 2);
        install_caster(&mut battle, model)?;
        battle.trace_actor(CASTER, [(BEGIN, false), (Tick, false)], |actor| {
            actor.cast_releasing
        })?;
        assert!(!battle.ledger.achievements[0].attacked_or_hit);
        let paid = battle.idle()?;
        assert_eq!(paid.actors[0].tp, PAID_TP);
        assert!(paid.actors[0].cast_releasing);
        assert!(battle.ledger.achievements[0].attacked_or_hit);
        assert_eq!(battle.ledger.achievements[0].released_elements, 0);
        assert_eq!(paid.actors[0].activity, Activity::Casting { held: false });
        assert_eq!(paid.release_count(), 0);
        let announcement = cast_announcement(paid.actions[0].0, CastPhase::Released);
        assert!(!paid.cues.contains(&announcement));
        assert_eq!(caster_motion(&battle).clip, 1);
        assert_eq!(caster_motion(&battle).frame, 0.);
        battle.actors[0].haste = ActionRate::new(100, 1800);
        let held = battle.step_paused()?;
        assert_eq!(held.release_count(), 0);
        assert!(held.actors[0].cast_releasing);
        assert_eq!(caster_motion(&battle).frame, 0.);

        // The start frame and four blend updates precede the half-frame clock.
        // A shorter clip must shorten release too; no spell-specific delay is used.
        let updates = 4 + (clip_frames * 2.) as usize;
        let waiting = (0, false, false, PAID_TP);
        battle.trace(repeat_n((Tick, waiting), updates), |b, f| {
            (
                f.release_count(),
                f.cues.contains(&announcement),
                b.primary_active(),
                f.actors[0].tp,
            )
        })?;
        assert_eq!(caster_motion(&battle).frame, clip_frames);
        assert!(!caster_motion(&battle).finished);
        let release = battle.idle()?;
        assert!(release.release_count() > 0);
        assert_ne!(battle.ledger.achievements[0].released_elements, 0);
        assert!(release.cues.contains(&announcement));
        assert!(release.actors[0].cast_releasing);
        assert!(battle.primary_active());
        assert_eq!(release.actors[0].tp, PAID_TP);
        assert_eq!(caster_motion(&battle).clip, 1);
        battle.actors[0].haste = Default::default();
        let next = battle.idle()?;
        assert_eq!(next.release_count(), 0);
        assert_eq!(next.actors[0].tp, PAID_TP);
        assert!(next.actors[0].cast_releasing);
        assert_eq!(next.actors[0].activity, Recovering);
        assert_eq!(caster_motion(&battle).frame, clip_frames);
        assert_eq!(
            caster_motion(&battle).clip,
            1,
            "recovery retains the completed cast pose"
        );
        let recovery = battle.prepared.casting(CAST).unwrap().recovery;
        let mut closing_frames = vec![];
        for _ in 0..recovery {
            let frame = battle.idle()?;
            assert_eq!(frame.actors[0].tp, PAID_TP);
            if frame.actors[0].activity == Recovering {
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
        let idle = battle.idle()?;
        assert!(!idle.actors[0].cast_releasing);
        assert_eq!(caster_motion(&battle).clip, 0);
    }
    Ok(())
}

#[test]
fn anticipated_and_authored_release_clocks_match_pose_endpoints() -> Result<()> {
    use Control::Enemy;
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Release {
        Anticipated,
        Stored,
        Authored,
    }
    use Release::*;

    // Clip length, playback rate, blend, optional loop. Times below are counted
    // from admission. Keep the expected pose and release visits independent
    // of the runtime's lead and blend calculations.
    let standard = (14., 0.5, 4, None);
    let quick = (7., 1., 2, None);
    let long = (38., 0.5, 4, None);
    let looping = (38., 0.5, 4, Some(15.));
    for (control, duration, clip, kind, (start, first, release)) in [
        (Auto, 40, standard, Anticipated, (9, 2., 42)),
        (Auto, 45, looping, Anticipated, (1, 2., 78)),
        (Enemy, 40, standard, Anticipated, (41, 0., 74)),
        (Enemy, 40, quick, Anticipated, (41, 0., 53)),
        (Enemy, 40, standard, Stored, (9, 2., 41)),
        (Enemy, 40, quick, Stored, (32, 4., 41)),
        (Enemy, 45, long, Anticipated, (46, 0., 127)),
        (Enemy, 45, looping, Anticipated, (46, 0., 127)),
        (Enemy, 1, quick, Anticipated, (2, 0., 14)),
        (Manual, 40, standard, Authored, (41, 2., 70)),
        (Enemy, 40, standard, Authored, (41, 2., 70)),
    ] {
        let (clip_frames, rate, blend, loop_start) = clip;
        let authored = kind == Authored;
        let mut prepared = prepared_cast(control, duration, CASTER_TP);
        if control == Enemy {
            prepared.actors[0].side = Side::Enemy;
            prepared.actors[1].side = Side::Party;
            prepared.resources.actor_setup[0].techniques.clear();
            assign_action(&mut prepared, 0, CAST);
        }
        let pose = AttackPose {
            repeat: loop_start.is_some(),
            start: 4. * rate,
            ..attack_pose(7, 1, rate, blend)
        };
        let cast = casting_definition(&mut prepared);
        cast.release_voice = authored.then_some(Sound::Cue(0));
        cast.release_pose = if authored {
            CastReleasePose::Authored(Some(pose))
        } else {
            CastReleasePose::Anticipated {
                release: Some(pose),
                release_loop_start: loop_start.unwrap_or(0.),
            }
        };
        if kind == Stored {
            scene_release(cast);
        }
        let mut battle = prepared.finish()?;
        let mut model = caster_model([(0, 1.), (1, clip_frames)], (!authored).then_some(1));
        model.idle_motions = [Some(0); 2];
        install_caster(&mut battle, model)?;
        battle.play(BEGIN)?;
        let visits = (1..=release).map(|clock| {
            let tp = if clock <= duration {
                CASTER_TP
            } else {
                PAID_TP
            };
            let expected = (
                tp,
                u16::from(clock >= start),
                clock == release,
                usize::from(authored && clock == release),
            );
            ((control, kind, duration, clock), expected)
        });
        battle.check_steps(visits, |battle, &(_, _, _, clock)| {
            let frame = battle.idle()?;
            let motion = caster_motion(battle);
            if clock == start {
                assert_eq!(motion.frame, first, "{kind:?} at {clock}");
            }
            if clock == duration + 1 {
                assert!(frame.actors[0].cast_releasing);
                if matches!(
                    (kind, control, duration),
                    (Stored, _, _) | (Anticipated, Auto, 40)
                ) {
                    assert_eq!(motion.frame, clip_frames);
                }
            }
            if clock == release && kind != Stored {
                assert!(motion.finished);
                assert_eq!(
                    motion.frame,
                    loop_start.map_or(clip_frames, |start| start + rate)
                );
            }
            let voices = frame.count_cues(|cue| {
                matches!(
                    cue,
                    Cue::Voice {
                        sound: Sound::Cue(0),
                        ..
                    }
                )
            });
            Ok((
                frame.actors[0].tp,
                motion.clip,
                frame.release_count() > 0,
                voices,
            ))
        })?;
    }
    Ok(())
}

#[test]
fn trained_cast_replacement_releases_once_and_pays_for_the_selected_spell() -> Result<()> {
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
        let mut prepared = prepared_cast(Manual, 1, tp);
        prepared.random_seed = seed;
        let mut replacement = prepared.resources.actions[CAST].as_ref().clone();
        replacement.tp_cost = 100;
        assert_eq!(prepared.resources.actions.insert(replacement), ALTERNATE);
        prepared.resources.actions.insert(tests::cast(1, 7));
        let setup = &mut prepared.resources.actor_setup[0];
        setup.techniques = vec![
            casting_technique(CAST, SONG),
            casting_technique(ALTERNATE, REPLACEMENT),
            casting_technique(NORMAL, JUDGMENT),
        ];
        setup.techniques[0].capabilities.target = TechniqueTarget::SelfTarget;
        setup.cast_replacements.push(crate::CastReplacement {
            input: CAST,
            output: ALTERNATE,
            required_uses: vec![(TechniqueId(SONG), 50), (TechniqueId(JUDGMENT), 50)],
            trigger: crate::CastReplacementTrigger::Chance { one_in: 16 },
        });
        let mut battle = prepared
            .trained(
                CASTER,
                &[SONG, JUDGMENT],
                &[(SONG, uses[0]), (JUDGMENT, uses[1]), (REPLACEMENT, 0)],
            )?
            .finish()?;
        battle.finisher_ready_at = ready_at;
        let frame = battle.step(action_input(CASTER, CAST, CASTER))?;
        assert_cast_release(&mut battle, frame, if replaces { ALTERNATE } else { CAST })?;
        assert_eq!(battle.actors[0].tp, tp - if replaces { 100 } else { 7 });
        assert_eq!(
            battle.technique_is_current(CASTER, TechniqueId(REPLACEMENT)),
            Some(false)
        );
        let (id, count) = if replaces {
            (REPLACEMENT, 1)
        } else {
            (SONG, uses[0] + 1)
        };
        assert_eq!(battle.technique_uses(CASTER, TechniqueId(id)), Some(count));
    }
    Ok(())
}

fn add_finisher(setup: &mut crate::ActorSetup, minimum: u16, trigger: CastReplacementTrigger) {
    setup.techniques[1].capabilities.family = Some(crate::ArteFamily::Finisher);
    setup.cast_replacements.push(CastReplacement {
        input: CAST,
        output: ALTERNATE,
        required_uses: vec![(setup.techniques[0].catalogue, minimum)],
        trigger,
    });
}

#[test]
fn ineligible_cast_finisher_skips_the_chance_roll() -> Result<()> {
    let mut prepared = delay::controlled_prepared(Manual, 1, CASTER_TP);
    let setup = &mut prepared.resources.actor_setup[0];
    add_finisher(setup, 50, CastReplacementTrigger::Chance { one_in: 1 });
    let output = &mut setup.techniques[1].capabilities;
    output.requires_overlimit = true;
    output.hp_below_percent = Some(50);
    let mut battle = prepared
        .trained(CASTER, &[66], &[(65, 0), (66, 50)])?
        .finish()?;
    let (_, mut sequence) = battle.allocate_sequence(CAST, CASTER, TARGET)?;
    let random = battle.random_state();
    battle.actors[0].hp = 49;
    assert!(battle.replace_cast(&mut sequence).is_none());
    battle.actors[0].overlimit = OverLimit::active(1000)?;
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
        let mut prepared = delay::controlled_prepared(Manual, 1, CASTER_TP);
        prepared.actors[0].overlimit = OverLimit::active(1000)?;
        let setup = &mut prepared.resources.actor_setup[0];
        // Both rules choose the same learned spell. At 50 uses the chance rule wins.
        add_finisher(setup, 50, CastReplacementTrigger::Chance { one_in: 1 });
        add_finisher(setup, 49, CastReplacementTrigger::SpendOverlimit);
        let mut battle = prepared
            .trained(CASTER, &[65, 66], &[(65, 0), (66, uses)])?
            .finish()?;
        battle.step(action_input(CASTER, command, TARGET))?;
        battle.idle()?;
        assert!(battle.actors[0].overlimit.is_active());
        let frame = battle.idle()?;
        assert!(
            frame
                .casting_actions(CastPhase::Released)
                .any(|action| action == ALTERNATE)
        );
        assert_eq!(battle.actors[0].overlimit.is_active(), remains_active);
    }
    Ok(())
}

#[test]
fn overlimit_cast_replacement_requires_training_tp_and_active_overlimit() -> Result<()> {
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
        let mut prepared = delay::controlled_prepared(Auto, 1, tp);
        Arc::make_mut(&mut prepared.resources.actions.entries[ALTERNATE.0]).tp_cost = 100;
        let setup = &mut prepared.resources.actor_setup[0];
        setup.techniques = vec![
            casting_technique(CAST, INDIGNATION),
            casting_technique(ALTERNATE, REPLACEMENT),
        ];
        setup.techniques[0].capabilities.requires_overlimit = gated_input;
        // A higher training threshold must leave later rules for this input eligible.
        for minimum in [100, 50] {
            add_finisher(setup, minimum, CastReplacementTrigger::SpendOverlimit);
        }
        if active {
            prepared.actors[0].overlimit = OverLimit::active(1000)?;
        }
        let mut battle = prepared
            .trained(
                CASTER,
                &[INDIGNATION],
                &[(INDIGNATION, uses), (REPLACEMENT, 0)],
            )?
            .finish()?;
        assert!(battle.queue_technique_target(CASTER, CAST, TARGET)?);
        let frame = battle.play(BEGIN)?;
        assert_eq!(battle.runtime[0].combo.history.finisher, replaces);
        assert_eq!(
            battle.actors[0].overlimit.is_active(),
            active && (replaces || !gated_input)
        );
        // An interruption here must leave the learned command available to retry.
        assert_eq!(battle.pending_technique(CASTER), Some(CAST));
        assert_cast_release(&mut battle, frame, if replaces { ALTERNATE } else { CAST })?;
        assert_eq!(battle.pending_technique(CASTER), None);
        assert_eq!(battle.actors[0].tp, tp - if replaces { 100 } else { 7 });
        assert_eq!(
            battle.actors[0].overlimit.is_active(),
            active && !replaces && !gated_input
        );
    }
    Ok(())
}
