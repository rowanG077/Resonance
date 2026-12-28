use super::*;
use crate::ResourceId;
use crate::conditions::{Condition, ConditionSet};
use std::sync::Arc;

pub(crate) fn technique(action: crate::ActionKey, catalogue: u16) -> PreparedTechnique {
    PreparedTechnique {
        action,
        catalogue: TechniqueId(catalogue),
        player_range: [0., 120.],
        ai_range: [0., 120.],
        capabilities: TechniqueCapabilities::default(),
        element: None,
    }
}

pub(crate) fn enemy_choice(action: ActionKey) -> EnemyChoice {
    EnemyChoice {
        action,
        physical_arte: false,
        weight: 1,
        chain_group: 0,
        followup_chance: 0,
        requirements: Default::default(),
        target_policy: None,
        target_allies: false,
        return_to_formation: false,
        returning: None,
        return_speed: None,
        guard_chance: 0,
        range: [0, 0],
        tp: 0,
        approach_minimum: 0.,
        approach_range: 120.,
        approach: None,
    }
}

pub(crate) fn enemy_decision(choices: Vec<EnemyChoice>) -> EnemyDecisionDefinition {
    EnemyDecisionDefinition {
        enemy_id: EnemyId(0),
        engagement: resonance_content::battle_action::Engagement {
            nearby: 300.,
            small_party_limit: 2,
            normal_capacity: 3,
            unrestricted_difficulty: 2,
            unrestricted_capacity: 8,
            back_row_roll: 100.try_into().unwrap(),
        },
        disabled_choices: Vec::new(),
        strategy: TargetPolicy::Nearest,
        difficulty: Difficulty::Normal,
        choices,
        back_row: vec![],
        walk_speed: 2.,
        walk_override: None,
        cast_override: None,
        behavior: None,
        walk_motion: None,
        run_motion: None,
        turn_ticks: 8,
    }
}

/// Give a focused fixture a real technique or enemy choice. Enemy choices stay
/// ineligible for automatic selection so the test controls when they start.
pub(crate) fn assign_action(prepared: &mut PreparedBattle, owner: usize, action: crate::ActionKey) {
    let setup = &mut prepared.resources.actor_setup[owner];
    if setup.action_ids().any(|assigned| assigned == action) {
        return;
    }
    if prepared.actors[owner].side == Side::Party {
        setup.techniques.push(technique(
            action,
            u16::try_from(setup.techniques.len() + 1).unwrap(),
        ));
    } else {
        prepared.actors[owner].control = Control::Enemy;
        setup.decision.get_or_insert(DecisionDefinition {
            idle_ticks: u32::MAX,
            idle_variation: 0,
        });
        let definition = setup
            .enemy_decision
            .get_or_insert_with(|| EnemyDecisionDefinition {
                walk_speed: 1.,
                turn_ticks: 1,
                ..enemy_decision(vec![])
            });
        definition.choices.push(EnemyChoice {
            requirements: EnemyRequirements {
                hp_percent: Some(0),
                ..Default::default()
            },
            ..enemy_choice(action)
        });
    }
}

pub(crate) fn revive(
    battle: &mut Battle,
    actor: ActorId,
    percent: i16,
    cues: &mut Vec<Cue>,
) -> anyhow::Result<()> {
    let dead = battle.actor(actor)?.availability == ActorAvailability::Dead;
    battle.recover_vitals(actor, percent, false, true, cues)?;
    if dead {
        battle.enter_revival(actor, cues);
    }
    Ok(())
}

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

/// Advance a fixture when only the resulting state is relevant to its assertions.
pub(crate) fn step_idle(battle: &mut Battle, ticks: u32) -> anyhow::Result<()> {
    for _ in 0..ticks {
        battle.step(BattleInput::default())?;
    }
    Ok(())
}

