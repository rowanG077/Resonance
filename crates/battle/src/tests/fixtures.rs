//! Constructors shared by combat, animation and visual effect scenarios.
use crate::*;
use crate::{ResourceId, conditions::Condition};
use resonance_content::animation::Skeleton;
use resonance_content::battle_effect::{EffectOperation, ParticleBirth, ScheduledEvent};
use std::sync::{Arc, LazyLock};

impl Ledger {
    pub(crate) fn kills(&self) -> Vec<u16> {
        self.achievements.iter().map(|facts| facts.kills).collect()
    }

    pub(crate) fn deaths(&self) -> Vec<u8> {
        self.achievements.iter().map(|facts| facts.deaths).collect()
    }

    pub(crate) fn items(&self) -> Vec<u8> {
        self.achievements.iter().map(|facts| facts.items).collect()
    }
}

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

impl From<Side> for Actor {
    fn from(side: Side) -> Self {
        actor(side)
    }
}

impl Actor {
    /// Add to a fixture's current loadout without resetting unrelated effects.
    pub(crate) fn equip_ex(&mut self, effects: impl IntoIterator<Item = Ex>) {
        for effect in effects {
            self.equipment.ex.insert(effect);
        }
    }

    pub(crate) fn with_ex(mut self, effects: impl IntoIterator<Item = Ex>) -> Self {
        self.equip_ex(effects);
        self
    }

    pub(crate) fn at(mut self, position: [f32; 3]) -> Self {
        self.position = position;
        self
    }

    pub(crate) fn set_test_vitals(&mut self, hp: (i32, i32), tp: (u16, u16)) {
        self.set_test_hp(hp.0, hp.1);
        self.set_test_tp(tp.0, tp.1);
    }

    /// Set the final state without running the death sequence. Tests of
    /// that transition can still set HP or availability independently.
    pub(crate) fn mark_dead(&mut self) {
        self.hp = 0;
        self.availability = ActorAvailability::Dead;
    }

    pub(crate) fn set_vertical_motion(&mut self, height: f32, velocity: f32) {
        self.position[1] = height;
        self.movement.vertical = velocity;
    }

    pub(crate) fn set_test_hp(&mut self, current: i32, maximum: i32) {
        self.hp = current;
        self.equipment.max_hp = maximum;
    }

    pub(crate) fn set_test_tp(&mut self, current: u16, maximum: u16) {
        self.tp = current;
        self.equipment.max_tp = maximum;
    }

    pub(crate) fn controlled(mut self, control: Control) -> Self {
        self.control = control;
        self
    }
}

pub(crate) fn base_condition(condition: Condition) -> crate::conditions::Conditions {
    crate::conditions::Conditions::from_base(condition.into())
}

pub(crate) fn actor_with_collider(side: Side, radius: f32) -> Actor {
    let mut actor = actor(side);
    actor.body.collider = Some(Collider::sphere(radius));
    actor
}

impl PreparedBattle {
    pub(crate) fn bind_action(&mut self, owner: ActorId, action: ActionDefinition) -> ActionKey {
        let key = self.resources.actions.insert(action);
        assign_action(self, owner.index(), key);
        key
    }

