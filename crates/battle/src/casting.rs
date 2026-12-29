//! Casting progress, payment, storage and independent spell release.
use crate::conditions::Condition;
use crate::{ActionExecution, ActionKey, ActorId, Battle, Cue};
use anyhow::{Result, ensure};
use std::sync::Arc;

impl crate::prepare::BattleResources {
    pub(crate) fn casting(&self, action: crate::ActionKey) -> Option<&CastingDefinition> {
        match &self.actions.get(action)?.execution {
            ActionExecution::Casting(cast) => Some(cast),
            _ => None,
        }
    }
}

/// An ordinary cast can become a prepared spell after its training requirements are met.
#[derive(Debug, Clone)]
pub struct CastReplacement {
    pub input: crate::ActionKey,
    pub output: crate::ActionKey,
    pub required_uses: Vec<(crate::TechniqueId, u16)>,
    pub trigger: CastReplacementTrigger,
}

#[derive(Debug, Clone, Copy)]
pub enum CastReplacementTrigger {
    Chance {
        one_in: u16,
    },
    /// Consume Over Limit when this replacement starts its release.
    SpendOverlimit,
}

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

#[derive(Clone)]
pub(crate) enum CastingRun {
    Starting,
    Running(CastRun),
}

pub(crate) fn step(
    battle: &mut Battle,
    id: crate::ActionId,
    sequence: &mut crate::action::Sequence,
    run: CastingRun,
    cues: &mut Vec<Cue>,
) -> Result<Option<u32>> {
    match run {
        CastingRun::Starting => {
            let cast = CastRun::new(battle, sequence);
            let actor = sequence.actor;
            // Choose the replacement before consuming the input spell's Over Limit.
            // A spending replacement pays once, when it actually releases.
            if !sequence.unison && !cast.spend_overlimit {
                battle.spend_cast_overlimit(actor, cast.command)?;
            }
            // Block Magic retains this history even after an interrupted cast.
            battle.runtime[actor.index()].has_cast_spell = true;
            if let Some(threshold) = cast.definition.armor {
                let armor = &mut battle.actors[actor.index()].reaction.armor;
                armor.threshold = threshold;
                armor.received = 0;
            }
            if cast.definition.chant.is_empty() {
                battle.model_requests.push(crate::ModelRequest::Common {
                    actor,
                    pose: crate::CommonPose::Chant,
                });
            } else {
                cast.chant_pose(battle, actor, 0);
            }
            cues.push(Cue::Casting {
                source: None,
                actor,
                action: sequence.action,
                phase: CastPhase::Started,
            });
            sequence.execution = crate::action::Execution::Casting(CastingRun::Running(cast));
        }
        CastingRun::Running(mut cast) => match cast.step(battle, id, sequence, cues)? {
            Progress::Casting => {
                sequence.execution = crate::action::Execution::Casting(CastingRun::Running(cast))
            }
            Progress::Recovery(remaining) => return Ok(Some(remaining)),
            Progress::Finished => sequence.execution = crate::action::Execution::Finished,
            Progress::Cancelled => sequence.execution = crate::action::Execution::Cancelled,
        },
    }
    Ok(None)
}

/// Live equipped casting operands. Recipe validation remains in party preparation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CastingTraits {
    pub speed_cast: bool,
    pub angel_song: bool,
    pub rhythm: bool,
    pub spell_save: bool,
    pub reprise: bool,
    pub nimble: bool,
    pub quick: bool,
    pub random: bool,
    pub reducer: bool,
    pub lucky_magic: bool,
}

/// Repeated and interrupted cast memories survive ordinary actor resets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CastingState {
    /// Live spell strength, shared by the caster's already released contacts.
    pub power_percent: u8,
    pub(crate) previous_spell: Option<crate::ActionKey>,
    /// Prepared action and remaining ticks retained for Spell Save.
    pub(crate) interrupted: Option<(crate::ActionKey, u32)>,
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

