//! Constructors shared by combat, animation and visual effect scenarios.
use crate::*;
use crate::{ResourceId, conditions::Condition};
use resonance_content::animation::Skeleton;
use resonance_content::battle_effect::{EffectOperation, ParticleBirth, ScheduledEvent};
use std::sync::Arc;

pub(crate) fn actor(side: Side) -> Actor {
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

pub(crate) fn base_condition(condition: Condition) -> crate::conditions::Conditions {
    crate::conditions::Conditions::new(crate::conditions::Layers {
        base: condition.into(),
        ..Default::default()
    })
}

pub(crate) fn actor_with_collider(side: Side, radius: f32) -> Actor {
    let mut actor = actor(side);
    actor.body.collider = Some(Collider::sphere(radius));
    actor
}

impl PreparedBattle {
    pub(crate) fn trained(
        self,
        actor: ActorId,
        current: &[u16],
        counts: &[(u16, u16)],
    ) -> anyhow::Result<Self> {
        self.with_technique_learning_members(vec![counted_techniques(actor, current, counts)])
    }

    pub(crate) fn controls(
        &mut self,
        walk_speed: f32,
        attack: PreparedAttack,
    ) -> Arc<ControlDefinition> {
        Arc::new(ControlDefinition {
            walk_speed,
            run_speed: 2. * walk_speed,
            turn_ticks: 8,
            motions: None,
            normals: normal_controls(&mut self.resources.actions, attack, [0., 120.]),
        })
    }

    pub(crate) fn attack_mut(&mut self, index: usize) -> &mut PreparedAttack {
        attack_mut(Arc::make_mut(&mut self.resources.actions.entries[index]))
    }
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

pub(crate) fn prepared(actors: Vec<Actor>, end_at: u16) -> PreparedBattle {
    prepared_action(actors, action(end_at))
}

pub(crate) fn prepared_action(actors: Vec<Actor>, action: ActionDefinition) -> PreparedBattle {
    let mut prepared = prepare_actors(actors, 1);
    let key = prepared.resources.actions.insert(action);
    assign_action(&mut prepared, 0, key);
    prepared
}

pub(crate) fn action_request(actor: u8, action: ActionKey, target: u8) -> ActionRequest {
    ActionRequest {
        actor: ActorId(actor),
        action,
        target: ActorId(target),
    }
}

impl Battle {
    /// Attempt the standard fixture spell from actor zero, preserving slot rejections.
    pub(crate) fn release_test_spell(
        &mut self,
        target: ActorId,
        slot: SpellSlot,
        cues: &mut Vec<Cue>,
    ) -> anyhow::Result<Option<ActionId>> {
        self.release_volley(Arc::new(volley()), ActorId(0), target, slot, None, cues)
    }
}

impl crate::prepare::BattleResources {
    pub(crate) fn control_mut(&mut self, slot: usize) -> &mut ControlDefinition {
        Arc::make_mut(
            self.actor_setup[slot]
                .control
                .as_mut()
                .expect("controlled fighter"),
        )
    }

    pub(crate) fn technique_mut(
        &mut self,
        slot: usize,
        action: ActionKey,
    ) -> &mut PreparedTechnique {
        self.actor_setup[slot]
            .techniques
            .iter_mut()
            .find(|row| row.action == action)
            .expect("prepared technique")
    }

    pub(crate) fn enemy_mut(&mut self, slot: usize) -> &mut EnemyDecisionDefinition {
        self.actor_setup[slot]
            .enemy_decision
            .as_mut()
            .expect("enemy fixture")
    }

    pub(crate) fn companion_mut(&mut self, slot: usize) -> &mut CompanionDefinition {
        self.actor_setup[slot]
            .companion
            .as_mut()
            .expect("companion fixture")
    }
}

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

pub(crate) fn attack(end_at: u16) -> PreparedAttack {
    PreparedAttack::new(end_at)
}

pub(crate) fn attack_pose(model: u32, clip: u16, rate: f32, blend: u8) -> AttackPose {
    AttackPose {
        motion: MotionBinding {
            model: ResourceId(model),
            clip,
        },
        start: 0.,
        end: None,
        repeat: false,
        rate,
        blend,
    }
}

pub(crate) fn fixed_melee(hit: HitRule, radius: f32, half_height: f32) -> Arc<MeleeDefinition> {
    Arc::new(MeleeDefinition {
        hit,
        trail: None,
        volume: MeleeVolume::Fixed {
            offset: [0.; 3],
            radius,
            half_height,
        },
    })
}

/// Neutral physical hit. Each scenario specifies only the properties it exercises.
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
        hit: hit(),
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

pub(crate) fn projectile_definition() -> ProjectileDefinition {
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

pub(crate) fn effect_frame() -> BattleFrame {
    BattleFrame {
        actors: [Side::Party, Side::Enemy]
            .map(|side| {
                let state = actor(side);
                ActorFrame {
                    effect_center: state.effect_origin(),
                    state,
                    activity: Activity::Idle,
                    paralysis_recoil: false,
                    normal_landing_attack: false,
                    cast_releasing: false,
                    cast_target: None,
                    stun_remaining: 0,
                    stun_struggling: false,
                }
            })
            .to_vec(),
        ..Default::default()
    }
}

pub(crate) fn particle_definition(member: u16) -> ParticleDefinition {
    use resonance_content::battle_effect::{ParticleTemplate, declaration::Declaration};
    use std::sync::LazyLock;
    static TEMPLATE: LazyLock<ParticleTemplate> = LazyLock::new(|| {
        #[derive(serde::Deserialize)]
        struct Fixture {
            declaration: Declaration,
        }
        let fixture: Fixture = serde_json::from_str(include_str!(
            "../../tests/fixtures/stun-particle-source.json"
        ))
        .unwrap();
        fixture.declaration.particle().unwrap()
    });
    ParticleDefinition {
        member,
        model: None,
        data: TEMPLATE.clone(),
    }
}

pub(crate) fn particle_spawn(at: u32, particle: u8, birth: ParticleBirth) -> ScheduledEvent {
    ScheduledEvent {
        at,
        operation: EffectOperation::Spawn {
            particle,
            blend: None,
            palette: None,
            birth: Box::new(birth),
        },
    }
}

pub(crate) fn effect_model(resource: u32) -> anyhow::Result<PreparedEffectModel> {
    PreparedEffectModel::new(Arc::new(EffectModelDefinition {
        resource: ResourceId(resource),
        skeleton: Skeleton::single("root"),
        motions: Default::default(),
        secondary_motion: vec![],
    }))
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
    use resonance_content::animation::Motion;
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
        skeleton: Skeleton::single("root"),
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

pub(crate) fn companion_profile(
    defaults: [u8; 3],
    limits: [PolicyLimits; 8],
) -> CompanionDefinition {
    CompanionDefinition {
        tactics: Default::default(),
        target_strategies: TargetPolicy::PARTY,
        positioning: companion_positioning(),
        normal_selection: companion_normal_selection(),
        initial_policy: [0; 3],
        defaults,
        limits,
    }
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
