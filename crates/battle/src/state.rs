use crate::conditions::Condition;
use crate::prelude::*;
use crate::{
    ActionDefinition, ActorAvailability, BattlePhase, ControlInput, EnemyChoiceId, GuardKind,
    PreparedBattle, ProjectileDefinition, ProjectileFrame, ProjectileId, WeaponSlot,
    action::{Execution, Sequence, Step, finite, nonnegative, positive},
    contact::Contact,
    item::Provider,
    mobility::Mobility,
    projectile::Projectile,
};
use resonance_content::diagnostics::Diagnostics;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(transparent)]
pub struct ActorId(pub(crate) u8);

impl ActorId {
    /// Construct a checked public actor handle for host integrations.
    pub fn from_index(index: usize) -> Result<Self> {
        (index <= usize::from(u8::MAX)).require("actor index exceeds actor handle range")?;
        Ok(Self(index as u8))
    }

    pub fn index(self) -> usize {
        usize::from(self.0)
    }
}

// Only dense, actor-ordered tables accept ActorId. Other collections (including
// sparse model frames, projectiles and actions) keep their own indexing rules.
macro_rules! actor_tables {
    ($($row:ty),* $(,)?) => {$(
        actor_tables!(@index Vec<$row>, $row);
        actor_tables!(@index [$row], $row);
    )*};
    (@index $table:ty, $row:ty) => {
        actor_tables!(@impl $table, $row, ActorId);
        actor_tables!(@impl $table, $row, &ActorId);
    };
    (@impl $table:ty, $row:ty, $id:ty) => {
        impl std::ops::Index<$id> for $table {
            type Output = $row;
            fn index(&self, id: $id) -> &Self::Output { &self[id.index()] }
        }
        impl std::ops::IndexMut<$id> for $table {
            fn index_mut(&mut self, id: $id) -> &mut Self::Output { &mut self[id.index()] }
        }
    };
}

actor_tables! {
    Actor, ActorRuntime, ActorFrame, crate::ActorSetup, crate::ledger::ActorAchievements,
    Option<crate::model::Model>, (Actor, crate::ActorSetup),
}

/// Membership for the full actor-handle range, independent of formation size.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ActorSet([u64; (u8::MAX as usize + 1) / u64::BITS as usize]);

impl FromIterator<ActorId> for ActorSet {
    fn from_iter<T: IntoIterator<Item = ActorId>>(actors: T) -> Self {
        let mut set = Self::default();
        for actor in actors {
            set.insert(actor);
        }
        set
    }
}

impl ActorSet {
    pub fn contains(&self, actor: ActorId) -> bool {
        self.0[actor.index() / 64] & (1 << (actor.index() % 64)) != 0
    }

    /// Returns true if this actor was not already a member.
    pub fn insert(&mut self, actor: ActorId) -> bool {
        let fresh = !self.contains(actor);
        self.0[actor.index() / 64] |= 1 << (actor.index() % 64);
        fresh
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn remove(&mut self, actor: ActorId) {
        self.0[actor.index() / 64] &= !(1 << (actor.index() % 64));
    }
}

/// Never reused within a battle, including after interruption or completion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ActionId(pub(crate) u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Party,
    Enemy,
}

pub use resonance_content::{battle_action::SpellSlot, battle_profile::Species};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContactSource {
    Melee {
        actor: ActorId,
        action: ActionId,
    },
    Weapon {
        actor: ActorId,
        slot: WeaponSlot,
        action: ActionId,
    },
    Projectile(ProjectileId),
}

pub use resonance_content::battle_conditions::RecoveryKind;

state_record! {
    #[derive(Debug, Clone, PartialEq)]
    pub struct Actor {
        /// A fully healed actor at rest; entry preparation supplies placement and saved state.
        pub fn new(side: Side, control: Control, equipment: EquipmentAttributes) -> Self {
            let (hp, tp) = (equipment.max_hp, equipment.max_tp);
        }

        pub side: Side = side,
        /// Selected opponent. Actors outside the combat roster have no selection.
        pub target: Option<ActorId>,
        /// Attached components can fight and receive hits without being selectable opponents.
        pub target_excluded: bool,
        /// Camera tracks a newly selected opponent until this timer expires.
        pub target_settle_remaining: u16 = TARGET_SETTLE_UPDATES,
        pub species: Species,
        /// Matches for this target's species among the last 32 enemy spawns.
        pub species_encounters: u8,
        pub one_damage_per_hit: bool,
        /// Enemy information learned before entry, from contact, or through a scan.
        pub weakness_known: bool,
        pub resistance_known: bool,
        pub equipment: EquipmentAttributes = equipment,
        pub combat_adjustments: crate::CombatAdjustments,
        pub control: Control = control,
        /// Remaining actor updates that display the control mode above the portrait.
        pub control_label_ticks: u8,
        /// The character's current story state keeps the HUD portrait neutral.
        pub neutral_portrait: bool,
        /// Current formation/controller slot, independent of stable actor identity.
        pub control_slot: crate::ControllerPort = crate::ControllerPort::One,
        pub availability: ActorAvailability,
        pub guard: crate::Guard,
        pub hp: i32 = hp,
        pub tp: u16 = tp,
        /// HP and TP percentages last sampled for the portrait gauge trails.
        pub gauge_trail_targets: [i16; 2],
        pub control_ex_state: crate::ControlExState,
        pub casting_state: crate::CastingState,
        /// Prepared casting action stored for a later release.
        pub stored_spell: Option<ActionKey>,
        pub overlimit: crate::OverLimit,
        pub elements: crate::AttackElements,
        /// Current action power percentage; released attacks retain it at emission.
        pub attack_power: u16 = 100,
        pub proficiency: u8,
        /// Fresh movement and action intent sampled from the current input.
        pub input: crate::InputIntent,
        pub conditions: crate::conditions::Conditions,
        pub position: [f32; 3],
        pub heading: f32,
        /// Desired facing. Rendered heading approaches it independently of movement.
        pub facing_direction: [f32; 3] = [0., 0., 1.],
        /// Profile scale for effects emitted on this actor, independent of body scale.
        pub effect_scale: f32 = 1.,
        pub secondary_wind: crate::SecondaryWind,
        /// Slots hidden only while this actor is performing a normal attack.
        pub hidden_normal_weapons: BTreeSet<Option<WeaponSlot>>,
        pub body: crate::Body,
        pub movement: crate::Movement,
        pub reaction: crate::Reaction,
        /// Actor-local stop counter; common timers continue while commands are held.
        pub hit_stop: u8,
        /// Remaining world ticks with this actor's commands, motion, and common timers frozen.
        pub time_stop: u16,
        pub haste: crate::ActionRate,
    }
}

impl Actor {
    /// Spell effects can inherit an enemy's affinity, but never a party weapon's.
    pub fn spell_element(&self, authored: Option<crate::Element>) -> Option<crate::Element> {
        authored.or_else(|| match self.side {
            Side::Enemy => self.inherited_element(),
            Side::Party => None,
        })
    }

    pub fn has_ex(&self, effect: crate::Ex) -> bool {
        self.equipment.ex.has(effect)
    }

    /// Compute integer percentages before the renderer scales bars.
    pub fn hp_percent(&self) -> i16 {
        (i64::from(self.hp) * 100 / i64::from(self.equipment.max_hp)).clamp(0, 100) as i16
    }

    pub fn tp_percent(&self) -> i16 {
        if self.equipment.max_tp == 0 {
            0
        } else {
            (u32::from(self.tp) * 100 / u32::from(self.equipment.max_tp)) as i16
        }
    }

    pub(crate) fn sample_gauge_trails(&mut self) {
        self.gauge_trail_targets = [self.hp_percent(), self.tp_percent()];
    }

    pub fn airborne(&self) -> bool {
        self.position[1] > crate::movement::GROUND_TOLERANCE
    }

    /// Restore availability directly when an event admits or reloads a participant.
    pub(crate) fn restore_availability(&mut self, petrified: bool) {
        self.availability = if self.hp == 0 {
            ActorAvailability::Dead
        } else if petrified {
            ActorAvailability::Petrified
        } else {
            ActorAvailability::Active
        };
    }

    fn integrate_activity(&mut self, activity: Activity) {
        use Activity::*;
        match activity {
            Stunned | KnockedDown | GettingUp => return,
            Action | Casting { .. } if self.hit_stop != 0 => return,
            _ => {}
        }
        let movement = &mut self.movement;
        if self.guard.active && self.guard.kind == GuardKind::Special {
            movement.integrate_along(&mut self.position, self.reaction.direction);
        } else {
            movement.integrate(&mut self.position);
        }
        if matches!(activity, Action | Casting { .. } | Recovering | Item) {
            movement.brake(self.position[1], activity);
        }
    }

    pub(crate) fn needs_landing(&self) -> bool {
        self.airborne() && !self.movement.flying && !self.movement.fixed_height
    }

    /// Percentage and flat recovery report the same nominal and capped amounts.
    pub(crate) fn recover_percent(
        &mut self,
        actor: ActorId,
        kind: RecoveryKind,
        percent: i32,
        floating: bool,
    ) -> Cue {
        let mut percent = i64::from(percent.max(0));
        let maximum = match kind {
            RecoveryKind::Hp => {
                if self.has_ex(Ex::Boost) {
                    percent += percent / 5;
                }
                i64::from(self.equipment.max_hp)
            }
            RecoveryKind::Tp => i64::from(self.equipment.max_tp),
        };
        let amount = (maximum * percent / 100).clamp(1, i64::from(i32::MAX)) as i32;
        self.recover_flat(actor, kind, amount, floating)
    }

    pub(crate) fn recover_flat(
        &mut self,
        actor: ActorId,
        kind: RecoveryKind,
        nominal: i32,
        floating: bool,
    ) -> Cue {
        let applied = match kind {
            RecoveryKind::Hp => {
                let before = self.hp;
                self.recover_flat_hp(nominal);
                self.hp - before
            }
            RecoveryKind::Tp => {
                let before = self.tp;
                self.recover_flat_tp(nominal);
                i32::from(self.tp) - i32::from(before)
            }
        };
        Cue::Recovered {
            floating,
            actor,
            kind,
            nominal,
            applied,
        }
    }

    pub(crate) fn hp_recovery_cap(&self) -> i32 {
        if self.conditions.effective().contains(Condition::Weak) {
            self.equipment.max_hp / 2
        } else {
            self.equipment.max_hp
        }
    }

    pub(crate) fn recover_flat_hp(&mut self, amount: i32) {
        // Weak can lower the cap below current HP. Healing never removes HP.
        let cap = self.hp_recovery_cap().max(self.hp);
        self.hp = self.hp.saturating_add(amount.max(0)).min(cap);
    }

    pub(crate) fn recover_flat_tp(&mut self, amount: i32) {
        let gain = amount.clamp(0, i32::from(u16::MAX)) as u16;
        self.tp = self.tp.saturating_add(gain).min(self.equipment.max_tp);
    }