#[derive(Debug, Clone)]
pub struct CastingDefinition {
    /// Primary aim for casts without a party technique binding.
    pub aim: crate::TechniqueTarget,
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
    pub release: Arc<crate::PreparedSpell>,
    pub threat: Option<CastingThreat>,
}

impl CastingDefinition {
    /// An ordinary cast before applying the caster's timing, gestures and voice.
    pub fn new(aim: crate::TechniqueTarget, release: Arc<crate::PreparedSpell>) -> Self {
        Self {
            aim,
            release_voice: None,
            armor: None,
            duration_override: None,
            incantation_lead: None,
            self_incantation_lead: None,
            fallback_incantation_lead: None,
            fixed_timing: false,
            profile_ticks: 0,
            spell_ticks: 0,
            recovery: 0,
            chant: Vec::new(),
            release_pose: CastReleasePose::Ordinary,
            hide_primary_weapons: false,
            release,
            threat: None,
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
    Anticipated {
        release: Option<crate::AttackPose>,
        release_loop_start: f32,
    },
    /// Fit the release gesture to the end of the scene transition.
    Scene {
        opening: Option<crate::AttackPose>,
        release: Option<crate::AttackPose>,
        release_loop_start: f32,
        at: u16,
    },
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

    fn replace_cast(
        &mut self,
        sequence: &mut crate::action::Sequence,
    ) -> Option<CastReplacementTrigger> {
        if sequence.unison || self.unison.active() || self.update < self.finisher_ready_at {
            return None;
        }
        let actor = sequence.actor;
        let owner = &self.actors[actor.index()];
        for rule in &self.prepared.actor_setup[actor.index()].cast_replacements {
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
                && row.capabilities.family == Some(crate::ArteFamily::Finisher)
            {
                self.runtime[actor.index()]
                    .combo
                    .record(rule.output, Some(row.capabilities));
            }
            let trigger = rule.trigger;
            self.snapshot_technique_proficiency(actor, rule.output);
            return Some(trigger);
        }
        None
    }

    pub(crate) fn advance_cast_recovery_pose(&mut self, actor: ActorId, remaining: u32) {
        let Some(models) = &self.models else {
            return;
        };
        let Some(model) = models.definition(actor) else {
            return;
        };
        let Some(clip) = model.reactions.cast_recovery else {
            return;
        };
        let pose = crate::Pose {
            restart: false,
            ..Default::default()
        };
        let Some(duration) = models.motion_duration(actor, clip) else {
            return;
        };
        let duration = (duration / pose.rate) as u32 + u32::from(pose.blend);
        if remaining > 0 && remaining <= duration {
            self.request_pose(
                actor,
                Some(crate::MotionBinding {
                    model: model.resource,
                    clip,
                }),
                pose,
            );
        }
    }

    pub(crate) fn cast_hides_primary_weapons(&self, actor: ActorId) -> bool {
        if !self.actors[actor.index()].available() {
            return false;
        }
        let Some(models) = &self.models else {
            return false;
        };
        let (Some(model), Some(pose)) = (
            models.definition(actor),
            models.main_motion_observation(actor),
        ) else {
            return false;
        };
        self.sequences().any(|(_, sequence)| {
            if sequence.actor != actor
                || !matches!(
                    &sequence.execution,
                    crate::action::Execution::Casting(_)
                        | crate::action::Execution::Recovering { .. }
                )
            {
                return false;
            }
            let ActionExecution::Casting(cast) = &sequence.definition.execution else {
                return false;
            };
            cast.hide_primary_weapons
                && (model.reactions.chant == Some(pose.clip)
                    || model.reactions.cast == Some(pose.clip)
                    || matches!(cast.release_pose, CastReleasePose::Scene { opening: Some(opening), .. }
                        if opening.motion.model == model.resource && opening.motion.clip == pose.clip))
        })
    }

    pub(crate) fn learning_actor(&self) -> Option<ActorId> {
        self.sequences().find_map(|(_, sequence)| {
            (sequence.learning
                || matches!(
                    &sequence.execution,
                    crate::action::Execution::Casting(CastingRun::Running(cast)) if cast.stage == CastStage::Learning
                ))
            .then_some(sequence.actor)
        })
    }

    pub(crate) fn clear_cast_memory(&mut self, actor: ActorId) {
        let state = &mut self.actors[actor.index()].casting_state;
        state.previous_spell = None;
        state.interrupted = None;
    }

    pub(crate) fn sample_cast_inputs(&mut self, inputs: &[crate::ControlInput]) {
        self.cast_inputs.fill(CastInput::default());
        for input in inputs {
            let slot = self.actors[input.actor.index()].control_slot.index();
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
        let owner = &self.actors[actor.index()];
        self.phase() == crate::BattlePhase::Combat
            && owner.available()
            && matches!(
                owner.control,
                crate::Control::Manual | crate::Control::SemiAuto
            )
            && self.cast_inputs[owner.control_slot.index()].guard
    }

    /// Manual and Semi read Techs; Auto reads the issuing controller’s captured Delay Spell
    /// mapping while its command is pending. Holding the button gates release but does not stop
    /// a positive countdown.
    pub(crate) fn cast_delay_requested(&self, actor: ActorId) -> bool {
        match self.actors[actor.index()].control {
            crate::Control::Manual | crate::Control::SemiAuto => {
                self.cast_inputs[self.actors[actor.index()].control_slot.index()].technique
            }
            crate::Control::Auto => self
                .pending_technique_issuer(actor)
                .is_some_and(|slot| self.cast_inputs[slot.index()].delay_spell),
            crate::Control::Enemy => false,
        }
    }

    pub(crate) fn cast_command_changed(&self, actor: ActorId, action: crate::ActionKey) -> bool {
        self.pending_technique(actor)
            .is_some_and(|pending| pending != action)
    }

    fn cancel_cast(&mut self, actor: ActorId, cues: &mut Vec<Cue>) {
        self.stop_voice(actor, crate::VoicePriority::Action, cues);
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

pub(crate) enum Progress {
    Casting,
    Recovery(u32),
    Finished,
    Cancelled,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CastStage {
    Chanting,
    Learning,
    AnticipatedRelease,
    ReleasePose(u16),
    SceneRecovery(u32),
}

/// One cast owns its policy until recovery. The released spell is a separate
/// resident, so interrupting its caster never cancels an already released spell.
#[derive(Clone)]
pub(crate) struct CastRun {
    /// Keep a retryable command in the queue even when the cast becomes a hidden arte.
    command: crate::ActionKey,
    /// Several triggers can select the same spell with different release costs.
    spend_overlimit: bool,
    pub(crate) held: bool,
    pub(crate) remaining: u32,
    support_cursor: Option<crate::ControllerPort>,
    feedback_age: u32,
    previous_remaining: u32,
    self_incantation_lead: Option<u32>,
    chant_requested: bool,
    stage: CastStage,
    definition: Arc<CastingDefinition>,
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
        sequence: &crate::action::Sequence,
        step: i8,
    ) -> Option<crate::CastTarget> {
        let cursor = self.support_cursor?.index() as i8;
        let owner = sequence.actor;
        if self.stage != CastStage::Chanting
            || !matches!(
                battle.actors[owner.index()].control,
                crate::Control::Manual | crate::Control::SemiAuto
            )
        {
            return None;
        }
        let technique = battle.prepared.technique(owner, sequence.action)?;
        let slots = crate::PARTY_CAPACITY as i8;
        for distance in 1..=slots {
            let slot = (cursor + distance * step).rem_euclid(slots) as usize;
            if let Some((index, recipient)) = battle.actors.iter().enumerate().find(|(_, actor)| {
                actor.side == crate::Side::Party
                    && actor.availability != crate::ActorAvailability::Absent
                    && actor.control_slot.index() == slot
            }) {
                let actor = ActorId(index as u8);
                // Charge can mark any portrait, and revival can mark a petrified ally.
                // The spell checks who can receive its benefit when it lands.
                let eligible = matches!(
                    self.definition.release.policy,
                    crate::SpellPolicy::TransferRecovery { .. }
                ) || battle.prepared_target_eligible(owner, technique, actor)
                    || (recipient.is_petrified() && technique.capabilities.revives);
                return Some(crate::CastTarget { actor, eligible });
            }
        }
        None
    }

    fn chant_pose(&self, battle: &mut Battle, actor: ActorId, age: u32) {
        for &(_, pose) in self
            .definition
            .chant
            .iter()
            .filter(|(at, _)| u32::from(*at) == age)
        {
            pose.play(battle, actor.index());
        }
    }

    fn feedback(
        &mut self,
        battle: &Battle,
        sequence: &crate::action::Sequence,
        cues: &mut Vec<Cue>,
    ) {
        // A resumed or accelerated cast may begin after the long line's
        // lead. Each threshold can trigger once, including across haste steps.
        let previous = std::mem::replace(&mut self.previous_remaining, self.remaining);
        let crossed = |lead| self.remaining < lead && lead <= previous;
        let phase = if let Some(lead) = self.self_incantation_lead {
            crossed(lead).then_some(CastPhase::SelfIncantation)
        } else if self.definition.incantation_lead.is_some_and(crossed) {
            self.chant_requested = true;
            Some(CastPhase::Incantation)
        } else if self
            .definition
            .fallback_incantation_lead
            .is_some_and(crossed)
        {
            Some(CastPhase::FallbackIncantation {
                retry: self.chant_requested,
            })
        } else {
            None
        };
        // Observe the selected ally until release, when the spell can
        // choose a fallback recipient. A due chant supersedes the response.
        let actor = sequence.actor;
        let owner = &battle.actors[actor.index()];
        let target = battle.runtime[actor.index()].support_target;
        let lost = (!sequence.unison
            && owner.side == crate::Side::Party
            && owner.control == crate::Control::Auto
            && !battle.actors[target.index()].available()
            && battle
                .prepared
                .technique(actor, sequence.action)
                .is_some_and(|row| row.capabilities.healing))
        .then_some(CastPhase::HealingTargetLost {
            chant_due: phase.is_some(),
        });
        for phase in lost.into_iter().chain(phase) {
            cues.push(Cue::Casting {
                source: None,
                actor,
                action: sequence.action,
                phase,
            });
        }
        self.chant_effects(sequence, cues);
    }

    fn chant_effects(&mut self, sequence: &crate::action::Sequence, cues: &mut Vec<Cue>) {
        // Admission owns age zero; periodic artwork begins on the first casting update.
        let elapsed = self.feedback_age;
        self.feedback_age += 1;
        for (interval, phase, enabled) in [
            (CHARGED_EFFECT_INTERVAL, CastPhase::Charged, self.held),
            (CHANT_EFFECT_INTERVAL, CastPhase::Chanting, true),
        ] {
            if enabled && elapsed.is_multiple_of(interval) {
                cues.push(Cue::Casting {
                    source: None,
                    actor: sequence.actor,
                    action: sequence.action,
                    phase,
                });
            }
        }
    }

    pub(crate) fn save_progress(&self, actor: &mut crate::Actor, action: crate::ActionKey) {
        if self.stage == CastStage::Chanting {
            actor.casting_state.interrupted = Some((action, self.remaining));
        }
    }

    /// Every two Attack presses remove one cast tick.
    fn rhythm(&mut self, battle: &mut Battle, actor: ActorId) {
        let owner = &mut battle.actors[actor.index()];
        if self.remaining > 0
            && self.definition.release.summon.is_none()
            && owner.side == crate::Side::Party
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

    fn new(battle: &mut Battle, sequence: &mut crate::action::Sequence) -> Self {
        // The queue retains the learned command through an elemental change or finisher.
        let command = sequence.tp_action;
        let replacement = battle.replace_cast(sequence);
        let ActionExecution::Casting(definition) = &sequence.definition.execution else {
            unreachable!("native cast has a casting definition")
        };
        let actor = sequence.actor;
        let remaining = if sequence.unison {
            UNISON_CHANT_TICKS
        } else if definition.fixed_timing || definition.release.summon.is_some() {
            definition.duration(definition.profile_ticks).max(1)
        } else {
            let owner = &battle.actors[actor.index()];
            let traits = if owner.side == crate::Side::Party {
                owner.equipment.casting
            } else {
                Default::default()
            };
            let memory = owner.casting_state;
            let resumed = memory.interrupted.filter(|&(action, remaining)| {
                traits.spell_save && action == sequence.action && remaining > 0
            });
            let profile_ticks = battle.runtime[actor.index()]
                .enemy_cast_base_ticks
                .unwrap_or(definition.profile_ticks);
            let mut duration = i64::from(definition.duration(profile_ticks));
            let profile_ticks = i64::from(profile_ticks);
            if owner.overlimit.is_active() {
                duration -= profile_ticks.div_euclid(2);
            }
            if traits.speed_cast {
                duration -= profile_ticks.div_euclid(4);
            }
            if traits.angel_song {
                duration -= profile_ticks.div_euclid(2);
            }
            if traits.reprise && memory.previous_spell == Some(sequence.action) {
                duration -= profile_ticks.div_euclid(2);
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
        };
        let support_target = (!sequence.unison
            && battle
                .prepared
                .technique(actor, sequence.action)
                .is_some_and(|row| row.capabilities.target == crate::TechniqueTarget::Ally))
        .then(|| battle.runtime[actor.index()].support_target);
        Self {
            command,
            spend_overlimit: matches!(replacement, Some(CastReplacementTrigger::SpendOverlimit)),
            held: false,
            remaining,
            previous_remaining: remaining,
            chant_requested: false,
            // Moving the cursor later does not change the selected line.
            self_incantation_lead: definition
                .self_incantation_lead
                .filter(|_| support_target == Some(actor)),
            support_cursor: support_target.map(|target| battle.actors[target.index()].control_slot),
            feedback_age: 0,
            stage: CastStage::Chanting,
            definition: Arc::clone(definition),
        }
    }

    fn commit(
        &mut self,
        battle: &mut Battle,
        id: crate::ActionId,
        sequence: &mut crate::action::Sequence,
        store: bool,
        cues: &mut Vec<Cue>,
    ) -> Result<Progress> {
        let actor = sequence.actor;
        if self.definition.release.summon.is_some() && sequence.unison {
            battle.cancel_cast(actor, cues);
            cues.push(Cue::Rejected {
                actor,
                reason: crate::Rejection::Unavailable,
            });
            return Ok(Progress::Cancelled);
        }
        let lucky = if sequence.unison {
            false
        } else {
            let owner = &battle.actors[actor.index()];
            let quote = battle.resolved_action_quote(actor, sequence.tp_action, sequence.action);
            if u32::from(owner.tp) < quote {
                battle.cancel_cast(actor, cues);
                cues.push(Cue::Rejected {
                    actor,
                    reason: crate::Rejection::InsufficientTp,
                });
                return Ok(Progress::Cancelled);
            }
            let learned = if store {
                None
            } else {
                battle.commit_cast_use(sequence, cues)?
            };
            if let Some(action) = learned {
                let definition = Arc::clone(&battle.prepared.actions[action]);
                let ActionExecution::Casting(cast) = &definition.execution else {
                    anyhow::bail!("learned spell has no prepared cast");
                };
                self.definition = Arc::clone(cast);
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
        let owner = &mut battle.actors[actor.index()];
        if lucky && !store {
            cues.push(Cue::ExSkillLabel {
                actor,
                position: owner.condition_label_origin(),
            });
        }
        owner.casting_state.interrupted = None;
        if store {
            battle.store_committed_cast(actor, sequence.action, cues);
            return Ok(Progress::Finished);
        }
        if self.stage == CastStage::Learning {
            battle.request_timed_hold(LEARNING_HOLD_TICKS, None);
            return Ok(Progress::Casting);
        }
        self.begin_release(battle, id, sequence, cues)
    }

    fn release_gesture(&self, battle: &Battle, actor: ActorId, unison: bool) -> CastReleasePose {
        let owner = &battle.actors[actor.index()];
        if matches!(
            self.definition.release_pose,
            CastReleasePose::Anticipated { .. }
        ) && owner.side == crate::Side::Party
            && (unison || owner.control != crate::Control::Auto)
        {
            CastReleasePose::Ordinary
        } else {
            self.definition.release_pose
        }
    }

    fn begin_release(
        &mut self,
        battle: &mut Battle,
        id: crate::ActionId,
        sequence: &mut crate::action::Sequence,
        cues: &mut Vec<Cue>,
    ) -> Result<Progress> {
        let actor = sequence.actor;
        // An interrupted chant or a stored spell never enters the release pose.
        battle.ledger.achievements[actor.index()].attacked_or_hit = true;
        match self.release_gesture(battle, actor, sequence.unison) {
            CastReleasePose::Authored(Some(pose)) => {
                battle.request_pose(actor, Some(pose.motion), pose.playback());
                self.held = false;
                self.stage = CastStage::AnticipatedRelease;
                return Ok(Progress::Casting);
            }
            CastReleasePose::Authored(None) => {}
            CastReleasePose::Anticipated {
                release,
                release_loop_start,
            } => {
                // Stored scenes register on the payment update and own their
                // transition; resident effects wait for the gesture to finish.
                if self.definition.release.transition_ticks == 0 {
                    if battle.actors[actor.index()].side == crate::Side::Enemy
                        && let Some(pose) = release
                    {
                        // Enemies finish chanting before beginning the release gesture.
                        battle.request_pose(
                            actor,
                            Some(pose.motion),
                            crate::Pose {
                                frame: 0.,
                                blend: crate::Pose::default().blend,
                                loop_start: release_loop_start,
                                ..pose.playback()
                            },
                        );
                    }
                    self.held = false;
                    self.stage = CastStage::AnticipatedRelease;
                    return Ok(Progress::Casting);
                }
            }
            CastReleasePose::Ordinary => {
                if self.definition.release.summon.is_none() {
                    battle.model_requests.push(crate::ModelRequest::Common {
                        actor,
                        pose: crate::CommonPose::Cast,
                    });
                }
            }
            CastReleasePose::Scene {
                opening,
                release,
                release_loop_start,
                at,
            } => {
                ensure!(
                    at <= self.definition.release.transition_ticks,
                    "cast handoff must lie within the spell transition"
                );
                if let Some(pose) = if at == 0 { release } else { opening } {
                    let mut playback = pose.playback();
                    if at == 0 {
                        playback.loop_start = release_loop_start;
                    }
                    battle.request_pose(actor, Some(pose.motion), playback);
                }
            }
        }
        // Resident spells wait for the release pose; stored scenes own a transition.
        if battle.actors[actor.index()].side == crate::Side::Party
            && self.definition.release.transition_ticks == 0
            && self.definition.release.summon.is_none()
            && !matches!(self.definition.release_pose, CastReleasePose::Authored(_))
        {
            self.stage = battle
                .models
                .as_ref()
                .and_then(|models| models.definition(actor))
                .and_then(|model| model.reactions.cast)
                .map_or(CastStage::Chanting, CastStage::ReleasePose);
        }
        self.held = false;
        if matches!(self.stage, CastStage::ReleasePose(_)) {
            Ok(Progress::Casting)
        } else {
            self.release(battle, id, sequence, cues)
        }
    }

    fn release(
        &mut self,
        battle: &mut Battle,
        id: crate::ActionId,
        sequence: &mut crate::action::Sequence,
        cues: &mut Vec<Cue>,
    ) -> Result<Progress> {
        let actor = sequence.actor;
        sequence.target = battle.spell_target(actor, sequence.action);
        if let Some(technique) = battle.prepared.technique(actor, sequence.action) {
            battle.ledger.achievements[actor.index()].release_spell(technique.element);
        }
        let started = battle.dispatch_spell(
            actor,
            sequence.action,
            crate::SpellSlot::Primary,
            Some(id),
            cues,
        )?;
        if started && self.spend_overlimit {
            battle.end_overlimit(actor)?;
        }
        // Keep the local gesture's final sample on this release update, before
        // ordinary recovery can choose idle without a native common-motion role.
        if matches!(
            self.definition.release_pose,
            CastReleasePose::Authored(Some(_))
        ) && let Some(models) = &mut battle.models
        {
            models.preserve_pose_through(actor, battle.update + 1);
        }
        if let Some(threat) = self.definition.threat {
            battle.publish_special_guard_threat(actor, sequence.target, threat);
        }
        let owner = &mut battle.actors[actor.index()];
        owner.casting_state.previous_spell = Some(sequence.action);
        if self.definition.release.summon.is_some() {
            // The cinematic completes this action at its restore boundary.
            return Ok(Progress::Casting);
        }
        let recovery = if owner.side == crate::Side::Party && owner.equipment.casting.nimble {
            NIMBLE_RECOVERY_TICKS
        } else {
            self.definition.recovery
        };
        if self.definition.release.transition_ticks > 0 {
            self.stage = CastStage::SceneRecovery(recovery);
            Ok(Progress::Casting)
        } else {
            Ok(Progress::Recovery(recovery))
        }
    }

    pub(crate) fn step(
        &mut self,
        battle: &mut Battle,
        id: crate::ActionId,
        sequence: &mut crate::action::Sequence,
        cues: &mut Vec<Cue>,
    ) -> Result<Progress> {
        let actor = sequence.actor;
        let index = actor.index();

        let occupied = battle.spell_active(actor, crate::SpellSlot::Primary);
        if battle.phase() != crate::BattlePhase::Combat {
            battle.cancel_cast(actor, cues);
            return Ok(Progress::Cancelled);
        }
        let awaiting_scene = self.remaining == 0
            && !sequence.unison
            && self.definition.release.transition_ticks != 0
            && battle.stored_cast_blocked();
        // A long release pose can outlast scene framing. Finish its first
        // cycle before recovery, without waiting for the independent spell.
        match self.stage {
            CastStage::Chanting => {}
            CastStage::Learning if awaiting_scene => return Ok(Progress::Casting),
            CastStage::Learning => {
                self.stage = CastStage::Chanting;
                return self.begin_release(battle, id, sequence, cues);
            }
            CastStage::SceneRecovery(recovery) => {
                if matches!(
                    self.definition.release_pose,
                    CastReleasePose::Scene {
                        release: Some(_),
                        ..
                    }
                ) && battle.models.as_ref().is_some_and(|models| {
                    !models.motion_finished_this_update(actor, battle.actors[index].hit_stop == 0)
                }) {
                    return Ok(Progress::Casting);
                }
                self.stage = CastStage::Chanting;
                if matches!(self.definition.release_pose, CastReleasePose::Scene { .. }) {
                    cues.push(Cue::Casting {
                        source: Some(id),
                        actor,
                        action: sequence.action,
                        phase: crate::CastPhase::Released,
                    });
                }
                return Ok(Progress::Recovery(recovery));
            }
            CastStage::AnticipatedRelease => {
                if matches!(
                    self.release_gesture(battle, actor, sequence.unison),
                    CastReleasePose::Anticipated {
                        release: Some(_),
                        ..
                    } | CastReleasePose::Authored(Some(_))
                ) && battle.models.as_ref().is_some_and(|models| {
                    !models.motion_finished_this_update(actor, battle.actors[index].hit_stop == 0)
                }) {
                    return Ok(Progress::Casting);
                }
                self.stage = CastStage::Chanting;
                return self.release(battle, id, sequence, cues);
            }
            CastStage::ReleasePose(clip) => {
                let complete = battle
                    .models
                    .as_ref()
                    .and_then(|models| models.main_motion_observation(actor))
                    .is_some_and(|motion| {
                        motion.clip == clip && !motion.repeat && motion.frame >= motion.end
                    });
                return if complete && !occupied {
                    self.release(battle, id, sequence, cues)
                } else {
                    Ok(Progress::Casting)
                };
            }
        }
        self.chant_pose(battle, actor, sequence.age);
        if let CastReleasePose::Anticipated {
            release: Some(pose),
            release_loop_start,
        } = self.release_gesture(battle, actor, sequence.unison)
            && (battle.actors[index].side == crate::Side::Party
                || self.definition.release.transition_ticks > 0)
            && let Some(duration) = battle
                .models
                .as_ref()
                .and_then(|models| models.motion_duration(actor, pose.motion.clip))
        {
            let lead = (duration / pose.rate) as u32 + u32::from(pose.blend);
            if self.remaining > 0 && self.remaining <= lead {
                battle.request_pose(
                    actor,
                    Some(pose.motion),
                    crate::Pose {
                        restart: false,
                        loop_start: release_loop_start,
                        ..pose.playback()
                    },
                );
            }
        }
        if sequence.unison {
            if self.remaining == 0 && !occupied {
                return self.commit(battle, id, sequence, false, cues);
            }
            if !occupied {
                self.remaining = self.remaining.saturating_sub(1);
            }
            self.feedback(battle, sequence, cues);
            return Ok(Progress::Casting);
        }
        let step = battle.cast_inputs[battle.actors[index].control_slot.index()].support_step;
        if battle.action_substep.is_none()
            && step != 0
            && let Some(target) = self.support_target(battle, sequence, step)
        {
            self.support_cursor = Some(battle.actors[target.actor.index()].control_slot);
            battle.runtime[index].support_target =
                if target.eligible { target.actor } else { actor };
        }
        let remaining = self.remaining;
        let guard = battle.cast_guard_requested(actor);
        // A replacement finisher bypasses both Delay Spell and Spell Charge.
        let can_charge = remaining == 0
            && battle
                .prepared
                .technique(actor, sequence.action)
                .is_none_or(|row| row.capabilities.family != Some(crate::ArteFamily::Finisher));
        self.held = can_charge && (battle.cast_delay_requested(actor) || guard && self.held);
        if can_charge && battle.store_cast_requested(actor, sequence.action)? {
            return self.commit(battle, id, sequence, true, cues);
        }
        if remaining == 0 && !self.held && !occupied && !awaiting_scene {
            return self.commit(battle, id, sequence, false, cues);
        }
        if remaining > 0
            && (guard
                || battle.has_pending_item(actor)
                || battle.cast_command_changed(actor, self.command)
                || battle.special_guard_threat_pending(actor))
        {
            // A circle due on this update outlives the interrupted cast.
            self.chant_effects(sequence, cues);
            battle.cancel_cast(actor, cues);
            return Ok(Progress::Cancelled);
        }
        if battle.action_substep.is_none() {
            self.rhythm(battle, actor);
        }
        if !occupied {
            self.remaining = self.remaining.saturating_sub(1);
        }
        if self.held
            && sequence.age.is_multiple_of(CHARGE_POWER_INTERVAL)
            && battle.actors[index].casting_state.power_percent < MAX_CHARGED_POWER
        {
            battle.actors[index].casting_state.power_percent += 1;
        }
        if battle.action_substep.is_none() {
            self.feedback(battle, sequence, cues);
        }
        Ok(Progress::Casting)
    }
}

#[cfg(test)]
mod tests;
