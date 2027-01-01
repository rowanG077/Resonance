//! Action definitions used during battle preparation.
use crate::prelude::*;
use crate::{
    arte::document::Key as ArteKey, battle_enemy::Physical, battle_voice::Sound, menu_data::Element,
};

mod command;
pub use command::{Command, WeaponTrailDuration, finite, nonnegative, positive};

/// Zero holds a pose. These limits let the playback clock advance in either direction.
pub fn valid_animation_rate(rate: f32) -> bool {
    rate == 0. || (0.005..=4.).contains(&rate.abs())
}

/// Anchor for action effects and projectiles, sampled when the event fires.
#[symphonia_script::asset(snake_case, strict, Copy, Default, PartialEq, symphonia_script::TryMap)]
pub enum AttackOrigin<B = ()> {
    World([f32; 3]),
    #[default]
    ActorRoot,
    ActorAim,
    TargetRoot,
    TargetAim,
    TargetAimHeight {
        minimum_height: f32,
    },
    TargetRootOffset {
        offset: [f32; 3],
        rotated: bool,
    },
    TargetAimOffset {
        offset: [f32; 3],
        rotated: bool,
    },
    WorldOffset {
        offset: [f32; 3],
        rotated: bool,
    },
    /// A bound joint lives on the prepared actor, never in authored scene coordinates.
    #[serde(skip)]
    Bone(B),
}

impl AttackOrigin {
    pub fn bind<B>(self, follow: bool) -> Result<AttackOrigin<B>> {
        let origin = self.try_map(|()| Err(anyhow::anyhow!("unbound action joint")))?;
        match origin {
            AttackOrigin::World(offset)
            | AttackOrigin::TargetRootOffset { offset, .. }
            | AttackOrigin::TargetAimOffset { offset, .. }
            | AttackOrigin::WorldOffset { offset, .. } => {
                finite(offset).require("invalid action offset")?
            }
            AttackOrigin::TargetAimHeight { minimum_height } => minimum_height
                .is_finite()
                .require("invalid action height clamp")?,
            _ => return Ok(origin),
        }
        (!follow).require("action offset effects cannot follow an unshifted anchor")?;
        Ok(origin)
    }
}

/// A carried weapon binding within one actor's model.
#[symphonia_script::asset(Copy, PartialEq, Eq, PartialOrd, Ord)]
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
#[symphonia_script::asset(Copy)]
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
#[symphonia_script::asset(sparse, defaults)]
#[serde(bound(deserialize = "E: Deserialize<'de>, A: Deserialize<'de>, I: Deserialize<'de>"))]
pub struct EnemyActions<E = EnemyExecution, A = crate::battle_voice::Sound, I = u16> {
    pub rows: Vec<EnemyAction<E, A, I>>,
    #[serde(default, skip_serializing_if = "EnemyPolicy::is_empty")]
    pub policy: EnemyPolicy,
}

