use crate::{ActionId, ActorId, Battle, Cue, SpellSlot, TechniqueTarget};
use anyhow::{Context, Result};

#[derive(Debug, Clone)]
pub struct SpellChargeDefinition {
    pub automatic: bool,
    pub enabled: bool,
}

impl Battle {
    pub(crate) fn spell_target(&self, actor: ActorId, action: crate::ActionKey) -> ActorId {
        self.aimed_target(
            actor,
            self.spell_aim(actor, action),
            self.runtime[actor.index()].target,
        )
    }

    pub(crate) fn aimed_target(
        &self,
        actor: ActorId,
        aim: TechniqueTarget,
        target: ActorId,
    ) -> ActorId {
        match aim {
            TechniqueTarget::Ally => self.runtime[actor.index()].support_target,
            TechniqueTarget::SelfTarget => actor,
            TechniqueTarget::Enemy | TechniqueTarget::Unavailable => {
                // An allied action can still release a spell at its owner's opponent.
                if self.actors[target.index()].side == self.actors[actor.index()].side {
                    self.runtime[actor.index()].target
                } else {
                    target
                }
            }
        }
    }

    pub(crate) fn spell_aim(&self, actor: ActorId, action: crate::ActionKey) -> TechniqueTarget {
        // The arte owns the aim even when its release also heals the caster or party.
        if let Some(arte) = self.prepared.technique(actor, action) {
            return arte.capabilities.target;
        }
        self.prepared
            .casting(action)
            .map_or(TechniqueTarget::Enemy, |cast| cast.aim)
    }

    pub(crate) fn store_cast_requested(
        &mut self,
        actor: ActorId,
        action: crate::ActionKey,
    ) -> Result<bool> {
        let index = actor.index();
        if self.actors[index].stored_spell.is_some() {
            return Ok(false);
        }
        let Some(binding) = self.prepared.actor_setup[index]
            .spell_charge
            .as_ref()
            .filter(|binding| binding.enabled)
        else {
            return Ok(false);
        };
        let cast = self
            .prepared
            .casting(action)
            .context("stored cast is not prepared")?;
        Ok(match self.actors[index].control {
            crate::Control::Manual | crate::Control::SemiAuto => {
                self.cast_inputs[self.actors[index].control_slot.index()].attack
            }
            crate::Control::Auto => {
                cast.threat.is_some_and(|threat| threat.offensive)
                    && binding.automatic
                    && self.random.next_u16() & 1 != 0
            }
            crate::Control::Enemy => false,
        })
    }

    pub(crate) fn store_committed_cast(
        &mut self,
        actor: ActorId,
        action: crate::ActionKey,
        cues: &mut Vec<Cue>,
    ) {
        let index = actor.index();
        cues.push(Cue::Casting {
            source: None,
            actor,
            action,
            phase: crate::CastPhase::Stored,
        });
        self.actors[index].casting_state.previous_spell = Some(action);
        self.actors[index].stored_spell = Some(action);
        let owner = &self.actors[index];
        cues.push(Cue::ExSkillLabel {
            actor,
            position: owner.condition_label_origin(),
        });
        self.stop_voice(actor, crate::VoicePriority::Action, cues);
        if self.has_pending_item(actor)
            || self.cast_command_changed(actor, action)
            || self.special_guard_threat_pending(actor)
        {
            self.clear_cast_memory(actor);
        }
    }

    /// Spell Charge already admitted and paid for the cast before storage.
    pub(crate) fn discharge_stored_spell(
        &mut self,
        parent: ActionId,
        actor: ActorId,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        let index = actor.index();
        let Some(action) = self.actors[index].stored_spell else {
            return Ok(());
        };
        if self.phase() != crate::BattlePhase::Combat
            || self.spell_active(actor, SpellSlot::Primary)
        {
            return Ok(());
        }
        if !self.dispatch_spell(actor, action, SpellSlot::Primary, Some(parent), cues)? {
            return Ok(());
        }
        self.actors[index].casting_state.power_percent = 100;
        self.actors[index].stored_spell = None;
        Ok(())
    }