#[test]
fn equipment_refresh_preserves_live_vitals_and_condition_base() {
    let mut current = actor(Side::Party);
    current.hp = 37;
    current.tp = 9;
    current.species = crate::Species::Human;
    current.combat_adjustments.attack = -50;
    current.equipment.damage.weapon_species = Some(crate::Species::Undead);
    current.equipment.damage.critical_chance_bonus = 1;
    current.conditions = crate::conditions::Conditions::new(crate::conditions::Layers {
        base: ConditionSet::of(&[Condition::Weak]),
        ..Default::default()
    });
    let prepared = prepare_actors(vec![current], 1);
    let id = prepared.actor_ids().next().unwrap();
    let mut battle = prepared.finish().unwrap();
    let mut replacement = actor(Side::Party);
    replacement.equipment.max_hp = 200;
    replacement.equipment.max_tp = 80;
    //A freshly derived gear row has no actor-template species. Only that
    //profile field survives; weapon/EX damage traits must still be rebuilt.
    replacement.equipment.damage.weapon_species = Some(crate::Species::Aquatic);
    replacement.equipment.damage.critical_chance_bonus = 7;
    replacement.conditions = crate::conditions::Conditions::new(crate::conditions::Layers {
        base: battle.actors()[id.index()].conditions.base(),
        intrinsic: ConditionSet::of(&[Condition::Acuity]),
        equipment_overlay: ConditionSet::of(&[Condition::ReduceItemEffect]),
        immunity: ConditionSet::of(&[Condition::Guard]),
    });
    crate::tests::equip(&mut battle, id, replacement).unwrap();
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
    let first = actor(Side::Party);
    let second = actor(Side::Party);
    let prepared = prepare_actors(vec![first, second], 1);
    let mut battle = prepared.finish().unwrap();
    let mut changed = actor(Side::Party);
    changed.equipment.max_hp = 200;
    let mut invalid = actor(Side::Party);
    invalid.equipment.max_hp = 0;
    let error = battle
        .replace_equipment_batch(vec![
            EquipmentReplacement {
                actor: ActorId(0),
                attributes: changed.equipment.clone(),
                conditions: changed.conditions.clone(),
                equipment: None,
            },
            EquipmentReplacement {
                actor: ActorId(1),
                attributes: invalid.equipment.clone(),
                conditions: invalid.conditions.clone(),
                equipment: None,
            },
        ])
        .unwrap_err();
    assert!(error.to_string().contains("invalid battle HP"));
    assert_eq!(battle.actors()[0].equipment.max_hp, 100);
    assert_eq!(battle.actors()[1].side, Side::Party);
}

#[path = "diagnostic_tests.rs"]
mod diagnostic_tests;

pub(super) fn actor(side: Side) -> Actor {
    Actor {
        hp: 50,
        tp: 40,
        ..Actor::new(
            side,
            Default::default(),
            crate::EquipmentAttributes {
                normal_combo_limit: 3,
                ..crate::EquipmentAttributes::new(100, 40, crate::CombatStats::default())
            },
        )
    }
}
pub(crate) fn particle_definition(member: u16) -> ParticleDefinition {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../tests/fixtures/stun-particle-source.json")).unwrap();
    let declaration: resonance_content::battle_effect::declaration::Declaration =
        serde_json::from_value(fixture["declaration"].clone()).unwrap();
    ParticleDefinition {
        member,
        model: None,
        data: declaration.particle().unwrap(),
    }
}

pub(crate) fn attach_weapon(
    body: &mut ModelDefinition,
    slot: Option<crate::WeaponSlot>,
    initially_visible: bool,
) {
    body.weapons.push(Arc::new(crate::WeaponDefinition {
        slot,
        initially_visible,
        attachment: Some(0),
        effect_interval: None,
        layers: vec![crate::WeaponLayerDefinition {
            resource: ResourceId(body.resource.0 + 1),
            skeleton: body.skeleton.clone(),
            motions: body.motions.clone(),
            playback: crate::WeaponPlayback::Rigid,
            secondary_motion: vec![],
            texture_animation: None,
        }],
        links: vec![],
    }));
}

/// A single-root model for fixtures whose behavior does not depend on animation tracks.
pub(crate) fn model_definition(
    resource: u32,
    motions: impl IntoIterator<Item = (u16, f32)>,
) -> ModelDefinition {
    use resonance_content::animation::{Bone, Motion, Skeleton, Transform};
    let motions: Vec<_> = motions.into_iter().collect();
    ModelDefinition {
        tint: [64, 64, 64, 255],
        body_spheres: vec![],
        sole_points: None,
        reception_spheres: None,
        defeat_appearance: crate::DefeatAppearance::Retain,
        resource: ResourceId(resource),
        initial: Playback {
            clip: motions[0].0,
            frame: 0.,
            rate: 0.5,
            repeat: true,
        },
        skeleton: Skeleton {
            bones: vec![Bone {
                name: "root".into(),
                parent: None,
                parent_transform: None,
                shadow_bounds: true,
                bind: Transform::default(),
            }],
        },
        motions: motions
            .into_iter()
            .map(|(clip, duration_frames)| {
                (
                    clip,
                    Motion {
                        duration_frames,
                        tracks: vec![],
                    }
                    .into(),
                )
            })
            .collect(),
        secondary_motion: vec![],
        pose_attractions: Default::default(),
        reactions: Default::default(),
        idle_motions: [None; 2],
        idle_expression: [0; 4],
        active_expression: [0; 4],
        forced_eye_frame: None,
        blinks: vec![],
        weapon_motion_slots: Default::default(),
        weapon_fallbacks: Default::default(),
        weapons: vec![],

        shadow: None,
        suppress_root_translation: [false; 3],
    }
}