#[symphonia_script::asset(sparse, Default)]
pub struct EnemyPolicy {
    /// Set current and maximum health after ordinary difficulty scaling.
    pub fixed_hp: Option<u32>,
    pub normalize_affinities: Vec<AffinityNormalization>,
    pub back_row: Vec<EnemyBackRow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub walk_override: Option<EnemyWalkOverride>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cast_override: Option<EnemyCastOverride>,
    pub behavior: Option<EnemyBehavior>,
    pub items_forbidden: bool,
    /// Requires an encounter event to release the enemy's health hold.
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
#[symphonia_script::asset(Copy, PartialEq, Eq)]
pub struct EventHpHold {
    pub hold_ticks: u32,
    pub hp_floor_percent: u8,
    /// Subtract the rounded-down portion of each physical attack stat.
    pub attack_reduction_percent: u8,
}

/// Return these damage responses to normal when every event flag is set.
#[symphonia_script::asset(sparse(elements, neutral))]
pub struct AffinityNormalization {
    pub flags: Vec<u16>,
    pub elements: Vec<Element>,
    pub neutral: bool,
}

/// A choice in the owning enemy's action list, distinct from an executable action.
#[symphonia_script::asset(Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(transparent)]
pub struct EnemyChoiceId(pub usize);

impl std::fmt::Display for EnemyChoiceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// Encounter preparation resolves only motion aliases, bones and equipment.
/// Choice indices, thresholds and combat timing pass through unchanged.
#[symphonia_script::asset(sparse(airborne_recover_in_air), omit_none, snake_case)]
#[derive(symphonia_script::TryMap)]
pub enum EnemyBehavior<
    Clip = u16,
    Scales = Vec<(String, f32)>,
    Reveal = Vec<String>,
    Weapons = EnemyWeapons,
> {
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
        #[serde(
            with = "crate::battle_motion::pairs",
            bound = "Clip: Copy + Into<u16> + From<u16>"
        )]
        motion_aliases: Vec<(u16, Clip)>,
        release: StageRelease,
        initial_station: EnemyStation,
        initial_actions: std::ops::Range<EnemyChoiceId>,
        final_actions: std::ops::Range<EnemyChoiceId>,
    },
    CarriedAnimationRate {
        slot: WeaponSlot,
        rate: f32,
    },
    /// Break the equipped weapon, then move the carried spare into its slot.
    ReplaceWeapon {
        action: EnemyChoiceId,
        hide_at: u16,
        replace_at: u16,
        source: WeaponSlot,
        destination: WeaponSlot,
        disabled_action: EnemyChoiceId,
    },
    /// Select visible weapons by attack, restoring the idle group on exit.
    ActionWeapons(Weapons),
    ThreeStations {
        /// Choice that changes stations and the interval for clearing its used flag.
        action: EnemyChoiceId,
        rearm_ticks: u32,
        stations: [EnemyStation; 3],
        /// Elapsed action time, including animation blend holds.
        change_at: u16,
    },
    ModelParts {
        bone_scales: Scales,
    },
    Transformation {
        reveal_hp_percent: u8,
        revealed_bones: Reveal,
        reveal_armor: Option<u8>,
        airborne_hp_percent: u8,
        airborne_recover_in_air: bool,
        airborne_walk_speed: f32,
        #[serde(
            with = "crate::battle_motion::pairs",
            bound = "Clip: Copy + Into<u16> + From<u16>"
        )]
        airborne_motions: Vec<(u16, Clip)>,
        hover_height: f32,
        initial_actions: std::ops::Range<EnemyChoiceId>,
        final_actions: std::ops::Range<EnemyChoiceId>,
    },
}

#[symphonia_script::asset(omit_none)]
pub struct EnemyWeapons<Weapon = (u8, WeaponSlot), Effect = u16, Anchor = u8, Drop = WeaponDrop> {
    /// Model identity and destination attachment slot for each equipped group.
    pub groups: Vec<Vec<Weapon>>,
    pub actions: Vec<Option<u8>>,
    /// Restore this group outside attacks; absent means the weapons stay hidden.
    pub idle_group: Option<u8>,
    pub effect: Effect,
    /// Body attachment slots at which equipment changes emit their effect.
    pub anchors: Vec<Anchor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drop_on_hurt: Option<Drop>,
}

#[symphonia_script::asset(Copy)]
pub struct StageRelease {
    pub turning: bool,
    pub pushing: bool,
    pub unison: bool,
}

/// Equipment knocked loose by a hit at low health, then left on the ground.
#[symphonia_script::asset(Copy)]
pub struct WeaponDrop {
    pub slot: WeaponSlot,
    pub hp_percent: u8,
    pub upward_speed: f32,
    pub gravity: f32,
    pub pitch: f32,
}

#[symphonia_script::asset(Copy)]
pub struct EnemyStation {
    pub position: [f32; 3],
    pub heading: f32,
}

/// A walking speed and motion adopted at low health and retained after healing.
#[symphonia_script::asset(Copy)]
pub struct EnemyWalkOverride {
    pub hp_percent: u8,
    pub speed: f32,
    /// Logical walking clip and the replacement clip.
    #[serde(with = "crate::battle_motion::pair")]
    pub motion_alias: (u16, u16),
}

/// Retain a new base casting time once both conditions are met.
#[symphonia_script::asset(Copy)]
pub struct EnemyCastOverride {
    pub minimum_difficulty: u8,
    pub allies_remaining: u8,
    pub base_ticks: i16,
}