    pub(crate) fn validate(&self) -> Result<()> {
        self.equipment.validate()?;
        (0..=self.equipment.max_hp)
            .contains(&self.hp)
            .require("invalid battle HP")?;
        (self.tp <= self.equipment.max_tp).require("invalid battle TP")?;
        (self.proficiency <= 5).require("invalid technique proficiency")?;
        (finite(self.position)
            && finite(self.facing_direction)
            && self.heading.is_finite()
            && finite(self.effect_origin())
            && finite(self.target_center()))
        .require("invalid battle position")?;
        nonnegative(self.effect_scale).require("invalid battle effect scale")?;
        self.movement.validate()?;
        self.reaction.validate()?;
        self.body.validate()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ActionRequest {
    pub actor: ActorId,
    pub action: ActionKey,
    pub target: ActorId,
}

/// One mixer observation for a battle visit. Conversation and victory wait for
/// announcements. A response that requires silence also waits for queued lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VoiceActivity {
    pub announcements: ActorSet,
    pub occupied: ActorSet,
}

/// Input for one simulation update. A paused menu advances neither action ages nor tasks.
#[derive(Debug, Default)]
#[cfg_attr(test, derive(Clone))]
pub struct BattleInput {
    /// Without a mixer, continuous speech falls back to authored line durations.
    pub voices: Option<VoiceActivity>,
    pub controllers: Vec<ControlInput>,
    pub unison: Option<crate::UnisonInput>,
    /// Actor-owned executable roots; released children are dispatched internally.
    pub actions: Vec<ActionRequest>,
    pub interrupt: Vec<ActionId>,
    /// Menus and command pages freeze gameplay and feedback together.
    pub paused: bool,
}

impl From<ActionRequest> for BattleInput {
    fn from(action: ActionRequest) -> Self {
        Self {
            actions: vec![action],
            ..Default::default()
        }
    }
}

impl From<ControlInput> for BattleInput {
    fn from(controller: ControlInput) -> Self {
        Self {
            controllers: vec![controller],
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejection {
    BattleEnding,
    Busy,
    Defeated,
    Petrified,
    InsufficientTp,
    Unavailable,
}

pub use resonance_content::battle_action::WeaponTrailDuration;

/// Speech decisions sampled during contact, before later hits or healing change the actor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefenderVoice {
    Guard,
    RepeatGuard,
    ArteGuardBreak,
    Critical,
    FifthHit,
    HalfHp,
    InterruptedCast,
    Hurt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementalVoice {
    AttackNullified,
    WeaknessExploited,
}

pub use resonance_content::action::ArteScene;

// The event catalogue defines common payload types and the delivery order
// at the host boundary. Host feedback precedes this update's actor and
// contact events. Other pending feedback is drained by publish.
macro_rules! battle_cues {
    ($(
        $(#[$doc:meta])* $([$timing:ident])? $name:ident $(($value:ty))?
        $({ $($(#[$note:meta])* $field:ident $(: $ty:ty)?),* $(,)? })?
    ),* $(,)?) => {
        #[derive(Debug, Clone, PartialEq)]
        pub enum Cue {
            $(
                $(#[$doc])* $name $(($value))? $({
                    $($(#[$note])* $field: battle_cues!(@field $field $(: $ty)?),)*
                })?,
            )*
        }
        impl Cue {
            fn before_actors(&self) -> bool {
                match self {
                    $(Self::$name { .. } => battle_cues!(@before $($timing)?),)*
                }
            }
        }
    };
    (@before host) => { true };
    (@before) => { false };
    (@field $field:ident: $ty:ty) => { $ty };
    (@field actor) => { ActorId };
    (@field owner) => { ActorId };
    (@field target) => { ActorId };
    (@field action) => { ActionId };
    (@field projectile) => { ProjectileId };
    (@field position) => { [f32; 3] };
    (@field request) => { crate::EffectRequest };
}

battle_cues! {
    TechnicalSmash { bonuses: crate::TechnicalSmash, total_percent: u8 },
    /// Retire existing effect emitters and particles before a cinematic's first effect.
    ClearEffects,
    /// Retire one actor's spell scene without disturbing other effect resources.
    ClearEffectBank { actor, resource: crate::ResourceId },
    Effect(crate::EffectRequest),
    /// Initialize at creation, before the ordinary emitter update.
    InitializedEffect(crate::EffectRequest),
    /// Resolve a detached emission after the current model pose is ready.
    BoneEffect { request, anchor: crate::MeleeAnchor, initialized: bool },
    InitializedActionEffect { action, request },
    /// Hold ordinary scene effects without stopping the combat schedule.
    HoldEffects(u16),
    /// Start after particle updates; initial particles become visible on the next update.
    DeferredEffect(crate::EffectRequest),
    /// Run every emitter visit after particles, publishing each birth next update.
    AfterParticlesEffect(crate::EffectRequest),
    /// Result growth feedback shares one fanfare across the awarded party members.
    ResultAdvancement { actors: Vec<ActorId>, level_up: bool },
    [host] TechniqueAcquired { actor, action: ActionKey, spell: bool },
    /// A cinematic emitter runs while ordinary effects are held; particles keep their own clock.
    EffectDuringPause(crate::EffectRequest),
    /// Scene-owned scenery tint; its timer is independent of the released spell.
    StageTint(crate::StageTint),
    /// Clear scene lighting to neutral before the next scene starts.
    ClearStageTint,
    /// Apply an entrance tint before this update’s scenery color step.
    InitializedStageTint { tint: crate::StageTint, step: u8 },
    Cutin { action, scene: ArteScene, image: u8, duration: u16 },
    /// Start on the next scene update, independently of the actor's hit stop.
    ActionEffect { action, request },
    /// Hold this update's action emissions while its commands wait.
    PauseActionEffects(ActionId),
    /// Finish this emission visit, then stop future births; existing particles remain independent.
    RetireActionEffects(ActionId),
    /// A completed poison tick. Presentation owns its optional feedback.
    PoisonPulse { actor, amount: i32 },
    SelfCured { actor },
    Defeated { actor },
    Landed { actor, position },
    CombatRetired,
    Casting {
        actor,
        action: ActionKey,
        /// Owning action for a release callout that may wait for an announcement.
        source: Option<ActionId>,
        phase: crate::CastPhase,
    },
    /// An existing attack accepted this technique through its continuation window.
    TechniqueLinked { actor, action: ActionKey },
    [host] TechniqueQueued { actor },
    Jumped { actor, position },
    Backstepped { actor },
    Taunted { actor },
    GuardReady { actor },
    Countered { actor },
    Charged { actor, level: crate::ChargeLevel },
    KnockdownImpact { actor },
    UnisonReady,
    /// Clear the defender’s weapon ribbon paths on an unprotected incoming hit.
    ClearWeaponTrails { actor },
    /// Optional weapon ribbon. Presentation owns sampling, lifetime and fading.
    WeaponTrail { actor, slot: WeaponSlot, duration: WeaponTrailDuration },
    /// Presentation owns the color and lifetime; this cannot change actor opacity.
    ActorFlash { actor, color: [u8; 3] },
    /// Color first appears on the next body publication.
    DeferredFlash {
        actor,
        color: [u8; 3],
        /// Actor callbacks fade once before publication; late recovery callbacks do not.
        fade_first: bool,
    },
    /// Brief color override lasting two active actor updates.
    ActorPulse {
        actor,
        color: [u8; 3],
        /// Contacts arrive after the target's body has been published for this update.
        deferred: bool,
    },
    /// Presentation owns camera displacement and controller pulse lifetimes.
    Shake { duration: u32, amplitude: u32 },
    OverLimitEntered { actor, position },
    OverLimitExpired { actor },
    /// A successful release, emitted after inventory and knowledge are committed.
    ItemReleased { user: ActorId, target, effect: crate::item::Effect, discovered: bool },
    Paralyzed { actor },
    Breakfall { actor },
    ItemNotice { actor, item: u16, duration: u16 },
    EnemyScanned { actor },
    Started { definition: Option<ActionKey>, action, actor },
    Rejected { actor, reason: Rejection },
    Completed { action },
    Released {
        action,
        /// Recoil callbacks have no surviving action task to name as parent.
        parent: Option<ActionId>,
        actor,
        slot: SpellSlot,
    },
    Interrupted { action },
    HammerRevenge { projectile },
    ProjectileStarted {
        projectile,
        action,
        /// Direction at emission, before the first movement updates steering.
        velocity: [f32; 3],
    },
    /// A model follows the projectile's ricochet and later floor bounces.
    ProjectileRebound {
        projectile,
        first: bool,
        /// Ground ricochets begin at a new pitch. Contacts preserve the current pitch.
        pitch: Option<f32>,
    },
    /// Change the departure clip now; follow its direction after this particle update.
    ProjectileDeparture { projectile, animation: resonance_content::battle_effect::ModelAnimation },
    /// Attached effects retain their flight orientation when motion stops at the floor.
    ProjectileStopped { projectile },
    ProjectileExpired { projectile },
    ProjectileClashed { projectile, other: ContactSource, position },
    /// Resolved contact data; presentation selects impact artwork and audio.
    Hit {
        source: ContactSource,
        owner,
        actor,
        position,
        element: Option<crate::Element>,
        contact_sound: Option<crate::Sound>,
        suppress_guard_sound: bool,
        defender_voice: Option<DefenderVoice>,
        attacker_voice: Option<ElementalVoice>,
        overlimit: bool,
        stunned: bool,
        /// This contact confirmed the victim’s defeat after rescue and encounter rules.
        defeated: bool,
        /// Another contact reached this actor within the impact effect interval.
        repeated: bool,
        result: crate::HitResult,
    },
    /// The host resolves text from the prepared action. Presentation retains
    /// the independent window lifetime after interruption or completion.
    Notice { actor, action: ActionKey, duration: u16 },
    /// An action-name window requested by a prepared effect timeline.
    EffectNotice { actor, text: String, duration: u16 },
    Stole { actor, loot: crate::item::Stolen },
    Rescued { actor, kind: crate::RescueKind },
    ExSkillLabel { actor, position },
    CustomLabel { actor, position, left: String, right: String, duration: u32 },
    ConditionLabel { actor, kind: crate::conditions::ConditionLabel, position },
    /// Contact-time values before defeat/recovery clears the victim's counters.
    Combo { actor, hits: i32, damage: i32 },
    IncidentalDamage { actor, amount: i32 },
    Recovered {
        /// Spell and item recovery may also show a number over the recipient.
        floating: bool,
        kind: crate::RecoveryKind,
        actor,
        nominal: i32,
        applied: i32,
    },
    /// A support spell or party recovery item reached this recipient.
    AidReceived { actor },
    [host] Voice {
        actor,
        /// Deferrable arte callout owner; reactions and incidental speech use None.
        action: Option<ActionId>,
        priority: crate::VoicePriority,
        sound: crate::Sound,
        position,
        centered: bool,
        timing: crate::VoiceTiming,
    },
    EnemyDefeatedReaction { actor },
    [host] VoiceVolume { actor, percent: u8 },
    StopVoice {
        actor,
        /// Stop voices at or below this priority, preserving higher-priority speech.
        max_priority: crate::VoicePriority,
    },
    Sound { actor, sound: crate::Sound, position, priority: u8 },
    GlobalSound { sound: crate::Sound, priority: u8 },
    TargetChanged { actor, target },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BattleResult {
    Escaped,
    Victory,
    Defeat,
}

#[derive(Debug, Clone)]
pub struct BattleOutcome {
    pub result: BattleResult,
    pub(crate) completion: Arc<()>,
}

impl PartialEq for BattleOutcome {
    fn eq(&self, other: &Self) -> bool {
        self.result == other.result && Arc::ptr_eq(&self.completion, &other.completion)
    }
}

/// Select from stable roster order, preferring nonautomatic party members, then formation slot.
/// Availability does not affect selection, and ties retain roster order.
pub fn preferred_party_leader<'a>(actors: impl IntoIterator<Item = &'a Actor>) -> Option<ActorId> {
    actors
        .into_iter()
        .enumerate()
        .filter(|(_, actor)| actor.side == Side::Party)
        .min_by_key(|(_, actor)| (actor.control == Control::Auto, actor.control_slot.index()))
        .map(|(index, _)| ActorId(index as u8))
}

/// Party portrait selected by a chanting player, even when the spell cannot affect it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CastTarget {
    pub actor: ActorId,
    pub eligible: bool,
}

state_record! {
    /// An actor observation, derived when the battle publishes its frame.
    #[derive(Debug, Clone, PartialEq)]
    pub struct ActorFrame {
        fn observe(battle: &Battle, id: ActorId) -> Self {
            let actor = &battle.actors[id];
            let task = battle.runtime[id].task();
            let sequence = task.action();
            let (cast_target, cast_releasing) = match sequence.map(|s| (s, &s.execution)) {
                Some((s, Execution::Casting(Some(cast)))) =>
                    (cast.support_target(battle, s, 0), cast.releasing()),
                Some((s, Execution::Recovering { .. })) =>
                    (None, matches!(s.definition, ActionDefinition::Casting(_))),
                _ => (None, false),
            };
            let (stun_remaining, stun_struggling) = match *task {
                ActorTask::Stunned { remaining, struggle_ticks } => (remaining, struggle_ticks > 0),
                _ => (0, false),
            };
        }

        pub state: Actor = {
            let mut observed = actor.clone();
            if let Some((issuer, target)) = battle.command_target && issuer == id {
                observed.target = Some(target);
            }
            observed
        },
        /// Center sampled at the actor visit, before movement updates its root.
        pub effect_center: [f32; 3] = battle.runtime[id].geometry.center,
        /// This encounter revealed the enemy's vitals for inspection.
        pub scanned: bool = battle.ledger.achievements[id].scanned,
        pub activity: Activity = task.activity(actor),
        /// A command refused by paralysis is playing its recoil pose.
        pub paralysis_recoil: bool = matches!(task, ActorTask::Paralysis { .. }),
        /// The normal attack's landing phase is still drawing the attack portrait.
        pub normal_landing_attack: bool = sequence.is_some_and(Sequence::in_normal_landing_window),
        /// The paid spell release pose or its recovery, distinct from chanting.
        pub cast_releasing: bool = cast_releasing,
        /// Element of the spell still being performed by this actor.
        pub cast_element: Option<crate::Element> = sequence.and_then(|s| match &s.definition {
            ActionDefinition::Casting(cast) => actor.spell_element(cast.release.element),
            _ => None,
        }),
        pub cast_target: Option<CastTarget> = cast_target,
        /// Remaining controller updates, used by the attached stun birds.
        pub stun_remaining: u32 = stun_remaining,
        /// A fresh horizontal input is accelerating this stun update.
        pub stun_struggling: bool = stun_struggling,
    }
}

impl std::ops::Deref for ActorFrame {
    type Target = Actor;

    fn deref(&self) -> &Actor {
        &self.state
    }
}

impl std::ops::DerefMut for ActorFrame {
    fn deref_mut(&mut self) -> &mut Actor {
        &mut self.state
    }
}

/// Timing selected once for an update. New effect holds start on the next update.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BattleClock {
    #[default]
    Running,
    Held,
    /// The final enemy’s defeat presentation holds gameplay while hit feedback animates.
    DefeatHold,
    /// Gameplay waits while pause-enabled activation effects continue.
    TimedHold,
    Rescue(ActorId),
    /// Acquisition holds actors while the camera frames the caster.
    Learning(ActorId),
    /// Stored-scene framing runs while ordinary gameplay and actor playback wait.
    SpellTransition,
    /// Summon staging holds gameplay while actor poses and cinematic feedback advance.
    SummonTransition,
}

impl BattleClock {
    pub fn paused(self) -> bool {
        self != Self::Running
    }

    pub fn feedback_paused(self) -> bool {
        matches!(
            self,
            Self::Held | Self::DefeatHold | Self::TimedHold | Self::Rescue(_)
        )
    }
}

state_record! {
    /// One coherent state for drawing. No renderer can mutate simulation actors.
    #[derive(Debug, Clone, Default, PartialEq)]
    pub struct BattleFrame {
        fn published(battle: &Battle) -> Self {}

        pub clock: BattleClock = battle.clock,
        pub combat_active: bool,
        /// Actor clocks held during this update, before contacts could start a new hold.
        pub paused_actors: ActorSet,
        /// Actors whose own visit was stopped by an Hourglass on this update.
        pub hourglass_actors: ActorSet = battle.hourglass_actors,
        pub unison_gauge: i16 = battle.unison_gauge,
        pub unison_available: bool = battle.prepared.unison_available,
        pub unison: Option<crate::UnisonFrame>,
        pub summon: Option<crate::SummonFrame>,
        pub enemy_presentation: Option<crate::EnemyPresentationFrame> =
            battle.enemy_presentation.frame(),
        pub escape: Option<crate::EscapeFrame> = battle.escape_frame(),
        pub item_cooldown: u16 = battle.items.cooldown,
        pub hourglass_remaining: u16 = battle.hourglass_remaining(),
        /// A selected technique changes the material of every ribbon its owner is drawing.
        pub highlighted_weapon_trails: ActorSet = battle.highlighted_weapon_trails,
        pub update: u64 = battle.update,
        pub target_selector: Option<ActorId> =
            battle.target_selector.or_else(|| battle.command_target.map(|(actor, _)| actor)),
        pub actors: Vec<ActorFrame> = battle.actor_ids().map(|id| ActorFrame::observe(battle, id)).collect(),
        /// Scene-owned drawing data, filled after native publication.
        pub models: Vec<crate::ModelFrame>,
        pub weapons: Vec<crate::WeaponFrame>,
        pub model_requests: Vec<crate::ModelRequest>,
        pub weapon_flights: Vec<crate::WeaponFlightFrame>,
        pub actions: Vec<(ActionId, ActorId, u32)>,
        pub spell_origins: Vec<(ActionId, [f32; 3])>,
        pub spell_effect_positions: Vec<(ActionId, u16, [f32; 3])>,
        pub projectiles: Vec<ProjectileFrame>,
        /// The scene publishes effects after sampling actor and weapon poses.
        pub particles: Vec<crate::ParticleFrame>,
        pub projectile_shadows: Vec<crate::ProjectileShadowFrame>,
        pub camera: Option<crate::CameraPose>,
        /// An attack or event can override the ordinary combat lens.
        pub camera_fov_degrees: Option<f32>,
        /// Action and start tick distinguish continuous orbits from cuts between shots.
        pub camera_shot: Option<(ActionId, u32)>,
        /// Entry or event cover rendered through the shared battle transition layer.
        pub event_fade: Option<crate::TransitionFrame>,
        /// Captured outgoing scene blended over an event camera/formation change.
        pub event_dissolve: u8,
        pub cues: Vec<Cue>,
        /// Result presented by the HUD. A victory cover remains provisional
        /// during the final enemy performance.
        pub recognized_result: Option<BattleResult> = battle.terminal.result,
        /// The party has entered the victory results scene.
        pub victory_results_active: bool = battle.victory_results_active(),
        /// The final enemy's defeat presentation has begun and the battle result is still pending.
        pub enemy_defeat_started: bool =
            battle.enemy_presentation.defeat_started && battle.terminal.result.is_none(),
        /// Delivered once. Subsequent calls after an outcome are rejected.
        pub outcome: Option<BattleOutcome>,
    }
}

impl BattleFrame {
    /// Geometry and publication read the same scene fields. The geometry pass
    /// keeps their storage across visits and reads live actors without cloning.
    fn sample_scene(&mut self, battle: &Battle) {
        self.combat_active = battle.phase() == BattlePhase::Combat;
        self.paused_actors = battle.paused_actors;
        self.unison = battle.unison.frame(battle.actors.len());
        self.summon = battle.summon_entry.frame();
        self.actions.clear();
        self.actions.extend(battle.active_actions());
        self.weapon_flights.clear();
        self.weapon_flights.extend(
            battle
                .weapon_flights
                .values()
                .filter_map(|flight| flight.shown),
        );
    }

    /// Scene flashes take priority over the ordinary battle transition.
    pub fn scene_cover(&self) -> Option<crate::TransitionFrame> {
        if let Some(cover) = &self.event_fade {
            return Some(cover.clone());
        }
        if let Some(summon) = self.summon.as_ref().filter(|s| s.flash_active) {
            return Some(crate::TransitionFrame {
                color: [255; 3],
                alpha: summon.flash,
                wipe: None,
            });
        }
        self.enemy_presentation.as_ref()?.flash.clone()
    }

    pub fn vertical_fov_degrees(&self) -> f32 {
        self.camera_fov_degrees
            .unwrap_or(crate::VERTICAL_FOV_DEGREES)
    }
}

pub use resonance_content::random::Random;

/// Mutually exclusive native work owned by an actor. Physical movement and
/// released effects have independent lifetimes.
#[derive(Default, Clone)]
pub(crate) enum ActorTask {
    #[default]
    None,
    EnteringGuard,
    Approach(crate::approach::Approach),
    Returning(crate::steering::ReturnState),
    Escaping,
    Hurt {
        remaining: u32,
    },
    /// One final visit before idle, using the shorter post-hit decision delay.
    AfterHit,
    Recovering {
        remaining: u32,
        idle_pose: Option<(crate::MotionBinding, crate::Pose)>,
    },
    /// A carried participant recovers from its host's release before choosing work.
    Released,
    Paralysis {
        remaining: u8,
    },
    /// The sleep condition owns the timer and can be cured early.
    Sleeping,
    Stunned {
        remaining: u32,
        struggle_ticks: u8,
    },
    Knockdown(crate::knockdown::Recovery),
    Item(crate::item::Use),
    Mobility(Mobility),
    Taunt {
        remaining: u32,
    },
    Action(Box<Sequence>),
}

impl ActorTask {
    pub(crate) fn activity(&self, actor: &Actor) -> Activity {
        if actor.availability == ActorAvailability::Dead {
            return Activity::Defeated;
        }
        match self {
            Self::None if actor.guard.active || actor.guard.recovery > 0 => Activity::Guarding,
            Self::None => Activity::Idle,
            Self::Approach(_) | Self::Returning(_) => Activity::Approaching,
            Self::EnteringGuard => Activity::Guarding,
            Self::Escaping => Activity::Escaping,
            Self::Hurt { .. } | Self::Paralysis { .. } => Activity::Hurt,
            Self::Recovering { .. } | Self::AfterHit | Self::Released => Activity::Recovering,
            Self::Sleeping => Activity::Sleeping,
            Self::Stunned { .. } => Activity::Stunned,
            Self::Knockdown(crate::knockdown::Recovery::Down { .. }) => Activity::KnockedDown,
            Self::Knockdown(crate::knockdown::Recovery::Rising { .. }) => Activity::GettingUp,
            Self::Item(_) => Activity::Item,
            Self::Mobility(motion) => motion.activity(),
            Self::Taunt { .. } => Activity::Taunting,
            Self::Action(sequence) => sequence.activity(),
        }
    }

    pub(crate) fn handle(&self) -> Option<ActionId> {
        match self {
            Self::Action(sequence) => Some(sequence.id),
            Self::Item(item) => Some(item.action),
            _ => None,
        }
    }

    pub(crate) fn action(&self) -> Option<&Sequence> {
        match self {
            Self::Action(sequence) => Some(sequence),
            _ => None,
        }
    }
    pub(crate) fn approach(&self) -> Option<crate::approach::Approach> {
        match self {
            Self::Approach(approach) => Some(*approach),
            _ => None,
        }
    }
    pub(crate) fn item(&self) -> Option<crate::item::Use> {
        match self {
            Self::Item(item) => Some(*item),
            _ => None,
        }
    }
    pub(crate) fn mobility(&self) -> Option<Mobility> {
        match self {
            Self::Mobility(mobility) => Some(*mobility),
            _ => None,
        }
    }
}

pub(crate) const TARGET_SETTLE_UPDATES: u16 = 120;

/// Geometry for one actor pass. Haste starts another pass, while a global hold
/// leaves the previous aim and the sampled placements untouched.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(crate) struct ActorGeometry {
    /// Root and stride before arena correction and body separation.
    pub position: [f32; 3],
    pub step: f32,
    /// Sampled just before movement, in actor visit order.
    pub center: [f32; 3],
    /// Projectile aim is fixed for the pass at the preceding center.
    pub emission: [f32; 3],
    /// Attachments use the current pose at this pre-pose placement.
    pub placement: Option<resonance_content::animation::Matrix>,
}

state_record! {
    /// State owned by one actor throughout the battle. Public actor values and model
    /// poses stay separate so gameplay and animation can borrow them independently.
    #[derive(Clone)]
    pub(crate) struct ActorRuntime {
        fn from_setup(
            id: ActorId, entry: &mut PreparedBattle, ledger: &mut crate::Ledger,
        ) -> Result<Self> {
            let actor = &mut entry.actors[id];
            let setup = &mut entry.resources.actor_setup[id];
            let target = actor.opponent();
            if actor.availability == ActorAvailability::Dead && !actor.airborne() {
                actor.reaction.defeat_pose = crate::death::DefeatPose::Grounded;
            }
            if setup.control.is_some() {
                actor.movement.braking = 0.55;
                actor.movement.gravity = if actor.movement.flying { 0. } else { -1. };
            }
            let facts = &mut ledger.achievements[id];
            facts.available_at_entry = actor.available();
            facts.poisoned_at_entry =
                actor.conditions.effective().intersects(crate::conditions::POISON);
            let control = setup.control.as_ref().map(|_| crate::control::Controller::new(id, target));
            let companion_policy = setup
                .companion
                .as_ref()
                .map(|definition| definition.resolve(definition.initial_policy))
                .transpose()?;
        }

        pub(crate) geometry: ActorGeometry,
        pub(crate) sample: ControlInput = ControlInput::neutral(id),
        pub(crate) combo: crate::action_selection::Combo,
        pub(crate) control: Option<crate::control::Controller> = control,
        pub(crate) repertoire: crate::learning::Repertoire =
            crate::learning::Repertoire::activate(setup, &entry.resources.actions, actor.equipment.technique_balance),

        pub(crate) item_target_excluded: bool = setup.item_target_excluded,
        pub(crate) victory_started: bool,
        pub(crate) contact_voices: crate::voice::ContactState,
        pub(crate) enemy_choice: Option<EnemyChoiceId>,
        pub(crate) last_executed_enemy_row: Option<EnemyChoiceId>,
        pub(crate) enemy_effective_hit: bool,
        pub(crate) body_bypass: bool,
        pub(crate) body_bypass_ticks: u8,
        pub(crate) used_enemy_choices: BTreeSet<EnemyChoiceId>,
        pub(crate) enemy_walk_override: Option<f32>,
        pub(crate) enemy_cast_base_ticks: Option<i16>,
        pub(crate) enemy_behavior: crate::enemy_policy::State,
        pub(crate) capture: crate::capture::State,
        task: ActorTask,
        /// Remains visible to admission checks while a tick borrows the action out of the slot.
        pub(crate) martial_scene: Option<ActionId>,
        pub(crate) idle_timer: u32,
        pub(crate) companion_policy: Option<crate::companion::ResolvedPolicy> = companion_policy,
        pub(crate) has_cast_spell: bool,
        pub(crate) recovery: crate::CommonRecoveryState,
        pub(crate) angel_tear_armed: bool = actor.has_ex(Ex::AngelTear),
        pub(crate) support_target: ActorId = id,
        pub(crate) special_guard_pending: Option<crate::TechniqueId>,
        pub(crate) free_arte_pending: bool,
    }
}

impl Actor {
    pub(crate) fn opponent(&self) -> ActorId {
        self.target
            .expect("a prepared actor always has a selected opponent")
    }

    pub(crate) fn set_target(&mut self, target: ActorId) {
        if self.target != Some(target) {
            self.target = Some(target);
            self.target_settle_remaining = TARGET_SETTLE_UPDATES;
        }
    }
}

impl ActorRuntime {
    pub(crate) fn action_mut(&mut self) -> Option<&mut Sequence> {
        match &mut self.task {
            ActorTask::Action(sequence) => Some(sequence),
            _ => None,
        }
    }

    pub(crate) fn sequence(&self, action: ActionId) -> Option<&Sequence> {
        self.task.action().filter(|s| s.id == action)
    }

    pub(crate) fn sequence_mut(&mut self, action: ActionId) -> Option<&mut Sequence> {
        self.action_mut().filter(|s| s.id == action)
    }

    pub(crate) fn task(&self) -> &ActorTask {
        &self.task
    }
}

state_record! {
    #[derive(Clone)]
    pub struct Battle {
        fn assemble(mut entry: PreparedBattle) -> Result<Self> {
            let mut ledger = crate::Ledger::new(entry.actors.len(), entry.settings.grade_rank);
            let runtime = entry.actor_ids()
                .map(|id| ActorRuntime::from_setup(id, &mut entry, &mut ledger))
                .collect::<Result<_>>()?;
            let conversations = crate::enemy_conversation::State::new(entry.enemy_conversations);
            let escape = crate::escape::State::new(entry.resources.escape.as_ref());
            let defense = entry.resources.defense_system.as_ref().map_or(0, |system| {
                entry.actors[system.core.enemy].equipment.stats.defense
            });
        }

        pub(crate) settings: crate::BattleSettings = entry.settings,
        pub(crate) runtime: Vec<ActorRuntime> = runtime,
        /// Combo hits by victim and attacker. The fixed roster caps the table
        /// at 256 × 256 bytes, with a single allocation per prediction clone.
        contributor_hits: Box<[u8]> = vec![0; entry.actors.len().pow(2)].into_boxed_slice(),
        #[cfg(feature = "test-support")]
        pub(crate) contact_observations:
            Option<Vec<crate::contact_observation::ContactObservation>>,
        #[cfg(feature = "test-support")]
        pub(crate) automatic_decisions_suppressed: bool,
        #[cfg(feature = "test-support")]
        pub(crate) fixture_enemy_chains:
            Option<std::collections::VecDeque<crate::FixtureEnemyChainInput>>,
        #[cfg(any(test, feature = "test-support"))]
        pub(crate) random_inputs: Option<crate::random_inputs::Inputs>,
        pub(crate) unison_gauge: i16 = entry.unison_gauge,
        pub(crate) highlighted_weapon_trails: ActorSet,
        pub(crate) unison: crate::unison::State,
        pub(crate) used_finishers: BTreeSet<(ActorId, ActionKey)>,
        pub(crate) finisher_ready_at: u64,
        pub(crate) summon_entry: crate::summon_entry::State,
        pub(crate) enemy_presentation: crate::enemy_presentation::State,
        pub(crate) enemy_conversations: crate::enemy_conversation::State = conversations,
        pub(crate) defense_system: crate::defense_system::State =
            crate::defense_system::State::new(defense),
        pub(crate) escape: crate::escape::State = escape,
        pub(crate) items: crate::item::State,
        pub(crate) diagnostics: Diagnostics = Diagnostics::new(true),
        pub(crate) diagnostic: bool,
        pub(crate) instant_kill: bool,
        pub(crate) cast_inputs: [crate::casting::CastInput; 4],
        pub(crate) ledger: crate::Ledger = ledger,
        pub(crate) weapon_flights: BTreeMap<(ActorId, WeaponSlot), crate::weapon_flight::Flight>,
        pub(crate) target_selector: Option<ActorId>,
        pub(crate) command_target: Option<(ActorId, ActorId)>,
        pub(crate) prepared: Arc<crate::prepare::BattleResources> = Arc::new(entry.resources),
        pub(crate) hosted_participants: Vec<crate::HostedParticipant> = entry.hosted_participants,
        pub(crate) actors: Box<[Actor]> = entry.actors,
        pub(crate) volleys: BTreeMap<ActionId, crate::release::Volley>,
        pub(crate) random: Random = Random::new(entry.random_seed),
        /// Voice variation follows speculative clones without consuming combat rolls.
        pub(crate) voice_random: Random = Random::new(!entry.random_seed),
        pub(crate) elemental_voice_used: bool,
        pub(crate) model_requests: Vec<crate::ModelRequest>,
        pub(crate) models: crate::Models,
        pub(crate) projectiles: BTreeMap<ProjectileId, Projectile>,
        pub(crate) camera: Option<crate::camera::Camera> = entry.camera,
        pub(crate) entry_remaining: u8 = entry.entry_remaining,
        pub(crate) update: u64,
        pub(crate) timed_hold: Option<crate::overlimit::Hold>,
        pub(crate) event_boss: Option<crate::outcome::EventBossHold>,
        pub(crate) clock: BattleClock,
        pub(crate) action_substep: Option<ActorSet>,
        pub(crate) action_pass: ActionPass,
        paused_actors: ActorSet,
        pub(crate) hourglass_actors: ActorSet,
        pub(crate) next_action: u64 = 1,
        /// One ordered stream for the current host operation, shared by every
        /// actor pass, contact and haste visit. Drained before returning to the host.
        pub(crate) cues: Vec<Cue>,
        /// Requests made between updates, plus effects deferred until publication.
        pub(crate) pending_cues: Vec<Cue>,
        pub(crate) next_projectile: u64 = 1,
        pub(crate) terminal: crate::outcome::Terminal,
        pub(crate) ended: bool,
    }
}

state_record! {
    /// Equipment-derived values; live action, movement and presentation state stay with the actor.
    #[derive(Debug, Clone, PartialEq)]
    pub struct EquipmentAttributes {
        /// Base combat values with no equipment bonuses or elemental affinities.
        pub fn new(max_hp: i32, max_tp: u16, stats: crate::CombatStats) -> Self {}

        /// Live equipped weapon, including changes from the battle equipment menu.
        pub weapon: Option<resonance_content::items::Key>,
        pub max_hp: i32 = max_hp,
        pub max_tp: u16 = max_tp,
        /// Current board and matching compounds. Timers and entry-only grants live on the actor.
        pub ex: crate::ExSet,
        /// Equipment rescue capabilities in consumption priority order.
        pub rescue: [Option<crate::RescueEquipment>; 3],
        pub technique_balance: i8,
        pub free_arte_chance: u8,
        pub combo_damage: Vec<resonance_content::menu_data::ComboDamage>,
        pub dagger_reach: bool,
        pub normal_combo_limit: u8 = 1,
        pub luck: u16,
        pub stats: crate::CombatStats = stats,
        pub base_element: Option<crate::Element>,
        pub affinities: [crate::Affinity; 9] = [crate::Affinity::Normal; 9],
        pub damage: crate::DamageTraits,
        pub speed_multiplier: f32 = 1.,
    }
}

impl EquipmentAttributes {
    fn validate(&self) -> Result<()> {
        (self.max_hp > 0).require("invalid battle HP")?;
        (self.normal_combo_limit > 0).require("invalid normal combo limit")?;
        self.damage
            .weapon_species
            .is_none_or(|species| species != Species::Unknown)
            .require("invalid weapon species bonus")?;
        positive(self.speed_multiplier).require("invalid battle movement")
    }
}
/// One fully prepared row published at the Equip return boundary. Keeping
/// this as a named value makes the model/contact/trail ownership explicit and
/// gives the transaction one authoritative input shape.
pub struct EquipmentReplacement {
    pub actor: ActorId,
    pub attributes: EquipmentAttributes,
    pub conditions: crate::conditions::Conditions,
    pub equipment: Option<[Option<resonance_content::items::Key>; 2]>,
}

/// Scratch space for one ordered actor pass, reused by haste visits and later
/// ticks. An interrupted or failed pass drops all outstanding work together.
#[derive(Clone, Default)]
pub(crate) struct ActionPass {
    geometry: Option<Box<BattleFrame>>,
    pub(crate) contacts: Vec<Contact>,
    /// Actor shots and rebound children need bones from the completed pose.
    defer_projectile_anchors: bool,
    transitions: Vec<(ActionId, ActorId, Step)>,
}

enum ProjectilePass {
    Moving,
    Launch(ProjectileId),
    Spell(ProjectileId),
}

pub(crate) enum VolleyPass {
    All,
    Transitions,
    ReleasedSince(ActionId),
}

impl Battle {
    pub(crate) fn action_quote(&self, actor: ActorId, key: ActionKey) -> u32 {
        let resolved = if self.actors[actor].has_ex(Ex::Reducer)
            && let Some(row) = self.prepared.technique(actor, key)
            && row.capabilities.spell
        {
            self.selection_technique(actor, *row).action
        } else {
            key
        };
        self.resolved_action_quote(actor, key, resolved)
    }

    /// Price the command, but apply repeat-cast discounts to the spell that will fire.
    pub(crate) fn resolved_action_quote(
        &self,
        actor: ActorId,
        key: ActionKey,
        resolved: ActionKey,
    ) -> u32 {
        let action = &self.prepared.actions[key];
        // A form finisher has a fixed TP requirement, including when a
        // discount or a free ordinary arte would otherwise change the quote.
        if self.is_form_finisher(actor, key) {
            return u32::from(action.cost());
        }
        if self.runtime[actor].free_arte_pending && action.normal_attack().is_none() {
            return 0;
        }
        let owner = &self.actors[actor];
        if self.special_guard_learned(actor, key) {
            crate::tp::special_guard_debit(owner, action.cost())
        } else {
            crate::tp::action_quote(owner, resolved, action)
        }
    }

    /// A fixture may edit one prediction without mutating its source battle.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn rules_mut(&mut self) -> &mut crate::prepare::BattleResources {
        Arc::make_mut(&mut self.prepared)
    }

    pub(crate) fn from_prepared(mut prepared: PreparedBattle) -> Result<Self> {
        let unison = prepared.unison.take();
        let presentations = std::mem::take(&mut prepared.enemy_presentations);
        let mut battle = Self::assemble(prepared)?;
        if let Some(definition) = unison {
            battle.configure_unison(definition)?;
        }
        battle.initialize_entry_state()?;
        // Entry targeting uses the battle formation before dialogue moves its speakers.
        battle.enemy_presentation = crate::enemy_presentation::State::new(
            &mut battle.actors,
            presentations,
            battle.entry_remaining != 0,
        );
        if battle.enemy_presentation.opening() {
            battle.entry_remaining = 0;
        }
        for (actor, state) in battle.actors.iter().zip(&mut battle.runtime) {
            state.geometry.center = actor.effect_origin();
            state.geometry.emission = state.geometry.center;
        }
        Ok(battle)
    }

    fn contributor_row(&self, victim: ActorId) -> std::ops::Range<usize> {
        let width = self.actors.len();
        let start = victim.index() * width;
        start..start + width
    }

    pub(crate) fn contributor_hits(&self, victim: ActorId) -> &[u8] {
        &self.contributor_hits[self.contributor_row(victim)]
    }

    pub(crate) fn contributor_hits_mut(&mut self, victim: ActorId) -> &mut [u8] {
        let row = self.contributor_row(victim);
        &mut self.contributor_hits[row]
    }

    pub fn actors(&self) -> &[Actor] {
        &self.actors
    }

    /// Testing toggle: party damage defeats enemies through the normal contact flow.
    pub fn set_instant_kill(&mut self, enabled: bool) {
        self.instant_kill = enabled;
    }

    pub fn activity(&self, actor: ActorId) -> Activity {
        self.runtime[actor].task.activity(&self.actors[actor])
    }

    pub fn actor_ids(&self) -> impl ExactSizeIterator<Item = ActorId> + use<> {
        (0..self.actors.len()).map(|index| ActorId(index as u8))
    }

    pub(crate) fn actor_set(&self, include: impl Fn(ActorId, &Actor) -> bool) -> ActorSet {
        self.actor_ids()
            .filter(|&id| include(id, &self.actors[id]))
            .collect()
    }

    /// Prefer a nonautomatic party member, then the first slot, regardless of availability.
    pub(crate) fn preferred_party_leader(&self) -> Option<ActorId> {
        preferred_party_leader(&self.actors)
    }

    /// Resolve prepared item identities, then publish all actor changes together.
    pub fn replace_equipment_batch(
        &mut self,
        replacements: Vec<EquipmentReplacement>,
    ) -> Result<()> {
        (self.phase() == BattlePhase::Combat).require("equipment requires combat")?;
        (!replacements.is_empty()).require("equipment replacement set is empty")?;
        let mut ids = ActorSet::default();
        for replacement in &replacements {
            let id = replacement.actor;
            ids.insert(id)
                .require("equipment replacement actor is duplicated")?;
            let actor = self.actor(id)?;
            (actor.side == Side::Party).require("equipment owner is not a party actor")?;
            replacement.attributes.validate()?;
        }
        // Validate every native replacement before committing any of them.
        for replacement in replacements {
            let id = replacement.actor;
            let actor = &mut self.actors[id];
            actor.equipment = replacement.attributes;
            actor.conditions = replacement.conditions;
            actor.hp = actor.hp.min(actor.equipment.max_hp);
            actor.tp = actor.tp.min(actor.equipment.max_tp);
            if let Some(items) = replacement.equipment {
                self.model_requests
                    .push(crate::ModelRequest::Equip { actor: id, items });
            }
        }
        Ok(())
    }

    /// Share the startup error policy and diagnostic history with the host.
    /// Standalone battles retain strict validation unless configured explicitly.
    pub fn set_diagnostics(&mut self, diagnostics: Diagnostics) {
        self.diagnostics = diagnostics;
    }

    pub fn diagnostics(&self) -> &Diagnostics {
        &self.diagnostics
    }

    /// A skipped simulation fault makes this run unsuitable for persistent
    /// results. Unrelated host or presentation diagnostics do not set this flag.
    pub fn is_diagnostic(&self) -> bool {
        self.diagnostic
    }

    pub(crate) fn simulation_fault(&mut self, scope: &str, error: anyhow::Error) -> Result<()> {
        self.diagnostics.report(scope, error)?;
        self.diagnostic = true;
        Ok(())
    }

    /// During an update, operations also available to the host publish feedback here.
    pub(crate) fn with_command_cues<T>(&mut self, operation: impl FnOnce(&mut Self) -> T) -> T {
        let start = self.pending_cues.len();
        let result = operation(self);
        self.cues.extend(self.pending_cues.drain(start..));
        result
    }

    /// Publish pending feedback once, after all host mutations.
    pub fn publish(&mut self, mut cues: Vec<Cue>) -> BattleFrame {
        cues.append(&mut self.pending_cues);
        let mut frame = self.snapshot();
        frame.cues = cues;
        frame.model_requests = std::mem::take(&mut self.model_requests);
        frame
    }

    pub(crate) fn transitioning_volley(&self) -> Option<&crate::release::Volley> {
        self.volleys.values().find(|volley| volley.transitioning())
    }

    pub fn command_admission_allowed(&self) -> bool {
        self.phase() == BattlePhase::Combat
            && !self.target_selector_active()
            && !self.unison.active()
            && !self.summon_entry.active()
            && !self.enemy_presentation.holding()
            && self.transitioning_volley().is_none()
            && !self
                .scene_owners()
                .any(|owner| self.actors[owner].side == Side::Party)
    }

    pub fn random_state(&self) -> u64 {
        self.random.state()
    }

    pub(crate) fn sequences(&self) -> impl Iterator<Item = &Sequence> {
        self.runtime
            .iter()
            .filter_map(|runtime| runtime.task.action())
    }

    pub(crate) fn sequence(&self, id: &ActionId) -> Option<&Sequence> {
        self.sequences().find(|s| s.id == *id)
    }

    #[cfg(test)]
    pub(crate) fn sequence_mut(&mut self, id: &ActionId) -> Option<&mut Sequence> {
        self.runtime
            .iter_mut()
            .find_map(|owner| owner.sequence_mut(*id))
    }

    /// The actor slot is stable while contacts can interrupt or replace its work.
    pub(crate) fn take_sequence(&mut self, owner: ActorId, id: ActionId) -> Option<Box<Sequence>> {
        let task = &mut self.runtime[owner].task;
        if task.action()?.id != id {
            return None;
        }
        let ActorTask::Action(sequence) = std::mem::take(task) else {
            unreachable!()
        };
        Some(sequence)
    }

    /// Replacing a task retires its action. Taking an action to visit it does not.
    fn replace_task(&mut self, actor: ActorId, task: ActorTask) -> ActorTask {
        let previous = std::mem::replace(&mut self.runtime[actor].task, task);
        if let ActorTask::Action(sequence) = &previous {
            sequence.retire(self);
        }
        previous
    }

    pub(crate) fn set_task(&mut self, actor: ActorId, task: ActorTask) {
        self.replace_task(actor, task);
    }

    pub(crate) fn put_sequence(&mut self, sequence: Box<Sequence>) {
        let slot = &mut self.runtime[sequence.actor].task;
        debug_assert!(matches!(slot, ActorTask::None));
        *slot = ActorTask::Action(sequence);
    }

    /// Prepared definition identity of a live actor action.
    pub fn action_definition(&self, handle: ActionId) -> Option<ActionKey> {
        self.sequence(&handle).map(|s| s.action)
    }

    /// Listed in publication order: actors, independent spell releases, then items.
    fn active_actions(&self) -> impl Iterator<Item = (ActionId, ActorId, u32)> {
        let actors = self.sequences().map(|s| (s.id, s.actor, s.age));
        let spells = self.volleys.iter().map(|(&id, v)| (id, v.actor, v.age));
        let items = self.actor_ids().filter_map(|actor| {
            let item = self.runtime[actor].task.item()?;
            Some((item.action, actor, item.elapsed))
        });
        actors.chain(spells).chain(items)
    }

    pub fn action_age(&self, handle: ActionId) -> Option<u32> {
        self.active_actions()
            .find_map(|(id, _, age)| (id == handle).then_some(age))
    }

    /// Remaining chant updates for an actor's live cast.
    pub fn casting_remaining(&self, actor: ActorId) -> Option<u32> {
        Some(self.actor_sequence(actor)?.cast_run()?.remaining)
    }

    pub fn action_recovery_remaining(&self, handle: ActionId) -> Option<u32> {
        match self.sequence(&handle)?.execution {
            Execution::Recovering { remaining } => Some(remaining),
            _ => None,
        }
    }

    pub(crate) fn interrupt_actor(&mut self, actor: ActorId) {
        self.interrupt_capture(actor);
        let task = self.replace_task(actor, ActorTask::None);
        let runtime = &mut self.runtime[actor];
        let owner = &mut self.actors[actor];
        runtime.body_bypass = false;
        runtime.body_bypass_ticks = 0;
        runtime.combo = Default::default();
        owner.input = Default::default();
        owner.secondary_wind.set(false, 0);
        if let Some(action) = task.handle() {
            self.cues.push(Cue::Interrupted { action });
        }
        if let ActorTask::Action(sequence) = task {
            if matches!(sequence.execution, Execution::LeavingArena) {
                owner.movement.steering.leaving_arena = false;
            }
            if !sequence.unison
                && let Some(cast) = sequence.cast_run()
            {
                cast.save_progress(owner, sequence.action);
            }
        }
        if let Some(control) = &mut runtime.control {
            control.cancel_action();
        }
        runtime.special_guard_pending = None;
        self.clear_special_guard(actor);
    }

    pub fn step(&mut self, input: BattleInput) -> Result<BattleFrame> {
        let cues = self.update(input, &mut crate::item::Unavailable)?;
        Ok(self.publish(cues))
    }

    fn combat_held(&self) -> bool {
        !self.ended && self.phase() == BattlePhase::Combat && self.clock == BattleClock::Held
    }

    /// A timed battle scene disposes released combat work before taking the view.
    /// Actor commands stay held until the scene returns them to their formation.
    pub fn clear_event_effects(&mut self) -> Result<Vec<Cue>> {
        self.combat_held()
            .require("battle event effect cleanup requires held combat")?;
        // Unlike combat retirement, the scene retires each projectile individually.
        let projectiles = std::mem::take(&mut self.projectiles);
        self.retire_releases(true);
        self.cues.extend(
            projectiles
                .into_keys()
                .map(|projectile| Cue::ProjectileExpired { projectile }),
        );
        self.cues.push(Cue::ClearEffects);
        Ok(std::mem::take(&mut self.cues))
    }

    /// Invalidation discards notifications while still retiring every release.
    pub(crate) fn retire_releases(&mut self, notify: bool) {
        if notify {
            self.cues.extend(
                self.volleys
                    .keys()
                    .map(|&action| Cue::Interrupted { action }),
            );
        }
        self.volleys.clear();
        self.projectiles.clear();
        self.retire_weapon_flights();
    }

    /// A timed battle scene returns actors to their formation and ends their interrupted work.
    /// Headings and displayed model clips remain until the next ordinary actor visit.
    pub fn resume_event_combat(&mut self, formation: &[[f32; 3]]) -> Result<Vec<Cue>> {
        (self.combat_held()
            && formation.len() == self.actors.len()
            && formation.iter().copied().all(finite))
        .require("invalid battle event return")?;
        self.models.clear_draw_movement();
        for (id, &position) in self.actor_ids().zip(formation) {
            self.interrupt_actor(id);
            let actor = &mut self.actors[id];
            actor.position = position;
            actor.reaction.recoil = Default::default();
            actor.movement.airborne_action = false;
        }
        // Leaving Free Run aims at the opponent's restored position.
        for id in self.actor_ids() {
            self.enter_idle(id);
        }
        Ok(std::mem::take(&mut self.cues))
    }

    /// Admit the party member already prepared for the encounter's rescue scene.
    pub fn activate_event_party_member(&mut self, id: ActorId) -> Result<()> {
        (!self.ended && self.phase() == BattlePhase::Combat)
            .require("battle event party activation outside combat")?;
        let actor = self
            .actors
            .get_mut(id.index())
            .context("missing battle event reserve")?;
        (actor.side == Side::Party && actor.availability == ActorAvailability::Absent)
            .require("battle event party member is not reserved")?;
        actor.restore_availability(actor.conditions.effective().contains(Condition::Petrified));
        Ok(())
    }

    /// Event ownership changes advance elapsed time while combat and actors remain held.
    pub fn advance_event_transition(&mut self) -> Result<()> {
        self.combat_held()
            .require("battle event transition requires held combat")?;
        self.ledger.advance(false);
        self.update += 1;
        Ok(())
    }

    /// Advance simulation and return its events. Call `publish` after all host mutations.
    pub fn update(&mut self, input: BattleInput, items: &mut dyn Provider) -> Result<Vec<Cue>> {
        (!self.ended).require("battle has ended or faulted")?;
        // Reject stale/external input before mutating any state.
        self.validate_controls(&input.controllers)?;
        for request in &input.actions {
            self.actor(request.actor)?;
            self.actor(request.target)?;
            self.prepared
                .actions
                .get(request.action)
                .is_some()
                .require_with(|| format!("unknown battle action {}", request.action))?;
            self.prepared.actor_setup[request.actor]
                .action_ids()
                .any(|action| action == request.action)
                .require_with(|| {
                    format!(
                        "battle action {} is not assigned to actor {}",
                        request.action,
                        request.actor.index()
                    )
                })?;
        }
        for action in &input.interrupt {
            self.action_age(*action)
                .is_some()
                .require("stale battle action handle")?;
        }
        self.cues.clear();
        self.advance(input, items)
            .inspect_err(|_| self.invalidate())?;
        Ok(std::mem::take(&mut self.cues))
    }

    fn advance(&mut self, input: BattleInput, items: &mut dyn Provider) -> Result<()> {
        self.sample_controls(&input.controllers);
        self.hourglass_actors = ActorSet::default();
        self.clock = BattleClock::Held;
        if input.paused {
            return Ok(());
        }
        if self.summon_entry.active() {
            self.clock = BattleClock::SummonTransition;
        } else {
            if !self.unison.active() {
                self.admit_target_selector();
            }
            if let Some(actor) = self.target_selector {
                return self.control_target_selector(actor);
            }
            if let Some((_, target)) = self.command_target {
                return self.step_camera(crate::camera::Update::Selecting(target));
            }
            self.clock = match self.timed_hold {
                Some(hold) => match hold.actor {
                    Some(actor) => BattleClock::Rescue(actor),
                    None => self
                        .learning_actor()
                        .map_or(BattleClock::TimedHold, BattleClock::Learning),
                },
                None if self.transitioning_volley().is_some() => BattleClock::SpellTransition,
                None => BattleClock::Running,
            };
        }
        // Host requests precede this update’s actor and contact events.
        self.cues
            .extend(self.pending_cues.extract_if(.., |cue| cue.before_actors()));
        // A performance that ends on this visit still allows its released attacks to land.
        let awaiting_boss =
            self.victory_pending() && self.enemy_presentation.delays_departure(&self.actors);
        let opening = self.enemy_presentation.opening();
        let presenting = self.advance_enemy_presentation()?;
        if !presenting && !self.clock.feedback_paused() {
            self.summon_entry.tick_flash();
        }
        if presenting || self.summon_entry.active() {
            self.paused_actors.clear();
            self.ledger
                .advance(!presenting && self.phase() == BattlePhase::Combat);
            if !presenting {
                self.advance_summon_entry()?;
            }
            self.update += 1;
            return Ok(());
        }
        if !self.clock.paused() {
            self.step_unison(input.unison)?;
        }
        let entry_tick = if self.entry_remaining != 0 && !self.clock.paused() {
            self.entry_remaining -= 1;
            Some(crate::prepare::ENTRY_RESUME_UPDATE - self.entry_remaining)
        } else {
            None
        };
        if !self.clock.paused() && !self.unison.active() {
            self.retarget_selected_opponent()?;
        }
        if !awaiting_boss {
            self.with_command_cues(Self::recognize_update);
        }
        self.ledger.advance(self.phase() == BattlePhase::Combat);
        if !opening
            && self.unison.camera().is_none()
            && self.phase() != BattlePhase::Results
            && !self.terminal.ordinary_camera_finished
            && let Some(camera) = &mut self.camera
        {
            if let Some(tick) = entry_tick {
                // The first actor update completes the pan before tracking starts.
                camera.frame_entry(tick);
            } else {
                self.step_camera(if self.clock.feedback_paused() {
                    crate::camera::Update::Held
                } else if let Some(update) = self.unison.camera_update() {
                    update
                } else if let BattleClock::Learning(actor) = self.clock {
                    crate::camera::Update::CloseUp(actor)
                } else if let Some(volley) = self.transitioning_volley() {
                    crate::camera::Update::CloseUp(volley.actor)
                } else if self.terminal.result == Some(BattleResult::Defeat) {
                    crate::camera::Update::Defeat
                } else {
                    crate::camera::Update::Tracking
                })?;
            }
        }
        // Combat waits for framing while the scene keeps animating.
        if self.unison.holds_world() && !self.clock.paused() {
            self.paused_actors.clear();
        } else if self.clock == BattleClock::SpellTransition {
            self.advance_volleys(VolleyPass::Transitions)?;
        } else if self.clock.paused() {
            self.advance_timed_hold();
        } else {
            self.advance_gameplay(input, items)?;
            self.recheck_pending_victory();
        }
        if self.phase() == BattlePhase::Results
            && let Some(camera) = &mut self.camera
        {
            camera.frame_results();
        }
        self.terminal.ordinary_camera_finished |= self.terminal.result.is_some();
        self.update += 1;
        Ok(())
    }

    fn advance_gameplay(&mut self, input: BattleInput, items: &mut dyn Provider) -> Result<()> {
        self.advance_enemy_conversations(input.voices.map(|v| v.announcements));
        for actor in &mut self.actors {
            actor.time_stop = actor.time_stop.saturating_sub(1);
        }
        self.advance_defense_system();
        self.advance_escape();
        self.items.cooldown = self.items.cooldown.saturating_sub(1);
        for action in input.interrupt {
            if let Some(actor) = self
                .actor_ids()
                .find(|&id| self.runtime[id].task.handle() == Some(action))
            {
                self.interrupt_actor(actor);
                self.enter_idle(actor);
            } else if self.volleys.remove(&action).is_some() {
                self.cues.push(Cue::Interrupted { action });
            }
        }
        if !self.unison.staged() {
            for request in input.actions {
                self.start(request)?;
            }
        }
        self.advance_action_phase(items)?;
        let mut visits = [ActorSet::default(); crate::ActionRate::MAX_EXTRA];
        for actor in self.actor_ids() {
            let haste = &mut self.actors[actor].haste;
            let previous_rate = haste.multiplier();
            let extra = haste.advance();
            if extra != 0
                && !self.paused_actors.contains(actor)
                && self.haste_action_eligible(actor)
            {
                for visit in &mut visits[..extra] {
                    visit.insert(actor);
                }
            }
            self.refresh_haste_motion(actor, previous_rate);
        }
        for visit in visits {
            if visit == ActorSet::default() || self.summon_entry.active() {
                break;
            }
            let paused = std::mem::take(&mut self.paused_actors);
            self.action_substep = Some(visit);
            let result = self.advance_action_phase(items);
            self.action_substep = None;
            self.paused_actors = paused;
            result?;
        }
        Ok(())
    }

    fn haste_action_eligible(&self, actor: ActorId) -> bool {
        let owner = &self.actors[actor];
        if !owner.available()
            || owner.hit_stop != 0
            || owner.time_stop != 0
            || self.is_captured(actor)
            || self.unison.staged()
        {
            return false;
        }
        match &self.runtime[actor].task {
            ActorTask::Recovering { .. } => true,
            ActorTask::Action(sequence) if !sequence.unison && !sequence.learning => {
                match &sequence.execution {
                    Execution::Recovering { .. } => true,
                    Execution::Casting(Some(cast)) => cast.haste_eligible(),
                    _ => sequence.attacking(),
                }
            }
            _ => false,
        }
    }

    fn advance_action_phase(&mut self, items: &mut dyn Provider) -> Result<()> {
        // Existing spells have already advanced when Haste grants an extra action visit.
        let ordinary = self.action_substep.is_none();
        let volleys = if ordinary {
            VolleyPass::All
        } else {
            VolleyPass::ReleasedSince(ActionId(self.next_action))
        };
        // Take the whole pass before propagating an error or a summon. No
        // outstanding contacts or transitions can leak into a later visit.
        let sampled = self.sample_contacts(items, ordinary);
        let mut pass = std::mem::take(&mut self.action_pass);
        let Some(phase) = sampled? else { return Ok(()) };
        let resolve_contacts = phase != BattlePhase::Entry;
        if resolve_contacts {
            pass.resolve_contacts(self)?;
            for actor in self.actor_ids() {
                if !self.actors[actor].available() && self.actor_sequence(actor).is_some() {
                    self.interrupt_actor(actor);
                }
            }
        }
        // Every attack keeps its airborne classification through the landing contacts,
        // including martial successors that no longer own a normal recovery callback.
        for actor in &mut self.actors {
            if !actor.airborne() {
                actor.movement.airborne_action = false;
            }
        }
        // Resolve the current attack before replacing its power, hit history, or recovery.
        // The live actor owns at most one action. Commit in handle order,
        // selecting by height before this update moved the actor.
        pass.transitions.sort_unstable_by_key(|row| row.0);
        for (id, actor, transition) in pass.transitions.drain(..) {
            self.visit_sequence(actor, id, transition, items)?;
        }
        self.advance_action_weapons()?;
        if resolve_contacts {
            self.advance_volleys(volleys)?;
        }
        pass.contacts.clear();
        self.action_pass = pass;
        self.release_hosted_participants()
    }

    /// Advance actors, then sample the completed pose and incoming contacts.
    /// A summon can interrupt this visit before its placement phase.
    fn sample_contacts(
        &mut self,
        items: &mut dyn Provider,
        ordinary: bool,
    ) -> Result<Option<BattlePhase>> {
        use crate::model::UpdatePhase::*;
        for (actor, state) in self.actors.iter().zip(&mut self.runtime) {
            let g = &mut state.geometry;
            g.position = actor.position;
            g.step = 0.;
            g.emission = g.center;
            g.placement = None;
        }
        self.models.prepare_approach_geometry(&self.actors)?;
        // All action visits share the draw origin and visibility from the start of the update.
        if ordinary {
            self.models
                .begin_draw_movement(&self.actors, self.update + 1);
        }
        self.sample_weapon_return_hands();
        self.action_pass.defer_projectile_anchors = true;
        let actor_result = self.advance_actors(items);
        self.models.finish_approach_queries();
        let knockdown_visits = actor_result?;
        // Entry interrupts the old world on its releasing actor's visit. In particular,
        // contacts already collected by earlier actors must not escape into the scene.
        if self.summon_entry.active() {
            self.paused_actors.clear();
            self.hourglass_actors = ActorSet::default();
            return Ok(None);
        }
        let phase = self.phase();
        let resolve_contacts = phase != BattlePhase::Entry;
        for (state, placement) in self.runtime.iter_mut().zip(self.models.placements()) {
            state.geometry.placement = placement;
        }
        let defense_arm_positions = self.defense_arm_positions()?;
        let knockdown_pose_finished = self.actor_set(|id, actor| {
            knockdown_visits.contains(id)
                && self
                    .models
                    .motion_finished_this_update(id, actor.hit_stop == 0)
        });
        self.prepare_contact_models(resolve_contacts, PoseOnly)?;
        // Carried creatures consume the current pose before the host's placement
        // is published, just like this update's contact geometry.
        let hosted_positions = self.hosted_positions()?;
        // Knockdown recovery consumes completed pose readiness before movement.
        for actor in self.actor_ids() {
            if knockdown_visits.contains(actor) {
                if let ActorTask::Knockdown(recovery) = self.runtime[actor].task
                    && self.actors[actor].available()
                    && self.actors[actor].time_stop == 0
                    && !self.is_captured(actor)
                {
                    self.advance_knockdown(
                        actor,
                        recovery,
                        knockdown_pose_finished.contains(actor),
                    )?;
                }
                self.finish_actor_update(actor, false)?;
            }
        }
        // The introduction preserves the prepared formation.
        if resolve_contacts {
            self.push_bodies();
            // Attachment callbacks below already choose their pose's drawing position.
            self.models.finish_draw_movement(&self.actors);
        }
        self.attach_defense_arms(defense_arm_positions);
        self.follow_hosted_participants(hosted_positions);
        if ordinary {
            for actor in self.actor_ids() {
                // The hand uses the current pose at its placement before movement.
                let hand = self.runtime[actor].geometry.placement;
                self.advance_weapon_flights(actor, hand)?;
            }
        }

        let first_child = ProjectileId(self.next_projectile);
        if ordinary {
            self.visit_projectiles(ProjectilePass::Moving)?;
        }
        // Captured actors follow the current pose before the captor's placement is published.
        if resolve_contacts && !self.unison.staged() {
            for actor in self.actor_ids() {
                if self.actors[actor].time_stop == 0 {
                    self.follow_capture(actor)?;
                }
            }
        }
        // Refresh placement and late requests; this update's pose clock already advanced.
        self.prepare_contact_models(resolve_contacts, FinishPose)?;
        self.action_pass.defer_projectile_anchors = false;
        // Weapon palettes and simulated joints are ready only after the final pose pass.
        for cue in &mut self.cues {
            if let Cue::BoneEffect {
                request,
                anchor,
                initialized,
            } = cue
            {
                request.origin = self
                    .models
                    .require("carried effect has no model")?
                    .draw_anchor(request.owner, *anchor)?;
                *cue = if *initialized {
                    Cue::InitializedEffect(request.clone())
                } else {
                    Cue::Effect(request.clone())
                };
            }
        }
        self.visit_projectiles(ProjectilePass::Launch(first_child))?;
        Ok(Some(phase))
    }

    /// Descending handles preserve the original order and exclude any child
    /// emitted during the visit, without retaining a separate roster of ids.
    fn visit_projectiles(&mut self, pass: ProjectilePass) -> Result<()> {
        let mut cursor = ProjectileId(self.next_projectile);
        while let Some((&id, projectile)) = self.projectiles.range(..cursor).next_back() {
            cursor = id;
            let advance = match pass {
                ProjectilePass::Moving if !projectile.pending_launch => true,
                // Actor emissions move on their authored update. A child born
                // during the projectile loop waits until the next update.
                ProjectilePass::Launch(first_child) if projectile.pending_launch => {
                    id < first_child
                }
                ProjectilePass::Spell(first) if id < first => break,
                ProjectilePass::Spell(_) => true,
                _ => continue,
            };
            self.visit_projectile(id, advance)?;
        }
        Ok(())
    }

    fn visit_projectile(&mut self, id: ProjectileId, advance: bool) -> Result<()> {
        let result = (|| {
            let projectile = &self.projectiles[&id];
            if projectile.retiring {
                self.expire_projectile(id);
                return Ok(());
            }
            if projectile.pending_launch {
                let (position, direction) = self.projectile_launch_anchors(
                    &projectile.definition.motion,
                    projectile.frame.owner,
                    projectile.frame.position,
                )?;
                let projectile = self.projectiles.get_mut(&id).unwrap();
                projectile.frame.position = position;
                if let Some(birth) = projectile.finish_launch(&mut self.pending_cues, direction) {
                    self.pending_cues.push(Cue::InitializedEffect(birth));
                }
            }
            if !advance {
                return Ok(());
            }
            self.advance_projectile_seal(id)?;
            let projectile = self.projectiles.get_mut(&id).unwrap();
            // A deferred rebound keeps the target origin from the ricochet visit.
            let rebound_origin = projectile.target_point;
            let rebound = projectile.take_rebound_projectile();
            projectile.advance_motion(&self.actors, &mut self.random, &mut self.cues)?;
            self.action_pass.submit_projectile(projectile)?;
            self.cues
                .extend(projectile.effects().into_iter().map(Cue::InitializedEffect));
            if let Some((target, definition)) = rebound {
                let from_spell = projectile.from_spell;
                let (action, owner) = (projectile.action, projectile.frame.owner);
                let launch = crate::projectile::Launch {
                    heading: projectile.frame.heading,
                    element: projectile.element,
                    ..Default::default()
                };
                let child =
                    self.emit_at(definition, action, owner, target, rebound_origin, launch)?;
                self.projectiles.get_mut(&child).unwrap().from_spell = from_spell;
                self.visit_projectile(child, true)?;
            }
            Ok(())
        })();
        if let Err(error) = result {
            self.simulation_fault("battle projectile", error)?;
            self.action_pass
                .contacts
                .retain(|contact| contact.source != ContactSource::Projectile(id));
            self.expire_projectile(id);
        }
        Ok(())
    }

    fn prepare_contact_models(
        &mut self,
        settle: bool,
        phase: crate::model::UpdatePhase,
    ) -> Result<()> {
        if self.models.is_empty() {
            return Ok(());
        }
        let mut frame = self.action_pass.geometry.take().unwrap_or_default();
        frame.sample_scene(self);
        // All geometry visits share one pose clock for this update.
        frame.update = self.update + 1;
        frame.model_requests = std::mem::take(&mut self.model_requests);
        self.models.advance_phase(
            &mut frame,
            self.clock,
            settle,
            phase,
            &self.hosted_participants,
            Some((&self.actors, &self.runtime)),
        )?;
        self.model_requests = std::mem::take(&mut frame.model_requests);
        self.action_pass.geometry = Some(frame);
        Ok(())
    }

    /// Volleys run after contacts in release order, independently of their casters.
    pub(crate) fn advance_volleys(&mut self, pass: VolleyPass) -> Result<()> {
        let first_projectile = ProjectileId(self.next_projectile);
        let ids: Vec<_> = self
            .volleys
            .iter()
            .filter_map(|(&id, volley)| match pass {
                VolleyPass::All => Some(id),
                VolleyPass::Transitions => volley.transitioning().then_some(id),
                VolleyPass::ReleasedSince(first) => (id >= first).then_some(id),
            })
            .collect();
        for id in ids {
            let mut volley = self.volleys.remove(&id).unwrap();
            match volley.step(self, id) {
                Ok(true) => self.cues.push(Cue::Completed { action: id }),
                Ok(false) => {
                    self.volleys.insert(id, volley);
                }
                Err(error) => {
                    self.simulation_fault("spell volley", error)?;
                    self.discard_projectiles(|p| p.action == id);
                    self.cues.push(Cue::Interrupted { action: id });
                }
            }
        }
        // Spell emissions occur after the ordinary projectile pass. Give their
        // newborns the same first motion/effect visit as actor emissions; age zero
        // cannot submit a contact, so contact resolution stays in its usual phase.
        for (_, projectile) in self.projectiles.range_mut(first_projectile..) {
            projectile.from_spell = true;
        }
        self.visit_projectiles(ProjectilePass::Spell(first_projectile))
    }

    fn advance_actors(&mut self, items: &mut dyn Provider) -> Result<ActorSet> {
        let mut knockdown_visits = ActorSet::default();
        for volley in self.volleys.values_mut() {
            volley.projectile_target = self.runtime[volley.aim()].geometry.emission;
        }
        let dead_at_start =
            self.actor_set(|_, actor| actor.availability == ActorAvailability::Dead);
        self.paused_actors.clear();
        for actor in self.actor_ids() {
            if self.summon_entry.active() {
                break;
            }
            if self.action_substep.is_some_and(|selected| {
                !selected.contains(actor) || !self.haste_action_eligible(actor)
            }) {
                self.paused_actors.insert(actor);
                continue;
            }
            let owner = &self.actors[actor];
            let before = owner.position;
            if owner.hit_stop != 0 || owner.time_stop != 0 {
                self.paused_actors.insert(actor);
            }
            if owner.availability == ActorAvailability::Absent {
                continue;
            }
            if let Some(target) = self.target(actor) {
                let movement = &mut self.actors[actor].movement;
                movement.target_direction = crate::distance::planar_direction(
                    self.runtime[target].geometry.center,
                    self.runtime[actor].geometry.center,
                    movement.target_direction,
                );
            }
            let owner = &mut self.actors[actor];
            self.runtime[actor].geometry.center = owner.effect_origin();
            if self.unison.target() == Some(actor)
                || (owner.available() && self.unison.holds_opening_combo(actor))
            {
                owner.reaction.advance_contact_feedback();
                if owner.hit_stop != 0 {
                    owner.hit_stop -= 1;
                } else if !self.unison.combined()
                    || !matches!(self.runtime[actor].task(), ActorTask::None)
                {
                    owner.recoil_step(Activity::Hurt);
                }
                // An idle combined target keeps its last stride for body separation.
                self.runtime[actor].geometry.step = owner.movement.forward_step;
                self.constrain_actor(actor, Some(before));
                continue;
            }
            if self.unison.staged() && self.unison.holds_actor(actor) {
                continue;
            }
            if self.phase() == BattlePhase::Entry {
                self.advance_actor_common(actor)?;
                continue;
            }
            if self.actors[actor].time_stop != 0 {
                self.hourglass_actors.insert(actor);
                continue;
            }
            if self.is_captured(actor) {
                let hit_stop = self.actors[actor].hit_stop;
                self.advance_actor_common(actor)?;
                self.actors[actor].hit_stop = hit_stop;
                continue;
            }
            let mut action_advanced = false;
            if !self.advance_escape_actor(actor) {
                match self.actors[actor].availability {
                    ActorAvailability::Absent => unreachable!(),
                    ActorAvailability::Dead => self.advance_dead(actor),
                    ActorAvailability::Petrified => self.advance_petrified(actor),
                    // A new revival starts its recovery task on the next actor visit.
                    ActorAvailability::Active if dead_at_start.contains(actor) => {}
                    ActorAvailability::Active => {
                        let was_knocked_down =
                            matches!(self.runtime[actor].task, ActorTask::Knockdown(_));
                        if let Some((id, transition)) = self.advance_active_actor(actor, items)? {
                            action_advanced = transition == Step::Advance;
                            self.action_pass.transitions.push((id, actor, transition));
                        }
                        if was_knocked_down
                            && matches!(self.runtime[actor].task, ActorTask::Knockdown(_))
                        {
                            knockdown_visits.insert(actor);
                            continue;
                        }
                    }
                }
            }
            if self.summon_entry.active() {
                break;
            }
            self.finish_actor_update(actor, action_advanced)?;
        }
        Ok(knockdown_visits)
    }

    fn finish_actor_update(&mut self, actor: ActorId, action_advanced: bool) -> Result<()> {
        // Position commands and arena correction do not add movement to separation.
        self.runtime[actor].geometry.step = self.actors[actor].movement.forward_step;
        self.constrain_actor(actor, Some(self.runtime[actor].geometry.position));
        self.publish_landing(actor);
        let owner = &mut self.actors[actor];
        finite(owner.position).require("battle movement overflow")?;
        owner.movement.validate()?;
        if self.action_substep.is_none() {
            self.advance_actor_common_after_action(actor, action_advanced)?;
        } else {
            self.advance_enemy_behavior(actor, action_advanced)?;
        }
        Ok(())
    }

    /// Commands and tasks run only for available, unfrozen actors.
    /// Their transition commits after this update's contacts have resolved.
    fn advance_active_actor(
        &mut self,
        actor: ActorId,
        items: &mut dyn Provider,
    ) -> Result<Option<(ActionId, Step)>> {
        self.advance_enemy_victory(actor);
        let already_stopping = self.actors[actor].movement.locomotion == crate::Locomotion::Stop;
        let ordinary_visit = self.action_substep.is_none();
        if ordinary_visit && self.phase() == BattlePhase::Combat && self.actors[actor].hit_stop == 0
        {
            self.advance_enemy_transformation(actor)?;
        }
        let controls = self.runtime[actor].sample;
        let unison = self
            .actor_sequence(actor)
            .is_some_and(|sequence| sequence.unison)
            || self.unison.owns_commands(actor);
        if ordinary_visit && !unison {
            // A profile or direct ailment can also put an actor to sleep.
            if self.actors[actor].conditions.sleeping() {
                self.enter_sleep(actor);
            }
            if self.actors[actor].hit_stop == 0 {
                if matches!(self.runtime[actor].task, ActorTask::EnteringGuard) {
                    self.set_task(actor, ActorTask::None);
                    self.actors[actor].guard.active = true;
                }
                // Physical selection becomes an action on the next available visit.
                if self.actors[actor].control.player() {
                    self.consume_pending_special_guard(actor)?;
                }
            }
            self.sample_ground_stick(actor, controls.stick[0]);
            self.start_pending_item(actor)?;
            let activity = self.activity(actor);
            crate::knockdown::sample_contact_recovery(
                &mut self.actors[actor],
                activity,
                self.prepared.actor_setup[actor].contact_recovery,
                controls.guard.pressed,
                || self.random.next_u16(),
            );
            self.control_actor(controls)?;
            if self.actors[actor].control == Control::Auto
                && matches!(self.activity(actor), Activity::Idle | Activity::Guarding)
                && self.actors[actor].hit_stop == 0
            {
                self.consume_pending_special_guard(actor)?;
            }
            self.advance_ai(actor)?;
        }
        if ordinary_visit && self.advance_enemy_departure(actor)? {
            return Ok(None);
        }
        let player_ground_approach = self.player_ground_approach(actor);
        let task_movement = self.advance_task(controls, items)?;
        let runtime = &self.runtime[actor];
        let owner = &self.actors[actor];
        let (hold_entry, clear_stride) = match runtime.task.action() {
            // The linked opening holds translation and retains the last signed step for body push.
            Some(sequence) => {
                let linked = runtime.combo.normal_links > 0
                    && matches!(
                        sequence.normal,
                        Some(crate::control::NormalState::Attack(_))
                    );
                let entering = if linked {
                    sequence.age == 0
                } else {
                    sequence.at_admission(self.update)
                        && !self.enemy_physical_arte(actor, sequence.action)
                        && !(owner.side == Side::Party && owner.airborne())
                        && matches!(sequence.definition, ActionDefinition::Attack(_))
                };
                let ground_arte =
                    player_ground_approach && sequence.definition.normal_attack().is_none();
                (
                    entering && !ground_arte,
                    entering && !linked && !player_ground_approach,
                )
            }
            None => (false, false),
        };
        if clear_stride {
            self.actors[actor].movement.forward_step = 0.;
        }
        let mut movement_handled = task_movement
            || self.update_control_stop(actor, already_stopping)
            || self.update_guard(actor);
        let facing_ready = self.face_active_action(actor);
        let mut next = None;
        if facing_ready
            && let Some(id) = self.actor_sequence(actor).map(|s| s.id)
            && let Some(transition) = self.visit_sequence(actor, id, Step::Tick, items)?
        {
            // Recovery changes acceleration now; contact ownership commits later.
            let movement = &mut self.actors[actor].movement;
            match transition {
                Step::Recover(_) | Step::Land(_) => movement.restore_gravity(),
                // Completed recovery owns no movement or body-separation step.
                Step::FinishRecovery => {
                    movement.forward_step = 0.;
                    movement_handled = true;
                }
                Step::Advance | Step::Tick => {}
            }
            next = Some((id, transition));
        }
        // Explicit traversal starts moving on its authored tick, including admission.
        // Other attacks retain their entry hold, and other movement gates still apply.
        movement_handled |= hold_entry
            && self
                .actor_sequence(actor)
                .is_none_or(|sequence| sequence.traversal.is_none());
        if self.summon_entry.active() {
            return Ok(next);
        }
        if !movement_handled && facing_ready {
            let activity = self.activity(actor);
            self.actors[actor].integrate_activity(activity);
            if activity == Activity::Idle {
                self.advance_hover(actor, true);
            }
            if let Some((id, remaining)) = self.brake_control(actor) {
                next = Some((id, Step::Land(remaining)));
            }
        }
        // A policy change applies to movement beginning with the next update.
        self.update_enemy_overrides(actor);
        Ok(next)
    }

    /// True if this task already integrated movement or owns a later movement visit.
    fn advance_task(&mut self, controls: ControlInput, items: &mut dyn Provider) -> Result<bool> {
        use ActorTask::{
            Action, AfterHit, Approach, EnteringGuard, Escaping, Hurt, Item, Knockdown, Mobility,
            Paralysis, Recovering, Released, Returning, Sleeping, Stunned, Taunt,
        };
        let actor = controls.actor;
        Ok(match self.runtime[actor].task {
            Approach(_) => self.update_approach(actor)?,
            Returning(state) => self.update_recovery_return(actor, state),
            Hurt { remaining } => self.advance_hurt(controls, remaining)?,
            AfterHit
            | Recovering {
                remaining: 0,
                idle_pose: None,
            } => {
                self.enter_idle(actor);
                false
            }
            Recovering {
                ref mut remaining,
                ref mut idle_pose,
            } => {
                if *remaining != 0 {
                    *remaining -= 1;
                } else if let Some((motion, pose)) = idle_pose.take() {
                    self.request_pose(actor, Some(motion), pose);
                }
                false
            }
            Released => {
                if !self.actors[actor].needs_landing() {
                    let owner = &mut self.actors[actor];
                    owner.movement.direction = owner.facing_direction;
                    owner.movement.forward = 0.;
                    owner.movement.vertical = 0.;
                    owner.movement.acceleration = 0.;
                    self.defer_idle(actor);
                    self.request_common(actor, crate::CommonPose::Idle);
                }
                false
            }
            Paralysis { remaining } => self.advance_paralysis(actor, remaining),
            Sleeping => self.advance_sleep(actor),
            Stunned {
                remaining,
                struggle_ticks,
            } => self.advance_stun(
                actor,
                remaining,
                struggle_ticks,
                controls.horizontal_pressed != 0,
            ),
            Knockdown(_) => true,
            Mobility(_) => self.update_mobility(actor)?,
            Taunt { remaining } => self.advance_taunt(actor, remaining, controls),
            Item(item) => {
                self.advance_item(actor, item, items)?;
                false
            }
            Action(_) | ActorTask::None | EnteringGuard | Escaping => false,
        })
    }

    /// Only same-tick successors enter the contact pass. Recheck the handle
    /// because contacts can interrupt or replace the action.
    fn visit_sequence(
        &mut self,
        actor: ActorId,
        id: ActionId,
        step: Step,
        items: &mut dyn Provider,
    ) -> Result<Option<Step>> {
        let Some(mut sequence) = self.take_sequence(actor, id) else {
            return Ok(None);
        };
        // Only the current actor can submit melee here. Flights and projectiles
        // are visited after every actor, so a failed tick owns the entire tail.
        let pending = self.action_pass.contacts.len();
        let result = self.step_sequence(&mut sequence, step, items);
        if let Ok(Some(next)) = result {
            self.put_sequence(sequence);
            return Ok((next != Step::Tick).then_some(next));
        }
        sequence.retire(self);
        if let Err(error) = result {
            let scope = if step == Step::Tick {
                "battle action"
            } else {
                "battle action transition"
            };
            self.simulation_fault(scope, error)?;
            self.discard_action(&sequence);
            self.action_pass.contacts.truncate(pending);
        }
        Ok(None)
    }

    /// Discard a detached sequence and its gameplay work. Released particles finish independently.
    pub(crate) fn discard_action(&mut self, sequence: &Sequence) {
        let id = sequence.id;
        self.enter_idle(sequence.actor);
        self.weapon_flights.retain(|_, flight| flight.action != id);
        self.discard_projectiles(|p| p.action == id);
        self.cues.push(Cue::Interrupted { action: id });
    }

    pub(crate) fn discard_projectiles(&mut self, discard: impl Fn(&Projectile) -> bool) {
        for (projectile, _) in self.projectiles.extract_if(.., |_, live| discard(live)) {
            self.cues.push(Cue::ProjectileExpired { projectile });
        }
    }

    /// Inspect native state without consuming pending feedback or advancing time.
    pub fn snapshot(&self) -> BattleFrame {
        let mut frame = BattleFrame::published(self);
        frame.sample_scene(self);
        // Only authored attack shots take over the lens and shot identity.
        frame.camera = self
            .enemy_presentation
            .camera()
            .or_else(|| self.summon_entry.camera())
            .or_else(|| self.unison.camera());
        if frame.camera.is_none() {
            if let Some((pose, fov, shot)) = self.attack_camera() {
                frame.camera = Some(pose);
                frame.camera_fov_degrees = Some(fov);
                frame.camera_shot = Some(shot);
            } else {
                frame.camera = self.camera.as_ref().map(|camera| camera.frame());
            }
        }
        for (&action, volley) in &self.volleys {
            if let Some(point) = volley.effect_origin {
                frame.spell_origins.push((action, point));
            }
            for &(index, position) in &volley.effect_positions {
                frame.spell_effect_positions.push((action, index, position));
            }
        }
        // Models, weapons and event overlays are filled after simulation.
        frame.projectiles.reserve(self.projectiles.len());
        for projectile in self.projectiles.values() {
            frame.projectile_shadows.extend(projectile.shadow_frame());
            frame.projectiles.push(projectile.frame.clone());
        }
        frame
    }

    pub(crate) fn start(&mut self, request: ActionRequest) -> Result<()> {
        self.start_actor_command(request).map(|_| ())
    }

    /// The Unison scene has selected and placed this actor. Run its prepared arte
    /// without ordinary TP admission, learning rolls or player action chaining.
    /// Return the action if its selected track can extend the scene.
    pub(crate) fn start_unison_arte(&mut self, request: ActionRequest) -> Result<Option<ActionId>> {
        let (id, track_duration) = self.start_unison_action(request, true)?;
        Ok(track_duration.then_some(id))
    }

    pub(crate) fn start_unison_combination(&mut self, request: ActionRequest) -> Result<ActionId> {
        self.start_unison_action(request, false).map(|(id, _)| id)
    }

    fn start_unison_action(
        &mut self,
        request: ActionRequest,
        arte: bool,
    ) -> Result<(ActionId, bool)> {
        let ActionRequest {
            actor,
            action: command,
            target,
        } = request;
        let owner = self.actor(actor)?;
        let opponent = self.actor(target)?;
        (self.phase() == BattlePhase::Combat
            && owner.side == Side::Party
            && owner.can_perform_unison_arte()
            && opponent.side == Side::Enemy
            && opponent.available())
        .require("invalid Unison arte participants")?;
        let (action, variation) = if arte {
            self.learned_technique(actor, command)
                .is_some_and(|row| row.capabilities.target == crate::TechniqueTarget::Enemy)
                .require("Unison arte is not a learned offensive technique")?;
            let selected = self.elemental_action(actor, command);
            self.record_unison_use(actor, command)?;
            selected
        } else {
            (command, None)
        };
        let mut sequence = self.allocate_sequence(action, actor, target)?;
        sequence.unison = true;
        sequence.combo = None;
        // A lucky alternate can outlast the base placement even when it
        // wins over the automatic elemental change and keeps the base key.
        let track_duration = if let Some(definition) = variation {
            sequence.select_attack_track(definition);
            true
        } else {
            arte && self
                .technique_catalogue_for_action(actor, action)
                .and_then(|id| self.prepared.elemental_base(id))
                .is_some()
        };
        sequence.elemental_change = action != command;
        self.cancel_pending_item(actor);
        self.interrupt_actor(actor);
        self.clear_cast_memory(actor);
        self.clear_matching_technique_command(actor, command);
        self.actors[actor].proficiency = 0;
        if arte {
            self.select_weapon_trail_palette(actor, action);
            self.snapshot_technique_proficiency(actor, action);
        }
        self.actors[actor].set_target(target);
        self.runtime[actor].support_target = actor;
        self.actors[actor].guard.active = false;
        self.actors[actor].attack_power = 100;
        self.prepare_action_body(&sequence);
        Ok((self.start_sequence(sequence), track_duration))
    }

    pub(crate) fn select_weapon_trail_palette(&mut self, actor: ActorId, action: ActionKey) {
        if let Some(technique) = self.prepared.technique(actor, action) {
            if technique.capabilities.spell
                || technique.capabilities.family.is_some()
                || technique.capabilities.regal_family.is_some()
            {
                self.highlighted_weapon_trails.insert(actor);
            } else {
                self.highlighted_weapon_trails.remove(actor);
            }
        } else if self.prepared.actions[action].normal_attack().is_some() {
            self.highlighted_weapon_trails.remove(actor);
        }
    }

    /// Commit an action immediately after its admission check.
    pub(crate) fn start_admitted_action(&mut self, request: ActionRequest) -> Result<()> {
        let finisher = self.attack_finisher(request.actor, request.action);
        self.start_selected_action(request, finisher)
    }

    pub(crate) fn start_selected_action(
        &mut self,
        request: ActionRequest,
        finisher: Option<ActionKey>,
    ) -> Result<()> {
        let ActionRequest {
            actor,
            target,
            action: command,
        } = request;
        if self.action_scene_blocks(actor) {
            self.cues.push(Cue::Rejected {
                actor,
                reason: Rejection::Busy,
            });
            return Ok(());
        }
        let (selected, variation) = match finisher {
            Some(output) => (output, None),
            None => self.elemental_action(actor, command),
        };
        let form_finisher = self.is_form_finisher(actor, selected);
        // Neither a replacement nor a linked follow-up can turn into a learned arte.
        let mut learned = None;
        if finisher.is_some() || form_finisher {
            self.record_technique_use(actor, selected, false);
            if !form_finisher {
                self.used_finishers.insert((actor, selected));
                self.end_overlimit(actor)?;
            }
        } else if matches!(self.prepared.actions[selected], ActionDefinition::Attack(_)) {
            if selected != command {
                learned = self.commit_martial_use(actor, command)?;
            }
            if learned.is_none() {
                learned = self.commit_martial_use(actor, selected)?;
            }
            if learned.is_none() {
                (self.action_quote(actor, command) <= u32::from(self.actors[actor].tp))
                    .require("admitted action exceeds available TP")?;
            }
        }
        let action = learned.unwrap_or(selected);
        let mut sequence = self.allocate_sequence(action, actor, target)?;
        sequence.tp_action = finisher.unwrap_or(command);
        if action == selected
            && let Some(definition) = variation
        {
            sequence.select_attack_track(definition);
        }
        self.select_weapon_trail_palette(actor, action);
        sequence.elemental_change = selected != sequence.tp_action && action == selected;
        sequence.learning = learned.is_some();
        if sequence.learning {
            self.request_timed_hold(crate::casting::LEARNING_HOLD_TICKS, None);
        }
        self.set_task(actor, ActorTask::None);
        self.prepare_action_body(&sequence);
        let owner = &self.actors[actor];
        let technique = self.prepared.technique(actor, action).map(|row| {
            self.ledger.achievements[actor].admit_technique(row.catalogue, owner.control);
            row.capabilities
        });
        if self.record_enemy_action(actor, action)
            || matches!(sequence.definition, ActionDefinition::Attack(_))
                && technique.is_some_and(|row| row.requires_overlimit)
        {
            self.end_overlimit(actor)?;
        }
        self.initialize_normal(&mut sequence);
        let combo = &mut self.runtime[actor].combo;
        if sequence.normal.is_some() && combo.last.is_some() {
            combo.normal_links += 1;
        }
        combo.record(action, technique);
        match &sequence.definition {
            ActionDefinition::LeaveArena => {}
            ActionDefinition::Attack(attack) => {
                self.ledger.achievements[actor].attacked_or_hit = true;
                if sequence.definition.normal_attack().is_some() {
                    self.apply_normal_guard(actor, attack.end_at);
                }
                self.clear_matching_technique_command(actor, command);
                self.snapshot_technique_proficiency(actor, action);
                if let Some(protection) = attack.scene_protection() {
                    self.begin_action_scene(sequence.id, actor, protection);
                }
            }
            ActionDefinition::Casting(_) => {
                self.snapshot_technique_proficiency(actor, action);
                if self.spell_aim(actor, action) == crate::TechniqueTarget::Ally
                    && self.actors[target].side == self.actors[actor].side
                {
                    self.runtime[actor].support_target = target;
                } else if self.actors[actor].side == Side::Party {
                    // A queued offensive spell can become an ally cast. Start
                    // with the caster, even after a previous order healed an ally.
                    self.runtime[actor].support_target = actor;
                }
            }
        }
        self.start_sequence(sequence);
        Ok(())
    }

    fn prepare_action_body(&mut self, sequence: &Sequence) {
        let owner = &mut self.actors[sequence.actor];
        owner.movement.locomotion = crate::Locomotion::Action;
        if matches!(sequence.execution, Execution::Casting(_)) {
            owner.casting_state.power_percent = 100;
        }
    }

    pub(crate) fn start_sequence(&mut self, sequence: Box<Sequence>) -> ActionId {
        let action = sequence.id;
        self.cues.push(Cue::Started {
            actor: sequence.actor,
            definition: Some(sequence.action),
            action,
        });
        self.put_sequence(sequence);
        action
    }

    pub(crate) fn allocate_sequence(
        &mut self,
        definition: ActionKey,
        actor: ActorId,
        target: ActorId,
    ) -> Result<Box<Sequence>> {
        Ok(Box::new(Sequence::new(
            self.allocate_action_id()?,
            definition,
            &self.prepared.actions[definition],
            actor,
            target,
            self.update,
        )))
    }

    pub(crate) fn allocate_action_id(&mut self) -> Result<ActionId> {
        let id = ActionId(self.next_action);
        self.next_action = self
            .next_action
            .checked_add(1)
            .context("battle action handle exhausted")?;
        Ok(id)
    }

    pub(crate) fn actor(&self, id: ActorId) -> Result<&Actor> {
        self.actors
            .get(id.index())
            .context("invalid battle actor handle")
    }

    #[cfg(test)]
    pub(crate) fn special_guard_family_available(&self, actor: ActorId) -> bool {
        self.prepared
            .special_guard(actor)
            .is_some_and(|binding| self.action_family_available(actor, binding))
    }

    pub(crate) fn special_guard_threat_pending(&self, actor: ActorId) -> bool {
        self.runtime
            .get(actor.index())
            .is_some_and(|state| state.special_guard_pending.is_some())
    }

    pub(crate) fn publish_special_guard_threat(
        &mut self,
        caster: ActorId,
        target: ActorId,
        threat: crate::CastingThreat,
    ) {
        let Some(caster_actor) = self.actors.get(caster.index()) else {
            return;
        };
        let Some(target_actor) = self.actors.get(target.index()) else {
            return;
        };
        let Some(technique) = self.learned_guard(target) else {
            return;
        };
        let guard_catalogue = technique.catalogue;
        if caster_actor.side != Side::Enemy
            || target_actor.side != Side::Party
            || !threat.offensive
            || threat.element.is_none()
            || !matches!(
                target_actor.affinity(threat.element),
                crate::Affinity::Normal | crate::Affinity::Weak
            )
            || target_actor.overlimit.is_active()
            || target_actor.control != Control::Auto
            || self.runtime[target].special_guard_pending.is_some()
            || !self
                .prepared
                .meets_activation_requirements(target_actor, technique)
            || !self.technique_enabled(target, technique.action)
        {
            return;
        }
        let can_guard = match self.activity(target) {
            Activity::Idle | Activity::Guarding => true,
            Activity::Action => target_actor.guard.kind == GuardKind::Special,
            Activity::Casting { .. } => self
                .casting_remaining(target)
                .is_some_and(|remaining| remaining > 0),
            _ => false,
        };
        if can_guard {
            self.runtime[target].special_guard_pending = Some(guard_catalogue);
            self.runtime[caster].special_guard_pending = Some(guard_catalogue);
        }
    }

    pub(crate) fn consume_pending_special_guard(&mut self, actor: ActorId) -> Result<bool> {
        let Some(catalogue) = self.runtime[actor].special_guard_pending.take() else {
            return Ok(false);
        };
        let Some(technique) = self
            .learned_guard(actor)
            .filter(|row| row.catalogue == catalogue)
        else {
            return Ok(false);
        };
        self.start_special_guard(actor, technique.action)
    }

    pub(crate) fn start_special_guard(
        &mut self,
        actor: ActorId,
        action: ActionKey,
    ) -> Result<bool> {
        let request = actor.request(action, actor);
        if self.actors[actor].hit_stop != 0 || self.admit_command(request, None, false).is_err() {
            return Ok(false);
        }
        if self.check_command_paralysis(actor).is_some() {
            return Ok(true);
        }
        self.actors[actor].guard.active = false;
        self.actors[actor].guard.recovery = 0;
        self.actors[actor].movement.forward = 0.;
        self.actors[actor].attack_power = 100;
        self.runtime[actor].combo = Default::default();
        self.start_admitted_action(request)?;
        Ok(true)
    }

    pub(crate) fn begin_special_guard(&mut self, actor: ActorId, action: ActionKey) -> Result<()> {
        self.special_guard_learned(actor, action)
            .require("actor has no prepared Special Guard action")?;
        let owner = &mut self.actors[actor];
        owner.guard.active = true;
        owner.guard.kind = GuardKind::Special;
        owner.guard.pressure = 0;
        owner.reaction.direction = owner.movement.direction;
        Ok(())
    }

    pub(crate) fn clear_special_guard(&mut self, actor: ActorId) {
        let guard = &mut self.actors[actor].guard;
        if guard.kind == GuardKind::Special {
            guard.active = false;
            guard.kind = GuardKind::Normal;
            guard.pressure = 0;
        }
    }

    pub(crate) fn clear_special_guard_pending(&mut self, actor: ActorId) {
        if let Some(state) = self.runtime.get_mut(actor.index()) {
            state.special_guard_pending = None;
        }
    }

    pub(crate) fn expire_projectile(&mut self, id: ProjectileId) {
        self.projectiles.remove(&id);
        self.cues.push(Cue::ProjectileExpired { projectile: id });
    }

    pub(crate) fn emit(
        &mut self,
        definition: Arc<ProjectileDefinition>,
        action: ActionId,
        owner: ActorId,
        target: ActorId,
        position: [f32; 3],
    ) -> Result<ProjectileId> {
        self.emit_at(
            definition,
            action,
            owner,
            target,
            position,
            self.actor(owner)?.heading,
        )
    }

    pub(crate) fn emit_at(
        &mut self,
        definition: Arc<ProjectileDefinition>,
        action: ActionId,
        owner: ActorId,
        target: ActorId,
        position: [f32; 3],
        launch: impl Into<crate::projectile::Launch>,
    ) -> Result<ProjectileId> {
        let crate::projectile::Launch {
            heading,
            element,
            velocity,
            aim,
            world_direction,
        } = launch.into();
        let position = match definition.motion.origin {
            crate::ProjectileOrigin::ActorFloor => [position[0], 0., position[2]],
            crate::ProjectileOrigin::TargetFloor => {
                let target = self.actor(target)?.position;
                [target[0], 0., target[2]]
            }
            _ => position,
        };
        let deferred = self.action_pass.defer_projectile_anchors
            && (matches!(definition.motion.origin, crate::ProjectileOrigin::Bone(_))
                || definition.motion.bone_direction.is_some());
        let (position, direction) = if deferred {
            (position, None)
        } else {
            self.projectile_launch_anchors(&definition.motion, owner, position)?
        };
        (finite(position) && heading.is_finite() && aim.is_none_or(finite))
            .require("invalid projectile emission transform")?;
        let id = ProjectileId(self.next_projectile);
        self.next_projectile = self
            .next_projectile
            .checked_add(1)
            .context("battle projectile handle exhausted")?;
        let frame = ProjectileFrame::new(id, owner, target, position, heading);
        let mut projectile = Projectile::new(definition, action, frame, self.actors.len());
        projectile.element = element;
        projectile.pending_launch = deferred;
        if let Some(velocity) = velocity {
            projectile.velocity = velocity;
        }
        projectile.attack_power = self.actor(owner)?.attack_power;
        projectile.target_point = match aim {
            Some(point) => point,
            None => {
                self.runtime
                    .get(target.index())
                    .context("missing projectile target")?
                    .geometry
                    .center
            }
        };
        #[cfg(any(test, feature = "test-support"))]
        let input_key = crate::random_inputs::Key {
            clock: self.ledger.elapsed_ticks,
            owner,
            target,
            action: action.0,
            contact: crate::random_inputs::Contact::Projectile(id.0),
        };
        let draw = |axis, amplitude| {
            #[cfg(any(test, feature = "test-support"))]
            if let Some(inputs) = &mut self.random_inputs {
                return inputs.velocity(input_key, axis, amplitude);
            }
            #[cfg(not(any(test, feature = "test-support")))]
            let _ = (axis, amplitude);
            Ok(self.random.next_u16())
        };
        if let Some(birth) =
            projectile.initialize(&mut self.pending_cues, draw, world_direction.or(direction))?
        {
            self.pending_cues.push(Cue::InitializedEffect(birth));
        }
        self.projectiles.insert(id, projectile);
        Ok(id)
    }

    fn projectile_launch_anchors(
        &self,
        motion: &crate::ProjectileMotion,
        owner: ActorId,
        position: [f32; 3],
    ) -> Result<([f32; 3], Option<[f32; 3]>)> {
        let anchor = |bone| -> Result<[f32; 3]> {
            let models = self.models.require("projectile launch has no models")?;
            let model = models
                .definition(owner)
                .context("projectile launch has no body")?;
            models.anchor(owner, model.body_anchor(u16::from(bone)))
        };
        let position = match motion.origin {
            crate::ProjectileOrigin::Bone(bone) => anchor(bone)?,
            _ => position,
        };
        let direction = motion
            .bone_direction
            .map(|direction| -> Result<[f32; 3]> {
                let from = anchor(direction.from)?;
                let to = anchor(direction.to)?;
                let delta = std::array::from_fn(|axis| to[axis] - from[axis]);
                let length = crate::distance::length(delta);
                positive(length).require("invalid projectile launch anchors")?;
                Ok(delta.map(|value| value / length))
            })
            .transpose()?;
        Ok((position, direction))
    }

    pub(crate) fn recover(&mut self, id: ActorId, percent: i16, lucky: bool) -> Result<()> {
        let actor = self.actor(id)?;
        if actor.hp <= 0 && !actor.available() {
            return Ok(());
        }
        self.recover_vitals(id, percent, lucky, true)
    }

    pub(crate) fn recover_vitals(
        &mut self,
        id: ActorId,
        percent: i16,
        lucky: bool,
        floating: bool,
    ) -> Result<()> {
        let actor = self.actor(id)?;
        let (lucky, luck) = (
            lucky && actor.has_ex(Ex::LuckyRecovery),
            actor.equipment.luck,
        );
        let mut value = i32::from(percent.max(0));
        if lucky && self.random.next_u16() % 100 < luck / 20 + 5 {
            value += value / 2;
        }
        let actor = &mut self.actors[id];
        self.cues
            .push(actor.recover_percent(id, RecoveryKind::Hp, value, floating));
        Ok(())
    }
}

#[cfg(test)]
mod melee_tests;

#[cfg(test)]
mod spell_tests;