pub(crate) fn models(
    actors: &[Actor],
    definitions: impl IntoIterator<Item = Option<Arc<ModelDefinition>>>,
) -> anyhow::Result<Models> {
    Models::new(
        actors,
        definitions.into_iter().collect(),
        Default::default(),
        resonance_content::diagnostics::Diagnostics::new(true),
    )
}

pub(crate) fn attack(end_at: u16) -> PreparedAttack {
    PreparedAttack::new(end_at)
}

pub(crate) fn camera_shot(duration: u16, vertical_fov_degrees: f32) -> AttackEvent {
    use resonance_content::battle_normal::{CameraKey, CameraShot};
    let keys = [(0, 700., 20.), (duration, 500., -60.)].map(|(tick, distance, yaw)| CameraKey {
        tick,
        focus_offset: [0.; 3],
        distance,
        yaw,
        pitch: 5.,
    });
    AttackEvent::CameraShot(Arc::new(CameraShot {
        vertical_fov_degrees,
        keys: keys.into(),
    }))
}

pub(crate) fn action(end_at: u16) -> ActionDefinition {
    ActionDefinition::attack(attack(end_at), 0)
}

pub(crate) fn cast(duration: u32, cost: u16) -> ActionDefinition {
    ActionDefinition {
        normal: None,
        tp_cost: cost,
        execution: ActionExecution::Casting(Arc::new(CastingDefinition {
            duration_override: Some(duration),
            profile_ticks: i16::try_from(duration).unwrap(),
            ..CastingDefinition::new(TechniqueTarget::Enemy, Arc::new(volley()))
        })),
    }
}

pub(crate) fn normal_controls(
    actions: &mut ActionDefinitions,
    attack: PreparedAttack,
    range: [f32; 2],
) -> [NormalControl; 7] {
    NormalAttack::ALL.map(|kind| NormalControl {
        continuation: normal_continuation(kind),
        action: actions.insert(ActionDefinition {
            normal: Some(kind),
            tp_cost: 0,
            execution: ActionExecution::Attack(attack.clone()),
        }),
        minimum_reach: range[0],
        reach: range[1],
    })
}

pub(crate) fn normal_continuation(kind: NormalAttack) -> NormalContinuation {
    use NormalAttack::*;
    let (directions, fallback) = match kind {
        Neutral => (0b0001110, Some(Finisher)),
        Rising => (0b1100000, Some(AerialSlash)),
        Thrust | Low => (0b0001111, None),
        AerialSlash | AerialThrust => (0b1100000, None),
        Finisher => (0, None),
    };
    NormalContinuation {
        directions,
        fallback,
        buffer_aerial_input: false,
    }
}

pub(crate) fn cast_mut(action: &mut ActionDefinition) -> &mut CastingDefinition {
    let ActionExecution::Casting(cast) = &mut action.execution else {
        panic!("fixture requires a casting action")
    };
    Arc::make_mut(cast)
}

pub(crate) fn attack_mut(action: &mut ActionDefinition) -> &mut PreparedAttack {
    let ActionExecution::Attack(attack) = &mut action.execution else {
        panic!("fixture requires a native attack")
    };
    attack
}

pub(crate) fn prepare_actors(actors: Vec<Actor>, seed: u64) -> PreparedBattle {
    PreparedBattle::new(
        actors
            .into_iter()
            .map(|actor| (actor, Default::default()))
            .collect(),
        Default::default(),
        seed,
    )
    .unwrap()
}

pub(super) fn prepared(actors: Vec<Actor>, end_at: u16) -> PreparedBattle {
    let mut prepared = prepare_actors(actors, 1);
    prepared.resources.actions.insert(action(end_at));
    crate::tests::assign_action(&mut prepared, 0, crate::ActionKey(0));
    prepared
}

