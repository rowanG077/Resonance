//! Prepared attacks run resolved events on the actor's gameplay clock.
use crate::WeaponSlot;
use crate::action::Sequence;
use crate::{
    ActionExecution, ActionId, Battle, Cue, MeleeDefinition, MotionBinding, Sound, VoicePriority,
    WeaponFlightDefinition,
};
#[cfg(test)]
use crate::{ResourceId, TechniqueId};
use anyhow::{Context, Result, ensure};
use resonance_content::battle_martial::StealBonusOdds;
use std::{num::NonZeroU16, sync::Arc};

mod hammer;
mod shot;
pub use hammer::{HammerProjectile, HammerRing};
pub use shot::{ProjectileScatter, ProjectileShot};

const ATTACK_BRAKING: f32 = 0.4125;

#[derive(Debug, Clone, Copy)]
pub struct AttackPose {
    pub motion: MotionBinding,
    pub start: f32,
    pub end: Option<f32>,
    pub repeat: bool,
    pub rate: f32,
    pub blend: u8,
}

impl AttackPose {
    pub(crate) fn playback(self) -> crate::Pose {
        crate::Pose {
            frame: self.start,
            end: self.end,
            repeat: self.repeat,
            rate: self.rate,
            blend: self.blend,
            ..Default::default()
        }
    }

    pub(crate) fn play(self, battle: &mut Battle, index: usize) {
        battle.request_pose(
            crate::ActorId(index as u8),
            Some(self.motion),
            self.playback(),
        );
    }
}

impl AttackEvent {
    pub fn sound(sound: Option<Sound>) -> Self {
        Self::Sound { sound, priority: 1 }
    }

    /// Only a connected melee hit supplies a victim for a contact-floor launch.
    pub fn projectile(definition: Arc<crate::ProjectileDefinition>) -> Self {
        if definition.motion.origin == crate::ProjectileOrigin::ContactFloor {
            Self::ContactBurst {
                definition,
                appearance: None,
            }
        } else {
            Self::Projectile(definition)
        }
    }

    fn has_pending_contact(&self, battle: &Battle, sequence: &Sequence) -> bool {
        match self {
            // ContinueContact shares the active window's struck list.
            Self::Contact { .. } | Self::Throw(_) => true,
            Self::Projectile(definition) | Self::ProjectileAt { definition, .. } => {
                definition.contact.is_some()
            }
            Self::ProjectileShot(shot) => shot.definition.contact.is_some(),
            Self::ContactBurst { definition, .. } => {
                sequence.contact_target == Some(sequence.target) && definition.contact.is_some()
            }
            Self::CycloneContact { definition, .. } => {
                sequence
                    .cyclone_target
                    .is_some_and(|(target, _)| target == sequence.target)
                    && definition.contact.is_some()
            }
            // Test eligibility only. The bonus roll stays on the release tick.
            Self::StealBonus { odds, projectile } => {
                projectile.contact.is_some()
                    && odds.base_percent != 0
                    && battle.action_uses(sequence) >= odds.minimum_uses
            }
            // Variant selection stays on the release tick.
            Self::HammerProjectile(hammer) => {
                hammer.projectiles().any(|shot| shot.contact.is_some())
            }
            _ => false,
        }
    }

    /// Events after a terminal landing keep their own times during the wait and settle.
    pub fn runs_during_landing(&self) -> bool {
        matches!(
            self,
            Self::Sound { .. }
                | Self::CameraShot(_)
                | Self::Cutin { .. }
                | Self::PassThrough { enabled: false, .. }
                | Self::ReactionArmor(0)
        )
    }

    fn run_timed(
        &self,
        battle: &mut Battle,
        sequence: &mut Sequence,
        action: ActionId,
        cues: &mut Vec<Cue>,
    ) {
        let actor = sequence.actor;
        match *self {
            Self::CameraShot(ref shot) => sequence.start_camera_shot(battle, shot),
            Self::Sound {
                sound: Some(sound),
                priority,
            } => cues.push(Cue::Sound {
                actor,
                sound,
                position: battle.actors[actor.index()].position,
                priority,
            }),
            Self::Cutin {
                scene,
                image,
                duration,
                hold_ticks,
            } => {
                battle.request_timed_hold(hold_ticks, None);
                cues.push(Cue::Cutin {
                    action,
                    scene,
                    image,
                    duration,
                });
            }
            Self::PassThrough { enabled, duration } => {
                let runtime = &mut battle.runtime[actor.index()];
                runtime.body_bypass = enabled;
                runtime.body_bypass_ticks = if enabled { duration } else { 0 };
            }
            Self::ReactionArmor(0) => {
                let protection = &mut battle.actors[actor.index()].reaction.protection;
                if protection.mode == crate::ProtectionMode::Armor {
                    *protection = Default::default();
                }
            }
            _ => {}
        }
    }
}

#[derive(Debug, Clone)]
pub enum AttackEvent {
    /// Emission has its own clock, but interruption cancels its pending births.
    ActionEffect {
        appearance: crate::EffectAppearance,
        origin: AttackOrigin,
    },
    /// Action-owned emission initialized before this update's particle visit.
    InitializedActionEffect {
        appearance: crate::EffectAppearance,
        origin: AttackOrigin,
    },
    /// Hold ordinary scene effects while the action schedule continues.
    HoldEffects(u16),
    /// Gameplay waits while the acting model keeps animating.
    BattlePause(u16),
    /// Initialize at creation before the ordinary effect update.
    InitializedEffect {
        appearance: crate::EffectAppearance,
        origin: AttackOrigin,
    },
    UnisonFeedback {
        duration: u16,
        limit: u8,
    },
    StageTint(crate::StageTint),
    SceneCamera(crate::SpellCamera),
    CameraShot(Arc<resonance_content::battle_normal::CameraShot>),
    CameraDistance {
        distance: f32,
        duration: u16,
        focus_offset: Option<[f32; 3]>,
    },
    Cutin {
        scene: crate::ArteScene,
        image: u8,
        duration: u16,
        hold_ticks: u16,
    },
    TemporaryWeapons(Vec<Arc<crate::WeaponDefinition>>),
    RestoreWeapons,
    Contact {
        definition: Arc<MeleeDefinition>,
        /// Number of active gameplay updates, including this event's update.
        duration: u16,
    },
    /// Change an active contact's definition and expiry while retaining its victims.
    ContinueContact {
        definition: Arc<MeleeDefinition>,
        duration: u16,
    },
    Throw(Arc<WeaponFlightDefinition>),
    Projectile(Arc<crate::ProjectileDefinition>),
    GroundProjectiles {
        definitions: [Arc<crate::ProjectileDefinition>; 2],
        retreat: f32,
    },
    HammerProjectile(Arc<HammerProjectile>),
    ProjectileShot(Arc<ProjectileShot>),
    /// Release independently of this attack; an occupied slot consumes the event silently.
    ReleaseSpell {
        definition: Arc<crate::PreparedSpell>,
        aim: crate::TechniqueTarget,
        slot: crate::SpellSlot,
        effect: Option<crate::EffectAppearance>,
        tint: crate::effect::EffectTint,
        sound: Option<Sound>,
    },
    ProjectileAt {
        definition: Arc<crate::ProjectileDefinition>,
        origin: AttackOrigin,
        heading: Option<f32>,
        height: Option<f32>,
    },
    /// Fire inward from a randomly selected point on a ring around the live target.
    ProjectileRing {
        definition: Arc<crate::ProjectileDefinition>,
        radius: f32,
        directions: u16,
    },
    /// Choose one appearance and release on a world-space grid around the actor.
    ScatteredProjectile {
        choices: Arc<[Arc<crate::ProjectileDefinition>]>,
        offset: [f32; 3],
        step: [f32; 3],
        range: u16,
    },
    /// Burst once at the last melee victim's current ground position; misses do nothing.
    ContactBurst {
        definition: Arc<crate::ProjectileDefinition>,
        appearance: Option<crate::EffectAppearance>,
    },
    EffectAt {
        appearance: crate::EffectAppearance,
        origin: AttackOrigin,
        heading: Option<f32>,
        /// None adopts the actor's effect scale.
        scale: Option<f32>,
        follow: bool,
    },
    /// Postpone the first follow-up for an actor below the specified proficiency.
    DelayChainBelowProficiency {
        minimum: u8,
        ticks: u16,
    },
    StealBonus {
        odds: StealBonusOdds,
        projectile: Arc<crate::ProjectileDefinition>,
    },
    UseItem(u16),
    Steal(Arc<StealDefinition>),
    Seal(crate::SealDefinition),
    RecoveryDown {
        color: [u8; 3],
        duration: resonance_content::battle_conditions::Duration,
    },
    MarkCycloneTarget(crate::EffectAppearance),
    CycloneContact {
        definition: Arc<crate::ProjectileDefinition>,
        appearance: crate::EffectAppearance,
        capture: Option<resonance_content::battle_martial::CycloneCapture>,
    },
    Drain {
        kind: crate::RecoveryKind,
        percent: u8,
        ex_bonus: u16,
    },
    HealOtherAllies {
        radius: f32,
        percent: u8,
        tint: Option<[u8; 3]>,
    },
    Notice {
        duration: u16,
    },
    EffectNotice {
        text: String,
        duration: u16,
    },
    Trail {
        slot: WeaponSlot,
        duration: crate::WeaponTrailDuration,
    },
    Voice {
        sound: Sound,
        priority: crate::VoicePriority,
    },
    WeightedVoice {
        choice: resonance_content::battle_voice::Choice,
        priority: crate::VoicePriority,
    },
    VoiceChoice {
        options: Arc<[Sound]>,
        elemental_change: Option<bool>,
        short_if_delayed: Option<Sound>,
    },
    Sound {
        sound: Option<Sound>,
        priority: u8,
    },
    Move {
        forward: Option<f32>,
        vertical: Option<f32>,
    },
    Acceleration(f32),
    Gravity(f32),
    Braking(f32),
    Turn(f32),
    TurnMotion(f32),
    FaceTarget,
    TraverseTarget {
        duration: u16,
        clearance: f32,
        /// Maximum planar travel, including the clearance beyond the target.
        max_distance: f32,
    },
    SetPosition([f32; 3]),
    PositionFromTarget {
        height: f32,
        retreat: f32,
    },
    OffsetPosition {
        height: f32,
        retreat: f32,
    },
    SecondaryWind {
        enabled: bool,
        duration: u16,
    },
    PrimaryWeapons(bool),
    Tint([u8; 3]),
    /// Defeat the owner without damage; released projectiles remain independent.
    Defeat {
        rewards: bool,
    },
    PassThrough {
        enabled: bool,
        /// Zero lasts until the action ends; otherwise shared actor updates count down.
        duration: u8,
    },
    SpecialGuard,
    HealSelf(u8),
    Armor(u8),
    ReactionArmor(u16),
    TransitionProtection(u16),
    /// Entry metadata; admission owns the reservation before any event executes.
    ActionScene {
        party_protection: u16,
    },
    StatUp {
        condition: crate::conditions::Condition,
        amount: i16,
    },
    AfflictOpponents {
        groups: Vec<Vec<crate::conditions::Condition>>,
        value: i8,
        dispel: bool,
    },
    Stun,
    /// Pause event timing until melee contact, without extending a missed action.
    WaitForHit {
        deadline: u16,
        recovery: Option<AttackPose>,
    },
    WaitForEffectiveHit {
        deadline: u16,
    },
    ReleaseCaptured {
        hitstun: u16,
    },
    CapturedVisibility(bool),
    CapturedForward(f32),
    CapturedVertical(f32),
    /// Keep the link window relative to the end of the landing tail.
    WaitForLandingChain {
        settle: u16,
    },
    /// Wait for the ground. Timed commands after a terminal landing run independently.
    Land {
        pose: Option<AttackPose>,
        effect: Option<crate::EffectAppearance>,
        /// Terminal landing tail; its deadline uses the existing action age.
        settle: Option<u16>,
        /// Pose selected at the terminal settling deadline.
        recovery_pose: Option<AttackPose>,
    },
    Pose(AttackPose),
    PartialPose {
        pose: AttackPose,
        bones: Vec<u16>,
    },
    PoseKeepingParts(AttackPose),
    AnimationRate(f32),
    CarriedPose {
        slot: WeaponSlot,
        clip: u16,
        rate: f32,
        repeat: bool,
    },
    WeaponVisibility(Vec<(Option<WeaponSlot>, bool)>),
    ActionWeaponVisibility(Vec<(Option<WeaponSlot>, bool)>),
    Effect {
        appearance: crate::EffectAppearance,
        tints: [crate::effect::EffectTint; 10],
        /// Attach to the body center instead of the actor root.
        centered: bool,
    },
}

