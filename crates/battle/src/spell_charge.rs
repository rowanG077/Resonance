use crate::{ActionId, ActorId, Battle, Cue, SpellSlot, TechniqueTarget};
use crate::{ActionKey, CastPhase, CastReleasePose, Control, VoicePriority};
use anyhow::{Context, Result};

#[derive(Debug, Clone)]
pub struct SpellChargeDefinition {
    pub automatic: bool,
    pub enabled: bool,
}

impl Battle {
    pub(crate) fn spell_target(&self, actor: ActorId, action: ActionKey) -> ActorId {
        self.aimed_target(
            actor,
            self.spell_aim(actor, action),
            self.runtime[actor].target,
        )
    }

    pub(crate) fn aimed_target(
        &self,
        actor: ActorId,
        aim: TechniqueTarget,
        target: ActorId,
    ) -> ActorId {
        match aim {
            TechniqueTarget::Ally => self.runtime[actor].support_target,
            TechniqueTarget::SelfTarget => actor,
            // An allied action can still release a spell at its owner's opponent.
            _ if self.actors[target].side == self.actors[actor].side => self.runtime[actor].target,
            _ => target,
        }
    }

    pub(crate) fn spell_aim(&self, actor: ActorId, action: ActionKey) -> TechniqueTarget {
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
        action: ActionKey,
    ) -> Result<bool> {
        if self.actors[actor].stored_spell.is_some() {
            return Ok(false);
        }
        let Some(binding) = self.prepared.actor_setup[actor]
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
        Ok(match self.actors[actor].control {
            Control::Manual | Control::SemiAuto => {
                self.cast_inputs[self.actors[actor].control_slot.index()].attack
            }
            Control::Auto => {
                cast.threat.is_some_and(|threat| threat.offensive)
                    && binding.automatic
                    && self.random.next_u16() & 1 != 0
            }
            Control::Enemy => false,
        })
    }

    pub(crate) fn store_committed_cast(
        &mut self,
        actor: ActorId,
        action: ActionKey,
        cues: &mut Vec<Cue>,
    ) {
        cues.push(CastPhase::Stored.cue(actor, action, None));
        let owner = &mut self.actors[actor];
        owner.casting_state.previous_spell = Some(action);
        owner.stored_spell = Some(action);
        cues.push(Cue::ExSkillLabel {
            actor,
            position: owner.condition_label_origin(),
        });
        self.stop_voice(actor, VoicePriority::Action, cues);
        if self.cast_interrupted(actor, action) {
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
        let Some(action) = self.actors[actor].stored_spell else {
            return Ok(());
        };
        if self.phase() == crate::BattlePhase::Combat
            && !self.spell_active(actor, SpellSlot::Primary)
            && self.dispatch_spell(actor, action, SpellSlot::Primary, Some(parent), cues)?
        {
            self.actors[actor].casting_state.power_percent = 100;
            self.actors[actor].stored_spell = None;
        }
        Ok(())
    }

    /// Aerial Spell and Spell Revenge skip the chant and admit a new cast here.
    /// Spirit entry needs the primary slot, even for a basic spell.
    pub(crate) fn secondary_spell_ready(&self, actor: ActorId, action: ActionKey) -> bool {
        !self.spell_active(actor, SpellSlot::Secondary)
            && !self.prepared.is_spirit_summon(action)
            && self
                .learned_technique(actor, action)
                .is_some_and(|command| {
                    self.prepared
                        .meets_activation_requirements(&self.actors[actor], command)
                })
    }

    /// Starts a resident in the requested independent slot. Failed admission has no side effects.
    pub(crate) fn dispatch_spell(
        &mut self,
        actor: ActorId,
        action: ActionKey,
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
            CastPhase::SceneOpening
        } else {
            CastPhase::Released
        };
        let release_pose = casting.release_pose;
        let release_voice = casting.release_voice;
        let target = self.spell_target(actor, action);
        if let Some(summon) = &release.summon {
            let entry = crate::SummonEntryDefinition {
                effect: summon.timeline.entry_effect,
                sound: summon.timeline.entry_sound,
            };
            if slot != SpellSlot::Primary
                || !self.begin_summon_entry(entry, release, actor, target, parent, cues)?
            {
                return Ok(false);
            }
        } else {
            let Some(id) = self.release_volley(release, actor, target, slot, parent, cues)? else {
                return Ok(false);
            };
            let volley = self.volleys.get_mut(&id).unwrap();
            if matches!(release_pose, CastReleasePose::Scene { .. }) {
                volley.cast_pose = parent.map(|id| (id, action));
            }
            if phase == CastPhase::SceneOpening {
                volley.scene_action = Some(crate::release::SceneAction {
                    key: action,
                    emit_release: volley.cast_pose.is_none(),
                });
            }
        }
        if slot == SpellSlot::Secondary {
            self.spend_cast_overlimit(actor, action)?;
        }
        cues.push(phase.cue(actor, action, parent));
        if let Some(sound) = release_voice {
            cues.push(self.actors[actor].voice(
                actor,
                sound,
                VoicePriority::Action,
                parent,
                false,
                Default::default(),
            ));
        }
        Ok(true)
    }

    pub(crate) fn try_spell_revenge(
        &mut self,
        actor: ActorId,
        inputs: &[crate::ControlInput],
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        let reaction = &self.actors[actor].reaction;
        if !self.actors[actor].equipment.spell_revenge
            || reaction.spell_revenge_used
            || reaction.recoil.kind == crate::RecoilKind::Normal
        {
            return Ok(());
        }
        let Some(command) = inputs
            .iter()
            .find(|input| input.actor == actor)
            .and_then(|input| input.assigned_arte)
            .and_then(|id| self.prepared_technique(actor, id))
        else {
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
            self.actors[actor].casting_state.power_percent = 100;
            self.actors[actor].reaction.spell_revenge_used = true;
        }
        Ok(())
    }
}