fn request(actor: u8) -> BattleInput {
    BattleInput::from(ActionRequest {
        actor: ActorId(actor),
        action: crate::ActionKey(0),
        target: ActorId(actor),
    })
}
fn started(frame: &BattleFrame) -> ActionId {
    frame
        .cues
        .iter()
        .find_map(|cue| match cue {
            Cue::Started { action, .. } => Some(*action),
            _ => None,
        })
        .unwrap()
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
    assert_eq!(
        battle
            .actors
            .iter()
            .map(|actor| (actor.hp, actor.tp))
            .collect::<Vec<_>>(),
        [(50, 40); 2]
    );
    assert_eq!(battle.random_state(), 1);
    assert!(!battle.is_diagnostic());
    assert!(
        battle
            .step(BattleInput::default())
            .unwrap()
            .actions
            .is_empty()
    );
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
    assert_eq!(
        frame
            .cues
            .iter()
            .filter(|cue| matches!(
                cue,
                Cue::Started {
                    actor: ActorId(0),
                    ..
                }
            ))
            .count(),
        1
    );
}

#[test]
fn insufficient_tp_and_busy_admission_do_not_repeat_costs() {
    let mut actors = vec![actor(Side::Party); 2];
    actors[1].tp = 27;
    let mut p = prepared(actors, 5);
    Arc::make_mut(&mut p.resources.actions.entries[0]).tp_cost = 28;
    crate::tests::assign_action(&mut p, 1, crate::ActionKey(0));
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
    attack_mut(Arc::make_mut(&mut prepared.resources.actions.entries[0])).events = [0, 2, 4]
        .map(|at| (at, AttackEvent::sound(Some(sound))))
        .into();
    let mut battle = prepared.finish().unwrap();
    let random = battle.random.state();
    let first = battle.step(request(0)).unwrap();
    let id = started(&first);
    assert!(first.cues.contains(&Cue::Sound {
        actor: ActorId(0),
        sound,
        position: [0.; 3],
        priority: 1,
    }));
    let paused = battle
        .step(BattleInput {
            paused: true,
            ..Default::default()
        })
        .unwrap();
    assert!(paused.cues.is_empty());
    battle.actors[0].hit_stop = 2;
    for _ in 0..2 {
        assert!(battle.step(BattleInput::default()).unwrap().cues.is_empty());
    }
    assert!(battle.step(BattleInput::default()).unwrap().cues.is_empty());
    battle.actors[0].position = [9., 0., 4.];
    let second = battle.step(BattleInput::default()).unwrap();
    assert_eq!(
        second.cues,
        [Cue::Sound {
            actor: ActorId(0),
            sound,
            position: [9., 0., 4.],
            priority: 1,
        }]
    );
    assert_eq!(battle.random.state(), random);
    assert_eq!(
        battle
            .step(BattleInput {
                interrupt: vec![id],
                ..Default::default()
            })
            .unwrap()
            .cues,
        [Cue::Interrupted { action: id }]
    );
    for _ in 0..5 {
        assert!(battle.step(BattleInput::default()).unwrap().cues.is_empty());
    }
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
    assert!(battle.step(BattleInput::default()).is_ok());
    let frame = battle.finish_result().unwrap();
    assert_eq!(frame.outcome.unwrap().result, BattleResult::Victory);
    assert!(frame.actions.is_empty());
    assert!(battle.finish_result().is_err());
    assert!(battle.step(BattleInput::default()).is_err());
}