/// Resolve the live participant or target transform at the event's gameplay age.
#[derive(Debug, Clone, Copy)]
pub enum AttackOrigin {
    World([f32; 3]),
    ActorRoot,
    ActorAim,
    TargetRoot,
    TargetAim,
    TargetAimHeight { minimum_height: f32 },
    TargetRootOffset { offset: [f32; 3], rotated: bool },
    TargetAimOffset { offset: [f32; 3], rotated: bool },
    WorldOffset { offset: [f32; 3], rotated: bool },
    Bone(crate::MeleeAnchor),
}

impl AttackOrigin {
    fn effect_cue(self, request: crate::EffectRequest, initialized: bool) -> Cue {
        match self {
            Self::Bone(anchor) => Cue::BoneEffect {
                request,
                anchor,
                initialized,
            },
            _ if initialized => Cue::InitializedEffect(request),
            _ => Cue::Effect(request),
        }
    }

    fn resolve(
        self,
        battle: &Battle,
        actor: crate::ActorId,
        target: crate::ActorId,
    ) -> Result<([f32; 3], Option<crate::EffectFollow>)> {
        Ok(match self {
            Self::World(position) => (position, None),
            Self::ActorRoot => (
                battle.actor(actor)?.position,
                Some(crate::EffectFollow::Actor(actor)),
            ),
            Self::ActorAim => (
                battle.actor(actor)?.effect_origin(),
                Some(crate::EffectFollow::Center(actor)),
            ),
            Self::TargetRoot => (
                battle.actor(target)?.position,
                Some(crate::EffectFollow::Actor(target)),
            ),
            Self::TargetAim => (
                battle.actor(target)?.effect_origin(),
                Some(crate::EffectFollow::Center(target)),
            ),
            Self::TargetAimHeight { minimum_height } => {
                let mut position = battle.actor(target)?.effect_origin();
                position[1] = position[1].max(minimum_height);
                (position, None)
            }
            Self::TargetRootOffset { offset, rotated }
            | Self::TargetAimOffset { offset, rotated }
            | Self::WorldOffset { offset, rotated } => {
                let base = match self {
                    Self::TargetRootOffset { .. } => battle.actor(target)?.position,
                    Self::TargetAimOffset { .. } => battle.actor(target)?.effect_origin(),
                    _ => [0.; 3],
                };
                let offset = if rotated {
                    crate::geometry::rotate(offset, battle.actor(actor)?.heading)
                } else {
                    offset
                };
                (std::array::from_fn(|axis| base[axis] + offset[axis]), None)
            }
            Self::Bone(anchor) => (
                battle
                    .models
                    .as_ref()
                    .context("action effect has no model")?
                    .anchor(actor, anchor)?,
                None,
            ),
        })
    }
}

#[derive(Debug, Clone)]
pub struct StealDefinition {
    pub gald: bool,
    pub luck_divisor: NonZeroU16,
    pub success: Arc<crate::ActionDefinition>,
    pub success_voice: Option<Sound>,
    pub failure_voice: Option<Sound>,
}

#[derive(Debug, Clone, Copy)]
pub enum EntryCondition {
    Airborne,
    Lucky {
        minimum_uses: u16,
        luck_divisor: NonZeroU16,
    },
}

/// Replace the primary track once at action entry if the condition holds.
#[derive(Debug, Clone)]
pub struct AttackEntry {
    pub condition: EntryCondition,
    pub alternate: Arc<crate::ActionDefinition>,
}

impl AttackEntry {
    /// Only a lucky alternate can take precedence over an elemental substitution.
    pub(crate) fn roll_lucky(&self, uses: u16, luck: u16, random: &mut crate::Random) -> bool {
        matches!(self.condition, EntryCondition::Lucky { minimum_uses, luck_divisor }
            if roll_lucky_alternate(uses, minimum_uses, luck, luck_divisor, random))
    }
}

#[derive(Debug, Clone)]
pub struct PreparedAttack {
    /// Resolve once before the first combo input.
    pub entry: Option<AttackEntry>,
    /// Completing a pose blend lets an active contact hit the same target again.
    pub rearm_on_blend: bool,
    pub contact_recovery: Option<crate::ContactRecovery>,
    /// Technique chaining opens at this age; ordinary combos come from the controller.
    pub chain_at: Option<u16>,
    pub chain_retry_at: Option<u16>,
    /// Last gameplay age for a player to request a follow-up. Omission uses the attack end.
    pub combo_input_until: Option<u16>,
    /// Gameplay age at which recovery may begin, after the last event.
    pub end_at: u16,
    /// None keeps the actor's current pose.
    pub opening: Option<AttackPose>,
    /// Played when ordinary recovery starts after the final combo decision.
    pub recovery_pose: Option<AttackPose>,
    /// Ordered by gameplay age. Hit-stop pauses the clock; animation does not.
    pub events: Vec<(u16, AttackEvent)>,
    pub recovery: u16,
}

impl PreparedAttack {
    // Admission precedes payment and the entry roll. Both variants must reserve
    // the same scene, so looking at the first track consumes no random draws.
    pub(crate) fn scene_protection(&self) -> Option<u16> {
        self.events.iter().find_map(|(_, event)| match event {
            AttackEvent::ActionScene { party_protection } => Some(*party_protection),
            _ => None,
        })
    }