    /// Aerial Spell and Spell Revenge skip the chant and admit a new cast here.
    /// Spirit entry needs the primary slot, even for a basic spell.
    pub(crate) fn secondary_spell_ready(&self, actor: ActorId, action: crate::ActionKey) -> bool {
        !self.spell_active(actor, SpellSlot::Secondary)
            && !self.prepared.is_spirit_summon(action)
            && self
                .learned_technique(actor, action)
                .is_some_and(|command| {
                    self.prepared
                        .meets_activation_requirements(&self.actors[actor.index()], command)
                })
    }

    /// Starts a resident in the requested independent slot. Failed admission has no side effects.
    pub(crate) fn dispatch_spell(
        &mut self,
        actor: ActorId,
        action: crate::ActionKey,
        slot: SpellSlot,
        parent: Option<ActionId>,
        cues: &mut Vec<Cue>,
    ) -> Result<bool> {
        let casting = self
            .prepared
            .casting(action)
            .context("spell release requires a casting action")?;
        let release = casting.release.clone();
        let phase = if release.transition_ticks > 0 {
            crate::CastPhase::SceneOpening
        } else {
            crate::CastPhase::Released
        };
        let release_pose = casting.release_pose;
        let release_voice = casting.release_voice;
        let target = self.spell_target(actor, action);
        let started = if let Some(summon) = &release.summon {
            slot == SpellSlot::Primary
                && self.begin_summon_entry(summon.entry, release, actor, target, parent, cues)?
        } else {
            let resident = self.release_volley(release, actor, target, slot, parent, cues)?;
            if let Some(resident) = resident
                && phase == crate::CastPhase::SceneOpening
            {
                self.volleys.get_mut(&resident).unwrap().scene_action =
                    Some(crate::release::SceneAction {
                        key: action,
                        emit_release: !(parent.is_some()
                            && matches!(release_pose, crate::CastReleasePose::Scene { .. })),
                    });
            }
            if let (
                Some(resident),
                Some(parent),
                crate::CastReleasePose::Scene {
                    opening,
                    release,
                    release_loop_start,
                    at,
                },
            ) = (resident, parent, release_pose)
            {
                self.volleys.get_mut(&resident).unwrap().cast_pose =
                    Some(crate::release::CastPoseTransition {
                        parent,
                        action,
                        opening: opening.map(|pose| pose.motion),
                        release,
                        release_loop_start,
                        at,
                    });
            }
            resident.is_some()
        };
        if !started {
            return Ok(false);
        }
        if slot == SpellSlot::Secondary
            && self
                .prepared
                .technique(actor, action)
                .is_some_and(|row| row.capabilities.requires_overlimit)
        {
            self.end_overlimit(actor)?;
        }
        cues.push(Cue::Casting {
            source: parent,
            actor,
            action,
            phase,
        });
        if let Some(sound) = release_voice {
            cues.push(Cue::Voice {
                timing: Default::default(),
                actor,
                action: parent,
                sound,
                priority: crate::VoicePriority::Action,
                position: self.actors[actor.index()].audio_position(),
                centered: false,
            });
        }
        Ok(true)
    }

    pub(crate) fn try_spell_revenge(
        &mut self,
        actor: ActorId,
        inputs: &[crate::ControlInput],
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        let index = actor.index();
        let reaction = &self.actors[index].reaction;
        if !self.actors[index].equipment.spell_revenge
            || reaction.spell_revenge_used
            || reaction.recoil.kind == crate::RecoilKind::Normal
        {
            return Ok(());
        }
        let Some(action) = inputs
            .iter()
            .find(|input| input.actor == actor)
            .and_then(|input| input.assigned_arte)
            .and_then(|id| self.assigned_action(actor, id))
        else {
            return Ok(());
        };
        let Some(command) = self.prepared.technique(actor, action) else {
            return Ok(());
        };
        let action = command.action;
        if !command.capabilities.spell
            || command.capabilities.family != Some(crate::ArteFamily::Basic)
            || !self.secondary_spell_ready(actor, action)
        {
            return Ok(());
        }
        if self.dispatch_spell(actor, action, SpellSlot::Secondary, None, cues)? {
            self.actors[index].casting_state.power_percent = 100;
            self.actors[index].reaction.spell_revenge_used = true;
        }
        Ok(())
    }
}
