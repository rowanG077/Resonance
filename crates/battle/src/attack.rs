//! Prepared attacks run resolved events on the actor's gameplay clock.
use crate::action::{ActionStep, Execution, Sequence, Step, nonnegative, positive};
use crate::prelude::*;
use crate::{
    ActionDefinition, MeleeDefinition, MotionBinding, VoicePriority, WeaponFlightDefinition,
};
use crate::{
    ContactSource, EffectAppearance, NormalAttack, ProjectileDefinition, action::finite,
    control::NormalState,
};
use crate::{EffectFollow, EffectRequest, ModelRequest, WeaponSlot};
#[cfg(test)]
use crate::{ResourceId, TechniqueId};
use resonance_content::battle_action::Command as Op;
use resonance_content::battle_martial::StealBonusOdds;
use std::num::NonZeroU16;

mod hammer;
mod shot;
pub use hammer::{HammerProjectile, HammerRing};
pub use shot::{ProjectileScatter, ProjectileShot, ShotHeading};

const ATTACK_BRAKING: f32 = 0.4125;

pub type AttackPose = resonance_content::battle_action::ActionPose<MotionBinding>;

pub(crate) trait PlayPose {
    fn playback(self) -> crate::Pose;
    fn play(self, battle: &mut Battle, actor: ActorId);
}

impl PlayPose for AttackPose {
    fn playback(self) -> crate::Pose {
        crate::Pose {
            end: self.end,
            ..crate::Pose::new(self.start, self.rate, self.repeat, self.blend)
        }
    }

    fn play(self, battle: &mut Battle, actor: ActorId) {
        battle.request_pose(actor, Some(self.clip), self.playback());
    }
}

