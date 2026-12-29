//! Action definitions used during battle preparation.
use crate::menu_data::Element;
use serde::{Deserialize, Serialize};

/// A carried weapon binding within one actor's model.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(transparent)]
pub struct WeaponSlot(pub u8);

impl WeaponSlot {
    pub const PRIMARY: [Self; 2] = [Self(0), Self(1)];

    pub const fn is_primary(self) -> bool {
        self.0 < 2
    }
}

impl TryFrom<u16> for WeaponSlot {
    type Error = std::num::TryFromIntError;

    fn try_from(value: u16) -> Result<Self, Self::Error> {
        u8::try_from(value).map(Self)
    }
}

/// Distant enemies take turns in front. Larger parties and higher difficulty
/// can admit more attackers. Nearby enemies always engage immediately.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct Engagement {
    pub nearby: f32,
    /// Up to this party size, allow one more attacker than party members.
    pub small_party_limit: u8,
    pub normal_capacity: u8,
    pub unrestricted_difficulty: u8,
    pub unrestricted_capacity: u8,
    /// The sum of back-row weights can fall short of this roll, causing a wait.
    pub back_row_roll: std::num::NonZeroU16,
}

/// Enemy choices and their resolved contact resources.
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(bound(deserialize = "E: Deserialize<'de>, A: Deserialize<'de>, I: Deserialize<'de>"))]
pub struct EnemyActions<E = EnemyExecution, A = crate::battle_voice::Sound, I = u16> {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<EnemyAction<E, A, I>>,
    #[serde(default, skip_serializing_if = "EnemyPolicy::is_empty")]
    pub policy: EnemyPolicy,
}

