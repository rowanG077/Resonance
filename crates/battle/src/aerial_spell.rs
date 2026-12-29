//! Release an eligible basic spell while chaining an aerial attack.
use crate::{ActionId, ActorId, Battle, Control, Cue};
use anyhow::Result;

impl crate::prepare::BattleResources {
    pub(crate) fn is_aerial_spell(&self, command: &crate::PreparedTechnique) -> bool {
        command.capabilities.spell
            && command.capabilities.offensive
            && command.capabilities.family == Some(crate::ArteFamily::Basic)
            && self.casting(command.action).is_some()
    }
}

impl Battle {
    pub(crate) fn can_use_aerial_spell(
        &self,
        actor: ActorId,
        action: crate::ActionKey,
        height: f32,
    ) -> bool {
        let index = actor.index();
        self.prepared.actor_setup[index].aerial_spells
            && matches!(
                self.actors[index].control,
                Control::Manual | Control::SemiAuto
            )
            && height > crate::movement::GROUND_TOLERANCE
            && self
                .prepared
                .technique(actor, action)
                .is_some_and(|command| self.prepared.is_aerial_spell(command))
    }

    /// Admit first, then release and debit exactly once. The current aerial action continues.
    pub(crate) fn try_aerial_spell_selection(
        &mut self,
        actor: ActorId,
        action: crate::ActionKey,
        height: f32,
        parent: Option<ActionId>,
        cues: &mut Vec<Cue>,
    ) -> Result<bool> {
        let index = actor.index();
        // A secondary release dispatches the learned spell directly, without elemental changes.
        let Some(spell) = self.learned_technique(actor, action) else {
            return Ok(false);
        };
        if !self.can_use_aerial_spell(actor, action, height)
            || !self.secondary_spell_ready(actor, action)
            || !self.actors[index].conditions.arte_queue_allowed()
            || !self.technique_family_available(actor, spell)
            || !self.chain_count_available(actor, self.runtime[index].combo.normal_links)
        {
            return Ok(false);
        }
        let quote = self.resolved_action_quote(actor, action, action);
        if u32::from(self.actors[index].tp) < quote {
            return Ok(false);
        }
        let lucky = self.pay_spell_cost(actor, quote);
        self.record_immediate_spell_use(actor, action)?;
        if lucky {
            let owner = &self.actors[index];
            cues.push(Cue::ExSkillLabel {
                actor,
                position: owner.condition_label_origin(),
            });
        }
        self.actors[index].casting_state.power_percent = 100;
        self.actors[index].attack_power = 100;
        self.dispatch_spell(actor, action, crate::SpellSlot::Secondary, parent, cues)
    }
}
