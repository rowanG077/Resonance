//! Casting progress, payment, storage and independent spell release.
use crate::action::{ActionStep, ActionTick, Execution, Sequence, due};
use crate::attack::PlayPose;
use crate::conditions::Condition;
use crate::{ActionExecution, ActionKey, ActorId, Battle, Cue};
use crate::{
    ActionId, Actor, ActorAvailability, ArteFamily, BattlePhase, CastTarget, CommonPose, Control,
    ModelRequest, MotionBinding, Pose, Rejection, Side, SpellPolicy, SpellSlot, TechniqueTarget,
    VoicePriority,
};
use anyhow::Result;
use resonance_content::requirements;
use std::sync::Arc;

impl Sequence {
    pub(crate) fn cast_run(&self) -> Option<&CastRun> {
        match &self.execution {
            Execution::Casting(run) => run.as_ref(),
            _ => None,
        }
    }

    fn cast(&self) -> &CastingDefinition {
        let ActionExecution::Casting(cast) = &self.definition.execution else {
            unreachable!("native cast has a casting definition")
        };
        cast
    }
}

impl crate::prepare::BattleResources {
    pub(crate) fn casting(&self, action: ActionKey) -> Option<&CastingDefinition> {
        match &self.actions.get(action)?.execution {
            ActionExecution::Casting(cast) => Some(cast),
            _ => None,
        }
    }
}

/// An ordinary cast can become a prepared spell after its training requirements are met.
#[derive(Debug, Clone)]
pub struct CastReplacement {
    pub input: ActionKey,
    pub output: ActionKey,
    pub required_uses: Vec<(crate::TechniqueId, u16)>,
    pub trigger: CastReplacementTrigger,
}

pub use resonance_content::battle_rules::CastReplacementTrigger;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CastPhase {
    /// Casting sound at admission; artwork follows the live cast cadence.
    Started,
    /// Voice timed to finish shortly before casting completes.
    Incantation,
    /// An ally spell initially aimed at its caster uses a separate recording.
    SelfIncantation,
    /// Try a shorter line only if the caster's voice channel is free.
    FallbackIncantation {
        /// The longer chant already requested a line for this cast.
        retry: bool,
    },
    /// While an automatic heal has lost its target, the caster may speak once when idle.
    HealingTargetLost {
        /// A simultaneous incantation replaces the response on the same channel.
        chant_due: bool,
    },
    Chanting,
    Charged,
    Stored,
    /// A stored scene announces its cast before the opening transition.
    SceneOpening,
    Released,
}

impl CastPhase {
    pub(crate) fn cue(self, actor: ActorId, action: ActionKey, source: Option<ActionId>) -> Cue {
        Cue::Casting {
            actor,
            action,
            source,
            phase: self,
        }
    }
}

pub(crate) fn step(mut tick: ActionTick<'_>, run: Option<CastRun>) -> ActionStep {
    if let Some(cast) = run {
        return cast.step(tick);
    }
    let (battle, _, sequence, cues) = tick.parts();
    let cast = CastRun::new(battle, sequence);
    let actor = sequence.actor;
    // Choose the replacement before consuming the input spell's Over Limit.
    // A spending replacement pays once, when it actually releases.
    if !sequence.unison && !cast.spend_overlimit {
        battle.spend_cast_overlimit(actor, cast.command)?;
    }
    // Block Magic retains this history even after an interrupted cast.
    battle.runtime[actor].has_cast_spell = true;
    let definition = sequence.cast();
    if let Some(threshold) = definition.armor {
        let armor = &mut battle.actors[actor].reaction.armor;
        armor.threshold = threshold;
        armor.received = 0;
    }
    if definition.chant.is_empty() {
        battle.model_requests.push(ModelRequest::Common {
            actor,
            pose: CommonPose::Chant,
        });
    } else {
        definition.chant_pose(battle, actor, 0);
    }
    cues.push(CastPhase::Started.cue(actor, sequence.action, None));
    cast.hold(tick)
}

ex_traits! {
    /// Live equipped casting operands. Recipe validation remains in party preparation.
    pub struct CastingTraits {
        pub speed_cast: bool = SPEED_CAST,
        pub angel_song: bool = ANGEL_SONG,
        pub rhythm: bool = RHYTHM,
        pub spell_save: bool = SPELL_SAVE,
        pub reprise: bool = REPRISE,
        pub nimble: bool = NIMBLE,
        pub quick: bool = QUICK_CAST,
        pub random: bool = RANDOM_CAST,
        pub reducer: bool = REDUCER,
        pub lucky_magic: bool = LUCKY_MAGIC,
    }
}