#[symphonia_script::asset(Copy)]
pub struct EnemyBackRow {
    pub action: u8,
    pub weight: u8,
}

#[symphonia_script::asset(sparse, PartialEq, Eq, defaults)]
#[serde(bound(deserialize = "I: Deserialize<'de>"))]
#[derive(symphonia_script::TryMap)]
pub struct EnemyRequirements<I = u16> {
    #[required]
    #[initial(0..=2)]
    pub difficulty: std::ops::RangeInclusive<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hp_percent: Option<u8>,
    /// Maximum available enemies, including the actor choosing this action.
    pub max_enemies: Option<u8>,
    pub priority: bool,
    /// Starting the action consumes its eligibility for the rest of this battle.
    pub once_per_battle: bool,
    /// Requires active Over Limit and spends it when the finisher starts.
    pub overlimit_finisher: bool,
    pub target_guarding: bool,
    pub followup_only: bool,
    pub followup_requires_hit: bool,
    pub predicates: Vec<EnemyPredicate<I>>,
}

#[symphonia_script::asset(snake_case, Copy, PartialEq, Eq)]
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

asset_choices! {
    /// Native IDs are one-based in declaration order. The first eight policies
    /// are also available as party strategy choices.
    #[derive(PartialOrd, Ord)]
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
}

impl TargetPolicy {
    /// Party strategy slots in the order used by saves and the menu.
    pub const PARTY: [Self; 8] = *Self::ALL.first_chunk().unwrap();
}

impl TryFrom<u8> for TargetPolicy {
    type Error = anyhow::Error;

    fn try_from(value: u8) -> anyhow::Result<Self> {
        value
            .checked_sub(1)
            .and_then(|index| Self::ALL.get(usize::from(index)))
            .copied()
            .ok_or_else(|| anyhow::anyhow!("unsupported target policy {value}"))
    }
}

/// Decoded action data, independent of an enemy's catalogue identity.
#[symphonia_script::asset(snake_case, strict)]
pub enum EnemyExecution {
    Attack(EnemyAttack),
    LeaveArena,
}

#[symphonia_script::asset(snake_case, Copy, PartialEq, Eq)]
pub enum SpellSlot {
    Primary,
    Secondary,
}

#[symphonia_script::asset(sparse(chain_at, armor, vulnerable, events), omit_none, strict)]
pub struct EnemyAttack {
    /// A physical arte adds release callbacks to this same gameplay clock.
    pub physical: Option<Box<Physical>>,
    /// Elapsed gameplay ticks, including animation blend holds.
    pub duration: u16,
    /// One follow-up attempt on the same elapsed clock as the attack events.
    pub chain_at: Option<u16>,
    pub recovery_ticks: u8,
    pub recovery_pose: ActionPose,
    pub armor: u8,
    pub vulnerable: [u16; 2],
    pub contact_recovery: Option<EnemyContactRecovery>,
    /// Event times use the same elapsed clock as duration.
    pub events: Vec<(u16, EnemyEvent)>,
}

/// The retreat selected after this enemy's attack makes contact.
#[symphonia_script::asset(PartialEq)]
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

// Enemy phase changes use the same playback defaults as attack poses.
pub(crate) const POSE_RATE: f32 = 0.5;
pub(crate) const POSE_BLEND: u8 = 4;

#[symphonia_script::asset(sparse, strict, Copy, PartialEq)]
#[serde(bound = "M: crate::battle_motion::Label")]
#[derive(symphonia_script::TryMap)]
pub struct ActionPose<M = u16> {
    #[serde(with = "crate::battle_motion")]
    pub clip: M,
    /// Positions in the decoded clip's frame units.
    pub start: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<f32>,
    #[initial(POSE_RATE)]
    pub rate: f32,
    #[initial(POSE_BLEND)]
    pub blend: u8,
    pub repeat: bool,
}

#[symphonia_script::asset(snake_case, PartialEq, Eq)]
pub enum ContactAttachments {
    Groups(Vec<u8>),
    BodyBone(u16),
    /// A callback resolves this joint on the current costume.
    BodyJoint(String),
    BodyCenter {},
}