impl<E, A, I> Default for EnemyActions<E, A, I> {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            policy: EnemyPolicy::default(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct EnemyPolicy {
    /// Set current and maximum health after ordinary difficulty scaling.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed_hp: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub normalize_affinities: Vec<AffinityNormalization>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub back_row: Vec<EnemyBackRow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub walk_override: Option<EnemyWalkOverride>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cast_override: Option<EnemyCastOverride>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub behavior: Option<EnemyBehavior>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub items_forbidden: bool,
    /// Requires an encounter event to release the enemy's health hold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_hp_hold: Option<EventHpHold>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unsupported_reason: Option<String>,
}

impl EnemyPolicy {
    pub fn is_empty(&self) -> bool {
        self.back_row.is_empty()
            && self.fixed_hp.is_none()
            && self.normalize_affinities.is_empty()
            && self.walk_override.is_none()
            && self.cast_override.is_none()
            && self.behavior.is_none()
            && !self.items_forbidden
            && self.event_hp_hold.is_none()
            && self.unsupported_reason.is_none()
    }
}

/// Temporary boss modifiers measured on the combat clock.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
pub struct EventHpHold {
    pub hold_ticks: u32,
    pub hp_floor_percent: u8,
    /// Subtract the rounded-down portion of each physical attack stat.
    pub attack_reduction_percent: u8,
}

/// Return these damage responses to normal when every event flag is set.
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct AffinityNormalization {
    pub flags: Vec<u16>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub elements: Vec<Element>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub neutral: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
pub enum EnemyBehavior {
    /// Adopt recoil traits permanently after crossing the health threshold.
    HealthRecoil {
        hp_percent: u8,
        knockdown_immune: bool,
        clear_pending_on_hit: bool,
    },
    /// Leave when either the health threshold or elapsed gameplay time is reached.
    Retreat {
        hp_percent: u8,
        after_ticks: u32,
    },
    /// Switch choices permanently and clear selected restrictions.
    HealthStage {
        hp_percent: u8,
        #[serde(with = "crate::battle_motion::pairs")]
        motion_aliases: Vec<(u16, u16)>,
        release: StageRelease,
        initial_station: EnemyStation,
        initial_actions: std::ops::Range<u8>,
        final_actions: std::ops::Range<u8>,
    },
    CarriedAnimationRate {
        slot: WeaponSlot,
        rate: f32,
    },
    /// Break the equipped weapon, then move the carried spare into its slot.
    ReplaceWeapon {
        action: u8,
        hide_at: u16,
        replace_at: u16,
        source: WeaponSlot,
        destination: WeaponSlot,
        disabled_action: u8,
    },
    ActionWeapons {
        /// Model identity and destination attachment slot for each equipped group.
        groups: Vec<Vec<(u8, WeaponSlot)>>,
        actions: Vec<Option<u8>>,
        /// Restore this group outside attacks; absent means the weapons stay hidden.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        idle_group: Option<u8>,
        effect: u16,
        /// Body attachment slots at which equipment changes emit their effect.
        anchors: Vec<u8>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        drop_on_hurt: Option<WeaponDrop>,
    },
    ThreeStations {
        /// Choice that changes stations and the interval for clearing its used flag.
        action: u8,
        rearm_ticks: u32,
        stations: [EnemyStation; 3],
        /// Elapsed action time, including animation blend holds.
        change_at: u16,
    },
    ModelParts {
        bone_scales: Vec<(String, f32)>,
    },
    Transformation {
        reveal_hp_percent: u8,
        revealed_bones: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reveal_armor: Option<u8>,
        airborne_hp_percent: u8,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        airborne_recover_in_air: bool,
        airborne_walk_speed: f32,
        #[serde(with = "crate::battle_motion::pairs")]
        airborne_motions: Vec<(u16, u16)>,
        hover_height: f32,
        initial_actions: std::ops::Range<u8>,
        final_actions: std::ops::Range<u8>,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct StageRelease {
    pub turning: bool,
    pub pushing: bool,
    pub unison: bool,
}

/// Equipment knocked loose by a hit at low health, then left on the ground.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct WeaponDrop {
    pub slot: WeaponSlot,
    pub hp_percent: u8,
    pub upward_speed: f32,
    pub gravity: f32,
    pub pitch: f32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct EnemyStation {
    pub position: [f32; 3],
    pub heading: f32,
}

/// A walking speed and motion adopted at low health and retained after healing.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct EnemyWalkOverride {
    pub hp_percent: u8,
    pub speed: f32,
    /// Logical walking clip and the replacement clip.
    #[serde(with = "crate::battle_motion::pair")]
    pub motion_alias: (u16, u16),
}

/// Retain a new base casting time once both conditions are met.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct EnemyCastOverride {
    pub minimum_difficulty: u8,
    pub allies_remaining: u8,
    pub base_ticks: i16,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct EnemyBackRow {
    pub action: u8,
    pub weight: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(bound(deserialize = "I: Deserialize<'de>"))]
#[derive(symphonia_script::TryMap)]
pub struct EnemyRequirements<I = u16> {
    pub difficulty: std::ops::RangeInclusive<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hp_percent: Option<u8>,
    /// Maximum available enemies, including the actor choosing this action.
    #[serde(default)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_enemies: Option<u8>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub priority: bool,
    /// Starting the action consumes its eligibility for the rest of this battle.
    #[serde(default)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub once_per_battle: bool,
    #[serde(default)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub target_guarding: bool,
    #[serde(default)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub followup_only: bool,
    #[serde(default)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub followup_requires_hit: bool,
    #[serde(default)]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub predicates: Vec<EnemyPredicate<I>>,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
#[derive(symphonia_script::TryMap)]
pub enum EnemyPredicate<I = u16> {
    /// Available participants on the acting side, including the actor itself.
    AlliesAtLeast(u8),
    /// No released stored spell occupies the acting side's scene slot.
    SceneAvailable,
    AllyAbsent(I),
    DoNotRepeat,
    OriginDistance {
        minimum: Option<u16>,
        maximum: Option<u16>,
    },
    OpponentCount {
        minimum: Option<u8>,
        maximum: Option<u8>,
    },
    TargetAttacking,
}

impl<I> Default for EnemyRequirements<I> {
    fn default() -> Self {
        Self {
            difficulty: 0..=2,
            hp_percent: None,
            max_enemies: None,
            priority: false,
            once_per_battle: false,
            target_guarding: false,
            followup_only: false,
            followup_requires_hit: false,
            predicates: Vec::new(),
        }
    }
}
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum TargetPolicy {
    Nearest,
    Farthest,
    Leader,
    Spread,
    Flying,
    Casting,
    LowestHp,
    Protect,
    SelfTarget,
    Random,
    NearestIncapacitated,
}

impl TargetPolicy {
    /// Party strategy slots in the order used by saves and the menu.
    pub const PARTY: [Self; 8] = [
        Self::Nearest,
        Self::Farthest,
        Self::Leader,
        Self::Spread,
        Self::Flying,
        Self::Casting,
        Self::LowestHp,
        Self::Protect,
    ];
}

impl TryFrom<u8> for TargetPolicy {
    type Error = anyhow::Error;

    fn try_from(value: u8) -> anyhow::Result<Self> {
        Ok(match value {
            1 => Self::Nearest,
            2 => Self::Farthest,
            3 => Self::Leader,
            4 => Self::Spread,
            5 => Self::Flying,
            6 => Self::Casting,
            7 => Self::LowestHp,
            8 => Self::Protect,
            9 => Self::SelfTarget,
            10 => Self::Random,
            11 => Self::NearestIncapacitated,
            _ => anyhow::bail!("unsupported target policy {value}"),
        })
    }
}

/// Decoded action data, independent of an enemy's catalogue identity.
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum EnemyExecution<A = EnemyAttack> {
    Attack(A),
    Physical {
        attack: A,
        #[serde(rename = "callbacks")]
        physical: Box<crate::battle_enemy::Physical>,
    },
    LeaveArena,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SpellSlot {
    Primary,
    Secondary,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(bound(deserialize = "E: Deserialize<'de>"), deny_unknown_fields)]
pub struct EnemyAttack<E = EnemyEvent> {
    /// Elapsed gameplay ticks, including animation blend holds.
    pub duration: u16,
    /// One follow-up attempt on the same elapsed clock as the attack events.
    #[serde(default)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chain_at: Option<u16>,
    pub recovery_ticks: u8,
    pub recovery_pose: ActionPose,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub armor: u8,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub vulnerable: [u16; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_recovery: Option<EnemyContactRecovery>,
    /// Event times use the same elapsed clock as duration.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<(u16, E)>,
}

/// The retreat selected after this enemy's attack makes contact.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct EnemyContactRecovery {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pose: Option<ActionPose>,
    pub movement: [Option<f32>; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub braking: Option<f32>,
    pub pass_through_ticks: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice: Option<crate::battle_voice::Sound>,
    pub expressions: [u8; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(bound = "M: crate::battle_motion::Label")]
#[derive(symphonia_script::TryMap)]
pub struct ActionPose<M = u16> {
    #[serde(with = "crate::battle_motion")]
    pub clip: M,
    /// Positions in the decoded clip's frame units.
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub start: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<f32>,
    #[serde(default = "pose_rate", skip_serializing_if = "ordinary_pose_rate")]
    pub rate: f32,
    #[serde(default = "pose_blend", skip_serializing_if = "ordinary_pose_blend")]
    pub blend: u8,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub repeat: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
pub enum ContactAttachments {
    Groups(Vec<u8>),
    BodyBone(u16),
    /// A callback resolves this joint on the current costume.
    BodyJoint(String),
    BodyCenter {},
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
    symphonia_script::TryMap,
)]
pub struct MeleeContact<H = ActionHit> {
    pub duration: u16,
    #[serde(flatten)]
    pub attachments: ContactAttachments,
    pub shape: crate::battle_projectile::HitShape,
    pub radius: f32,
    pub height: f32,
    pub hit: H,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
pub enum EnemyEvent {
    /// A callback command uses the ordinary authored action contract.
    AuthoredCallback {
        /// Override the physical arte's artwork for this projectile only.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        skill: Option<crate::arte::document::Key>,
        event: Box<crate::battle_normal::Event>,
    },
    /// A stored skill presentation command on this enemy's own action clock.
    SkillPresentation {
        /// Override the physical arte's artwork for this command only.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        skill: Option<crate::arte::document::Key>,
        event: crate::battle_martial::Presentation,
    },
    Effect(u16),
    /// A burst at a carried model's current bone position.
    CarriedEffect {
        slot: WeaponSlot,
        bone: u16,
        member: u16,
    },
    /// Shared effect attached to the actor's body center.
    CommonEffect(u16),
    /// Hold gameplay while the acting model and its activation effects animate.
    BattlePause(u16),
    /// Temporary RGB tint, returning to the stage color one unit per update.
    Tint([u8; 3]),
    /// End the actor's participation without dealing damage to it.
    Defeat {
        rewards: bool,
    },
    /// Pause pending action events until contact; a miss still reaches this action age.
    WaitForHit {
        deadline: u16,
    },
    /// Pause pending action events until an unguarded hit overcomes reaction protection.
    WaitForEffectiveHit {
        deadline: u16,
    },
    ReleaseCaptured {
        hitstun: u16,
    },
    CapturedVisibility(bool),
    CapturedForward(f32),
    CapturedVertical(f32),
    Pose(ActionPose),
    /// Earlier partial poses take precedence over later overlapping parts.
    PartialPose {
        first_bone: u16,
        pose: ActionPose,
    },
    PoseKeepingParts(ActionPose),
    CarriedPose {
        slot: WeaponSlot,
        clip: u16,
        rate: f32,
        repeat: bool,
    },
    AnimationRate(f32),
    Contact(MeleeContact),
    /// Update an overlapping row without resetting the current window's victims.
    ContinueContact(MeleeContact),
    Projectile {
        definition: Box<crate::battle_projectile::Projectile>,
        hit: ActionHit,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        feedback: Option<crate::battle_martial::ProjectileFeedback>,
    },
    /// Emit at up to two distinct living opponents, retreating from their ground positions.
    GroundProjectiles {
        definitions: Box<[crate::battle_projectile::Projectile; 2]>,
        hit: ActionHit,
        retreat: f32,
    },
    /// Release a prepared spell from the attack timeline without chanting.
    ReleaseSpell {
        technique: crate::arte::document::Key,
        slot: SpellSlot,
    },
    UseItem {
        item: crate::items::Key,
        party: bool,
    },
    Forward(f32),
    Vertical(f32),
    Acceleration(f32),
    Gravity(f32),
    Braking(f32),
    /// Replace world position without changing velocity.
    SetPosition([i16; 3]),
    /// Start at the selected target, retreat along its cached bearing, then set height.
    PositionFromTarget {
        height: i16,
        retreat: i16,
    },
    /// Retreat from the current position along the cached target bearing, then set height.
    OffsetPosition {
        height: i16,
        retreat: i16,
    },
    /// Turn movement from its retained action direction and add degrees to facing.
    TurnMotion(f32),
    /// Align facing and action movement with the current target bearing.
    FaceTarget,
    /// Suppress ordinary hit reactions for this many common updates.
    ReactionArmor(u16),
    SecondaryWind {
        enabled: bool,
        duration: u16,
    },
    /// Apply a temporary percentage increase to the owner.
    StatUp {
        condition: Condition,
        amount: i16,
    },
    /// Apply one random condition from each group to every living opponent.
    AfflictOpponents {
        groups: Vec<Vec<Condition>>,
        /// Magnitude for stat changes. Ordinary ailments ignore this.
        value: i8,
        dispel: bool,
    },
    Stun,
    WeaponVisibility {
        slot: WeaponSlot,
        visible: bool,
    },
    PassThrough {
        enabled: bool,
        /// Zero lasts until the action ends; otherwise shared actor updates count down.
        duration: u8,
    },
    Trail {
        slot: WeaponSlot,
        duration: u16,
    },
    Sound(u16),
    Voice {
        sound: Option<crate::battle_voice::Sound>,
        announcement: bool,
    },
}

impl EnemyExecution {
    /// The attack's own opening and melee artwork is independent of its event list.
    pub fn effect_skill(&self) -> Option<&crate::arte::document::Key> {
        match self {
            Self::Physical { physical, .. } if physical.skill_effects => Some(&physical.arte),
            _ => None,
        }
    }

    /// Resolve artwork only for a portrait, a skill effect or an active
    /// projectile effect from the skill bank.
    pub fn event_skill<'a>(
        &'a self,
        event: &'a EnemyEvent,
    ) -> anyhow::Result<Option<&'a crate::arte::document::Key>> {
        use crate::{battle_martial::Presentation, battle_normal::Event};
        let skill = match event {
            EnemyEvent::AuthoredCallback { skill, event } => {
                let Event::EmitProjectile { definition, .. } = event.as_ref() else {
                    return Ok(None);
                };
                let bindings = &definition.bindings;
                let effects = [
                    bindings.birth_effect,
                    bindings.trail_effect,
                    bindings.ground_effect,
                ];
                if !effects
                    .iter()
                    .any(|effect| effect.bank == 2 && effect.member != 0)
                {
                    return Ok(None);
                }
                skill
            }
            EnemyEvent::SkillPresentation {
                skill,
                event: Presentation::SkillEffect { .. } | Presentation::Cutin { .. },
            } => skill,
            _ => return Ok(None),
        };
        match (skill, self) {
            (Some(skill), _) => Ok(Some(skill)),
            (None, Self::Physical { physical, .. }) => Ok(Some(&physical.arte)),
            _ => anyhow::bail!("enemy event requires an explicit skill outside a physical arte"),
        }
    }

    pub(crate) fn validate(&self) -> anyhow::Result<()> {
        use anyhow::ensure;
        let attack = match self {
            Self::LeaveArena => return Ok(()),
            Self::Attack(attack) => attack,
            Self::Physical { attack, physical } => {
                ensure!(
                    physical.landing.is_none_or(|landing| matches!(
                        landing.kind,
                        crate::battle_martial::LandingKind::Chain { .. }
                    )),
                    "enemy landing must open a chain window"
                );
                crate::battle_martial::validate_launches(
                    "execution.track.physical.callbacks",
                    &physical.launches,
                    None,
                    None,
                    physical.seal,
                    physical.contact_burst.is_some(),
                )?;
                for tick in physical
                    .launches
                    .iter()
                    .map(|launch| launch.at)
                    .chain(physical.shockwaves.iter().map(|wave| wave.at))
                {
                    ensure!(
                        tick <= attack.duration,
                        "enemy release at tick {tick} exceeds final tick {}",
                        attack.duration
                    );
                }
                attack
            }
        };
        if let Some((tick, _)) = attack.events.last() {
            ensure!(
                *tick <= attack.duration,
                "enemy event at tick {tick} exceeds final tick {}",
                attack.duration
            );
        }
        ensure!(
            attack.duration > 0
                && attack.chain_at.is_none_or(|at| at <= attack.duration)
                && attack.events.windows(2).all(|p| p[0].0 <= p[1].0),
            "invalid enemy attack timeline"
        );
        Ok(())
    }

    pub fn events(&self) -> &[(u16, EnemyEvent)] {
        match self {
            Self::Attack(attack) | Self::Physical { attack, .. } => &attack.events,
            Self::LeaveArena => &[],
        }
    }
    /// Native dependencies remain explicit until the selected audio catalogue binds them.
    pub fn sounds(&self) -> std::collections::BTreeSet<crate::battle_voice::Sound> {
        use crate::battle_voice::Sound;
        let mut sounds = std::collections::BTreeSet::new();
        if let Self::Physical { physical, .. } = self {
            sounds.extend(physical.sounds());
        }
        if let Self::Attack(attack) | Self::Physical { attack, .. } = self {
            sounds.extend(
                attack
                    .contact_recovery
                    .as_ref()
                    .and_then(|recovery| recovery.voice),
            );
        }
        for (_, event) in self.events() {
            let hit = match event {
                EnemyEvent::Contact(contact) | EnemyEvent::ContinueContact(contact) => {
                    Some(&contact.hit)
                }
                EnemyEvent::Projectile { hit, .. } | EnemyEvent::GroundProjectiles { hit, .. } => {
                    Some(hit)
                }
                _ => None,
            };
            sounds.extend(hit.and_then(|hit| hit.sound).map(Sound::Cue));
            match event {
                EnemyEvent::AuthoredCallback { event, .. } => sounds.extend(event.sounds()),
                EnemyEvent::Sound(id) => {
                    sounds.insert(Sound::Cue(*id));
                }
                EnemyEvent::Voice { sound, .. } => sounds.extend(sound),
                EnemyEvent::Projectile {
                    feedback: Some(feedback),
                    ..
                } if feedback.sound != 0 => {
                    sounds.insert(Sound::Cue(feedback.sound));
                }
                _ => {}
            }
        }
        sounds
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(bound(deserialize = "E: Deserialize<'de>, S: Deserialize<'de>"))]
pub struct ActionHit<E = u16, S = u16> {
    pub kind: crate::battle_projectile::DamageKind,
    /// Additional contact program in the attacking enemy's effect bank.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effect: Option<E>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub effect_on_guard: bool,
    /// Omit the default blocking sound while retaining the authored contact cue.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suppress_guard_sound: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub capture: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<S>,
    pub power: Power,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub element: HitElement,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub arte: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub prevents_defeat: bool,
    /// Award the finisher grade bonus when this contact defeats an enemy.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub finisher_grade: bool,
    /// Restore nominal contact damage to the attacker on an unguarded, unsuppressed hit.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hp_drain: bool,
    #[serde(default)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub suppress_reaction: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub force_reaction: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alternate_motion: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub knock_down: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub launch: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hits_down: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub breaks_guard: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unbreakable_guard: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lift_guard: bool,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub guard_pressure: u8,
    #[serde(default)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub bypass_guard: bool,
    #[serde(default = "hitstun", skip_serializing_if = "ordinary_hitstun")]
    pub hitstun: u8,
    #[serde(default = "cooldown", skip_serializing_if = "ordinary_cooldown")]
    pub cooldown: u8,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub stun_chance: u8,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub stagger: u8,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub armor_damage: u8,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub recoil: u8,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub recoil_delay: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<HitCondition>,
}

pub(crate) fn pose_rate() -> f32 {
    0.5
}
pub(crate) fn ordinary_pose_rate(value: &f32) -> bool {
    *value == pose_rate()
}
pub(crate) fn pose_blend() -> u8 {
    4
}
pub(crate) fn ordinary_pose_blend(value: &u8) -> bool {
    *value == pose_blend()
}
fn one() -> u8 {
    1
}
fn is_one(value: &u8) -> bool {
    *value == one()
}
fn hitstun() -> u8 {
    20
}
fn ordinary_hitstun(value: &u8) -> bool {
    *value == hitstun()
}
fn cooldown() -> u8 {
    30
}
fn ordinary_cooldown(value: &u8) -> bool {
    *value == cooldown()
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(bound(deserialize = "E: Deserialize<'de>, A: Deserialize<'de>, I: Deserialize<'de>"))]
#[derive(symphonia_script::TryMap)]
pub struct EnemyAction<E = EnemyExecution, A = crate::battle_voice::Sound, I = u16> {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub physical_arte: bool,
    pub weight: u8,
    /// Saved story flag required when the encounter begins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_flag: Option<u16>,
    #[serde(default)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cast_ticks: Option<u16>,
    /// Hit armor installed when this spell begins chanting, including zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cast_armor: Option<u8>,
    #[serde(default)]
    #[serde(skip_serializing_if = "EnemyActionVoices::is_empty")]
    pub voices: EnemyActionVoices<A>,
    /// A follow-up selects from the next numbered group.
    #[serde(default)]
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub chain_group: u8,
    /// Percentage chance; zero disables follow-ups.
    #[serde(default)]
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub followup_chance: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_policy: Option<TargetPolicy>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub target_allies: bool,
    pub requirements: EnemyRequirements<I>,
    #[serde(
        default = "crate::defaults::enabled",
        skip_serializing_if = "crate::defaults::is_enabled"
    )]
    pub return_to_formation: bool,
    /// Use running motion and speed while returning to formation.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub run_return: bool,
    #[serde(default)]
    pub approach: EnemyApproach,
    pub range: [i16; 2],
    pub approach_range: i16,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub approach_minimum: i16,
    pub guard_chance: i8,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub tp: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub execution: Option<E>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unsupported_reason: Option<String>,
}

impl<E, A, I> EnemyAction<E, A, I> {
    pub fn try_map_execution<T, Error>(
        self,
        f: impl FnOnce(E) -> Result<T, Error>,
    ) -> Result<EnemyAction<T, A, I>, Error> {
        self.try_map(f, Ok, Ok)
    }
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
    symphonia_script::TryMap,
)]
pub struct EnemyActionVoices<A = crate::battle_voice::Sound> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub begin: Option<A>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release: Option<A>,
}
impl<A> Default for EnemyActionVoices<A> {
    fn default() -> Self {
        Self {
            begin: None,
            release: None,
        }
    }
}
impl<A> EnemyActionVoices<A> {
    pub fn is_empty(&self) -> bool {
        self.begin.is_none() && self.release.is_none()
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
pub enum EnemyApproach {
    #[default]
    Walk,
    Run,
    Custom {
        #[serde(with = "crate::battle_motion")]
        clip: u16,
        rate: f32,
        speed: f32,
    },
}

#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum HitElement {
    #[default]
    Inherited,
    Neutral,
    Element(Element),
}

#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Power {
    #[default]
    Normal,
    Percent(u16),
    Fixed(u16),
    /// Use current power for this contact, then adjust the owner's power.
    AdjustAfterContact(i16),
}

pub use crate::battle_conditions::Condition;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
pub struct HitCondition {
    pub condition: Condition,
    pub chance: u8,
    pub value: i8,
}