/// Repeated and interrupted cast memories survive ordinary actor resets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CastingState {
    /// Live spell strength, shared by the caster's already released contacts.
    pub power_percent: u8,
    pub(crate) previous_spell: Option<ActionKey>,
    /// Prepared action and remaining ticks retained for Spell Save.
    pub(crate) interrupted: Option<(ActionKey, u32)>,
    /// An unmatched Rhythm press carries over to the caster's next chant.
    rhythm_presses: u8,
}

/// The global input visit precedes every actor callback. In particular, an
/// Auto caster may read a command issued by a later party slot.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct CastInput {
    pub(crate) attack: bool,
    pub(crate) attack_held: bool,
    pub(crate) up_pressed: bool,
    support_step: i8,
    pub(crate) technique: bool,
    pub(crate) guard: bool,
    pub(crate) delay_spell: bool,
}

/// Prepared Special Guard threat parameters, published when casting releases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CastingThreat {
    pub offensive: bool,
    pub element: Option<crate::Element>,
}

state_record! {
    #[derive(Debug, Clone)]
    pub struct CastingDefinition {
        /// An ordinary cast before applying the caster's timing, gestures and voice.
        pub fn new(aim: TechniqueTarget, release: Arc<crate::PreparedSpell>) -> Self {}

        /// Primary aim for casts without a party technique binding.
        pub aim: TechniqueTarget = aim,
        pub release_voice: Option<crate::Sound>,
        /// Replace the actor's idle hit armor when this cast begins.
        pub armor: Option<u8>,
        /// An authored duration or enemy action time takes precedence over profile + spell.
        pub duration_override: Option<u32>,
        /// Remaining cast ticks when the incantation begins, including its quiet tail.
        pub incantation_lead: Option<u32>,
        pub self_incantation_lead: Option<u32>,
        pub fallback_incantation_lead: Option<u32>,
        /// Ignore casting accelerators and saved progress for an authored fixed clock.
        pub fixed_timing: bool,
        /// Actor timing used by casting skills and Over Limit.
        pub profile_ticks: i16,
        /// Spell timing used by equipment that accelerates casting.
        pub spell_ticks: i16,
        pub recovery: u32,
        /// Optional authored opening and loop poses on the existing casting clock.
        pub chant: Vec<(u16, crate::AttackPose)>,
        pub release_pose: CastReleasePose,
        /// Hide held equipment only while this cast owns its chanting or release pose.
        pub hide_primary_weapons: bool,
        pub release: Arc<crate::PreparedSpell> = release,
        pub threat: Option<CastingThreat>,
    }
}

impl CastingDefinition {
    fn chant_pose(&self, battle: &mut Battle, actor: ActorId, age: u32) {
        for pose in due(&self.chant, age) {
            pose.play(battle, actor);
        }
    }