// Group commands by dispatch and keep local operand checks next to their types.
// A check binds just the operands it needs, using the variant's ordinary pattern.
// Rules that depend on other events or deadlines live on PreparedAttack instead.
macro_rules! attack_events {
    ($(
        $group:ident { $(
            $(#[$doc:meta])*
            $name:ident $(($value:ty))? $({ $($fields:tt)* })?
            $(check $pattern:tt => $validate:expr)?,
        )+ }
    )+) => {
        #[derive(Debug, Clone)]
        pub enum AttackEvent {
            $($(
                $(#[$doc])*
                $name $(($value))? $({ $($fields)* })?,
            )+)+
        }
        impl AttackEvent {
            fn validate_operands(&self) -> Result<()> {
                match self {
                    $($($( Self::$name $pattern => $validate, )?)+)+
                    _ => {}
                }
                Ok(())
            }
        }
        $(macro_rules! $group {
            () => { $(Self::$name { .. })|+ };
        })+
    };
}

attack_events! {
    timeline_events {
        Steal(Arc<StealDefinition>),
        /// Pause event timing until melee contact, without extending a missed action.
        WaitForHit { deadline: u16, recovery: Option<AttackPose> },
        /// Keep the link window relative to the end of the landing tail.
        WaitForLandingChain { settle: u16 },
        /// Wait for the ground. Timed commands after a terminal landing run independently.
        Land {
            pose: Option<AttackPose>,
            effect: Option<EffectAppearance>,
            /// Terminal landing tail; its deadline uses the existing action age.
            settle: Option<u16>,
            /// Pose selected at the terminal settling deadline.
            recovery_pose: Option<AttackPose>,
        },
    }
    launch_events {
        Throw(Arc<WeaponFlightDefinition>)
            check (definition) => definition.validate()?,
        GroundProjectiles { definitions: [Arc<ProjectileDefinition>; 2], retreat: f32 }
            check { definitions, retreat } => {
                nonnegative(*retreat).require("invalid ground projectile retreat")?;
                for shot in definitions {
                    shot.validate_independent_launch()?;
                }
            },
        HammerProjectile(Arc<HammerProjectile>)
            check (definition) => definition.validate()?,
        Projectile { definition: Arc<ProjectileDefinition>, shot: ProjectileShot }
            check {definition, shot} => shot.validate(definition)?,
        /// Release independently of this attack; an occupied slot consumes the event silently.
        ReleaseSpell {
            definition: Arc<crate::PreparedSpell>,
            aim: crate::TechniqueTarget,
            slot: crate::SpellSlot,
            effect: Option<EffectAppearance>,
            tint: crate::effect::EffectTint,
            sound: Option<Sound>,
        } check { definition, .. } => definition.validate()?,
        /// Fire inward from a randomly selected point on a ring around the live target.
        ProjectileRing { definition: Arc<ProjectileDefinition>, radius: f32, directions: u16 }
            check { definition, radius, directions } => {
                definition.validate_independent_launch()?;
                (positive(*radius) && *directions > 0).require("invalid projectile ring")?;
            },
        /// Choose one appearance and release on a world-space grid around the actor.
        ScatteredProjectile {
            choices: Arc<[Arc<ProjectileDefinition>]>,
            offset: [f32; 3],
            step: [f32; 3],
            range: u16,
        } check { choices, offset, step, range } => {
            (!choices.is_empty() && *range > 0 && finite(*offset) && finite(*step)).require("invalid projectile scatter")?;
            for shot in choices.iter() {
                shot.validate_independent_launch()?;
            }
        },
        /// Burst once at the last melee victim's current ground position; misses do nothing.
        ContactBurst {
            definition: Arc<ProjectileDefinition>,
            appearance: Option<EffectAppearance>,
        } check { definition, .. } => definition.validate()?,
        StealBonus { odds: StealBonusOdds, projectile: Arc<ProjectileDefinition> }
            check { odds, projectile } => {
                (odds.base_percent <= 100).require("invalid steal bonus chance")?;
                projectile.validate_independent_launch()?;
            },
        MarkCycloneTarget(EffectAppearance),
        CycloneContact {
            definition: Arc<ProjectileDefinition>,
            appearance: EffectAppearance,
            capture: Option<resonance_content::battle_martial::CycloneCapture>,
        } check { definition, .. } => definition.validate_independent_launch()?,
    }
    gameplay_events {
        /// Resource-independent instructions are executed directly from the authored track.
        Command(Op) check (command) => command.validate()?,

        StageTint(crate::StageTint),
        SceneCamera(crate::SpellCamera),
        Cutin { scene: crate::ArteScene, image: u8, duration: u16, hold_ticks: u16 },
        TemporaryWeapons(Vec<Arc<crate::WeaponDefinition>>),
        RestoreWeapons,
        Contact(Arc<MeleeDefinition>),
        /// Change an active contact's definition and expiry while retaining its victims.
        ContinueContact(Arc<MeleeDefinition>),
        /// Postpone the first follow-up for an actor below the specified proficiency.
        DelayChainBelowProficiency { minimum: u8, ticks: u16 },
        UseItem(u16),
        Seal(crate::SealDefinition)
            check (definition) => definition.validate()?,
        RecoveryDown {
            color: [u8; 3],
            duration: resonance_content::battle_conditions::Duration,
        },
        Drain { kind: crate::RecoveryKind, percent: u8, ex_bonus: u16 }
            check { percent, .. } =>
                (1..=100).contains(percent).require("invalid contact drain percentage")?,
        SpecialGuard,
        Armor(u8),
        CarriedPose { slot: WeaponSlot, clip: u16, rate: f32, repeat: bool }
            check { rate, .. } => (rate.is_finite() && (0.01..=4.).contains(rate)).require("invalid carried animation rate")?,
    }
    feedback_events {
        /// Emission has its own clock, but interruption cancels its pending births.
        ActionEffect { appearance: EffectAppearance, origin: AttackOrigin },
        /// Action-owned emission initialized before this update's particle visit.
        InitializedActionEffect { appearance: EffectAppearance, origin: AttackOrigin },
        /// Hold ordinary scene effects while the action schedule continues.
        HoldEffects(u16)
            check (duration) => (*duration != 0).require("empty effect hold")?,
        /// Initialize at creation before the ordinary effect update.
        InitializedEffect { appearance: EffectAppearance, origin: AttackOrigin },
        UnisonFeedback { duration: u16, limit: u8 },
        EffectAt {
            appearance: EffectAppearance,
            origin: AttackOrigin,
            heading: Option<f32>,
            /// None adopts the actor's effect scale.
            scale: Option<f32>,
            follow: bool,
        } check { heading, scale, .. } => (heading.is_none_or(f32::is_finite) && scale.is_none_or(positive)).require("invalid targeted effect transform")?,
        Notice { duration: u16 },
        EffectNotice { text: String, duration: u16 },
        Voice { sound: Sound, priority: VoicePriority },
        WeightedVoice {
            choice: resonance_content::battle_voice::Choice,
            priority: VoicePriority,
        } check { choice, .. } => choice.validate()?,
        VoiceChoice {
            options: Arc<[Sound]>,
            elemental_change: Option<bool>,
            short_if_delayed: Option<Sound>,
        } check { options, .. } => (!options.is_empty()).require("attack voice has no options")?,
        Sound { sound: Option<Sound>, priority: u8 },
        PrimaryWeapons(bool),
        Pose(AttackPose),
        PartialPose { pose: AttackPose, bones: Vec<u16> },
        PoseKeepingParts(AttackPose),
        Effect {
            appearance: EffectAppearance,
            tints: [crate::effect::EffectTint; 10],
            /// Attach to the body center instead of the actor root.
            centered: bool,
        },
    }
}

impl From<Op> for AttackEvent {
    fn from(command: Op) -> Self {
        Self::Command(command)
    }
}

impl AttackEvent {
    pub fn sound(sound: Option<Sound>) -> Self {
        Self::Sound { sound, priority: 1 }
    }

    /// Only a connected melee hit supplies a victim for a contact-floor launch.
    pub fn projectile(definition: Arc<ProjectileDefinition>) -> Self {
        if definition.motion.origin == crate::ProjectileOrigin::ContactFloor {
            Self::ContactBurst {
                definition,
                appearance: None,
            }
        } else {
            Self::Projectile {
                definition,
                shot: Default::default(),
            }
        }
    }

    fn has_pending_contact(&self, battle: &Battle, sequence: &Sequence) -> bool {
        match self {
            // ContinueContact shares the active window's struck list.
            Self::Contact(_) | Self::Throw(_) => true,
            Self::Projectile { definition, .. } => definition.contact.is_some(),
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

    /// Feedback and redundant cleanup don't extend a completed attack.
    fn discardable(&self) -> bool {
        match self {
            feedback_events!()
            | Self::Command(
                Op::Trail { .. }
                | Op::BattlePause(_)
                | Op::Tint(_)
                | Op::AnimationRate(_)
                | Op::WeaponVisibility(_)
                | Op::ActionWeaponVisibility(_)
                | Op::PassThrough { enabled: false, .. },
            ) => true,
            gameplay_events!() | timeline_events!() | launch_events!() => false,
        }
    }

    /// Events after a terminal landing keep their own times during the wait and settle.
    pub fn runs_during_landing(&self) -> bool {
        matches!(
            self,
            Self::Sound { .. }
                | Self::Command(Op::CameraShot(_))
                | Self::Cutin { .. }
                | Self::Command(Op::PassThrough { enabled: false, .. })
                | Self::Command(Op::ReactionArmor(0))
        )
    }
}

/// Resolve the live participant or target transform at the event's gameplay age.
pub type AttackOrigin = resonance_content::battle_action::AttackOrigin<crate::MeleeAnchor>;

fn effect_cue(origin: AttackOrigin, request: EffectRequest, initialized: bool) -> Cue {
    match origin {
        AttackOrigin::Bone(anchor) => Cue::BoneEffect {
            request,
            anchor,
            initialized,
        },
        _ if initialized => Cue::InitializedEffect(request),
        _ => Cue::Effect(request),
    }
}

fn resolve_origin(
    origin: AttackOrigin,
    battle: &Battle,
    actor: ActorId,
    target: ActorId,
) -> Result<([f32; 3], Option<EffectFollow>)> {
    Ok(match origin {
        AttackOrigin::World(position) => (position, None),
        AttackOrigin::ActorRoot
        | AttackOrigin::TargetRoot
        | AttackOrigin::ActorAim
        | AttackOrigin::TargetAim => {
            let id = if matches!(origin, AttackOrigin::ActorRoot | AttackOrigin::ActorAim) {
                actor
            } else {
                target
            };
            let body = battle.actor(id)?;
            if matches!(origin, AttackOrigin::ActorAim | AttackOrigin::TargetAim) {
                (body.effect_origin(), Some(EffectFollow::Center(id)))
            } else {
                (body.position, Some(EffectFollow::Actor(id)))
            }
        }
        AttackOrigin::TargetAimHeight { minimum_height } => {
            let mut position = battle.actor(target)?.effect_origin();
            position[1] = position[1].max(minimum_height);
            (position, None)
        }
        AttackOrigin::TargetRootOffset { offset, rotated }
        | AttackOrigin::TargetAimOffset { offset, rotated }
        | AttackOrigin::WorldOffset { offset, rotated } => {
            let base = match origin {
                AttackOrigin::TargetRootOffset { .. } => battle.actor(target)?.position,
                AttackOrigin::TargetAimOffset { .. } => battle.actor(target)?.effect_origin(),
                _ => [0.; 3],
            };
            let offset = if rotated {
                crate::geometry::rotate(offset, battle.actor(actor)?.heading)
            } else {
                offset
            };
            (std::array::from_fn(|axis| base[axis] + offset[axis]), None)
        }
        AttackOrigin::Bone(anchor) => (
            battle
                .models
                .require("action effect has no model")?
                .anchor(actor, anchor)?,
            None,
        ),
    })
}

#[derive(Debug, Clone)]
pub struct StealDefinition {
    pub gald: bool,
    pub luck_divisor: NonZeroU16,
    pub success: Arc<PreparedAttack>,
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
    pub alternate: Arc<PreparedAttack>,
}

impl AttackEntry {
    /// Only a lucky alternate can take precedence over an elemental substitution.
    pub(crate) fn roll_lucky(&self, uses: u16, luck: u16, random: &mut crate::Random) -> bool {
        matches!(self.condition, EntryCondition::Lucky { minimum_uses, luck_divisor }
            if roll_lucky_alternate(uses, minimum_uses, luck, luck_divisor, random))
    }
}

state_record! {
    #[derive(Debug, Clone)]
    pub struct PreparedAttack {
        /// An attack with no events or recovery delay; callers supply its gameplay duration.
        pub fn new(end_at: u16) -> Self {}

        pub tp_cost: u16,
        pub normal: Option<NormalAttack>,
        /// Resolve once before the first combo input.
        pub entry: Option<AttackEntry>,
        /// Completing a pose blend lets an active contact hit the same target again.
        pub rearm_on_blend: bool = true,
        pub contact_recovery: Option<crate::ContactRecovery>,
        /// Technique chaining opens at this age; ordinary combos come from the controller.
        pub chain_at: Option<u16>,
        pub chain_retry_at: Option<u16>,
        /// Last gameplay age for a player to request a follow-up. Omission uses the attack end.
        pub combo_input_until: Option<u16>,
        /// Gameplay age at which recovery may begin, after the last event.
        pub end_at: u16 = end_at,
        /// None keeps the actor's current pose.
        pub opening: Option<AttackPose>,
        /// Played when ordinary recovery starts after the final combo decision.
        pub recovery_pose: Option<AttackPose>,
        /// Ordered by gameplay age. Hit-stop pauses the clock; animation does not.
        pub events: Vec<(u16, AttackEvent)>,
        pub recovery: u16,
    }
}

impl PreparedAttack {
    pub fn priced(mut self, tp_cost: u16) -> Arc<Self> {
        self.tp_cost = tp_cost;
        Arc::new(self)
    }

    // Admission precedes payment and the entry roll. Both variants must reserve
    // the same scene, so looking at the first track consumes no random draws.
    pub(crate) fn scene_protection(&self) -> Option<u16> {
        self.events.iter().find_map(|(_, event)| match event {
            AttackEvent::Command(Op::ActionScene { party_protection }) => Some(*party_protection),
            _ => None,
        })
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if let Some(entry) = &self.entry {
            let alternate = &entry.alternate;
            alternate.entry.is_none().require("nested attack choice")?;
            alternate.validate()?;
            (self.scene_protection() == alternate.scene_protection())
                .require("attack choices must agree on scene protection")?;
        }
        if let Some(recovery) = self.contact_recovery {
            recovery.validate()?;
        }
        self.events
            .is_sorted_by_key(|event| event.0)
            .require("unordered attack events")?;
        self.chain_at
            .is_none_or(|at| at <= self.end_at)
            .require("attack chain opens after recovery")?;
        self.chain_retry_at
            .is_none_or(|retry| self.chain_at.is_some_and(|at| retry >= at) && retry <= self.end_at)
            .require("attack combo retry is outside its chaining timeline")?;
        self.combo_input_until
            .is_none_or(|until| self.chain_at.is_some() && until <= self.end_at)
            .require("attack combo input deadline is outside its chaining timeline")?;
        use AttackEvent::*;
        let scene_count = self
            .events
            .iter()
            .filter(|(_, event)| matches!(event, Command(Op::ActionScene { .. })))
            .count();
        let mut contact_end = 0;
        for (index, (at, event)) in self.events.iter().enumerate() {
            event.validate_operands()?;
            match event {
                Contact(definition) | ContinueContact(definition) => {
                    crate::melee::validate(definition)?;
                    (definition.duration > 0).require("empty melee window")?;
                    let active = u32::from(*at) < contact_end;
                    if matches!(event, ContinueContact(_)) {
                        active.require("contact continuation has no active window")?;
                    } else {
                        (!active).require("overlapping attack contacts")?;
                    }
                    contact_end = u32::from(*at) + u32::from(definition.duration);
                }
                WaitForHit { deadline, .. } | Command(Op::WaitForEffectiveHit { deadline }) => {
                    (*at <= *deadline && *deadline <= self.end_at)
                        .require("contact wait deadline outside attack")?
                }
                Land {
                    settle: Some(_), ..
                } => {
                    self.events[index + 1..]
                            .iter()
                            .all(|(_, event)| event.runs_during_landing()).require("settling landing only permits sounds, cut-ins, camera shots, collision and armor cleanup afterward")?;
                }
                Steal(recipe) => {
                    let success = &recipe.success;
                    (success.entry.is_none()
                        && success.events.iter().all(|(age, event)| {
                            *age >= *at
                                && !matches!(event, Steal(_) | Command(Op::ActionScene { .. }))
                        }))
                    .require("invalid steal success continuation")?;
                    success.validate()?;
                }
                Command(Op::ActionScene { party_protection }) => {
                    (*at == 0 && *party_protection > 0 && scene_count == 1)
                        .require("invalid action scene entry")?
                }
                Command(Op::CameraShot(shot)) => {
                    shot.validate_end(*at, self.end_at)?;
                }
                _ => {}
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

impl Battle {
    fn action_uses(&self, sequence: &Sequence) -> u16 {
        self.technique_catalogue_for_action(sequence.actor, sequence.action)
            .and_then(|catalogue| self.technique_uses(sequence.actor, catalogue))
            .unwrap_or(0)
    }

    /// Keep a combo through gaps between authored hits, never through the outro.
    /// A final swing may already be submitted when the victim takes its turn.
    pub(crate) fn pending_mystic_combo(&self, victim: ActorId) -> Option<ActionId> {
        let reaction = &self.actors[victim].reaction;
        if reaction.combo_hits == 0 {
            return None;
        }
        self.sequences().find_map(|sequence| {
            let id = sequence.id;
            if sequence.target != victim || sequence.unison {
                return None;
            }
            let ActionDefinition::Attack(attack) = &sequence.definition else {
                return None;
            };
            if !sequence.hit_target || self.runtime[sequence.actor].martial_scene != Some(id) {
                // A party finisher can carry its owner's combo through startup,
                // even before its first scene hit or without a reservation.
                let row = self.prepared.technique(sequence.actor, sequence.action)?;
                if !row.capabilities.requires_overlimit
                    || !row.is_martial_finisher()
                    || self.contributor_hits(victim)[sequence.actor.index()] == 0
                {
                    return None;
                }
            }
            let next = match sequence.execution {
                Execution::Attack(AttackPhase::Opening { .. }) => 0,
                Execution::Attack(AttackPhase::Active { next_event, delay }) => {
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
                Execution::Attack(AttackPhase::Settling { .. }) | Execution::Recovering { .. } => {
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
                    .is_some_and(|window| !window.struck.contains(victim))
                || self.action_pass.pending_melee(id, victim)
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

impl Sequence {
    /// Scatter and hammer trajectories draw three values in order. A replay
    /// provides the entire triplet for this release or leaves the gameplay RNG in charge.
    fn projectile_samples(
        &mut self,
        battle: &mut Battle,
        #[cfg(any(test, feature = "test-support"))] recorded: impl FnOnce(
            &mut crate::random_inputs::Inputs,
            crate::random_inputs::Key,
        ) -> Result<[u16; 3]>,
    ) -> Result<[u16; 3]> {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(inputs) = &mut battle.random_inputs {
            let key = crate::random_inputs::Key {
                clock: battle.ledger.elapsed_ticks,
                owner: self.actor,
                target: self.target,
                action: self.id.0,
                contact: crate::random_inputs::Contact::Projectile(battle.next_projectile),
            };
            return recorded(inputs, key);
        }
        Ok(std::array::from_fn(|_| battle.random.next_u16()))
    }

    fn emit(
        &mut self,
        battle: &mut Battle,
        projectile: Arc<ProjectileDefinition>,
        position: [f32; 3],
        launch: crate::projectile::Launch,
    ) -> Result<()> {
        battle.emit_at(
            projectile,
            self.id,
            self.actor,
            self.target,
            position,
            launch,
        )?;
        Ok(())
    }

    fn advance_contact(&mut self, battle: &mut Battle, waiting: bool) -> Result<()> {
        let id = self.id;
        let Some(window) = &mut self.melee else {
            return Ok(());
        };
        let actor = self.actor;
        if let Some(slot) = window.definition.trail {
            // The countdown consumes one tick before this contact's draw visit.
            let duration = crate::WeaponTrailDuration::AtLeast(2);
            battle.cues.push(Cue::WeaponTrail {
                actor,
                slot,
                duration,
            });
        }
        let frozen = if waiting {
            window.end_at += 1;
            Some(window.origins.as_slice())
        } else {
            window.origins.clear();
            None
        };
        battle
            .action_pass
            .submit_melee(actor, id, &window.definition, window.struck, frozen)?;
        if self.age + 1 >= window.end_at {
            self.melee = None;
        }
        Ok(())
    }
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

    fn advance(&self, age: u32, actor: &mut Actor) {
        let elapsed = age.saturating_sub(self.started_at);
        actor.movement.acceleration = 0.;
        actor.movement.braking = 0.;
        let t = (elapsed + 1) as f32 / f32::from(self.duration);
        let weight = t * t * (3. - 2. * t);
        let next = |axis: usize| self.start[axis] + (self.end[axis] - self.start[axis]) * weight;
        let desired = [next(0), 0., next(2)];
        let distance = crate::distance::planar_gap(desired, actor.position);
        let delta = crate::distance::planar_delta(desired, actor.position);
        if distance > 0.001 {
            actor.movement.direction = [delta[0] / distance, 0., delta[2] / distance];
        }
        actor.movement.forward = distance;
    }
}

impl Battle {
    /// Hit stop delays payment and playback. The selected track already owns input.
    pub(crate) fn prepare_attack_entry(&mut self, sequence: &mut Sequence, waiting: bool) {
        let Execution::Attack(AttackPhase::Opening { selected }) = &mut sequence.execution else {
            return;
        };
        let ActionDefinition::Attack(attack) = &sequence.definition else {
            unreachable!("attack entry needs a prepared attack")
        };
        let actor = sequence.actor;
        if !waiting && !sequence.learning && !sequence.unison {
            let cost = self.action_quote(actor, sequence.tp_action);
            let owner = &mut self.actors[actor];
            let paid = cost.min(u32::from(owner.tp));
            owner.tp -= paid as u16;
            if attack.normal.is_none() {
                self.settle_arte_payment(actor, paid);
            }
        }
        if *selected {
            return;
        }
        *selected = true;
        let Some(entry) = &attack.entry else {
            return;
        };
        let owner = &self.actors[actor];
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
                self.unison.track_lucky_entry(sequence.actor, sequence.id);
            }
            sequence.select_attack_track(Arc::clone(&entry.alternate));
        }
    }
}

/// The attack track owns its cursor and its landing deadline.
#[derive(Clone, Copy)]
pub(crate) enum AttackPhase {
    /// Learning or hit stop can hold an already selected entry.
    Opening {
        selected: bool,
    },
    Active {
        next_event: usize,
        delay: u32,
    },
    Settling {
        terminal: usize,
        recover_at: u32,
    },
}

pub(crate) fn step(
    battle: &mut Battle,
    sequence: &mut Sequence,
    run: AttackPhase,
    items: &mut dyn crate::item::Provider,
) -> ActionStep {
    let ActionDefinition::Attack(attack) = sequence.definition.clone() else {
        unreachable!("attack lifecycle needs a prepared attack")
    };
    let actor = sequence.actor;

    let combo_recovery = if sequence.normal.is_some() && !battle.actors[actor].airborne() {
        battle.runtime[actor].combo.normal_recovery_ticks()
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
        battle.actors[actor].movement.forward = 0.;
    }
    // The impact and pose wait for ground. The commands after the terminal
    // landing use the original action age, even on an early touchdown.
    let age = sequence.age;
    use AttackEvent::*;
    let tail = |battle: &mut Battle,
                sequence: &mut Sequence,
                terminal: usize,
                recovering: bool|
     -> Result<()> {
        for (at, event) in &attack.events[terminal + 1..] {
            let at = u32::from(*at);
            // Recovery discards the remaining timeline. Remove pending armor
            // without playing later feedback early.
            let due = match event {
                Command(Op::PassThrough { .. }) => age >= at,
                Command(Op::ReactionArmor(0)) if recovering => age <= at,
                _ => age == at,
            };
            if due && event.runs_during_landing() {
                event.perform(battle, sequence)?;
            }
        }
        Ok(())
    };
    let settle = |battle: &mut Battle,
                  sequence: &mut Sequence,
                  terminal: usize,
                  recover_at: u32,
                  entering: bool|
     -> ActionStep {
        let complete = age >= recover_at;
        sequence.execution = Execution::Attack(AttackPhase::Settling {
            terminal,
            recover_at,
        });
        tail(battle, sequence, terminal, complete)?;
        // Landing changes the pose, not the lifetime of an active strike.
        if entering || !complete {
            sequence.advance_contact(battle, false)?;
        }

        let runtime = &mut battle.runtime[actor];
        if entering && runtime.body_bypass_ticks == 0 {
            runtime.body_bypass &= attack.events[terminal + 1..].iter().any(|(at, event)| {
                matches!(event, Command(Op::PassThrough { enabled: false, .. }))
                    && age < u32::from(*at)
            });
        }
        if complete
            && let Land {
                recovery_pose: Some(pose),
                ..
            } = attack.events[terminal].1
        {
            pose.play(battle, actor);
        }
        Ok(Some(if complete {
            Step::Recover(recovery)
        } else {
            Step::Advance
        }))
    };
    let (mut next_event, mut delay) = match run {
        AttackPhase::Opening { .. } => {
            let movement = &mut battle.actors[actor].movement;
            movement.braking = ATTACK_BRAKING;
            movement.restore_gravity();

            if let Some(pose) = attack.opening {
                pose.play(battle, actor);
            }
            (0, 0)
        }
        AttackPhase::Active { next_event, delay } => (next_event, delay),
        AttackPhase::Settling {
            terminal,
            recover_at,
        } => return settle(battle, sequence, terminal, recover_at, false),
    };
    if sequence
        .pose_blend
        .as_ref()
        .is_some_and(|blend| age >= blend.end)
    {
        sequence.pose_blend = None;
        if let Some(window) = &mut sequence.melee {
            // A continuing window keeps its victim for contact-floor follow-ups.
            if attack.rearm_on_blend {
                sequence.contact_target = None;
                window.struck = Default::default();
            }
        } else if attack.events[next_event..]
            .iter()
            .any(|(_, event)| matches!(event, Contact(_) | ContinueContact(_)))
        {
            sequence.contact_target = None;
        }
    }
    // A delayed continuation must not push pending movement past the action deadline.
    // An already-entered landing settlement keeps its own outer-age deadline above.
    if delay != 0 && age >= u32::from(attack.end_at) {
        if let Some(pose) = attack.events.iter().find_map(|(_, event)| match event {
            WaitForHit { recovery, .. } => *recovery,
            _ => None,
        }) {
            pose.play(battle, actor);
        }
        sequence.melee = None;
        return Ok(Some(Step::Recover(recovery)));
    }
    let event_age = age - delay;
    let initial_delay = delay;
    let mut defeat = None;
    while let Some((at, event)) = attack.events.get(next_event) {
        if u32::from(*at) > event_age || defeat.is_some_and(|(end, _)| *at > end) {
            break;
        }
        match event {
            WaitForHit { deadline, .. } | Command(Op::WaitForEffectiveHit { deadline }) => {
                let (hit, pose) = match event {
                    WaitForHit { recovery, .. } => (sequence.contact_target, *recovery),
                    _ => (sequence.struck_target(), None),
                };
                if hit.is_none() {
                    if age >= u32::from(*deadline) {
                        if let Some(pose) = pose {
                            pose.play(battle, actor);
                        }
                        sequence.melee = None;
                        return Ok(Some(Step::Recover(recovery)));
                    }
                    delay += 1;
                    break;
                }
            }
            Steal(recipe) => {
                let equipment = &battle.actors[actor].equipment;
                let item = match sequence.struck_target() {
                    Some(target) => items.steal(crate::item::StealRequest {
                        user: actor,
                        target,
                        guaranteed: equipment.ex.has(Ex::StealSuccess),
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
                        battle.play_voice(actor, voice, VoicePriority::Action, None, None);
                    }
                    battle.cues.push(Cue::Stole {
                        actor,
                        loot: stolen,
                    });
                    sequence.definition = ActionDefinition::Attack(recipe.success.clone());
                    sequence.combo = None;
                    sequence.melee = None;
                    let continuation = AttackPhase::Active {
                        next_event: 0,
                        delay: 0,
                    };
                    return step(battle, sequence, continuation, items);
                }
                if battle.random.next_u16() & 1 != 0
                    && let Some(voice) = recipe.failure_voice
                {
                    battle.play_voice(actor, voice, VoicePriority::Action, None, None);
                }
            }
            Command(Op::Defeat { rewards }) => {
                defeat = Some((*at, *rewards));
            }
            Command(Op::Stun) => {
                battle.enter_action_stun(actor);
                sequence.melee = None;
                return Ok(None);
            }
            WaitForLandingChain { .. } | Land { .. } => {
                let airborne = battle.actors[actor].airborne();
                if let WaitForLandingChain { settle } = event
                    && let Some(window) = &mut sequence.combo
                {
                    // Input can buffer during the dive. The earliest landing is
                    // the next visit while airborne, then the actual ground visit.
                    let landing = age + u32::from(airborne);
                    let duration = u32::from(*settle);
                    let rebase =
                        |at| landing + duration.saturating_sub(window.ends_at.saturating_sub(at));
                    window.opens_at = rebase(window.opens_at);
                    window.retry_at = window.retry_at.map(rebase);
                    window.ends_at = landing + duration;
                }
                if airborne {
                    if let Some(terminal) = attack.events.iter().rposition(|(_, event)| {
                        matches!(
                            event,
                            Land {
                                settle: Some(_),
                                ..
                            }
                        )
                    }) {
                        tail(battle, sequence, terminal, false)?;
                    }
                    break;
                }
                if let Land {
                    pose,
                    effect,
                    settle: duration,
                    ..
                } = event
                {
                    if let Some(pose) = pose {
                        pose.play(battle, actor);
                    }
                    if let Some(appearance) = effect {
                        let owner = &battle.actors[actor];
                        let mut request =
                            appearance.at(actor, actor, owner.position, owner.heading);
                        request.scale = owner.effect_scale;
                        battle.cues.push(Cue::InitializedEffect(request));
                    }
                    if let Some(ticks) = duration {
                        return settle(battle, sequence, next_event, age + u32::from(*ticks), true);
                    }
                }
            }
            _ => event.perform(battle, sequence)?,
        }
        next_event += 1;
    }
    let id = sequence.id;
    if let Some((_, rewards)) = defeat {
        if !rewards {
            battle.ledger.exclude_reward(actor);
        }
        battle.defeat_actor(actor);
        battle.retarget_after_defeat(actor)?;
        return Ok(None);
    }
    sequence.execution = Execution::Attack(AttackPhase::Active { next_event, delay });
    if let Some(traversal) = &sequence.traversal {
        traversal.advance(age, &mut battle.actors[actor]);
    }
    let waiting = delay != initial_delay;
    if waiting {
        battle.cues.push(Cue::PauseActionEffects(id));
    }
    sequence.advance_contact(battle, waiting)?;
    // Feedback and redundant cleanup cannot extend gameplay; contacts and landing can.
    if age >= u32::from(attack.end_at)
        && sequence.melee.is_none()
        && attack.events[next_event..]
            .iter()
            .all(|(_, event)| event.discardable())
    {
        return Ok(Some(Step::Recover(recovery)));
    }
    Ok(Some(Step::Advance))
}

impl Sequence {
    /// Play instructions that need no resource lookup. Waits and termination
    /// are resolved by the track before this point.
    fn issue(&mut self, battle: &mut Battle, op: &Op) -> Result<()> {
        use NormalAttack::{Low, Neutral, Thrust};
        use Op::*;
        let id = self.id;
        let actor = self.actor;
        let target = battle.actors[self.target].position;
        let owner = &mut battle.actors[actor];
        let movement = &mut owner.movement;
        let models = &mut battle.model_requests;
        match *op {
            Move { forward, vertical } => {
                let minimum_forward = owner.side == crate::Side::Party
                    && battle.runtime[actor].combo.normal_links == 0
                    && matches!(
                        self.normal,
                        Some(NormalState::Attack(Neutral | Thrust | Low))
                    );
                if let Some(forward) = forward {
                    // These first normal attacks retain a faster approach.
                    // Later links and other attacks assign the authored speed.
                    movement.forward = if minimum_forward {
                        movement.forward.max(forward)
                    } else {
                        forward
                    };
                }
                if let Some(vertical) = vertical {
                    movement.vertical = vertical;
                }
            }
            Acceleration(value) => movement.acceleration = value,
            Gravity(value) => movement.gravity = value,
            Braking(value) => movement.braking = value,
            Turn(degrees) | TurnMotion(degrees) => {
                owner.heading += degrees;
                if matches!(op, Turn(_)) {
                    owner.facing_direction =
                        crate::geometry::rotate(owner.facing_direction, degrees);
                    movement.direction = owner.facing_direction;
                } else {
                    movement.direction =
                        crate::geometry::rotate(movement.target_direction, degrees);
                }
            }
            FaceTarget => {
                let direction = movement.target_direction;
                crate::control::snap_heading(owner, direction);
                owner.movement.direction = direction;
            }
            TraverseTarget {
                duration,
                clearance,
                max_distance,
            } => {
                let start = owner.position;
                let direction =
                    crate::distance::planar_direction(target, start, owner.facing_direction);
                // Capture once: neither a distant target nor subsequent recoil may
                // turn a short lunge into an arena-wide relocation.
                let distance = ((target[0] - start[0]).hypot(target[2] - start[2]) + clearance)
                    .min(max_distance);
                self.traversal = Some(Traversal {
                    started_at: self.age,
                    duration,
                    start,
                    end: [
                        start[0] + direction[0] * distance,
                        start[1],
                        start[2] + direction[2] * distance,
                    ],
                });
            }
            SetPosition(position) => owner.position = position.map(f32::from),
            PositionFromTarget { .. } | OffsetPosition { .. } => {
                let (origin, height, retreat) = match *op {
                    PositionFromTarget { height, retreat } => (target, height, retreat),
                    OffsetPosition { height, retreat } => {
                        (owner.position, f32::from(height), f32::from(retreat))
                    }
                    _ => unreachable!(),
                };
                let direction = movement.target_direction;
                owner.position = [
                    origin[0] - direction[0] * retreat,
                    height,
                    origin[2] - direction[2] * retreat,
                ];
            }
            ReleaseCaptured { hitstun } => battle.request_capture_release(actor, hitstun),
            CapturedVisibility(visible) => battle.captured_visibility(actor, visible),
            CapturedForward(value) => battle.captured_velocity(actor, Some(value), None),
            CapturedVertical(value) => battle.captured_velocity(actor, None, Some(value)),
            BattlePause(duration) => battle.request_timed_hold(duration, Some(actor)),
            CameraDistance {
                distance,
                duration,
                focus_offset,
            } => {
                if let Some(camera) = &mut battle.camera {
                    let focus = focus_offset.map(|point| battle.actors[actor].local_point(point));
                    // Native distance-only cues can continue into the next action.
                    let form = battle.prepared.actor_setup[actor].battle_form;
                    let action = (form || focus.is_some()).then_some(id);
                    camera.request_distance(distance, duration, action, focus);
                }
            }
            CameraShot(ref shot) => self.start_camera_shot(battle, shot),
            PassThrough { enabled, duration } => {
                let runtime = &mut battle.runtime[actor];
                runtime.body_bypass = enabled;
                runtime.body_bypass_ticks = if enabled { duration } else { 0 };
            }
            ReactionArmor(0) => {
                let protection = &mut battle.actors[actor].reaction.protection;
                if protection.mode == crate::ProtectionMode::Armor {
                    *protection = Default::default();
                }
            }
            Tint(color) => models.push(ModelRequest::Tint { actor, color }),
            AnimationRate(rate) => models.push(ModelRequest::AnimationRate { actor, rate }),
            WeaponVisibility(ref slots) | ActionWeaponVisibility(ref slots) => {
                // Unison can miss before the scene takes its weapon snapshot.
                // Scope even an opener's initial show to the action.
                if self.unison || matches!(op, ActionWeaponVisibility(_)) {
                    battle
                        .models
                        .require_mut("action weapon visibility has no model")?
                        .override_action_weapons(actor, id, &[])?;
                }
                for &(slot, visible) in slots {
                    let hidden = &mut battle.actors[actor].hidden_normal_weapons;
                    if self.definition.normal_attack().is_some() && !visible {
                        hidden.insert(slot);
                        continue;
                    }
                    hidden.remove(&slot);
                    battle.models.set_weapon_visibility(actor, slot, visible)?;
                }
            }
            SecondaryWind { enabled, duration } => {
                battle.actors[actor].secondary_wind.set(enabled, duration);
            }
            HealOtherAllies {
                radius,
                percent,
                tint,
            } => {
                let owner = &battle.actors[actor];
                let (side, position) = (owner.side, owner.position);
                for id in battle.actor_ids() {
                    let ally = &battle.actors[id];
                    if id == actor
                        || ally.side != side
                        || !crate::release::in_recovery_area(ally, position, radius, true)
                    {
                        continue;
                    }
                    // Steam flashes nearby allies before checking whether
                    // their current state permits HP recovery.
                    if let Some(color) = tint {
                        battle
                            .model_requests
                            .push(ModelRequest::Tint { actor: id, color });
                    }
                    if ally.hp > 0 && ally.available() {
                        battle.recover_vitals(id, i16::from(percent), false, true)?;
                    }
                }
            }
            HealSelf(percent) => {
                let owner = &mut battle.actors[actor];
                if owner.hp > 0 {
                    let amount = i32::from(percent);
                    battle.cues.push(owner.recover_percent(
                        actor,
                        crate::RecoveryKind::Hp,
                        amount,
                        true,
                    ));
                }
            }
            ReactionArmor(duration) => battle.actors[actor]
                .reaction
                .protection
                .armor(u32::from(duration)),
            TransitionProtection(duration) => battle.actors[actor]
                .reaction
                .protection
                .protect_transition(u32::from(duration)),
            ActionScene { .. } => {}
            StatUp { condition, amount } => {
                let owner = &mut battle.actors[actor];
                owner.apply_script_stat(condition, amount, 0);
                battle
                    .cues
                    .push(owner.condition_label(actor, crate::conditions::ConditionLabel::Applied));
                battle.cues.push(Cue::DeferredFlash {
                    actor,
                    color: [112, 40, 40],
                    fade_first: true,
                });
            }
            AfflictOpponents {
                ref groups,
                value,
                dispel,
            } => {
                use crate::conditions::{AilmentRoll, Cure};
                let side = battle.actors[actor].side;
                for target in battle.actor_ids() {
                    let recipient = &battle.actors[target];
                    if recipient.side == side || recipient.hp == 0 || !recipient.available() {
                        continue;
                    }
                    if dispel {
                        battle.apply_cure(target, Cure::AntiMagic);
                    }
                    let mut label = None;
                    for group in groups {
                        let condition = group[usize::from(battle.random.next_u16()) % group.len()];
                        label = match battle.roll_direct_ailment(target, condition, 100) {
                            AilmentRoll::Miss => continue,
                            AilmentRoll::Resisted(kind) => Some(kind),
                            AilmentRoll::Apply => {
                                battle.actors[target].apply_rolled_ailment(condition, value, true)
                            }
                        }
                        .or(label);
                    }
                    if let Some(kind) = label {
                        battle
                            .cues
                            .push(battle.actors[target].condition_label(target, kind));
                    }
                }
            }
            Trail { slot, duration } => battle.cues.push(Cue::WeaponTrail {
                actor,
                slot,
                duration,
            }),
            Defeat { .. } | Stun | WaitForEffectiveHit { .. } => {
                unreachable!("timeline commands are handled by step")
            }
        }
        Ok(())
    }
}

impl AttackEvent {
    /// Commands that cannot suspend or replace the running attack.
    fn launch(&self, battle: &mut Battle, sequence: &mut Sequence) -> Result<()> {
        let id = sequence.id;
        use AttackEvent::*;
        let (actor, target) = (sequence.actor, sequence.target);
        let heading = battle.actors[actor].heading;
        let origin = battle.actors[actor].position;
        let launch = |battle: &mut Battle,
                      definition: &Arc<ProjectileDefinition>,
                      target,
                      position,
                      heading| {
            battle.emit_at(definition.clone(), id, actor, target, position, heading)
        };
        match self {
            Projectile { definition, shot } => shot.emit(battle, sequence, definition)?,
            StealBonus { odds, projectile } => {
                let count = steal_bonus_count(
                    *odds,
                    battle.action_uses(sequence),
                    battle.actors[actor].equipment.luck,
                    &mut battle.random,
                );
                for _ in 0..count {
                    battle.emit(projectile.clone(), id, actor, target, origin)?;
                }
            }
            MarkCycloneTarget(appearance) => {
                let origin = battle.actors[target].audio_position();
                sequence.cyclone_target = Some((target, origin));
                battle.cues.push(Cue::InitializedEffect(
                    appearance.at(actor, target, origin, 0.),
                ));
            }
            CycloneContact {
                definition,
                appearance,
                capture,
            } => {
                if let Some((target, marked)) = sequence.cyclone_target {
                    let recipient = &battle.actors[target];
                    let dx = recipient.position[0] - marked[0];
                    let dz = recipient.position[2] - marked[2];
                    if capture.is_some_and(|capture| {
                        battle.prepared.actor_setup[target].size >= capture.resisted_from
                            || recipient.airborne()
                            || dx * dx + dz * dz >= capture.radius * capture.radius
                    }) {
                        sequence.cyclone_target = None;
                    } else {
                        let origin = battle.runtime[target].geometry.emission;
                        launch(battle, definition, target, origin, heading)?;
                        battle.cues.push(Cue::InitializedEffect(EffectRequest {
                            follow: Some(EffectFollow::Center(target)),
                            ..appearance.at(actor, target, origin, 0.)
                        }));
                    }
                }
            }
            Throw(flight) => battle.throw_weapon(actor, id, Arc::clone(flight)),
            HammerProjectile(definition) => definition.emit(battle, sequence)?,
            GroundProjectiles {
                definitions,
                retreat,
            } => {
                let owner = &battle.actors[actor];
                let mut targets: Vec<_> = battle
                    .actor_ids()
                    .filter(|&id| {
                        let candidate = &battle.actors[id];
                        candidate.side != owner.side && candidate.available() && candidate.hp > 0
                    })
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
                    let [x, _, z] = battle.actors[target].position;
                    let origin = [x + offset[0], 0., z + offset[2]];
                    launch(battle, definition, target, origin, heading)?;
                }
            }
            ReleaseSpell {
                definition,
                aim,
                slot,
                effect,
                tint,
                sound,
            } => {
                let target = battle.aimed_target(actor, *aim, target);
                if let Some(resident) =
                    battle.release_volley(Arc::clone(definition), actor, target, *slot, Some(id))?
                {
                    battle.actors[actor].casting_state.power_percent = 100;
                    let volley = battle.volleys.get_mut(&resident).unwrap();
                    volley.cast_pose = Some((id, sequence.action));
                    let owner = &battle.actors[actor];
                    if let Some(appearance) = effect {
                        let request = EffectRequest {
                            target,
                            tint: *tint,
                            element: volley.element,
                            ..appearance.centered(actor, owner)
                        };
                        battle.cues.push(if definition.transition_ticks > 0 {
                            Cue::InitializedEffect(request)
                        } else {
                            Cue::Effect(request)
                        });
                    }
                    if let Some(sound) = sound {
                        battle
                            .cues
                            .push(Cue::sound(actor, *sound, owner.position, 1));
                    }
                }
            }
            ProjectileRing {
                definition,
                radius,
                directions,
            } => {
                let heading = f32::from(battle.random.next_u16() % directions)
                    * (360. / f32::from(*directions));
                let (sin, cos) = heading.to_radians().sin_cos();
                let [x, y, z] = battle.actor(target)?.position;
                let point = [x - sin * radius, y, z - cos * radius];
                launch(battle, definition, target, point, heading)?;
            }
            ScatteredProjectile {
                choices,
                offset,
                step,
                range,
            } => {
                let position = std::array::from_fn(|axis| {
                    let sample = i32::from(battle.random.next_u16() as i16) % i32::from(*range);
                    origin[axis] + offset[axis] + step[axis] * sample as f32
                });
                let choice = usize::from(battle.random.next_u16()) % choices.len();
                launch(battle, &choices[choice], target, position, heading)?;
            }
            ContactBurst {
                definition,
                appearance,
            } => {
                if let Some(victim) = sequence.contact_target {
                    let origin = battle.actor(victim)?.audio_position();
                    launch(battle, definition, target, origin, heading)?;
                    if let Some(appearance) = appearance {
                        battle.cues.push(Cue::InitializedEffect(
                            appearance.at(actor, victim, origin, heading),
                        ));
                    }
                }
            }
            _ => unreachable!("expected a projectile or spell"),
        }
        Ok(())
    }

    fn perform(&self, battle: &mut Battle, sequence: &mut Sequence) -> Result<()> {
        let id = sequence.id;
        use AttackEvent::*;
        let (actor, target) = (sequence.actor, sequence.target);
        let models = &mut battle.model_requests;
        let voice = |battle: &mut Battle, sound, priority, short| {
            let action = (priority == VoicePriority::Action
                && sequence.definition.normal_attack().is_none())
            .then_some(id);
            battle.play_voice(actor, sound, priority, action, short)
        };
        match *self {
            DelayChainBelowProficiency { minimum, ticks } => {
                if battle.actors[actor].proficiency < minimum
                    && let Some(window) = &mut sequence.combo
                {
                    window.opens_at += u32::from(ticks);
                }
            }
            UseItem(item) => {
                battle.release_enemy_item(actor, target, item)?;
            }
            ActionEffect { appearance, origin }
            | InitializedActionEffect { appearance, origin }
            | InitializedEffect { appearance, origin }
            | EffectAt {
                appearance, origin, ..
            } => {
                let (point, follow) = resolve_origin(origin, battle, actor, target)?;
                let owner = &battle.actors[actor];
                let mut request = appearance.at(actor, target, point, owner.heading);
                request.follow = follow;
                battle.cues.push(match *self {
                    EffectAt {
                        heading,
                        scale,
                        follow,
                        ..
                    } => {
                        request.heading = heading.unwrap_or(owner.heading);
                        request.scale = scale.unwrap_or(owner.effect_scale);
                        if !follow {
                            request.follow = None;
                        }
                        effect_cue(origin, request, false)
                    }
                    InitializedEffect { .. } => effect_cue(origin, request, true),
                    InitializedActionEffect { .. } => Cue::InitializedActionEffect {
                        action: id,
                        request,
                    },
                    _ => Cue::ActionEffect {
                        action: id,
                        request,
                    },
                });
            }
            HoldEffects(duration) => battle.cues.push(Cue::HoldEffects(duration)),
            UnisonFeedback { duration, limit } => battle.unison_feedback(duration, limit),
            StageTint(tint) => battle.cues.push(Cue::StageTint(tint)),
            SceneCamera(request) => {
                if let Some(camera) = &mut battle.camera {
                    camera.request_scene_from(Some(id), request);
                }
            }
            Sound { sound, priority } => {
                let position = battle.actors[actor].position;
                if let Some(sound) = sound {
                    battle
                        .cues
                        .push(Cue::sound(actor, sound, position, priority));
                }
            }
            Cutin {
                scene,
                image,
                duration,
                hold_ticks,
            } => {
                battle.cutin(id, scene, image, duration, hold_ticks);
            }
            TemporaryWeapons(_) | RestoreWeapons => {
                let models = battle
                    .models
                    .require_mut("temporary weapon action has no models")?;
                if let TemporaryWeapons(definitions) = self {
                    models.override_action_weapons(actor, id, definitions)?;
                } else {
                    models.restore_action_weapons(actor, id);
                }
            }
            Notice { duration } => battle.cues.push(Cue::Notice {
                actor,
                action: sequence.action,
                duration,
            }),
            EffectNotice { ref text, duration } => {
                battle.cues.push(Cue::effect_notice(actor, text, duration))
            }
            WeightedVoice { choice, priority } => {
                let roll = (battle.voice_random.next_u16() % 100) as u8;
                if let Some(sound) = choice.select(roll) {
                    voice(battle, sound, priority, None);
                }
            }
            Voice { sound, priority } => voice(battle, sound, priority, None),
            VoiceChoice {
                ref options,
                elemental_change,
                short_if_delayed,
            } => {
                if elemental_change.is_none_or(|required| sequence.elemental_change == required) {
                    let choice = if options.len() == 1 {
                        0
                    } else {
                        battle.voice_random.next_u32() as usize % options.len()
                    };
                    voice(
                        battle,
                        options[choice],
                        VoicePriority::Action,
                        short_if_delayed,
                    );
                }
            }
            PrimaryWeapons(visible) => models.push(ModelRequest::PrimaryWeapons { actor, visible }),
            Pose(pose) | PoseKeepingParts(pose) => {
                sequence.begin_pose_blend(pose.blend);
                if matches!(self, PoseKeepingParts(_)) {
                    models.push(ModelRequest::PlayKeepingParts {
                        actor,
                        motion: pose.clip,
                        pose: pose.playback(),
                    });
                } else {
                    pose.play(battle, actor);
                }
            }
            PartialPose { pose, ref bones } => models.push(ModelRequest::PartialPose {
                actor,
                motion: pose.clip,
                pose: pose.playback(),
                bones: bones.clone(),
            }),
            CarriedPose {
                slot,
                clip,
                rate,
                repeat,
            } => models.push(ModelRequest::CarriedPose {
                actor,
                slot,
                clip,
                rate,
                repeat,
            }),
            Effect {
                appearance,
                tints,
                centered,
            } => {
                let owner = &battle.actors[actor];
                let element = owner
                    .inherited_element()
                    .map_or(0, |element| element as usize + 1);
                let anchor = if centered {
                    AttackOrigin::ActorAim
                } else {
                    AttackOrigin::ActorRoot
                };
                let (point, follow) = resolve_origin(anchor, battle, actor, actor)?;
                battle.cues.push(Cue::Effect(EffectRequest {
                    follow,
                    tint: tints[element],
                    ..appearance.at(actor, actor, point, owner.heading)
                }));
            }
            Contact(ref definition) | ContinueContact(ref definition) => {
                let definition = Arc::clone(definition);
                let end_at = sequence.age + u32::from(definition.duration);
                if matches!(self, ContinueContact(_)) {
                    let window = sequence
                        .melee
                        .as_mut()
                        .context("contact continuation has no active window")?;
                    window.definition = definition;
                    window.end_at = end_at;
                } else {
                    sequence.melee = Some(crate::melee::Window {
                        definition,
                        end_at,
                        origins: Vec::new(),
                        struck: Default::default(),
                    });
                }
            }
            Seal(definition) => {
                let source = ContactSource::Melee { actor, action: id };
                battle.attempt_seal(actor, sequence.struck_target(), definition, source)?;
            }
            Drain {
                kind,
                percent,
                ex_bonus,
            } => {
                let damage = sequence.struck.map_or(0, |(_, damage)| damage);
                battle.drain_contact(actor, damage, kind, percent, ex_bonus)?;
            }
            RecoveryDown { color, duration } => {
                battle.apply_recovery_down(actor, target, color, duration)?;
            }
            SpecialGuard => {
                battle.begin_special_guard(actor, sequence.action)?;
            }
            Armor(threshold) => {
                let armor = &mut battle.actors[actor].reaction.armor;
                armor.threshold = threshold;
                armor.received = 0;
            }
            Command(ref op) => sequence.issue(battle, op)?,
            launch_events!() => self.launch(battle, sequence)?,
            timeline_events!() => unreachable!("timeline commands are handled by step"),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