#[symphonia_script::asset(PartialEq, symphonia_script::TryMap)]
pub struct MeleeContact<H = ActionHit, A = ContactAttachments> {
    /// Number of active gameplay updates, including the opening update.
    pub duration: u16,
    #[serde(flatten)]
    pub attachments: A,
    /// Sample this ribbon on each active update, preserving any longer request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trail: Option<WeaponSlot>,
    pub shape: crate::battle_projectile::HitShape,
    pub radius: f32,
    pub height: f32,
    pub hit: H,
}

#[symphonia_script::asset(sparse(skill, feedback), snake_case, PartialEq)]
pub enum EnemyEvent {
    /// A callback launch uses the owning arte's banks unless explicitly overridden.
    SkillProjectile {
        skill: Option<ArteKey>,
        definition: Box<crate::battle_projectile::Projectile>,
        hit: ActionHit,
        feedback: Option<crate::battle_martial::ProjectileFeedback>,
    },
    /// Unlike a direct enemy line, this requires a voice profile.
    SkillVoice(Option<Sound>),
    /// A stored skill presentation command on this enemy's own action clock.
    SkillPresentation {
        /// Override the physical arte's artwork for this command only.
        skill: Option<ArteKey>,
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
    /// Pause pending action events until contact; a miss still reaches this action age.
    WaitForHit {
        deadline: u16,
    },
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
    Contact(MeleeContact),
    /// Update an overlapping row without resetting the current window's victims.
    ContinueContact(MeleeContact),
    Projectile {
        definition: Box<crate::battle_projectile::Projectile>,
        hit: ActionHit,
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
        technique: ArteKey,
        slot: SpellSlot,
    },
    UseItem {
        item: crate::items::Key,
        party: bool,
    },
    Sound(u16),
    Voice {
        sound: Option<crate::battle_voice::Sound>,
        announcement: bool,
    },
    #[serde(untagged)]
    Command(Command),
}

/// A spell uses a complete action. Skills only lend the selected artwork.
#[derive(Default)]
pub(crate) struct EnemyDependencies<'a> {
    pub sounds: BTreeSet<Sound>,
    pub skills: BTreeSet<&'a ArteKey>,
    pub spells: BTreeSet<&'a ArteKey>,
}

impl EnemyExecution {
    pub fn attack(&self) -> Option<&EnemyAttack> {
        match self {
            Self::Attack(attack) => Some(attack),
            Self::LeaveArena => None,
        }
    }

    pub fn physical(&self) -> Option<&Physical> {
        self.attack()?.physical.as_deref()
    }

    pub fn events(&self) -> &[(u16, EnemyEvent)] {
        self.attack().map_or(&[], |attack| &attack.events)
    }

    /// The attack's own opening and melee artwork is independent of its event list.
    pub fn effect_skill(&self) -> Option<&ArteKey> {
        self.physical()
            .filter(|row| row.callbacks.skill_effects)
            .map(|row| &row.arte)
    }

    /// Resolve artwork only for a portrait, a skill effect or an active
    /// projectile effect from the skill bank.
    pub fn event_skill<'a>(&'a self, event: &'a EnemyEvent) -> anyhow::Result<Option<&'a ArteKey>> {
        use crate::battle_martial::Presentation;
        let skill = match event {
            EnemyEvent::SkillProjectile {
                skill, definition, ..
            } if definition.uses_skill_effect() => skill,
            EnemyEvent::SkillPresentation {
                skill,
                event: Presentation::SkillEffect { .. } | Presentation::Cutin { .. },
            } => skill,
            _ => return Ok(None),
        };
        skill
            .as_ref()
            .or_else(|| self.physical().map(|p| &p.arte))
            .map(Some)
            .ok_or_else(|| {
                anyhow::anyhow!("enemy event requires an explicit skill outside a physical arte")
            })
    }