    /// An attack with no events or recovery delay; callers supply its gameplay duration.
    pub fn new(end_at: u16) -> Self {
        Self {
            entry: None,
            rearm_on_blend: true,
            contact_recovery: None,
            chain_at: None,
            chain_retry_at: None,
            combo_input_until: None,
            end_at,
            opening: None,
            recovery_pose: None,
            events: Vec::new(),
            recovery: 0,
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if let Some(entry) = &self.entry {
            let ActionExecution::Attack(alternate) = &entry.alternate.execution else {
                anyhow::bail!("attack choice requires attacks");
            };
            ensure!(alternate.entry.is_none(), "nested attack choice");
            alternate.validate()?;
            ensure!(
                self.scene_protection() == alternate.scene_protection(),
                "attack choices must agree on scene protection"
            );
        }
        if let Some(recovery) = self.contact_recovery {
            recovery.validate()?;
        }
        ensure!(
            self.events.windows(2).all(|pair| pair[0].0 <= pair[1].0),
            "unordered attack events"
        );
        ensure!(
            self.chain_at.is_none_or(|at| at <= self.end_at),
            "attack chain opens after recovery"
        );
        ensure!(
            self.chain_retry_at.is_none_or(
                |retry| self.chain_at.is_some_and(|at| retry >= at) && retry <= self.end_at
            ),
            "attack combo retry is outside its chaining timeline"
        );
        ensure!(
            self.combo_input_until
                .is_none_or(|until| self.chain_at.is_some() && until <= self.end_at),
            "attack combo input deadline is outside its chaining timeline"
        );
        let mut contact_end = None;
        for (index, (at, event)) in self.events.iter().enumerate() {
            match event {
                AttackEvent::Contact {
                    definition,
                    duration,
                }
                | AttackEvent::ContinueContact {
                    definition,
                    duration,
                } => {
                    definition.validate()?;
                    ensure!(*duration > 0, "empty melee window");
                    if matches!(event, AttackEvent::ContinueContact { .. }) {
                        ensure!(
                            contact_end.is_some_and(|end| u32::from(*at) < end),
                            "contact continuation has no active window"
                        );
                    } else {
                        ensure!(
                            contact_end.is_none_or(|end| u32::from(*at) >= end),
                            "overlapping attack contacts"
                        );
                    }
                    contact_end = Some(u32::from(*at) + u32::from(*duration));
                }
                AttackEvent::WaitForHit { deadline, .. }
                | AttackEvent::WaitForEffectiveHit { deadline } => ensure!(
                    *at <= *deadline && *deadline <= self.end_at,
                    "contact wait deadline outside attack"
                ),
                AttackEvent::Land {
                    settle: Some(_), ..
                } => {
                    ensure!(
                        self.events[index + 1..]
                            .iter()
                            .all(|(_, event)| event.runs_during_landing()),
                        "settling landing only permits sounds, cut-ins, camera shots, collision and armor cleanup afterward"
                    );
                }
                AttackEvent::Move {
                    forward, vertical, ..
                } => ensure!(
                    forward.is_none_or(f32::is_finite) && vertical.is_none_or(f32::is_finite),
                    "invalid attack movement"
                ),
                AttackEvent::Steal(recipe) => {
                    let ActionExecution::Attack(success) = &recipe.success.execution else {
                        anyhow::bail!("steal success requires an attack");
                    };
                    ensure!(
                        success.entry.is_none()
                            && success.events.iter().all(|(age, event)| *age >= *at
                                && !matches!(
                                    event,
                                    AttackEvent::Steal(_) | AttackEvent::ActionScene { .. }
                                )),
                        "invalid steal success continuation"
                    );
                    success.validate()?;
                }
                AttackEvent::StealBonus { odds, projectile } => {
                    ensure!(odds.base_percent <= 100, "invalid steal bonus chance");
                    projectile.validate_independent_launch()?;
                }
                AttackEvent::ContactBurst { definition, .. } => definition.validate()?,
                AttackEvent::Projectile(projectile)
                | AttackEvent::CycloneContact {
                    definition: projectile,
                    ..
                } => projectile.validate_independent_launch()?,
                AttackEvent::GroundProjectiles {
                    definitions,
                    retreat,
                } => {
                    ensure!(
                        retreat.is_finite() && *retreat >= 0.,
                        "invalid ground projectile retreat"
                    );
                    for definition in definitions {
                        definition.validate_independent_launch()?;
                    }
                }
                AttackEvent::ReleaseSpell { definition, .. } => definition.validate()?,
                AttackEvent::HammerProjectile(definition) => definition.validate()?,
                AttackEvent::ProjectileShot(definition) => definition.validate()?,
                AttackEvent::Seal(definition) => definition.validate()?,
                AttackEvent::Drain { percent, .. } => ensure!(
                    (1..=100).contains(percent),
                    "invalid contact drain percentage"
                ),
                AttackEvent::HealSelf(percent) => ensure!(
                    (1..=100).contains(percent),
                    "invalid self healing percentage"
                ),
                AttackEvent::StatUp { condition, amount } => ensure!(
                    *amount >= 0
                        && matches!(
                            condition,
                            crate::conditions::Condition::AttackUp
                                | crate::conditions::Condition::DefenseUp
                        ),
                    "unsupported action stat increase"
                ),
                AttackEvent::AfflictOpponents { groups, .. } => ensure!(
                    !groups.is_empty() && groups.iter().all(|group| !group.is_empty()),
                    "empty opponent affliction choices"
                ),
                AttackEvent::ProjectileAt {
                    definition,
                    heading,
                    height,
                    ..
                } => {
                    definition.validate_independent_launch()?;
                    ensure!(
                        heading.is_none_or(f32::is_finite) && height.is_none_or(f32::is_finite),
                        "invalid targeted projectile transform"
                    );
                }
                AttackEvent::ProjectileRing {
                    definition,
                    radius,
                    directions,
                } => {
                    definition.validate_independent_launch()?;
                    ensure!(
                        radius.is_finite() && *radius > 0. && *directions > 0,
                        "invalid projectile ring"
                    );
                }
                AttackEvent::ScatteredProjectile {
                    choices,
                    offset,
                    step,
                    range,
                } => {
                    ensure!(
                        !choices.is_empty()
                            && *range > 0
                            && offset.iter().chain(step).all(|value| value.is_finite()),
                        "invalid projectile scatter"
                    );
                    for definition in choices.iter() {
                        definition.validate_independent_launch()?;
                    }
                }
                AttackEvent::EffectAt { heading, scale, .. } => {
                    ensure!(
                        heading.is_none_or(f32::is_finite)
                            && scale.is_none_or(|v| v.is_finite() && v > 0.),
                        "invalid targeted effect transform"
                    );
                }
                AttackEvent::Acceleration(value)
                | AttackEvent::Gravity(value)
                | AttackEvent::Turn(value)
                | AttackEvent::TurnMotion(value)
                | AttackEvent::CapturedForward(value)
                | AttackEvent::CapturedVertical(value) => {
                    ensure!(value.is_finite(), "invalid attack acceleration")
                }
                AttackEvent::SetPosition(value) => {
                    ensure!(
                        value.iter().all(|v| v.is_finite()),
                        "invalid action position"
                    )
                }
                AttackEvent::TraverseTarget {
                    duration,
                    clearance,
                    max_distance,
                } => ensure!(
                    *duration > 0
                        && clearance.is_finite()
                        && *clearance > 0.
                        && max_distance.is_finite()
                        && *max_distance > 0.,
                    "invalid target traversal"
                ),
                AttackEvent::PositionFromTarget { height, retreat }
                | AttackEvent::OffsetPosition { height, retreat } => ensure!(
                    height.is_finite() && retreat.is_finite(),
                    "invalid action position offset"
                ),
                AttackEvent::Braking(value) => {
                    ensure!(value.is_finite() && *value >= 0., "invalid attack braking")
                }
                AttackEvent::Throw(definition) => definition.validate()?,
                AttackEvent::CarriedPose { rate, .. } => ensure!(
                    rate.is_finite() && (0.01..=4.).contains(rate),
                    "invalid carried animation rate"
                ),
                AttackEvent::TransitionProtection(duration) => {
                    ensure!(*duration > 0, "empty transition protection")
                }
                AttackEvent::ActionScene { party_protection } => ensure!(
                    *at == 0
                        && *party_protection > 0
                        && self
                            .events
                            .iter()
                            .filter(|(_, event)| matches!(event, AttackEvent::ActionScene { .. }))
                            .count()
                            == 1,
                    "invalid action scene entry"
                ),
                AttackEvent::HealOtherAllies {
                    radius, percent, ..
                } => ensure!(
                    radius.is_finite() && *radius > 0. && (1..=100).contains(percent),
                    "invalid nearby ally recovery"
                ),
                AttackEvent::AnimationRate(rate) => ensure!(
                    resonance_content::battle_action::valid_animation_rate(*rate),
                    "invalid attack animation rate {rate}"
                ),
                AttackEvent::WeightedVoice { choice, .. } => choice.validate()?,
                AttackEvent::VoiceChoice { options, .. } => {
                    ensure!(!options.is_empty(), "attack voice has no options")
                }
                AttackEvent::UseItem(_)
                | AttackEvent::Voice { .. }
                | AttackEvent::DelayChainBelowProficiency { .. }
                | AttackEvent::FaceTarget
                | AttackEvent::Notice { .. }
                | AttackEvent::EffectNotice { .. }
                | AttackEvent::Trail { .. }
                | AttackEvent::Pose(_)
                | AttackEvent::PartialPose { .. }
                | AttackEvent::PoseKeepingParts(_)
                | AttackEvent::WeaponVisibility(_)
                | AttackEvent::ActionWeaponVisibility(_)
                | AttackEvent::PrimaryWeapons(_)
                | AttackEvent::Tint(_)
                | AttackEvent::RecoveryDown { .. }
                | AttackEvent::MarkCycloneTarget(_)
                | AttackEvent::Defeat { .. }
                | AttackEvent::Stun
                | AttackEvent::PassThrough { .. }
                | AttackEvent::SpecialGuard
                | AttackEvent::Armor(_)
                | AttackEvent::ReactionArmor(_)
                | AttackEvent::ReleaseCaptured { .. }
                | AttackEvent::CapturedVisibility(_)
                | AttackEvent::SecondaryWind { .. }
                | AttackEvent::WaitForLandingChain { .. }
                | AttackEvent::Land { .. }
                | AttackEvent::Sound { .. }
                | AttackEvent::Effect { .. }
                | AttackEvent::ActionEffect { .. }
                | AttackEvent::InitializedActionEffect { .. }
                | AttackEvent::InitializedEffect { .. } => {}
                AttackEvent::HoldEffects(duration) => ensure!(*duration != 0, "empty effect hold"),
                AttackEvent::BattlePause(duration) => ensure!(*duration != 0, "empty battle pause"),
                AttackEvent::UnisonFeedback { .. } => {}
                AttackEvent::CameraShot(shot) => {
                    shot.validate()?;
                    shot.validate_end(*at, self.end_at)?;
                }
                AttackEvent::CameraDistance {
                    distance,
                    duration,
                    focus_offset,
                } => ensure!(
                    distance.is_finite()
                        && *distance > 0.
                        && *duration != 0
                        && focus_offset.is_none_or(|point| point.into_iter().all(f32::is_finite)),
                    "invalid attack camera shot"
                ),
                AttackEvent::StageTint(_)
                | AttackEvent::SceneCamera(_)
                | AttackEvent::Cutin { .. }
                | AttackEvent::TemporaryWeapons(_)
                | AttackEvent::RestoreWeapons => {}
            }
        }
        Ok(())
    }
}

fn steal_roll(luck: u16, divisor: NonZeroU16, random: &mut crate::Random) -> u16 {
    (random.next_u16() % 100).saturating_sub(luck / divisor)
}

fn steal_bonus_count(
    odds: StealBonusOdds,
    uses: u16,
    luck: u16,
    random: &mut crate::Random,
) -> u16 {
    // Paid attempts consume this draw before the use threshold is checked.
    let chance = steal_roll(luck, odds.luck_divisor, random);
    if uses >= odds.minimum_uses && chance < u16::from(odds.base_percent) {
        random.next_u16() % u16::from(odds.max_count.get()) + 1
    } else {
        0
    }
}

fn roll_lucky_alternate(
    uses: u16,
    minimum_uses: u16,
    luck: u16,
    divisor: NonZeroU16,
    random: &mut crate::Random,
) -> bool {
    uses >= minimum_uses && random.next_u16() % 100 < luck / divisor
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum AttackRun {
    Starting,
    /// Hit-stop or learning delayed playback after the entry choice.
    WaitingToStart,
    Active {
        next_event: usize,
        delay: u32,
    },
    Settling {
        recover_at: u32,
    },
}

impl Battle {
    fn action_uses(&self, sequence: &Sequence) -> u16 {
        self.technique_catalogue_for_action(sequence.actor, sequence.action)
            .and_then(|catalogue| self.technique_uses(sequence.actor, catalogue))
            .unwrap_or(0)
    }

    /// Keep a combo through gaps between authored hits, never through the outro.
    /// A final swing may already be submitted when the victim takes its turn.
    pub(crate) fn pending_mystic_combo(
        &self,
        victim: crate::ActorId,
        contacts: &crate::contact::Contacts,
    ) -> Option<ActionId> {
        use crate::action::Execution;

        let reaction = &self.actors[victim.index()].reaction;
        if reaction.combo_hits == 0 {
            return None;
        }
        self.sequences().find_map(|(&id, sequence)| {
            if sequence.target != victim || sequence.unison {
                return None;
            }
            let ActionExecution::Attack(attack) = &sequence.definition.execution else {
                return None;
            };
            if !self
                .action_scenes
                .iter()
                .any(|scene| scene.action == id && scene.hit_target)
            {
                // A party finisher can carry its owner's combo through startup,
                // even before its first scene hit or without a reservation.
                let row = self.prepared.technique(sequence.actor, sequence.action)?;
                if !row.capabilities.requires_overlimit
                    || !row.is_martial_finisher()
                    || reaction.contributor_hits[sequence.actor.index()] == 0
                {
                    return None;
                }
            }
            let next = match sequence.execution {
                Execution::Attack(AttackRun::Starting | AttackRun::WaitingToStart) => 0,
                Execution::Attack(AttackRun::Active { next_event, delay }) => {
                    if attack.rearm_on_blend
                        && let Some(window) = &sequence.melee
                        && let Some(blend) = &sequence.pose_blend
                        && blend.end < window.end_at
                        && (delay == 0 || blend.end < u32::from(attack.end_at))
                    {
                        return Some(id);
                    }
                    next_event
                }
                // A final-tick launch can still hit while the actor recovers.
                Execution::Attack(AttackRun::Settling { .. }) | Execution::Recovering { .. } => {
                    attack.events.len()
                }
                _ => return None,
            };
            (attack.events[next..]
                .iter()
                .any(|(_, event)| event.has_pending_contact(self, sequence))
                || sequence
                    .melee
                    .as_ref()
                    .is_some_and(|window| !window.struck.contains(&victim))
                || contacts.pending_melee(id, victim)
                || self
                    .projectiles
                    .values()
                    .any(|shot| shot.action == id && shot.has_pending_hit(victim))
                || self
                    .weapon_flights
                    .values()
                    .any(|flight| flight.action == id && !flight.caught && flight.can_hit(victim)))
            .then_some(id)
        })
    }
}

fn advance_contact(
    id: ActionId,
    sequence: &mut Sequence,
    contacts: &mut crate::contact::Contacts,
    cues: &mut Vec<Cue>,
    waiting: bool,
) -> Result<()> {
    let actor = sequence.actor;
    if let Some(window) = &mut sequence.melee {
        if let Some(slot) = window.definition.trail {
            cues.push(Cue::WeaponTrail {
                actor,
                slot,
                // The countdown consumes one tick before this contact's draw visit.
                duration: crate::WeaponTrailDuration::AtLeast(2),
            });
        }
        if waiting {
            window.end_at += 1;
            contacts.melee_at(
                actor,
                id,
                &window.definition,
                &window.struck,
                Some(&window.origins),
            )?;
        } else {
            window.origins.clear();
            contacts.melee(actor, id, &window.definition, &window.struck)?;
        }
        if sequence.age + 1 >= window.end_at {
            sequence.melee = None;
        }
    }
    Ok(())
}

/// A captured endpoint keeps the pass readable even while the victim recoils.
/// Integration still belongs to ordinary actor movement, collision and hit-stop.
#[derive(Clone)]
pub(crate) struct Traversal {
    started_at: u32,
    duration: u16,
    start: [f32; 3],
    end: [f32; 3],
}

impl Traversal {
    fn finished(&self, age: u32) -> bool {
        age.saturating_sub(self.started_at) >= u32::from(self.duration)
    }

    fn advance(&self, age: u32, actor: &mut crate::Actor) {
        let elapsed = age.saturating_sub(self.started_at);
        actor.movement.acceleration = 0.;
        actor.movement.braking = 0.;
        let t = (elapsed + 1) as f32 / f32::from(self.duration);
        let weight = t * t * (3. - 2. * t);
        let desired = [
            self.start[0] + (self.end[0] - self.start[0]) * weight,
            actor.position[1],
            self.start[2] + (self.end[2] - self.start[2]) * weight,
        ];
        let delta = [
            desired[0] - actor.position[0],
            0.,
            desired[2] - actor.position[2],
        ];
        let distance = (delta[0] * delta[0] + delta[2] * delta[2]).sqrt();
        if distance > 0.001 {
            actor.movement.direction = [delta[0] / distance, 0., delta[2] / distance];
        }
        actor.movement.forward = distance;
    }
}

impl Battle {
    /// Resolve the entry once before sampling the first combo input.
    pub(crate) fn choose_attack_entry(&mut self, id: ActionId, sequence: &mut Sequence) {
        let ActionExecution::Attack(attack) = &sequence.definition.execution else {
            unreachable!("attack entry needs a prepared attack")
        };
        let Some(entry) = &attack.entry else {
            return;
        };
        let owner = &self.actors[sequence.actor.index()];
        let alternate = match entry.condition {
            EntryCondition::Airborne => owner.airborne(),
            EntryCondition::Lucky { .. } => entry.roll_lucky(
                self.action_uses(sequence),
                owner.equipment.luck,
                &mut self.random,
            ),
        };
        if alternate {
            if sequence.unison && matches!(entry.condition, EntryCondition::Lucky { .. }) {
                self.unison.track_lucky_entry(sequence.actor, id);
            }
            sequence.select_attack_track(Arc::clone(&entry.alternate));
        }
    }
}

pub(crate) fn step(
    battle: &mut Battle,
    id: ActionId,
    sequence: &mut Sequence,
    run: AttackRun,
    contacts: &mut crate::contact::Contacts,
    items: &mut dyn crate::item::Provider,
    cues: &mut Vec<Cue>,
) -> Result<Option<u32>> {
    let definition = Arc::clone(&sequence.definition);
    let ActionExecution::Attack(attack) = &definition.execution else {
        unreachable!("attack lifecycle needs a prepared attack")
    };
    let actor = sequence.actor;
    let index = actor.index();
    let combo_recovery = if sequence.normal.is_some() && !battle.actors[index].airborne() {
        battle.runtime[index].combo.normal_recovery_ticks()
    } else {
        0
    };
    let recovery = u32::from(attack.recovery) + combo_recovery;
    if sequence
        .traversal
        .as_ref()
        .is_some_and(|traversal| traversal.finished(sequence.age))
    {
        // Release the pass before this tick's authored movement takes ownership.
        sequence.traversal = None;
        battle.actors[index].movement.forward = 0.;
    }
    // The impact and pose wait for ground. The commands after the terminal
    // landing use the original action age, even on an early touchdown.
    let age = sequence.age;
    let step_landing_tail =
        |battle: &mut Battle, cues: &mut Vec<Cue>, sequence: &mut Sequence, recovering: bool| {
            let (terminal, pose) =
                attack
                    .events
                    .iter()
                    .enumerate()
                    .rev()
                    .find_map(|(i, (_, event))| match event {
                        AttackEvent::Land {
                            settle: Some(_),
                            recovery_pose,
                            ..
                        } => Some((i, *recovery_pose)),
                        _ => None,
                    })?;
            for (at, event) in &attack.events[terminal + 1..] {
                let at = u32::from(*at);
                // Recovery discards the remaining timeline. Remove pending armor
                // without playing later feedback early.
                let due = match event {
                    AttackEvent::PassThrough { .. } => age >= at,
                    AttackEvent::ReactionArmor(0) if recovering => age <= at,
                    _ => age == at,
                };
                if due {
                    event.run_timed(battle, sequence, id, cues);
                }
            }
            pose
        };
    let (mut next_event, mut delay) = match run {
        AttackRun::Starting | AttackRun::WaitingToStart => {
            let movement = &mut battle.actors[index].movement;
            movement.braking = ATTACK_BRAKING;
            movement.gravity = if movement.flying {
                0.
            } else {
                crate::movement::GRAVITY
            };

            if let Some(pose) = attack.opening {
                pose.play(battle, index);
            }
            (0, 0)
        }
        AttackRun::Active { next_event, delay } => (next_event, delay),
        AttackRun::Settling { recover_at } => {
            sequence.execution = crate::action::Execution::Attack(run);
            let pose = step_landing_tail(battle, cues, sequence, age >= recover_at);
            if age < recover_at {
                advance_contact(id, sequence, contacts, cues, false)?;
                return Ok(None);
            }
            if let Some(pose) = pose {
                pose.play(battle, index);
            }
            return Ok(Some(recovery));
        }
    };
    if sequence
        .pose_blend
        .as_ref()
        .is_some_and(|blend| sequence.age >= blend.end)
    {
        sequence.pose_blend = None;
        if let Some(window) = &mut sequence.melee {
            // A continuing window keeps its victim for contact-floor follow-ups.
            if attack.rearm_on_blend {
                sequence.contact_target = None;
                window.struck.clear();
            }
        } else if attack.events[next_event..].iter().any(|(_, event)| {
            matches!(
                event,
                AttackEvent::Contact { .. } | AttackEvent::ContinueContact { .. }
            )
        }) {
            sequence.contact_target = None;
        }
    }
    // A delayed continuation must not push pending movement past the action deadline.
    // An already-entered landing settlement keeps its own outer-age deadline above.
    if delay != 0 && sequence.age >= u32::from(attack.end_at) {
        if let Some(pose) = attack.events.iter().find_map(|(_, event)| match event {
            AttackEvent::WaitForHit { recovery, .. } => *recovery,
            _ => None,
        }) {
            pose.play(battle, index);
        }
        sequence.melee = None;
        return Ok(Some(recovery));
    }
    let event_age = sequence.age - delay;
    let mut waiting = false;
    let mut defeat = None;
    while let Some((at, event)) = attack.events.get(next_event) {
        if u32::from(*at) > event_age || defeat.is_some_and(|(end, _)| *at > end) {
            break;
        }
        match event {
            AttackEvent::WaitForHit { deadline, .. }
            | AttackEvent::WaitForEffectiveHit { deadline } => {
                let (hit, pose) = match event {
                    AttackEvent::WaitForHit { recovery, .. } => {
                        (sequence.contact_target, *recovery)
                    }
                    _ => (sequence.struck_target, None),
                };
                if hit.is_none() {
                    if sequence.age >= u32::from(*deadline) {
                        if let Some(pose) = pose {
                            pose.play(battle, index);
                        }
                        sequence.melee = None;
                        return Ok(Some(recovery));
                    }
                    delay += 1;
                    waiting = true;
                    break;
                }
            }
            AttackEvent::Steal(recipe) => {
                let equipment = &battle.actors[index].equipment;
                let item = match sequence.struck_target {
                    Some(target) => items.steal(crate::item::StealRequest {
                        user: actor,
                        target,
                        guaranteed: equipment.guaranteed_steal,
                        gald: recipe.gald,
                        adjusted_roll: steal_roll(
                            equipment.luck,
                            recipe.luck_divisor,
                            &mut battle.random,
                        ),
                    })?,
                    None => None,
                };
                if let Some(stolen) = item {
                    if let Some(voice) = recipe.success_voice {
                        cues.push(battle.voice_cue(actor, voice, VoicePriority::Action, None));
                    }
                    cues.push(Cue::Stole {
                        actor,
                        loot: stolen,
                    });
                    sequence.definition = Arc::clone(&recipe.success);
                    sequence.combo = None;
                    sequence.melee = None;
                    return step(
                        battle,
                        id,
                        sequence,
                        AttackRun::Active {
                            next_event: 0,
                            delay: 0,
                        },
                        contacts,
                        items,
                        cues,
                    );
                }
                if battle.random.next_u16() & 1 != 0
                    && let Some(voice) = recipe.failure_voice
                {
                    cues.push(battle.voice_cue(actor, voice, VoicePriority::Action, None));
                }
            }
            AttackEvent::Defeat { rewards } => {
                defeat = Some((*at, *rewards));
            }
            AttackEvent::Stun => {
                battle.enter_action_stun(actor, cues);
                sequence.melee = None;
                sequence.execution = crate::action::Execution::Finished;
                return Ok(None);
            }
            AttackEvent::WaitForLandingChain { settle } => {
                let airborne = battle.actors[index].airborne();
                if let Some(window) = &mut sequence.combo {
                    // Input can buffer during the dive. The earliest landing is
                    // the next visit while airborne, then the actual ground visit.
                    let landing = sequence.age + u32::from(airborne);
                    let tail = u32::from(*settle);
                    let rebase =
                        |at| landing + tail.saturating_sub(window.ends_at.saturating_sub(at));
                    window.opens_at = rebase(window.opens_at);
                    window.retry_at = window.retry_at.map(rebase);
                    window.ends_at = landing + tail;
                }
                if airborne {
                    step_landing_tail(battle, cues, sequence, false);
                    break;
                }
            }
            AttackEvent::Land {
                pose,
                effect,
                settle,
                recovery_pose,
            } => {
                if battle.actors[index].airborne() {
                    step_landing_tail(battle, cues, sequence, false);
                    break;
                }
                if let Some(pose) = pose {
                    pose.play(battle, index);
                }
                if let Some(appearance) = effect {
                    let owner = &battle.actors[index];
                    cues.push(Cue::InitializedEffect(crate::EffectRequest {
                        owner: actor,
                        target: actor,
                        appearance: *appearance,
                        origin: owner.position,
                        heading: owner.heading,
                        scale: owner.effect_scale,
                        follow: None,
                        tint: Default::default(),
                    }));
                }
                if let Some(settle) = settle {
                    step_landing_tail(battle, cues, sequence, *settle == 0);
                    // Landing changes the pose, not the lifetime of an active strike.
                    advance_contact(id, sequence, contacts, cues, false)?;
                    if battle.runtime[index].body_bypass_ticks == 0 {
                        battle.runtime[index].body_bypass &=
                            attack.events[next_event + 1..].iter().any(|(at, event)| {
                                matches!(event, AttackEvent::PassThrough { enabled: false, .. })
                                    && sequence.age < u32::from(*at)
                            });
                    }
                    sequence.execution = crate::action::Execution::Attack(AttackRun::Settling {
                        recover_at: sequence.age + u32::from(*settle),
                    });
                    if *settle == 0
                        && let Some(pose) = recovery_pose
                    {
                        pose.play(battle, index);
                    }
                    return Ok((*settle == 0).then_some(recovery));
                }
            }
            _ => event.perform(battle, id, sequence, cues)?,
        }
        next_event += 1;
    }
    if let Some((_, rewards)) = defeat {
        if !rewards {
            battle.ledger.exclude_reward(actor);
        }
        battle.defeat_actor(actor, cues);
        battle.retarget_after_defeat(actor)?;
        return Ok(None);
    }
    sequence.execution = crate::action::Execution::Attack(AttackRun::Active { next_event, delay });
    if let Some(traversal) = &sequence.traversal {
        traversal.advance(sequence.age, &mut battle.actors[index]);
    }
    if waiting {
        cues.push(Cue::PauseActionEffects(id));
    }
    advance_contact(id, sequence, contacts, cues, waiting)?;
    // Feedback and redundant cleanup cannot extend gameplay; contacts and landing can.
    if sequence.age >= u32::from(attack.end_at)
        && sequence.melee.is_none()
        && attack.events[next_event..].iter().all(|(_, event)| {
            matches!(
                event,
                AttackEvent::Notice { .. }
                    | AttackEvent::EffectNotice { .. }
                    | AttackEvent::Trail { .. }
                    | AttackEvent::Voice { .. }
                    | AttackEvent::WeightedVoice { .. }
                    | AttackEvent::VoiceChoice { .. }
                    | AttackEvent::Sound { .. }
                    | AttackEvent::Pose(_)
                    | AttackEvent::PartialPose { .. }
                    | AttackEvent::PoseKeepingParts(_)
                    | AttackEvent::AnimationRate(_)
                    | AttackEvent::WeaponVisibility(_)
                    | AttackEvent::ActionWeaponVisibility(_)
                    | AttackEvent::PrimaryWeapons(_)
                    | AttackEvent::Tint(_)
                    | AttackEvent::PassThrough { enabled: false, .. }
                    | AttackEvent::Effect { .. }
                    | AttackEvent::EffectAt { .. }
                    | AttackEvent::ActionEffect { .. }
                    | AttackEvent::InitializedActionEffect { .. }
                    | AttackEvent::HoldEffects(_)
                    | AttackEvent::BattlePause(_)
                    | AttackEvent::InitializedEffect { .. }
                    | AttackEvent::UnisonFeedback { .. }
            )
        })
    {
        return Ok(Some(recovery));
    }
    Ok(None)
}

impl AttackEvent {
    /// Commands that cannot suspend or replace the running attack.
    fn perform(
        &self,
        battle: &mut Battle,
        id: ActionId,
        sequence: &mut Sequence,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        let actor = sequence.actor;
        let index = actor.index();
        match self {
            Self::DelayChainBelowProficiency { minimum, ticks } => {
                if battle.actors[index].proficiency < *minimum
                    && let Some(window) = &mut sequence.combo
                {
                    window.opens_at += u32::from(*ticks);
                }
            }
            Self::UseItem(item) => {
                battle.release_enemy_item(actor, sequence.target, *item, cues)?;
            }
            Self::ReleaseCaptured { hitstun } => {
                battle.request_capture_release(actor, *hitstun);
            }
            Self::CapturedVisibility(visible) => {
                battle.captured_visibility(actor, *visible);
            }
            Self::CapturedForward(value) => {
                battle.captured_velocity(actor, Some(*value), None);
            }
            Self::CapturedVertical(value) => {
                battle.captured_velocity(actor, None, Some(*value));
            }
            Self::ActionEffect { appearance, origin }
            | Self::InitializedActionEffect { appearance, origin }
            | Self::InitializedEffect { appearance, origin } => {
                let (position, follow) = origin.resolve(battle, actor, sequence.target)?;
                let owner = &battle.actors[index];
                let request = crate::EffectRequest {
                    owner: actor,
                    target: sequence.target,
                    appearance: *appearance,
                    origin: position,
                    heading: owner.heading,
                    follow,
                    scale: 1.,
                    tint: Default::default(),
                };
                cues.push(if matches!(self, Self::InitializedEffect { .. }) {
                    origin.effect_cue(request, true)
                } else if matches!(self, Self::InitializedActionEffect { .. }) {
                    Cue::InitializedActionEffect {
                        action: id,
                        request,
                    }
                } else {
                    Cue::ActionEffect {
                        action: id,
                        request,
                    }
                });
            }
            Self::HoldEffects(duration) => cues.push(Cue::HoldEffects(*duration)),
            Self::BattlePause(duration) => battle.request_timed_hold(*duration, Some(actor)),
            Self::UnisonFeedback { duration, limit } => battle.unison_feedback(*duration, *limit),
            Self::StageTint(tint) => cues.push(Cue::StageTint(*tint)),
            Self::SceneCamera(request) => {
                if let Some(camera) = &mut battle.camera {
                    camera.request_scene_from(Some(id), *request);
                }
            }
            Self::CameraDistance {
                distance,
                duration,
                focus_offset,
            } => {
                if let Some(camera) = &mut battle.camera {
                    let focus = focus_offset.map(|point| battle.actors[index].local_point(point));
                    // Native distance-only cues can continue into the next action.
                    let form = battle.prepared.actor_setup[index].battle_form;
                    let action = (form || focus.is_some()).then_some(id);
                    camera.request_distance(*distance, *duration, action, focus);
                }
            }
            Self::Sound { .. }
            | Self::CameraShot(_)
            | Self::Cutin { .. }
            | Self::PassThrough { .. }
            | Self::ReactionArmor(0) => self.run_timed(battle, sequence, id, cues),
            Self::TemporaryWeapons(definitions) => battle
                .models
                .as_mut()
                .context("temporary weapon action has no models")?
                .override_action_weapons(actor, id, definitions)?,
            Self::RestoreWeapons => battle
                .models
                .as_mut()
                .context("temporary weapon action has no models")?
                .restore_action_weapons(actor, id),
            Self::EffectAt {
                appearance,
                origin,
                heading,
                scale,
                follow,
            } => {
                let (position, attachment) = origin.resolve(battle, actor, sequence.target)?;
                let request = crate::EffectRequest {
                    owner: actor,
                    target: sequence.target,
                    appearance: *appearance,
                    origin: position,
                    heading: heading.unwrap_or(battle.actors[index].heading),
                    scale: scale.unwrap_or(battle.actors[index].effect_scale),
                    follow: if *follow { attachment } else { None },
                    tint: Default::default(),
                };
                cues.push(origin.effect_cue(request, false));
            }
            Self::Notice { duration } => cues.push(Cue::Notice {
                actor,
                action: sequence.action,
                duration: *duration,
            }),
            Self::EffectNotice { text, duration } => cues.push(Cue::EffectNotice {
                actor,
                text: text.clone(),
                duration: *duration,
            }),
            Self::Trail { slot, duration } => {
                cues.push(Cue::WeaponTrail {
                    actor,
                    slot: *slot,
                    duration: *duration,
                });
            }
            Self::WeightedVoice { choice, priority } => {
                let roll = (battle.voice_random.next_u16() % 100) as u8;
                if let Some(sound) = choice.select(roll) {
                    cues.push(
                        battle.voice_cue(
                            actor,
                            sound,
                            *priority,
                            (*priority == crate::VoicePriority::Action
                                && sequence.definition.normal.is_none())
                            .then_some(id),
                        ),
                    );
                }
            }
            Self::Voice { sound, priority } => {
                let action = (*priority == VoicePriority::Action
                    && sequence.definition.normal.is_none())
                .then_some(id);
                cues.push(battle.voice_cue(actor, *sound, *priority, action));
            }
            Self::VoiceChoice {
                options,
                elemental_change,
                short_if_delayed,
            } => {
                if elemental_change.is_none_or(|required| sequence.elemental_change == required) {
                    let choice = if options.len() == 1 {
                        0
                    } else {
                        battle.voice_random.next_u32() as usize % options.len()
                    };
                    let action = sequence.definition.normal.is_none().then_some(id);
                    let mut cue =
                        battle.voice_cue(actor, options[choice], VoicePriority::Action, action);
                    if let Some(short) = short_if_delayed
                        && let Cue::Voice { timing, .. } = &mut cue
                    {
                        *timing = crate::VoiceTiming::ShortIfDelayed(*short);
                    }
                    cues.push(cue);
                }
            }
            Self::Move { forward, vertical } => {
                let minimum_forward = battle.actors[index].side == crate::Side::Party
                    && battle.runtime[index].combo.normal_links == 0
                    && matches!(
                        sequence.normal,
                        Some(crate::control::NormalState::Attack(
                            crate::NormalAttack::Neutral
                                | crate::NormalAttack::Thrust
                                | crate::NormalAttack::Low
                        ))
                    );
                let movement = &mut battle.actors[index].movement;
                if let Some(forward) = forward {
                    // These first normal attacks retain a faster approach.
                    // Later links and other attacks assign the authored speed.
                    movement.forward = if minimum_forward {
                        movement.forward.max(*forward)
                    } else {
                        *forward
                    };
                }
                if let Some(vertical) = vertical {
                    movement.vertical = *vertical;
                }
            }
            Self::Acceleration(value) => battle.actors[index].movement.acceleration = *value,
            Self::Gravity(value) => battle.actors[index].movement.gravity = *value,
            Self::Braking(value) => battle.actors[index].movement.braking = *value,
            Self::Turn(degrees) => {
                let owner = &mut battle.actors[index];
                let [x, y, z] = owner.facing_direction;
                let (sin, cos) = degrees.to_radians().sin_cos();
                owner.heading += *degrees;
                owner.facing_direction = [x * cos + z * sin, y, z * cos - x * sin];
                owner.movement.direction = owner.facing_direction;
            }
            Self::TurnMotion(degrees) => {
                let owner = &mut battle.actors[index];
                owner.heading += *degrees;
                let [x, y, z] = owner.movement.target_direction;
                let (sin, cos) = degrees.to_radians().sin_cos();
                owner.movement.direction = [x * cos + z * sin, y, z * cos - x * sin];
            }
            Self::FaceTarget => {
                let owner = &mut battle.actors[index];
                let direction = owner.movement.target_direction;
                crate::control::snap_heading(owner, direction);
                owner.movement.direction = direction;
            }
            Self::TraverseTarget {
                duration,
                clearance,
                max_distance,
            } => {
                let start = battle.actors[index].position;
                let target = battle.actors[sequence.target.index()].position;
                let direction = crate::distance::planar_direction(
                    target,
                    start,
                    battle.actors[index].facing_direction,
                );
                // Capture once: neither a distant target nor subsequent recoil may
                // turn a short lunge into an arena-wide relocation.
                let distance = ((target[0] - start[0]).hypot(target[2] - start[2]) + clearance)
                    .min(*max_distance);
                sequence.traversal = Some(Traversal {
                    started_at: sequence.age,
                    duration: *duration,
                    start,
                    end: [
                        start[0] + direction[0] * distance,
                        start[1],
                        start[2] + direction[2] * distance,
                    ],
                });
            }
            Self::SetPosition(position) => battle.actors[index].position = *position,
            Self::PositionFromTarget { height, retreat }
            | Self::OffsetPosition { height, retreat } => {
                let origin = if matches!(self, Self::PositionFromTarget { .. }) {
                    battle.actors[sequence.target.index()].position
                } else {
                    battle.actors[index].position
                };
                let owner = &mut battle.actors[index];
                let direction = owner.movement.target_direction;
                owner.position = [
                    origin[0] - direction[0] * retreat,
                    *height,
                    origin[2] - direction[2] * retreat,
                ];
            }
            Self::PrimaryWeapons(visible) => {
                battle
                    .model_requests
                    .push(crate::ModelRequest::PrimaryWeapons {
                        actor,
                        visible: *visible,
                    })
            }
            Self::Tint(color) => battle.model_requests.push(crate::ModelRequest::Tint {
                actor,
                color: *color,
            }),
            Self::Pose(pose) => {
                sequence.begin_pose_blend(pose.blend);
                pose.play(battle, index);
            }
            Self::PartialPose { pose, bones } => {
                battle
                    .model_requests
                    .push(crate::ModelRequest::PartialPose {
                        actor,
                        motion: pose.motion,
                        pose: pose.playback(),
                        bones: bones.clone(),
                    });
            }
            Self::PoseKeepingParts(pose) => {
                sequence.begin_pose_blend(pose.blend);
                battle
                    .model_requests
                    .push(crate::ModelRequest::PlayKeepingParts {
                        actor,
                        motion: pose.motion,
                        pose: pose.playback(),
                    });
            }
            Self::AnimationRate(rate) => {
                battle
                    .model_requests
                    .push(crate::ModelRequest::AnimationRate { actor, rate: *rate });
            }
            Self::CarriedPose {
                slot,
                clip,
                rate,
                repeat,
            } => battle
                .model_requests
                .push(crate::ModelRequest::CarriedPose {
                    actor,
                    slot: *slot,
                    clip: *clip,
                    rate: *rate,
                    repeat: *repeat,
                }),
            Self::WeaponVisibility(slots) | Self::ActionWeaponVisibility(slots) => {
                // Unison can miss before the scene takes its weapon snapshot.
                // Scope even an opener's initial show to the action.
                if sequence.unison || matches!(self, Self::ActionWeaponVisibility(_)) {
                    battle
                        .models
                        .as_mut()
                        .context("action weapon visibility has no model")?
                        .override_action_weapons(actor, id, &[])?;
                }
                for &(slot, visible) in slots {
                    let hidden = &mut battle.actors[index].hidden_normal_weapons;
                    if sequence.definition.normal.is_some() && !visible {
                        hidden.insert(slot);
                        continue;
                    }
                    hidden.remove(&slot);
                    battle.model_requests.push(crate::ModelRequest::Weapon {
                        actor,
                        slot,
                        visible,
                    });
                }
            }
            Self::Effect {
                appearance,
                tints,
                centered,
            } => {
                let element = crate::damage::resolve_element(
                    crate::HitElement::Inherited,
                    &battle.actors[index],
                )
                .map_or(0, |element| element as usize + 1);
                cues.push(Cue::Effect(crate::EffectRequest {
                    owner: actor,
                    target: actor,
                    appearance: *appearance,
                    origin: if *centered {
                        battle.actors[index].effect_origin()
                    } else {
                        battle.actors[index].position
                    },
                    heading: battle.actors[index].heading,
                    follow: Some(if *centered {
                        crate::EffectFollow::Center(actor)
                    } else {
                        crate::EffectFollow::Actor(actor)
                    }),
                    scale: 1.,
                    tint: tints[element],
                }));
            }

            Self::Contact { .. }
            | Self::ContinueContact { .. }
            | Self::SecondaryWind { .. }
            | Self::Projectile { .. }
            | Self::StealBonus { .. }
            | Self::Seal { .. }
            | Self::HealOtherAllies { .. }
            | Self::Drain { .. }
            | Self::RecoveryDown { .. }
            | Self::MarkCycloneTarget { .. }
            | Self::CycloneContact { .. }
            | Self::Throw { .. }
            | Self::HammerProjectile { .. }
            | Self::GroundProjectiles { .. }
            | Self::ProjectileShot { .. }
            | Self::ReleaseSpell { .. }
            | Self::ProjectileAt { .. }
            | Self::ProjectileRing { .. }
            | Self::ScatteredProjectile { .. }
            | Self::ContactBurst { .. }
            | Self::HealSelf { .. }
            | Self::SpecialGuard { .. }
            | Self::ReactionArmor { .. }
            | Self::TransitionProtection { .. }
            | Self::ActionScene { .. }
            | Self::StatUp { .. }
            | Self::AfflictOpponents { .. }
            | Self::Armor { .. } => self.apply_combat(battle, id, sequence, cues)?,
            Self::WaitForHit { .. }
            | Self::WaitForEffectiveHit { .. }
            | Self::Steal { .. }
            | Self::Defeat { .. }
            | Self::Stun { .. }
            | Self::WaitForLandingChain { .. }
            | Self::Land { .. } => unreachable!("timeline commands are handled by step"),
        }
        Ok(())
    }
    fn apply_combat(
        &self,
        battle: &mut Battle,
        id: ActionId,
        sequence: &mut Sequence,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        let actor = sequence.actor;
        let index = actor.index();
        match self {
            Self::Contact {
                definition: contact,
                duration,
            } => {
                sequence.melee = Some(crate::melee::Window {
                    definition: Arc::clone(contact),
                    end_at: sequence.age + u32::from(*duration),
                    origins: Vec::new(),
                    struck: Vec::new(),
                });
            }
            Self::ContinueContact {
                definition,
                duration,
            } => {
                let window = sequence
                    .melee
                    .as_mut()
                    .context("contact continuation has no active window")?;
                window.definition = Arc::clone(definition);
                window.end_at = sequence.age + u32::from(*duration);
            }
            Self::SecondaryWind { enabled, duration } => {
                battle.actors[index].secondary_wind.set(*enabled, *duration);
            }
            Self::Projectile(projectile) | Self::StealBonus { projectile, .. } => {
                let count = match self {
                    Self::StealBonus { odds, .. } => steal_bonus_count(
                        *odds,
                        battle.action_uses(sequence),
                        battle.actors[index].equipment.luck,
                        &mut battle.random,
                    ),
                    _ => 1,
                };
                for _ in 0..count {
                    battle.emit(
                        Arc::clone(projectile),
                        id,
                        actor,
                        sequence.target,
                        battle.actors[index].position,
                    )?;
                }
            }
            Self::Seal(definition) => {
                battle.attempt_seal(
                    actor,
                    sequence.struck_target,
                    *definition,
                    crate::ContactSource::Melee { actor, action: id },
                    cues,
                )?;
            }
            Self::HealOtherAllies {
                radius,
                percent,
                tint,
            } => {
                let owner = &battle.actors[index];
                let (side, position) = (owner.side, owner.position);
                for recipient in 0..battle.actors.len() {
                    let ally = &battle.actors[recipient];
                    if recipient == index
                        || ally.side != side
                        || !crate::release::in_recovery_area(ally, position, *radius, true)
                    {
                        continue;
                    }
                    let id = crate::ActorId::from_index(recipient)?;
                    // Steam flashes nearby allies before checking whether
                    // their current state permits HP recovery.
                    if let Some(color) = tint {
                        battle.model_requests.push(crate::ModelRequest::Tint {
                            actor: id,
                            color: *color,
                        });
                    }
                    if ally.hp > 0 && ally.available() {
                        battle.recover_vitals(id, i16::from(*percent), false, true, cues)?;
                    }
                }
            }
            Self::Drain {
                kind,
                percent,
                ex_bonus,
            } => {
                battle.drain_contact(
                    actor,
                    sequence.struck_damage,
                    *kind,
                    *percent,
                    *ex_bonus,
                    cues,
                )?;
            }
            Self::RecoveryDown { color, duration } => {
                battle.apply_recovery_down(actor, sequence.target, *color, *duration, cues)?;
            }
            Self::MarkCycloneTarget(appearance) => {
                let [x, _, z] = battle.actors[sequence.target.index()].position;
                let origin = [x, 0., z];
                sequence.cyclone_target = Some((sequence.target, origin));
                cues.push(Cue::InitializedEffect(crate::EffectRequest {
                    owner: actor,
                    target: sequence.target,
                    appearance: *appearance,
                    origin,
                    heading: 0.,
                    scale: 1.,
                    follow: None,
                    tint: Default::default(),
                }));
            }
            Self::CycloneContact {
                definition,
                appearance,
                capture,
            } => {
                if let Some((target, marked)) = sequence.cyclone_target {
                    let recipient = &battle.actors[target.index()];
                    let dx = recipient.position[0] - marked[0];
                    let dz = recipient.position[2] - marked[2];
                    if capture.is_some_and(|capture| {
                        battle.prepared.actor_setup[target.index()].size >= capture.resisted_from
                            || recipient.airborne()
                            || dx * dx + dz * dz >= capture.radius * capture.radius
                    }) {
                        sequence.cyclone_target = None;
                    } else {
                        let origin = battle.actor_emission_centers[target.index()];
                        battle.emit_at(
                            Arc::clone(definition),
                            id,
                            actor,
                            target,
                            origin,
                            battle.actors[index].heading,
                        )?;
                        cues.push(Cue::InitializedEffect(crate::EffectRequest {
                            owner: actor,
                            target,
                            appearance: *appearance,
                            origin,
                            heading: 0.,
                            scale: 1.,
                            follow: Some(crate::EffectFollow::Center(target)),
                            tint: Default::default(),
                        }));
                    }
                }
            }
            Self::Throw(flight) => battle.throw_weapon(actor, id, Arc::clone(flight)),
            Self::HammerProjectile(definition) => {
                definition.emit(battle, id, sequence)?;
            }
            Self::GroundProjectiles {
                definitions,
                retreat,
            } => {
                let owner = &battle.actors[index];
                let heading = owner.heading;
                let mut targets: Vec<_> = battle
                    .actors
                    .iter()
                    .enumerate()
                    .filter(|(_, candidate)| {
                        candidate.side != owner.side && candidate.available() && candidate.hp > 0
                    })
                    .map(|(index, _)| crate::ActorId(index as u8))
                    .collect();
                let offset = crate::geometry::rotate([0., 0., -*retreat], heading);
                for definition in definitions {
                    if targets.is_empty() {
                        break;
                    }
                    #[cfg(any(test, feature = "test-support"))]
                    let choice = battle
                        .random_inputs
                        .as_mut()
                        .map(|inputs| {
                            inputs.target(
                                battle.ledger.elapsed_ticks,
                                actor,
                                id,
                                battle.next_projectile,
                                &targets,
                            )
                        })
                        .transpose()?
                        .flatten()
                        .unwrap_or_else(|| usize::from(battle.random.next_u16()) % targets.len());
                    #[cfg(not(any(test, feature = "test-support")))]
                    let choice = usize::from(battle.random.next_u16()) % targets.len();
                    let target = targets.swap_remove(choice);
                    let [x, _, z] = battle.actors[target.index()].position;
                    battle.emit_at(
                        Arc::clone(definition),
                        id,
                        actor,
                        target,
                        [x + offset[0], 0., z + offset[2]],
                        heading,
                    )?;
                }
            }
            Self::ProjectileShot(definition) => {
                definition.emit(battle, id, actor, sequence.target)?;
            }
            Self::ReleaseSpell {
                definition,
                aim,
                slot,
                effect,
                tint,
                sound,
            } => {
                let target = battle.aimed_target(actor, *aim, sequence.target);
                if let Some(resident) = battle.release_volley(
                    Arc::clone(definition),
                    actor,
                    target,
                    *slot,
                    Some(id),
                    cues,
                )? {
                    battle.actors[index].casting_state.power_percent = 100;
                    battle.volleys.get_mut(&resident).unwrap().cast_pose =
                        Some(crate::release::CastPoseTransition {
                            parent: id,
                            action: sequence.action,
                            opening: None,
                            release: None,
                            release_loop_start: 0.,
                            at: 0,
                        });
                    let owner = &battle.actors[index];
                    if let Some(appearance) = effect {
                        let request = crate::EffectRequest {
                            owner: actor,
                            target,
                            appearance: *appearance,
                            origin: owner.effect_origin(),
                            heading: owner.heading,
                            follow: Some(crate::EffectFollow::Center(actor)),
                            scale: owner.effect_scale,
                            tint: *tint,
                        };
                        cues.push(if definition.transition_ticks > 0 {
                            Cue::InitializedEffect(request)
                        } else {
                            Cue::Effect(request)
                        });
                    }
                    if let Some(sound) = sound {
                        cues.push(Cue::Sound {
                            actor,
                            sound: *sound,
                            position: owner.position,
                            priority: 1,
                        });
                    }
                }
            }
            Self::ProjectileAt {
                definition,
                origin,
                heading,
                height,
            } => {
                let (mut position, _) = origin.resolve(battle, actor, sequence.target)?;
                if let Some(height) = height {
                    position[1] = *height;
                }
                battle.emit_at(
                    Arc::clone(definition),
                    id,
                    actor,
                    sequence.target,
                    position,
                    heading.unwrap_or(battle.actors[index].heading),
                )?;
            }
            Self::ProjectileRing {
                definition,
                radius,
                directions,
            } => {
                let heading = f32::from(battle.random.next_u16() % directions)
                    * (360. / f32::from(*directions));
                let (sin, cos) = heading.to_radians().sin_cos();
                let [x, y, z] = battle.actor(sequence.target)?.position;
                battle.emit_at(
                    Arc::clone(definition),
                    id,
                    actor,
                    sequence.target,
                    [x - sin * radius, y, z - cos * radius],
                    heading,
                )?;
            }
            Self::ScatteredProjectile {
                choices,
                offset,
                step,
                range,
            } => {
                let owner = battle.actor(actor)?;
                let origin = owner.position;
                let heading = owner.heading;
                let position = std::array::from_fn(|axis| {
                    let sample = i32::from(battle.random.next_u16() as i16) % i32::from(*range);
                    origin[axis] + offset[axis] + step[axis] * sample as f32
                });
                let choice = usize::from(battle.random.next_u16()) % choices.len();
                battle.emit_at(
                    Arc::clone(&choices[choice]),
                    id,
                    actor,
                    sequence.target,
                    position,
                    heading,
                )?;
            }
            Self::ContactBurst {
                definition,
                appearance,
            } => {
                if let Some(victim) = sequence.contact_target {
                    let [x, _, z] = battle.actor(victim)?.position;
                    let origin = [x, 0., z];
                    let heading = battle.actors[index].heading;
                    battle.emit_at(
                        Arc::clone(definition),
                        id,
                        actor,
                        sequence.target,
                        origin,
                        heading,
                    )?;
                    if let Some(appearance) = appearance {
                        cues.push(Cue::InitializedEffect(crate::EffectRequest {
                            owner: actor,
                            target: victim,
                            appearance: *appearance,
                            origin,
                            heading,
                            scale: 1.,
                            follow: None,
                            tint: Default::default(),
                        }));
                    }
                }
            }
            Self::HealSelf(percent) => {
                if battle.actors[index].hp > 0 {
                    cues.push(battle.actors[index].recover_percent(
                        actor,
                        crate::RecoveryKind::Hp,
                        i32::from(*percent),
                        true,
                    ));
                }
            }
            Self::SpecialGuard => {
                battle.begin_special_guard(actor, sequence.action)?;
            }
            Self::ReactionArmor(duration) => battle.actors[index]
                .reaction
                .protection
                .armor(u32::from(*duration)),
            Self::TransitionProtection(duration) => battle.actors[index]
                .reaction
                .protection
                .protect_transition(u32::from(*duration)),
            Self::ActionScene { .. } => {}
            Self::StatUp { condition, amount } => {
                let owner = &mut battle.actors[index];
                owner
                    .conditions
                    .apply_stat_condition(*condition, *amount, 0, false);
                cues.push(Cue::ConditionLabel {
                    actor,
                    kind: crate::conditions::ConditionLabel::Applied,
                    position: owner.condition_label_origin(),
                });
                cues.push(Cue::DeferredFlash {
                    actor,
                    color: [112, 40, 40],
                    fade_first: true,
                });
            }
            Self::AfflictOpponents {
                groups,
                value,
                dispel,
            } => {
                use crate::conditions::{AilmentRoll, Cure};
                let side = battle.actors[index].side;
                for index in 0..battle.actors.len() {
                    let recipient = &battle.actors[index];
                    if recipient.side == side || recipient.hp == 0 || !recipient.available() {
                        continue;
                    }
                    let target = crate::ActorId(index as u8);
                    if *dispel {
                        battle.apply_cure(target, Cure::AntiMagic, cues);
                    }
                    let mut label = None;
                    for group in groups {
                        let condition = group[usize::from(battle.random.next_u16()) % group.len()];
                        label = match battle.roll_direct_ailment(target, condition, 100) {
                            AilmentRoll::Miss => continue,
                            AilmentRoll::Resisted(kind) => Some(kind),
                            AilmentRoll::Apply => {
                                battle.actors[index].apply_rolled_ailment(condition, *value, true)
                            }
                        }
                        .or(label);
                    }
                    if let Some(kind) = label {
                        cues.push(Cue::ConditionLabel {
                            actor: target,
                            kind,
                            position: battle.actors[index].condition_label_origin(),
                        });
                    }
                }
            }
            Self::Armor(threshold) => {
                let armor = &mut battle.actors[index].reaction.armor;
                armor.threshold = *threshold;
                armor.received = 0;
            }

            _ => unreachable!("expected a combat command"),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