    fn duration(&self, profile_ticks: i16) -> u32 {
        self.duration_override.unwrap_or_else(|| {
            (i32::from(profile_ticks) + i32::from(self.spell_ticks)).max(0) as u32
        })
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub enum CastReleasePose {
    #[default]
    Ordinary,
    /// A scene-local gesture, independent of native common-motion roles and control mode.
    Authored(Option<crate::AttackPose>),
    /// Begin while chanting; resident spells wait for payment and gesture completion.
    Anticipated(Option<(MotionBinding, Pose)>),
    /// Fit the release gesture to the end of the scene transition.
    Scene {
        opening: Option<(MotionBinding, Pose)>,
        release: Option<(MotionBinding, Pose)>,
        at: u16,
    },
}

impl CastReleasePose {
    /// Resolve the model request once, including any loop offset from the caster profile.
    pub fn gesture(pose: crate::AttackPose, loop_start: f32) -> (MotionBinding, Pose) {
        (
            pose.clip,
            Pose {
                loop_start,
                ..pose.playback()
            },
        )
    }

    /// The same schedule selects both the pose to start and the pose that
    /// should still own the model before a later handoff.
    pub(crate) fn scene_pose(self, age: u32) -> Option<(u32, MotionBinding, Pose)> {
        let Self::Scene {
            at,
            opening,
            release,
        } = self
        else {
            return None;
        };
        let at = u32::from(at);
        let (start, (motion, pose)) = if age >= at {
            (at, release?)
        } else {
            (0, opening?)
        };
        Some((start, motion, pose))
    }

    pub(crate) fn play_scene(self, battle: &mut Battle, actor: ActorId, age: u32) {
        if let Some((at, motion, pose)) = self.scene_pose(age)
            && age == at
        {
            battle.request_pose(actor, Some(motion), pose);
        }
    }
}

impl Battle {
    pub(crate) fn spend_cast_overlimit(&mut self, actor: ActorId, action: ActionKey) -> Result<()> {
        if self
            .prepared
            .technique(actor, action)
            .is_some_and(|row| row.capabilities.requires_overlimit)
        {
            self.end_overlimit(actor)?;
        }
        Ok(())
    }

    fn replace_cast(&mut self, sequence: &mut Sequence) -> Option<CastReplacementTrigger> {
        if sequence.unison || self.unison.active() || self.update < self.finisher_ready_at {
            return None;
        }
        let actor = sequence.actor;
        let owner = &self.actors[actor];
        for rule in &self.prepared.actor_setup[actor].cast_replacements {
            // A finisher replaces the command even when its element would change the spell.
            if rule.input != sequence.tp_action
                || owner.tp < self.prepared.actions[rule.output].tp_cost
                || !self.finisher_output_allowed(actor, rule.output)
                || rule
                    .required_uses
                    .iter()
                    .any(|&(arte, minimum)| self.technique_uses(actor, arte).unwrap_or(0) < minimum)
            {
                continue;
            }
            let triggered = match rule.trigger {
                CastReplacementTrigger::Chance { one_in } => {
                    self.random.next_u16().is_multiple_of(one_in)
                }
                CastReplacementTrigger::SpendOverlimit => owner.overlimit.is_active(),
            };
            if !triggered {
                continue;
            }
            sequence.action = rule.output;
            sequence.tp_action = rule.output;
            sequence.elemental_change = false;
            sequence.definition = Arc::clone(&self.prepared.actions[rule.output]);
            // Admission recorded the base spell. Lock the combo only once it becomes a finisher.
            if let Some(row) = self.prepared.technique(actor, rule.output)
                && row.capabilities.family == Some(ArteFamily::Finisher)
            {
                self.runtime[actor]
                    .combo
                    .record(rule.output, Some(row.capabilities));
            }
            let trigger = rule.trigger;
            self.snapshot_technique_proficiency(actor, rule.output);
            return Some(trigger);
        }
        None
    }

    fn request_cast_pose(
        &mut self,
        actor: ActorId,
        remaining: u32,
        motion: MotionBinding,
        mut pose: Pose,
    ) {
        let Some(duration) = self
            .models
            .as_ref()
            .and_then(|models| models.motion_duration(actor, motion.clip))
        else {
            return;
        };
        let lead = (duration / pose.rate) as u32 + u32::from(pose.blend);
        if (1..=lead).contains(&remaining) {
            pose.restart = false;
            self.request_pose(actor, Some(motion), pose);
        }
    }

    pub(crate) fn advance_cast_recovery_pose(&mut self, actor: ActorId, remaining: u32) {
        if let Some(model) = self
            .models
            .as_ref()
            .and_then(|models| models.definition(actor))
            && let Some(clip) = model.reactions.cast_recovery
        {
            self.request_cast_pose(actor, remaining, model.binding(clip), Pose::default());
        }
    }

    pub(crate) fn cast_hides_primary_weapons(&self, actor: ActorId) -> bool {
        let (Some(models), Some((_, sequence))) =
            (&self.models, self.runtime[actor].task().action())
        else {
            return false;
        };
        let ActionExecution::Casting(cast) = &sequence.definition.execution else {
            return false;
        };
        if !cast.hide_primary_weapons
            || !self.actors[actor].available()
            || !matches!(
                sequence.execution,
                Execution::Casting(_) | Execution::Recovering { .. }
            )
        {
            return false;
        }
        let (Some(model), Some(pose)) = (
            models.definition(actor),
            models.main_motion_observation(actor),
        ) else {
            return false;
        };
        [model.reactions.chant, model.reactions.cast].contains(&Some(pose.clip))
            || matches!(cast.release_pose, CastReleasePose::Scene { opening: Some((motion, _)), .. }
                 if motion == model.binding(pose.clip))
    }

    pub(crate) fn learning_actor(&self) -> Option<ActorId> {
        self.sequences().find_map(|(_, s)| {
            (s.learning
                || s.cast_run()
                    .is_some_and(|cast| cast.stage == CastStage::Learning))
            .then_some(s.actor)
        })
    }

    pub(crate) fn clear_cast_memory(&mut self, actor: ActorId) {
        let state = &mut self.actors[actor].casting_state;
        state.previous_spell = None;
        state.interrupted = None;
    }

    pub(crate) fn sample_cast_inputs(&mut self, inputs: &[crate::ControlInput]) {
        self.cast_inputs.fill(CastInput::default());
        for input in inputs {
            let slot = self.actors[input.actor].control_slot.index();
            let sample = &mut self.cast_inputs[slot];
            // Several actors can retain one physical slot. A filtered Auto
            // callback sample must not erase another sample of that channel.
            sample.attack |= input.attack.pressed;
            sample.attack_held |= input.attack.held;
            sample.up_pressed |= input.vertical_pressed > 0;
            if input.cast_target_step != 0 {
                sample.support_step = input.cast_target_step;
            }
            sample.technique |= input.technique.held;
            sample.guard |= input.guard.held;
            sample.delay_spell |= input.delay_spell.held;
        }
    }

    pub(crate) fn cast_guard_requested(&self, actor: ActorId) -> bool {
        let owner = &self.actors[actor];
        self.phase() == BattlePhase::Combat
            && owner.available()
            && matches!(owner.control, Control::Manual | Control::SemiAuto)
            && self.cast_inputs[owner.control_slot.index()].guard
    }

    /// Manual and Semi read Techs; Auto reads the issuing controller’s captured Delay Spell
    /// mapping while its command is pending. Holding the button gates release but does not stop
    /// a positive countdown.
    pub(crate) fn cast_delay_requested(&self, actor: ActorId) -> bool {
        match self.actors[actor].control {
            Control::Manual | Control::SemiAuto => {
                self.cast_inputs[self.actors[actor].control_slot.index()].technique
            }
            Control::Auto => self
                .pending_technique_issuer(actor)
                .is_some_and(|slot| self.cast_inputs[slot.index()].delay_spell),
            Control::Enemy => false,
        }
    }

    pub(crate) fn cast_interrupted(&self, actor: ActorId, action: ActionKey) -> bool {
        self.has_pending_item(actor)
            || self
                .pending_technique(actor)
                .is_some_and(|pending| pending != action)
            || self.special_guard_threat_pending(actor)
    }

    fn cancel_cast(&mut self, actor: ActorId, cues: &mut Vec<Cue>) {
        self.stop_voice(actor, VoicePriority::Action, cues);
        self.clear_cast_memory(actor);
    }
}

const UNISON_CHANT_TICKS: u32 = 30;
const CHARGE_POWER_INTERVAL: u32 = 6;
const CHANT_EFFECT_INTERVAL: u32 = 8;
const CHARGED_EFFECT_INTERVAL: u32 = 32;
const MAX_CHARGED_POWER: u8 = 150;
const NIMBLE_RECOVERY_TICKS: u32 = 30;
pub(crate) const LEARNING_HOLD_TICKS: u16 = 60;

#[derive(Clone, Copy, PartialEq, Eq)]
enum CastStage {
    Chanting,
    Learning,
    AnticipatedRelease,
    ReleasePose(u16),
    SceneRecovery(u32),
}

state_record! {
    /// One cast owns its policy until recovery. The released spell is a separate
    /// resident, so interrupting its caster never cancels an already released spell.
    #[derive(Clone)]
    pub(crate) struct CastRun {
        fn new(battle: &mut Battle, sequence: &mut Sequence) -> Self {
            // The queue retains the learned command through an elemental change or finisher.
            let command = sequence.tp_action;
            let replacement = battle.replace_cast(sequence);
            let definition = sequence.cast();
            let actor = sequence.actor;
            let remaining = Self::chant_ticks(battle, sequence);
            let support_target = (!sequence.unison
                && battle
                    .prepared
                    .technique(actor, sequence.action)
                    .is_some_and(|row| row.capabilities.target == TechniqueTarget::Ally))
            .then(|| battle.runtime[actor].support_target);
        }

        /// Keep a retryable command in the queue even when the cast becomes a hidden arte.
        command: ActionKey = command,
        /// Several triggers can select the same spell with different release costs.
        spend_overlimit: bool =
            matches!(replacement, Some(CastReplacementTrigger::SpendOverlimit)),
        pub(crate) held: bool,
        pub(crate) remaining: u32 = remaining,
        support_cursor: Option<crate::ControllerPort> =
            support_target.map(|id| battle.actors[id].control_slot),
        feedback_age: u32,
        previous_remaining: u32 = remaining,
        // Moving the cursor later does not change the selected line.
        self_incantation_lead: Option<u32> = definition
            .self_incantation_lead
            .filter(|_| support_target == Some(actor)),
        chant_requested: bool,
        stage: CastStage = CastStage::Chanting,
    }
}

impl CastRun {
    pub(crate) fn haste_eligible(&self) -> bool {
        self.stage == CastStage::Chanting
    }

    pub(crate) fn releasing(&self) -> bool {
        !matches!(self.stage, CastStage::Chanting | CastStage::Learning)
    }

    /// A zero step observes the current portrait. Navigation skips empty slots,
    /// but keeps fallen and petrified party members available for selection.
    pub(crate) fn support_target(
        &self,
        battle: &Battle,
        sequence: &Sequence,
        step: i8,
    ) -> Option<CastTarget> {
        let cursor = self.support_cursor?.index() as i8;
        let owner = sequence.actor;
        if self.stage != CastStage::Chanting
            || !matches!(
                battle.actors[owner].control,
                Control::Manual | Control::SemiAuto
            )
        {
            return None;
        }
        let technique = battle.prepared.technique(owner, sequence.action)?;
        let slots = crate::PARTY_CAPACITY as i8;
        for distance in 1..=slots {
            let slot = (cursor + distance * step).rem_euclid(slots) as usize;
            if let Some((actor, recipient)) =
                battle.actor_ids().zip(&battle.actors).find(|(_, actor)| {
                    actor.side == Side::Party
                        && actor.availability != ActorAvailability::Absent
                        && actor.control_slot.index() == slot
                })
            {
                // Charge can mark any portrait, and revival can mark a petrified ally.
                // The spell checks who can receive its benefit when it lands.
                let eligible = matches!(
                    sequence.cast().release.policy,
                    SpellPolicy::TransferRecovery { .. }
                ) || battle.prepared_target_eligible(owner, technique, actor)
                    || (recipient.is_petrified() && technique.capabilities.revives);
                return Some(CastTarget { actor, eligible });
            }
        }
        None
    }

    fn feedback(&mut self, battle: &Battle, sequence: &Sequence, cues: &mut Vec<Cue>) {
        // A resumed or accelerated cast may begin after the long line's
        // lead. Each threshold can trigger once, including across haste steps.
        let previous = std::mem::replace(&mut self.previous_remaining, self.remaining);
        let crossed = |lead| self.remaining < lead && lead <= previous;
        let cast = sequence.cast();
        let phase = if let Some(lead) = self.self_incantation_lead {
            crossed(lead).then_some(CastPhase::SelfIncantation)
        } else if cast.incantation_lead.is_some_and(crossed) {
            self.chant_requested = true;
            Some(CastPhase::Incantation)
        } else {
            cast.fallback_incantation_lead
                .is_some_and(crossed)
                .then_some(CastPhase::FallbackIncantation {
                    retry: self.chant_requested,
                })
        };
        // Observe the selected ally until release, when the spell can
        // choose a fallback recipient. A due chant supersedes the response.
        let actor = sequence.actor;
        let owner = &battle.actors[actor];
        let target = battle.runtime[actor].support_target;
        let lost = (!sequence.unison
            && owner.side == Side::Party
            && owner.control == Control::Auto
            && !battle.actors[target].available()
            && battle
                .prepared
                .technique(actor, sequence.action)
                .is_some_and(|row| row.capabilities.healing))
        .then_some(CastPhase::HealingTargetLost {
            chant_due: phase.is_some(),
        });
        for phase in lost.into_iter().chain(phase) {
            cues.push(phase.cue(sequence.actor, sequence.action, None));
        }
        self.chant_effects(sequence, cues);
    }

    fn chant_effects(&mut self, sequence: &Sequence, cues: &mut Vec<Cue>) {
        // Admission owns age zero; periodic artwork begins on the first casting update.
        let elapsed = self.feedback_age;
        self.feedback_age += 1;
        for (interval, phase, enabled) in [
            (CHARGED_EFFECT_INTERVAL, CastPhase::Charged, self.held),
            (CHANT_EFFECT_INTERVAL, CastPhase::Chanting, true),
        ] {
            if enabled && elapsed.is_multiple_of(interval) {
                cues.push(phase.cue(sequence.actor, sequence.action, None));
            }
        }
    }

    pub(crate) fn save_progress(&self, actor: &mut Actor, action: ActionKey) {
        if self.stage == CastStage::Chanting {
            actor.casting_state.interrupted = Some((action, self.remaining));
        }
    }

    /// Every two Attack presses remove one cast tick.
    fn rhythm(&mut self, battle: &mut Battle, actor: ActorId) {
        let owner = &mut battle.actors[actor];
        if self.remaining > 0
            && owner.side == Side::Party
            && owner.equipment.casting.rhythm
            && battle.cast_inputs[owner.control_slot.index()].attack
        {
            owner.casting_state.rhythm_presses += 1;
            if owner.casting_state.rhythm_presses == 2 {
                owner.casting_state.rhythm_presses = 0;
                self.remaining -= 1;
            }
        }
    }

    fn chant_ticks(battle: &mut Battle, sequence: &Sequence) -> u32 {
        let actor = sequence.actor;
        let definition = sequence.cast();
        if sequence.unison {
            UNISON_CHANT_TICKS
        } else if definition.fixed_timing || definition.release.summon.is_some() {
            definition.duration(definition.profile_ticks).max(1)
        } else {
            let owner = &battle.actors[actor];
            let traits = if owner.side == Side::Party {
                owner.equipment.casting
            } else {
                Default::default()
            };
            let memory = owner.casting_state;
            let resumed = memory.interrupted.filter(|&(action, remaining)| {
                traits.spell_save && action == sequence.action && remaining > 0
            });
            let profile_ticks = battle.runtime[actor]
                .enemy_cast_base_ticks
                .unwrap_or(definition.profile_ticks);
            let mut duration = i64::from(definition.duration(profile_ticks));
            let profile_ticks = i64::from(profile_ticks);
            let reprise = traits.reprise && memory.previous_spell == Some(sequence.action);
            for (enabled, divisor) in [
                (owner.overlimit.is_active(), 2),
                (traits.speed_cast, 4),
                (traits.angel_song, 2),
                (reprise, 2),
            ] {
                if enabled {
                    duration -= profile_ticks.div_euclid(divisor);
                }
            }
            if duration != 0
                && owner
                    .conditions
                    .effective()
                    .contains(Condition::CastingSpeed)
            {
                duration -= i64::from(definition.spell_ticks).div_euclid(4);
            }
            let chant = i64::from(owner.conditions.magnitude(Condition::ShortChant))
                + i64::from(owner.conditions.magnitude(Condition::LongChant));
            duration -= duration.max(0) * chant / 100;
            let duration = resumed.map_or(
                duration.clamp(0, i64::from(u32::MAX)) as u32,
                |(_, remaining)| remaining,
            );
            crate::tp::initialize_random_clock(owner, resumed.is_some(), duration, || {
                battle.random.next_u16() % 100
            })
            .max(1)
        }
    }

    fn hold(self, tick: ActionTick<'_>) -> ActionStep {
        tick.resume(Execution::Casting(Some(self)))
    }

    fn commit(mut self, mut tick: ActionTick<'_>, store: bool) -> ActionStep {
        let (battle, _, sequence, cues) = tick.parts();
        let actor = sequence.actor;
        let reject = |tick: ActionTick<'_>, reason| {
            tick.battle.cancel_cast(actor, tick.cues);
            tick.cues.push(Cue::Rejected { actor, reason });
            tick.resume(Execution::Cancelled)
        };
        let lucky = if sequence.unison {
            if sequence.cast().release.summon.is_some() {
                return reject(tick, Rejection::Unavailable);
            }
            false
        } else {
            let quote = battle.resolved_action_quote(actor, sequence.tp_action, sequence.action);
            if u32::from(battle.actors[actor].tp) < quote {
                return reject(tick, Rejection::InsufficientTp);
            }
            let learned = if store {
                None
            } else {
                battle.commit_cast_use(sequence, cues)?
            };
            if let Some(action) = learned {
                let definition = Arc::clone(&battle.prepared.actions[action]);
                requirements!("learned spell has no prepared cast" =>
                    matches!(definition.execution, ActionExecution::Casting(_))
                );
                self.spend_overlimit = false;
                // Learning skips the spell's normal startup.
                battle.spend_cast_overlimit(actor, action)?;
                sequence.action = action;
                sequence.definition = definition;
                battle.snapshot_technique_proficiency(actor, action);
                self.stage = CastStage::Learning;
                false
            } else {
                let lucky = battle.pay_spell_cost(actor, quote);
                // Storage retains the requested spell and its existing payment order.
                if store {
                    let _ = battle.commit_cast_use(sequence, cues)?;
                }
                lucky
            }
        };
        battle.clear_matching_technique_command(actor, self.command);
        let owner = &mut battle.actors[actor];
        if lucky && !store {
            cues.push(Cue::ExSkillLabel {
                actor,
                position: owner.condition_label_origin(),
            });
        }
        owner.casting_state.interrupted = None;
        if store {
            battle.store_committed_cast(actor, sequence.action, cues);
            return tick.resume(Execution::Finished);
        }
        if self.stage == CastStage::Learning {
            battle.request_timed_hold(LEARNING_HOLD_TICKS, None);
            return self.hold(tick);
        }
        self.begin_release(tick)
    }

    fn release_gesture(battle: &Battle, sequence: &Sequence) -> CastReleasePose {
        let actor = &battle.actors[sequence.actor];
        match sequence.cast().release_pose {
            CastReleasePose::Anticipated(_)
                if actor.side == Side::Party
                    && (sequence.unison || actor.control != Control::Auto) =>
            {
                CastReleasePose::Ordinary
            }
            pose => pose,
        }
    }

    fn begin_release(mut self, mut tick: ActionTick<'_>) -> ActionStep {
        let (battle, _, sequence, _) = tick.parts();
        let actor = sequence.actor;
        // An interrupted chant or a stored spell never enters the release pose.
        battle.ledger.achievements[actor].attacked_or_hit = true;
        let definition = sequence.cast();
        let transition = definition.release.transition_ticks;
        let summon = definition.release.summon.is_some();
        let party = battle.actors[actor].side == Side::Party;
        self.held = false;
        use CastReleasePose::*;
        match Self::release_gesture(battle, sequence) {
            Authored(Some(pose)) => {
                pose.play(battle, actor);
                self.stage = CastStage::AnticipatedRelease;
            }
            // Stored scenes register on the payment update and own their
            // transition; resident effects wait for the gesture to finish.
            Anticipated(release) if transition == 0 => {
                if !party && let Some((motion, mut pose)) = release {
                    // Enemies finish chanting before beginning the release gesture.
                    pose.frame = 0.;
                    pose.blend = Pose::default().blend;
                    battle.request_pose(actor, Some(motion), pose);
                }
                self.stage = CastStage::AnticipatedRelease;
            }
            Ordinary if !summon => battle.model_requests.push(ModelRequest::Common {
                actor,
                pose: CommonPose::Cast,
            }),
            Scene { at, .. } => {
                requirements!("cast handoff must lie within the spell transition" =>
                    at <= transition
                );
                definition.release_pose.play_scene(battle, actor, 0);
            }
            _ => {}
        }
        // Resident spells wait for the release pose; stored scenes own a transition.
        if self.stage == CastStage::Chanting
            && party
            && transition == 0
            && !summon
            && !matches!(definition.release_pose, Authored(_))
            && let Some(model) = battle
                .models
                .as_ref()
                .and_then(|models| models.definition(actor))
            && let Some(clip) = model.reactions.cast
        {
            self.stage = CastStage::ReleasePose(clip);
        }
        if self.stage != CastStage::Chanting {
            return self.hold(tick);
        }
        self.release(tick)
    }

    fn release(mut self, mut tick: ActionTick<'_>) -> ActionStep {
        let (battle, id, sequence, cues) = tick.parts();
        let actor = sequence.actor;
        sequence.target = battle.spell_target(actor, sequence.action);
        let definition = sequence.cast();
        if let Some(technique) = battle.prepared.technique(actor, sequence.action) {
            battle.ledger.achievements[actor].release_spell(technique.element);
        }
        let started =
            battle.dispatch_spell(actor, sequence.action, SpellSlot::Primary, Some(id), cues)?;
        if started && self.spend_overlimit {
            battle.end_overlimit(actor)?;
        }
        // Keep the local gesture's final sample on this release update, before
        // ordinary recovery can choose idle without a native common-motion role.
        if matches!(definition.release_pose, CastReleasePose::Authored(Some(_))) {
            battle.hold_pose(actor);
        }
        if let Some(threat) = definition.threat {
            battle.publish_special_guard_threat(actor, sequence.target, threat);
        }
        let owner = &mut battle.actors[actor];
        owner.casting_state.previous_spell = Some(sequence.action);
        if definition.release.summon.is_some() {
            // The cinematic completes this action at its restore boundary.
            return self.hold(tick);
        }
        let recovery = if owner.side == Side::Party && owner.equipment.casting.nimble {
            NIMBLE_RECOVERY_TICKS
        } else {
            definition.recovery
        };
        if definition.release.transition_ticks > 0 {
            self.stage = CastStage::SceneRecovery(recovery);
            self.hold(tick)
        } else {
            Ok(Some(recovery))
        }
    }

    fn step(mut self, mut tick: ActionTick<'_>) -> ActionStep {
        let (battle, id, sequence, cues) = tick.parts();
        let actor = sequence.actor;

        let definition = sequence.cast();
        let occupied = battle.spell_active(actor, SpellSlot::Primary);
        if battle.phase() != BattlePhase::Combat {
            battle.cancel_cast(actor, cues);
            return tick.resume(Execution::Cancelled);
        }
        let awaiting_scene = self.remaining == 0
            && !sequence.unison
            && definition.release.transition_ticks != 0
            && battle.stored_cast_blocked();
        // Guard release and recovery on the live gesture. Switching an automatic
        // caster to manual control can change that gesture during the wait.
        let playing = || {
            battle.models.as_ref().is_some_and(|models| {
                !models.motion_finished_this_update(actor, battle.actors[actor].hit_stop == 0)
            })
        };
        use CastReleasePose::{Anticipated, Authored, Scene};
        match self.stage {
            CastStage::Chanting => {}
            CastStage::Learning if awaiting_scene => return self.hold(tick),
            CastStage::Learning => {
                self.stage = CastStage::Chanting;
                return self.begin_release(tick);
            }
            CastStage::SceneRecovery(recovery) => {
                // A long release pose can outlast scene framing. Finish its first
                // cycle before recovery, without waiting for the independent spell.
                if let Scene { release, .. } = definition.release_pose {
                    if release.is_some() && playing() {
                        return self.hold(tick);
                    }
                    cues.push(CastPhase::Released.cue(actor, sequence.action, Some(id)));
                }
                return Ok(Some(recovery));
            }
            CastStage::AnticipatedRelease => {
                if matches!(
                    Self::release_gesture(battle, sequence),
                    Anticipated(Some(_)) | Authored(Some(_))
                ) && playing()
                {
                    return self.hold(tick);
                }
                self.stage = CastStage::Chanting;
                return self.release(tick);
            }
            CastStage::ReleasePose(clip) => {
                if !occupied
                    && let Some(motion) = battle
                        .models
                        .as_ref()
                        .and_then(|m| m.main_motion_observation(actor))
                    && motion.clip == clip
                    && !motion.repeat
                    && motion.frame >= motion.end
                {
                    return self.release(tick);
                }
                return self.hold(tick);
            }
        }
        definition.chant_pose(battle, actor, sequence.age);
        if let CastReleasePose::Anticipated(Some((motion, pose))) =
            Self::release_gesture(battle, sequence)
            && (battle.actors[actor].side == Side::Party || definition.release.transition_ticks > 0)
        {
            battle.request_cast_pose(actor, self.remaining, motion, pose);
        }
        let primary = battle.action_substep.is_none();
        if !sequence.unison {
            let step = battle.cast_inputs[battle.actors[actor].control_slot.index()].support_step;
            if primary
                && step != 0
                && let Some(target) = self.support_target(battle, sequence, step)
            {
                self.support_cursor = Some(battle.actors[target.actor].control_slot);
                battle.runtime[actor].support_target =
                    if target.eligible { target.actor } else { actor };
            }
            let remaining = self.remaining;
            let guard = battle.cast_guard_requested(actor);
            // A replacement finisher bypasses both Delay Spell and Spell Charge.
            let can_charge = remaining == 0
                && battle
                    .prepared
                    .technique(actor, sequence.action)
                    .is_none_or(|row| row.capabilities.family != Some(ArteFamily::Finisher));
            self.held = can_charge && (battle.cast_delay_requested(actor) || guard && self.held);
            if can_charge && battle.store_cast_requested(actor, sequence.action)? {
                return self.commit(tick, true);
            }
            if remaining > 0 && (guard || battle.cast_interrupted(actor, self.command)) {
                // A circle due on this update outlives the interrupted cast.
                self.chant_effects(sequence, cues);
                battle.cancel_cast(actor, cues);
                return tick.resume(Execution::Cancelled);
            }
        }
        if self.remaining == 0 && !occupied && !self.held && !awaiting_scene {
            return self.commit(tick, false);
        }
        if !sequence.unison && primary && definition.release.summon.is_none() {
            self.rhythm(battle, actor);
        }
        if !occupied {
            self.remaining = self.remaining.saturating_sub(1);
        }
        if self.held
            && sequence.age.is_multiple_of(CHARGE_POWER_INTERVAL)
            && battle.actors[actor].casting_state.power_percent < MAX_CHARGED_POWER
        {
            battle.actors[actor].casting_state.power_percent += 1;
        }
        if sequence.unison || primary {
            self.feedback(battle, sequence, cues);
        }
        self.hold(tick)
    }
}

#[cfg(test)]
mod tests;