    pub(crate) fn validated_attack(&self) -> anyhow::Result<Option<&EnemyAttack>> {
        let Some(attack) = self.attack() else {
            return Ok(None);
        };
        if let Some(physical) = &attack.physical {
            let callbacks = &physical.callbacks;
            callbacks
                .landing
                .is_none_or(|landing| {
                    matches!(
                        landing.kind,
                        crate::battle_martial::LandingKind::Chain { .. }
                    )
                })
                .require("enemy landing must open a chain window")?;
            callbacks.validate("execution.track.attack.physical")?;
            callbacks.validate_duration(attack.duration)?;
        }
        if let Some((tick, _)) = attack.events.last() {
            (*tick <= attack.duration).require_with(|| {
                format!(
                    "enemy event at tick {tick} exceeds final tick {}",
                    attack.duration
                )
            })?;
        }
        (attack.duration > 0
            && attack.chain_at.is_none_or(|at| at <= attack.duration)
            && attack.events.windows(2).all(|p| p[0].0 <= p[1].0))
        .require("invalid enemy attack timeline")?;
        Ok(Some(attack))
    }

    /// Discover launches, artwork and native audio on one walk of the track.
    pub(crate) fn dependencies(&self) -> anyhow::Result<EnemyDependencies<'_>> {
        let mut deps = EnemyDependencies::default();
        let Some(attack) = self.attack() else {
            return Ok(deps);
        };
        deps.skills.extend(self.effect_skill());
        let sounds = &mut deps.sounds;
        if let Some(physical) = &attack.physical {
            sounds.extend(physical.callbacks.sounds());
        }
        sounds.extend(attack.contact_recovery.as_ref().and_then(|row| row.voice));
        use EnemyEvent::*;
        for (_, event) in &attack.events {
            deps.skills.extend(self.event_skill(event)?);
            let sound = match event {
                ReleaseSpell { technique, .. } => {
                    deps.spells.insert(technique);
                    None
                }
                Contact(contact) | ContinueContact(contact) => contact.hit.sound,
                Projectile { hit, feedback, .. } | SkillProjectile { hit, feedback, .. } => {
                    sounds.extend(
                        feedback
                            .as_ref()
                            .filter(|f| f.sound != 0)
                            .map(|f| crate::battle_voice::Sound::Cue(f.sound)),
                    );
                    hit.sound
                }
                GroundProjectiles { hit, .. } => hit.sound,
                Sound(id) => Some(*id),
                Voice { sound, .. } | SkillVoice(sound) => {
                    sounds.extend(sound);
                    None
                }
                _ => None,
            };
            sounds.extend(sound.map(crate::battle_voice::Sound::Cue));
        }
        Ok(deps)
    }
}

/// Steam's hit table selects an impulse by index. The omitted request selects the
/// ordinary recoil (1). Zero is an explicit request for the first impulse.
#[symphonia_script::asset(Copy, PartialEq, Eq)]
#[serde(transparent)]
pub struct RecoilRequest(pub u8);

impl Default for RecoilRequest {
    fn default() -> Self {
        Self(1)
    }
}

impl From<RecoilRequest> for usize {
    fn from(request: RecoilRequest) -> Self {
        usize::from(request.0)
    }
}