    pub(crate) fn trained(
        mut self,
        actor: ActorId,
        current: &[u16],
        counts: &[(u16, u16)],
    ) -> anyhow::Result<Self> {
        let training = counted_techniques(current, counts);
        self.resources.actor_setup[actor].repertoire.training = Some(Box::new(training));
        Ok(self)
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

    pub(crate) fn action_mut(&mut self, index: usize) -> &mut ActionDefinition {
        &mut self.resources.actions.entries[index]
    }

    pub(crate) fn attack_mut(&mut self, index: usize) -> &mut PreparedAttack {
        attack_mut(self.action_mut(index))
    }
}

pub(crate) fn prepare_actors(
    actors: impl IntoIterator<Item = impl Into<Actor>>,
    seed: u64,
) -> PreparedBattle {
    PreparedBattle::from_actors(actors, seed).unwrap()
}

pub(crate) fn prepared(
    actors: impl IntoIterator<Item = impl Into<Actor>>,
    end_at: u16,
) -> PreparedBattle {
    prepared_action(actors, action(end_at))
}

pub(crate) fn prepared_action(
    actors: impl IntoIterator<Item = impl Into<Actor>>,
    action: ActionDefinition,
) -> PreparedBattle {
    let mut prepared = prepare_actors(actors, 1);
    prepared.bind_action(ActorId(0), action);
    prepared
}

pub(crate) fn button(pressed: bool) -> ButtonInput {
    ButtonInput {
        pressed,
        held: pressed,
        released: false,
    }
}

pub(crate) fn free_run(actor: ActorId, stick: [i8; 2]) -> BattleInput {
    let mut input = ControlInput::neutral(actor);
    input.free_run = true;
    input.stick = stick;
    input.into()
}

pub(crate) fn action_request(actor: u8, action: ActionKey, target: u8) -> ActionRequest {
    ActorId(actor).request(action, ActorId(target))
}

impl Battle {
    /// Attempt the standard fixture spell from actor zero, preserving slot rejections.
    pub(crate) fn release_test_spell(
        &mut self,
        target: ActorId,
        slot: SpellSlot,
    ) -> anyhow::Result<Option<ActionId>> {
        self.release_volley(Arc::new(volley()), ActorId(0), target, slot, None)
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

pub(crate) fn technique(action: ActionKey, catalogue: u16) -> PreparedTechnique {
    PreparedTechnique::new(action, TechniqueId(catalogue))
}

pub(crate) fn arte(
    action: ActionKey,
    catalogue: u16,
    range: [f32; 2],
    capabilities: TechniqueCapabilities,
) -> PreparedTechnique {
    PreparedTechnique {
        player_range: range,
        ai_range: range,
        capabilities,
        ..technique(action, catalogue)
    }
}

pub(crate) fn enemy_choice(action: ActionKey) -> EnemyChoice {
    EnemyChoice::new(action)
}

pub(crate) fn enemy_decision(choices: Vec<EnemyChoice>) -> EnemyDecisionDefinition {
    EnemyDecisionDefinition::new(EnemyId(0), choices)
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

pub(crate) fn revive(battle: &mut Battle, actor: ActorId, percent: i16) -> anyhow::Result<()> {
    let dead = battle.actor(actor)?.availability == ActorAvailability::Dead;
    battle.recover_vitals(actor, percent, false, true)?;
    if dead {
        battle.enter_revival(actor);
    }
    Ok(())
}

pub(crate) fn action(end_at: u16) -> ActionDefinition {
    ActionDefinition::timeline(end_at, 0, [])
}

pub(crate) fn cast(duration: u32, cost: u16) -> ActionDefinition {
    ActionDefinition::casting(
        CastingDefinition {
            duration_override: Some(duration),
            profile_ticks: i16::try_from(duration).unwrap(),
            ..CastingDefinition::new(TechniqueTarget::Enemy, Arc::new(volley()))
        },
        cost,
    )
}

pub(crate) fn normal_controls(
    actions: &mut ActionDefinitions,
    attack: PreparedAttack,
    range: [f32; 2],
) -> [NormalControl; 7] {
    NormalAttack::ALL.map(|kind| NormalControl {
        continuation: normal_continuation(kind),
        action: actions.insert(ActionDefinition::attack(
            PreparedAttack {
                normal: Some(kind),
                ..attack.clone()
            },
            0,
        )),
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
    let ActionDefinition::Casting(cast) = action else {
        panic!("fixture requires a casting action")
    };
    Arc::make_mut(cast)
}

pub(crate) fn attack_mut(action: &mut ActionDefinition) -> &mut PreparedAttack {
    let ActionDefinition::Attack(attack) = action else {
        panic!("fixture requires a native attack")
    };
    Arc::make_mut(attack)
}

impl ActionDefinition {
    pub(crate) fn set_cost(&mut self, cost: u16) {
        match self {
            Self::Attack(track) => Arc::make_mut(track).tp_cost = cost,
            Self::Casting(cast) => Arc::make_mut(cast).tp_cost = cost,
            Self::LeaveArena => panic!("a departure has no TP cost"),
        }
    }

    pub(crate) fn track(self) -> Arc<PreparedAttack> {
        let Self::Attack(track) = self else {
            panic!("expected an attack")
        };
        track
    }
}

impl PreparedAttack {
    /// Replace the timeline without changing the controls or price being exercised.
    pub(crate) fn replace_track(&mut self, mut track: Self) {
        track.tp_cost = self.tp_cost;
        track.normal = self.normal;
        *self = track;
    }
}

pub(crate) fn attack(end_at: u16) -> PreparedAttack {
    PreparedAttack::new(end_at)
}

pub(crate) fn attack_pose(model: u32, clip: u16, rate: f32, blend: u8) -> AttackPose {
    AttackPose {
        clip: MotionBinding {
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
        duration: 1,
        attachments: MeleeVolume::Fixed([0.; 3]),
        radius,
        height: half_height,
        shape: HitShape::Cylinder,
    })
}

/// Neutral physical hit. Each scenario specifies only the properties it exercises.
pub(crate) fn hit() -> HitRule {
    HitRule {
        element: HitElement::Neutral,
        ..Default::default()
    }
}

pub(crate) fn fixed_hit(amount: u16) -> HitRule {
    HitRule {
        power: Power::Fixed(amount),
        ..hit()
    }
}

pub(crate) fn contact_projectile(clashes: bool, survives_contact: bool) -> ProjectileDefinition {
    let mut definition = projectile_definition();
    definition.birth = None;
    definition.contact = Some(ProjectileContact {
        hit: HitRule {
            cooldown: 120,
            ..hit()
        },
        radius: 5.,
        height: 5.,
        survives_contact,
        clashes,
        ..Default::default()
    });
    definition
}

pub(crate) fn projectile_definition() -> ProjectileDefinition {
    ProjectileDefinition {
        lifetime: Some(20),
        clamp_ground: true,
        birth: Some(EffectAppearance::fixture(37, 28)),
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
    benefit: RecoveryBenefit,
) -> SpellRecovery {
    SpellRecovery {
        at,
        duration: 1,
        targets,
        benefits: vec![benefit],
        effect: None,
        effect_placement: Default::default(),
        flash: None,
    }
}

pub(crate) fn volley() -> PreparedSpell {
    salvo(SpellOrigin::Caster, 16, [0, 8, 16])
}

pub(crate) fn salvo(
    origin: SpellOrigin,
    duration: u16,
    shots: impl IntoIterator<Item = u16>,
) -> PreparedSpell {
    let projectile = launch_projectile();
    PreparedSpell {
        projectiles: shots
            .into_iter()
            .map(|tick| SpellProjectile::new(tick, projectile.clone()))
            .collect(),
        ..PreparedSpell::new(origin, duration)
    }
}

pub(crate) fn launch_projectile() -> Arc<ProjectileDefinition> {
    Arc::new(ProjectileDefinition {
        birth: None,
        ..projectile_definition()
    })
}

pub(crate) fn effect_frame() -> BattleFrame {
    static ACTORS: LazyLock<Vec<ActorFrame>> = LazyLock::new(|| {
        prepare_actors([Side::Party, Side::Enemy], 1)
            .finish()
            .unwrap()
            .snapshot()
            .actors
    });
    BattleFrame {
        actors: ACTORS.clone(),
        ..Default::default()
    }
}

pub(crate) fn particle_definition(member: u16) -> ParticleDefinition {
    use resonance_content::battle_effect::{SourceBank, declaration::Declaration};
    static SOURCE: LazyLock<Arc<SourceBank>> = LazyLock::new(|| {
        #[derive(serde::Deserialize)]
        struct Fixture {
            declaration: Declaration,
        }
        let fixture: Fixture = serde_json::from_str(include_str!(
            "../../tests/fixtures/stun-particle-source.json"
        ))
        .unwrap();
        let source = SourceBank {
            actors: vec![fixture.declaration],
            ..Default::default()
        };
        source.particle(0).unwrap();
        Arc::new(source)
    });
    let mut definition = ParticleDefinition::bind(&SOURCE, 0);
    definition.member = member;
    definition
}

pub(crate) fn particle_spawn(at: u32, particle: u8, birth: ParticleBirth) -> ScheduledEvent {
    ScheduledEvent {
        at,
        operation: EffectOperation::Spawn {
            particle,
            blend: None,
            palette: None,
            birth: birth.into(),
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
            secondary_motion: vec![],
            ..crate::model::tests::weapon_layer(body, 0, crate::WeaponPlayback::Rigid)
        }],
        links: vec![],
    }));
}

/// A single-root model for fixtures whose behavior does not depend on animation tracks.
pub(crate) fn model_definition(
    resource: u32,
    motions: impl IntoIterator<Item = (u16, f32)>,
) -> ModelDefinition {
    use resonance_content::animation::fixture;
    let mut motions = motions.into_iter().peekable();
    let initial = Playback::new(motions.peek().unwrap().0, 0., 0.5, true);
    let mut body = ModelDefinition::new(ResourceId(resource), Skeleton::single("root"), initial);
    body.motions = motions
        .map(|(slot, duration)| (slot, fixture::clip(duration, []).into()))
        .collect();
    body
}

pub(crate) fn models(
    actors: &[Actor],
    definitions: impl IntoIterator<Item = Option<Arc<ModelDefinition>>>,
) -> anyhow::Result<Models> {
    Models::new(
        actors,
        definitions.into_iter().collect(),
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
    resonance_content::battle_action::Command::CameraShot(Arc::new(CameraShot {
        vertical_fov_degrees,
        keys: keys.into(),
    }))
    .into()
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
        current: &[u16],
        counts: &[(u16, u16)],
    ) -> anyhow::Result<crate::learning::Training> {
        use crate::learning::{LearningEntry, Training};

        let enabled = self.elemental_learning;
        let catalogue = Arc::new(self.build());
        Training::new(
            &catalogue,
            catalogue.learned_by(&learning_owner())?,
            LearningEntry {
                learn_elemental_artes: enabled,
                learn_both_arte_paths: false,
                level: 1,
                balance: 0,
                angel_progress: 1,
                current: current.iter().copied().map(TechniqueId).collect(),
                counts: counts
                    .iter()
                    .map(|&(id, count)| (TechniqueId(id), count))
                    .collect(),
            },
        )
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
            [(learning_owner(), self.allowed.into())].into(),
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
    current: &[u16],
    counts: &[(u16, u16)],
) -> crate::learning::Training {
    let ids: std::collections::BTreeSet<_> = current
        .iter()
        .copied()
        .chain(counts.iter().map(|&(id, _)| id))
        .collect();
    let catalogue = learning_catalogue(
        usize::from(ids.last().copied().unwrap_or(0)) + 1,
        &ids.into_iter().collect::<Vec<_>>(),
    );
    catalogue.member(current, counts).unwrap()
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