#[test]
fn invalid_external_input_is_atomic_and_does_not_fault_the_running_battle() {
    let mut battle = prepared(vec![actor(Side::Party)], 3).finish().unwrap();
    let mut input = request(0);
    input.actions.push(ActionRequest {
        actor: ActorId(0),
        target: ActorId(0),
        action: crate::ActionKey(1234),
    });
    assert!(battle.step(input).is_err());
    assert_eq!(battle.actors()[0].tp, 40);
    assert_eq!(battle.step(BattleInput::default()).unwrap().update, 1);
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

fn projectile_definition() -> ProjectileDefinition {
    ProjectileDefinition {
        lifetime: Some(20),
        clamp_ground: true,
        birth: Some(EffectAppearance {
            resource: ResourceId(37),
            member: 28,
        }),
        ..Default::default()
    }
}

pub(crate) fn heal(percent: u8) -> RecoveryBenefit {
    RecoveryBenefit::Hp {
        percent,
        lucky: true,
    }
}

pub(crate) fn recovery(
    at: u16,
    targets: RecoveryTargets,
    benefit: impl Into<SpellBenefit>,
) -> SpellRecovery {
    SpellRecovery {
        at,
        duration: 1,
        targets,
        benefits: vec![benefit.into()],
        effect: None,
        effect_placement: Default::default(),
        flash: None,
    }
}

pub(crate) fn volley() -> crate::PreparedSpell {
    let mut projectile = projectile_definition();
    projectile.birth = None;
    crate::PreparedSpell {
        projectiles: [0, 8, 16]
            .into_iter()
            .map(|at| crate::SpellProjectile::new(at, Arc::new(projectile.clone())))
            .collect(),
        ..crate::PreparedSpell::new(crate::SpellOrigin::Caster, 16)
    }
}

pub(super) fn projectile_battle(
    owner: usize,
    mut prepared: PreparedBattle,
    projectile: ProjectileDefinition,
    at: u16,
) -> Battle {
    prepared.resources.actor_setup[0].techniques.clear();
    prepared.resources.actor_setup[0].enemy_decision = None;
    crate::tests::assign_action(&mut prepared, owner, crate::ActionKey(0));
    attack_mut(Arc::make_mut(&mut prepared.resources.actions.entries[0])).events =
        vec![(at, AttackEvent::Projectile(Arc::new(projectile)))];
    PreparedBattle::new(
        (prepared.actors)
            .into_iter()
            .zip(prepared.resources.actor_setup)
            .collect(),
        prepared.resources.actions,
        prepared.random_seed,
    )
    .unwrap()
    .finish()
    .unwrap()
}

#[test]
fn prepared_attack_pays_once_and_owns_only_unreleased_projectiles() {
    let prepare = |wave| {
        let mut owner = actor(Side::Party);
        owner.equipment.normal_guard = true;
        PreparedBattle::new(
            vec![(
                owner,
                ActorSetup {
                    techniques: vec![crate::tests::technique(crate::ActionKey(0), 100)],
                    ..Default::default()
                },
            )],
            (vec![ActionDefinition {
                normal: None,
                tp_cost: 4,
                execution: ActionExecution::Attack(PreparedAttack {
                    chain_at: Some(5),
                    recovery: 2,
                    events: vec![
                        (0, AttackEvent::Notice { duration: 10 }),
                        (3, AttackEvent::Projectile(Arc::new(wave))),
                    ],
                    ..attack(6)
                }),
            }])
            .into(),
            1,
        )
        .unwrap()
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
        assert!(first.cues.iter().any(|cue| matches!(
            cue,
            Cue::Notice {
                action: crate::ActionKey(0),
                ..
            }
        )));
        let age = battle.action_age(id);
        assert!(
            battle
                .step(BattleInput {
                    paused: true,
                    ..Default::default()
                })
                .unwrap()
                .projectiles
                .is_empty()
        );
        assert_eq!(battle.action_age(id), age);
        let mut emissions = 0;
        let mut recovered = false;
        let mut completed = false;
        for tick in 1..12 {
            let frame = battle
                .step(BattleInput {
                    interrupt: if interrupt_at == Some(tick) {
                        vec![id]
                    } else {
                        vec![]
                    },
                    ..Default::default()
                })
                .unwrap();
            emissions += frame
                .cues
                .iter()
                .filter(|cue| matches!(cue, Cue::ProjectileStarted { action, .. } if *action == id))
                .count();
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
    battle.step(BattleInput::default()).unwrap();
    battle
}

/// Neutral physical hit; each scenario specifies only the properties it exercises.
pub(crate) fn hit() -> HitRule {
    HitRule {
        sound: None,
        effect_on_guard: false,
        effect: None,
        overlimit_pause: false,
        condition: None,
        arte: false,
        reaction: Default::default(),
        kind: DamageKind::Slash,
        power: Power::Normal,
        element: HitElement::Neutral,
        prevents_defeat: false,
        finisher_grade: false,
        hp_drain: false,
        guard: GuardRule::default(),
    }
}

pub(crate) fn contact_projectile(clashes: bool, survives_contact: bool) -> ProjectileDefinition {
    let mut definition = projectile_definition();
    definition.birth = None;
    definition.contact = Some(ProjectileContact {
        hit: crate::tests::hit(),
        cooldown: 120,
        repeat_limit: 0,
        radius: 5.,
        height: 5.,
        shape: HitShape::Sphere,
        offset: [0.; 3],
        radius_growth: 0.,
        height_growth: 0.,
        survives_contact,
        clashes,
    });
    definition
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
        let frame = battle.step(BattleInput::default()).unwrap();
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
        let paused = battle
            .step(BattleInput {
                paused: true,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(paused.projectiles, frame.projectiles);
        for _ in 0..6 {
            let frame = battle.step(BattleInput::default()).unwrap();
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
        assert!(clashes(&battle.step(BattleInput::default()).unwrap()).is_empty());
        let frame = battle.step(BattleInput::default()).unwrap();
        assert_eq!(clashes(&frame).len(), usize::from(enabled && height < 10.));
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
    battle
        .emit(party.clone(), ActionId(1), ActorId(0), ActorId(1), [0.; 3])
        .unwrap();
    for _ in 0..40 {
        battle
            .emit(
                party.clone(),
                ActionId(1),
                ActorId(0),
                ActorId(1),
                [100., 0., 0.],
            )
            .unwrap();
    }
    battle
        .emit(enemy.clone(), ActionId(2), ActorId(1), ActorId(0), [0.; 3])
        .unwrap();
    battle.step(BattleInput::default()).unwrap();
    let frame = battle.step(BattleInput::default()).unwrap();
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
        battle.step(BattleInput::default()).unwrap_err().to_string(),
        "projectile contact growth overflow"
    );
    assert!(battle.step(BattleInput::default()).is_err());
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
    let mut battle = projectile_battle(0, prepared(actors, 0), projectile, 0);
    let first = battle.step(request(0)).unwrap();
    assert!(hits(&first).is_empty());
    let frame = battle.step(BattleInput::default()).unwrap();
    assert_eq!(hits(&frame), [(ProjectileId(1), ActorId(1))]);
    assert_eq!(frame.actors[1].hp, 49);
    assert_eq!(frame.actors[3].hp, 50);
    let paused = battle
        .step(BattleInput {
            paused: true,
            ..Default::default()
        })
        .unwrap();
    assert!(hits(&paused).is_empty());
    assert_eq!(paused.update, frame.update);
    battle.actors[1].body.collider = None;
    let frame = battle.step(BattleInput::default()).unwrap();
    assert_eq!(hits(&frame), [(ProjectileId(1), ActorId(3))]);
    assert_eq!(frame.actors[3].hp, 49);
    assert!(hits(&battle.step(BattleInput::default()).unwrap()).is_empty());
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
    let frame = battle.step(BattleInput::default()).unwrap();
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

fn vulnerable(side: Side) -> Actor {
    let mut actor = actor(side);
    actor.body.collider = Some(crate::Collider::sphere(1.));
    actor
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
    battle.step(BattleInput::default()).unwrap();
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
            vec![actor(Side::Party), vulnerable(Side::Enemy)],
            projectile,
        );
        assert_eq!(hits(&battle.step(BattleInput::default()).unwrap()).len(), 1);
        let random = battle.random_state();
        if timed {
            battle.request_timed_hold(4, None);
        }
        for _ in 0..4 {
            assert!(
                hits(
                    &battle
                        .step(BattleInput {
                            paused: !timed,
                            ..Default::default()
                        })
                        .unwrap()
                )
                .is_empty()
            );
        }
        assert_eq!(battle.random_state(), random);
        for age in 2..=10 {
            let frame = battle.step(BattleInput::default()).unwrap();
            assert_eq!(hits(&frame).len(), usize::from(age == 4), "age {age}");
        }
        assert_eq!(battle.actors[1].hp, 48);
    }
}

#[test]
fn dead_and_petrified_targets_are_skipped() {
    let mut dead = vulnerable(Side::Enemy);
    dead.hp = 0;
    let mut stone = vulnerable(Side::Enemy);
    stone.availability = crate::ActorAvailability::Petrified;
    let mut battle = firing_battle(
        vec![actor(Side::Party), dead, stone, vulnerable(Side::Enemy)],
        contact_projectile(false, true),
    );
    assert_eq!(
        hits(&battle.step(BattleInput::default()).unwrap()),
        [(ProjectileId(1), ActorId(3))]
    );

    assert!(hits(&battle.step(BattleInput::default()).unwrap()).is_empty());
}

#[test]
fn results_interrupt_a_martial_sequence_between_projectile_releases() -> anyhow::Result<()> {
    let projectile = Arc::new(projectile_definition());
    let mut setup = prepared(vec![actor(Side::Party), vulnerable(Side::Enemy)], 60);
    attack_mut(Arc::make_mut(&mut setup.resources.actions.entries[0])).events = vec![
        (1, AttackEvent::Projectile(projectile.clone())),
        (3, AttackEvent::Projectile(projectile)),
    ];
    let mut battle = setup.finish()?;
    let action = started(&battle.step(request(0))?);
    battle.enter_death(ActorId(1), &mut Vec::new());
    assert_eq!(battle.recognize_result(), Some(BattleResult::Victory));
    battle.begin_transition(crate::TransitionKind::FadeOut, [255; 3], 255)?;
    let white = battle.step(BattleInput::default())?;
    assert_eq!(white.projectiles.len(), 1);
    assert!(!battle.advance_victory_fade()?);
    assert_eq!(battle.transition().unwrap().alpha, 255);
    assert_eq!(battle.phase(), crate::BattlePhase::Ending);

    battle.step(BattleInput::default())?;
    assert!(battle.advance_victory_fade()?);
    assert_eq!(
        battle.retire_combat()?,
        [Cue::Interrupted { action }, Cue::CombatRetired]
    );
    assert!(battle.snapshot().victory_results_active);
    let next = battle.step(BattleInput::default())?;
    assert!(next.actions.is_empty() && next.projectiles.is_empty());
    assert!(
        !next
            .cues
            .iter()
            .any(|cue| matches!(cue, Cue::ProjectileStarted { .. }))
    );
    assert!(battle.reset_result_actor(ActorId(0))?.is_empty());
    assert!(battle.retire_combat().is_err());
    Ok(())
}

#[test]
fn death_cancels_pending_attack_events_before_their_next_emission_and_delivers_one_outcome() {
    let mut projectile = contact_projectile(false, true);
    projectile.contact.as_mut().unwrap().hit.power = Power::Fixed(100);
    let mut battle = projectile_battle(
        1,
        prepared(vec![actor(Side::Party), vulnerable(Side::Enemy)], 30),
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
    battle.step(BattleInput::default()).unwrap();
    let frame = battle.step(BattleInput::default()).unwrap();
    assert_eq!(hits(&frame), [(ProjectileId(1), ActorId(1))]);
    assert!(frame.cues.contains(&Cue::Interrupted {
        action: ActionId(1)
    }));
    assert!(
        !frame
            .cues
            .iter()
            .any(|c| matches!(c, Cue::ProjectileStarted { .. }))
    );
    assert!(frame.outcome.is_none());
    assert_eq!(frame.recognized_result, None);
    let frame = battle.step(BattleInput::default()).unwrap();
    assert_eq!(frame.recognized_result, Some(BattleResult::Victory));
    assert!(frame.outcome.is_none());
    battle.retire_combat().unwrap();
    let frame = battle.finish_result().unwrap();
    let outcome = frame.outcome.unwrap();
    assert_eq!(outcome.result, BattleResult::Victory);
    assert_eq!(battle.actors()[1].hp, 0);
    assert!(battle.owns_outcome(&outcome));
    assert!(frame.actions.is_empty() && frame.projectiles.is_empty());
    assert!(battle.step(BattleInput::default()).is_err());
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
        let mut target = vulnerable(Side::Enemy);
        target.equipment.affinities[Element::Fire as usize + 1] = Affinity::Immune;
        target.equipment.affinities[Element::Water as usize + 1] = Affinity::Absorb;
        target.equipment.affinities[Element::Lightning as usize + 1] = Affinity::Weak;
        let mut projectile = contact_projectile(false, true);
        projectile.contact.as_mut().unwrap().hit.element = element;
        let mut battle = firing_battle(vec![owner, target], projectile);
        battle.actors[0].elements.enchantment = Some(Element::Water);
        let frame = battle
            .step(BattleInput {
                interrupt: vec![ActionId(1)],
                ..Default::default()
            })
            .unwrap();
        let result = frame
            .cues
            .iter()
            .find_map(|cue| match cue {
                Cue::Hit { result, .. } => Some(result),
                _ => None,
            })
            .unwrap();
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
        let mut target = vulnerable(Side::Enemy);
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
        let paused = battle
            .step(BattleInput {
                paused: true,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(
            (paused.actors[1].hp, paused.actors[1].guard.pressure),
            (50, 0)
        );
        assert_eq!(battle.random_state(), 1);
        let frame = battle.step(BattleInput::default()).unwrap();
        let Some(Cue::Hit { result, .. }) =
            frame.cues.iter().find(|c| matches!(c, Cue::Hit { .. }))
        else {
            panic!("missing contact")
        };
        assert_eq!(result.guard, expected_guard);
        assert_eq!(frame.actors[1].hp, hp);
        assert!(!frame.projectiles[0].disarmed);
        // A guard result does not itself deflect/disarm an ordinary projectile.
        let frame = battle.step(BattleInput::default()).unwrap();
        assert_eq!(frame.projectiles.len(), 1);
        assert!(frame.projectiles[0].contact_active);
        assert!(!frame.projectiles[0].disarmed);
        assert!(hits(&frame).is_empty());
        assert!(
            battle
                .step(BattleInput::default())
                .unwrap()
                .projectiles
                .is_empty()
        );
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
        crate::tests::equip(&mut battle, ActorId(0), replacement).unwrap();
        assert_eq!(battle.actors[0], expected);
        assert_eq!(battle.random_state(), random);
    }
}

/// Build the equipment-only transaction used by component fixtures.
pub(crate) fn equip(battle: &mut Battle, actor: ActorId, replacement: Actor) -> anyhow::Result<()> {
    battle.replace_equipment_batch(vec![crate::EquipmentReplacement {
        actor,
        attributes: replacement.equipment.clone(),
        conditions: replacement.conditions.clone(),
        equipment: None,
    }])
}

/// Count-only fixtures use an explicit catalogue with no automatic learning recipes.
pub(crate) fn arte_key(id: u16) -> resonance_content::arte::document::Key {
    resonance_content::arte::document::Key::new(format!("battle/artes/test-{id:05}")).unwrap()
}
pub(crate) fn learning_owner() -> resonance_content::characters::Key {
    resonance_content::characters::Key::new("characters/learner").unwrap()
}
#[derive(Clone)]
pub(crate) struct LearningFixture {
    pub rules: Vec<resonance_content::arte::Definition>,
    pub allowed: Vec<resonance_content::arte::document::Key>,
    pub elemental_learning: bool,
    menus: std::collections::BTreeMap<u16, resonance_content::arte::document::Menu>,
}
impl LearningFixture {
    pub fn link_elemental(&mut self, base: u16, variant: u16, element: crate::Element) {
        self.rules[usize::from(variant)].element = Some(element);
        self.menus.entry(variant).or_default().elemental_base = Some(arte_key(base));
    }

    pub fn member(
        self,
        actor: ActorId,
        current: &[u16],
        counts: &[(u16, u16)],
    ) -> anyhow::Result<crate::learning::TechniqueLearningMember> {
        use crate::learning::{LearningCatalogue, LearningEntry, TechniqueLearningMember};

        let enabled = self.elemental_learning;
        let member = LearningCatalogue::new(Arc::new(self.build()))?
            .with_elemental_learning(enabled)
            .prepare_member(LearningEntry {
                character: learning_owner(),
                level: 1,
                balance: 0,
                angel_progress: 1,
                current: current.iter().copied().map(TechniqueId).collect(),
                counts: counts
                    .iter()
                    .map(|&(id, count)| (TechniqueId(id), count))
                    .collect(),
            })?;
        Ok(TechniqueLearningMember { actor, member })
    }

    pub fn build(mut self) -> resonance_content::arte::Catalogue {
        let entries = self.rules.into_iter().enumerate().map(|(id, rules)| {
            let id = id.try_into().unwrap();
            let key = arte_key(id);
            let entry = resonance_content::arte::document::Entry {
                skill: None,
                action: resonance_content::action::Key::new(key.as_str()).unwrap(),
                rules,
                menu: self.menus.remove(&id).unwrap_or_default(),
                text: Default::default(),
            };
            (key, entry)
        });
        resonance_content::arte::Catalogue::new(
            resonance_content::resources::Catalogue::new(entries).unwrap(),
            [(learning_owner(), self.allowed)].into(),
        )
        .unwrap()
    }
}
pub(crate) fn learning_catalogue(count: usize, allowed: &[u16]) -> LearningFixture {
    LearningFixture {
        rules: vec![Default::default(); count],
        allowed: allowed.iter().copied().map(arte_key).collect(),
        elemental_learning: false,
        menus: Default::default(),
    }
}

pub(crate) fn counted_techniques(
    actor: ActorId,
    current: &[u16],
    counts: &[(u16, u16)],
) -> crate::learning::TechniqueLearningMember {
    let ids: std::collections::BTreeSet<_> = current
        .iter()
        .copied()
        .chain(counts.iter().map(|&(id, _)| id))
        .collect();
    let catalogue = learning_catalogue(
        usize::from(ids.last().copied().unwrap_or(0)) + 1,
        &ids.into_iter().collect::<Vec<_>>(),
    );
    catalogue.member(actor, current, counts).unwrap()
}

pub(crate) fn companion_positioning() -> resonance_content::battle_profile::CompanionPositioning {
    resonance_content::battle_profile::CompanionPositioning {
        idle_arrival_distance: 10.,
        formation_radius: 807.5,
        formation_occupancy_unit: 100.,
        approach_timeout_ticks: 300,
    }
}

pub(crate) fn companion_normal_selection()
-> resonance_content::battle_profile::CompanionNormalSelection {
    resonance_content::battle_profile::CompanionNormalSelection {
        airborne_target_height: 100.,
    }
}

pub(crate) fn companion_throws() -> resonance_content::battle_profile::CompanionThrows {
    resonance_content::battle_profile::CompanionThrows {
        ground: crate::NormalAttack::Thrust,
        flying: crate::NormalAttack::Low,
        melee_gap: 150.,
        melee_min_hp_percent: 75,
    }
}