/// A contact keeps its authored combat fields throughout preparation and play.
/// Only its artwork, sound and recoil reference require binding.
#[symphonia_script::asset(sparse, Copy, PartialEq, Eq, Default, symphonia_script::TryMap)]
#[serde(bound(
    serialize = "E: serde::Serialize + PartialEq + Default, S: serde::Serialize + PartialEq + Default, R: serde::Serialize + PartialEq + Default",
    deserialize = "E: Deserialize<'de> + Default, S: Deserialize<'de> + Default, R: Deserialize<'de> + Default"
))]
pub struct ActionHit<E = Option<u16>, S = Option<u16>, R = RecoilRequest> {
    #[required]
    pub kind: crate::battle_projectile::DamageKind,
    /// Additional artwork emitted at the accepted contact point.
    pub effect: E,
    /// Permit the artwork when the accepted hit is guarded.
    pub effect_on_guard: bool,
    /// Omit the default blocking sound while retaining the authored contact cue.
    pub suppress_guard_sound: bool,
    /// Attach a successfully hurt victim to this melee contact's body bone.
    pub capture: bool,
    #[asset_schema(as = "crate::sound::EffectKey<S>")]
    pub sound: S,
    #[required]
    pub power: Power,
    /// Inherited elements are resolved from the live owner at each contact.
    pub element: HitElement,
    /// Arte contacts do not restore the attacker's TP. The physical damage
    /// branch also uses this classification for the prepared EX bonus.
    pub arte: bool,
    /// Permit attacker pause against the active target independently of arte cost.
    #[initial(true)]
    pub overlimit_pause: bool,
    pub prevents_defeat: bool,
    /// Award the finisher grade bonus when this contact defeats an enemy.
    pub finisher_grade: bool,
    /// Restore nominal contact damage to the attacker on an unguarded, unsuppressed hit.
    pub hp_drain: bool,
    /// Deal damage without ordinary guard or hit reactions.
    pub suppress_reaction: bool,
    /// Override ordinary reaction defenses after resolving damage and conditions.
    pub force_reaction: bool,
    pub alternate_motion: bool,
    pub knock_down: bool,
    pub launch: bool,
    pub hits_down: bool,
    pub breaks_guard: bool,
    pub unbreakable_guard: bool,
    pub lift_guard: bool,
    #[initial(1)]
    pub guard_pressure: u8,
    pub bypass_guard: bool,
    #[initial(20)]
    pub hitstun: u8,
    #[initial(30)]
    pub cooldown: u8,
    #[initial(1)]
    pub stun_chance: u8,
    #[initial(1)]
    pub stagger: u8,
    pub armor_damage: u8,
    pub recoil: R,
    pub recoil_direction: crate::battle_projectile::RecoilDirection,
    pub recoil_delay: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<HitCondition>,
}

#[symphonia_script::asset(sparse)]
#[serde(bound(deserialize = "E: Deserialize<'de>, A: Deserialize<'de>, I: Deserialize<'de>"))]
#[derive(symphonia_script::TryMap)]
pub struct EnemyAction<E = EnemyExecution, A = crate::battle_voice::Sound, I = u16> {
    pub physical_arte: bool,
    #[required]
    pub weight: u8,
    /// Saved story flag required when the encounter begins.
    pub required_flag: Option<u16>,
    pub cast_ticks: Option<u16>,
    /// Hit armor installed when this spell begins chanting, including zero.
    pub cast_armor: Option<u8>,
    #[serde(default)]
    #[serde(skip_serializing_if = "EnemyActionVoices::is_empty")]
    pub voices: EnemyActionVoices<A>,
    /// A follow-up selects from the next numbered group.
    pub chain_group: u8,
    /// Percentage chance; zero disables follow-ups.
    pub followup_chance: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_policy: Option<TargetPolicy>,
    pub target_allies: bool,
    #[required]
    pub requirements: EnemyRequirements<I>,
    #[initial(true)]
    pub return_to_formation: bool,
    /// Use running motion and speed while returning to formation.
    pub run_return: bool,
    #[serde(default)]
    pub approach: EnemyApproach,
    #[required]
    pub range: [i16; 2],
    #[required]
    pub approach_range: i16,
    pub approach_minimum: i16,
    #[required]
    pub guard_chance: i8,
    pub tp: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub execution: Option<E>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unsupported_reason: Option<String>,
}

#[symphonia_script::asset(Copy, PartialEq, Eq, symphonia_script::TryMap, defaults)]
pub struct EnemyActionVoices<A = crate::battle_voice::Sound> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub begin: Option<A>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release: Option<A>,
}
impl<A> EnemyActionVoices<A> {
    pub fn is_empty(&self) -> bool {
        self.begin.is_none() && self.release.is_none()
    }
}

#[symphonia_script::asset(snake_case, Copy, Default)]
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

#[symphonia_script::asset(snake_case, Copy, Default, PartialEq, Eq)]
pub enum HitElement {
    #[default]
    Inherited,
    Neutral,
    Element(Element),
}

#[symphonia_script::asset(snake_case, Copy, Default, PartialEq, Eq)]
pub enum Power {
    #[default]
    Normal,
    Percent(u16),
    Fixed(u16),
    /// Use current power for this contact, then adjust the owner's power.
    AdjustAfterContact(i16),
}

pub use crate::battle_conditions::Condition;

#[symphonia_script::asset(Copy, PartialEq, Eq)]
pub struct HitCondition {
    pub condition: Condition,
    pub chance: u8,
    pub value: i8,
}
