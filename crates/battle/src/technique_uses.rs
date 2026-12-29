use crate::{ActorId, Battle, TechniqueId};
use anyhow::{Result, ensure};

impl Battle {
    pub(crate) fn technique_catalogue_for_action(
        &self,
        actor: ActorId,
        action: crate::ActionKey,
    ) -> Option<TechniqueId> {
        self.prepared
            .technique(actor, action)
            .map(|row| row.catalogue)
    }

    pub fn technique_counts(
        &self,
        actor: ActorId,
    ) -> Option<&std::collections::BTreeMap<TechniqueId, u16>> {
        self.learning_members
            .iter()
            .find(|row| row.actor == actor)
            .map(|row| row.member.counts())
    }

    pub fn technique_uses(&self, actor: ActorId, catalogue: TechniqueId) -> Option<u16> {
        self.technique_counts(actor)?.get(&catalogue).copied()
    }

    pub(crate) fn record_technique_use(
        &mut self,
        actor: ActorId,
        action: crate::ActionKey,
        casting: bool,
    ) -> Option<TechniqueId> {
        let catalogue = self.technique_catalogue_for_action(actor, action)?;
        let is_casting = self.prepared.actions.get(action).is_some_and(|definition| {
            matches!(&definition.execution, crate::ActionExecution::Casting(_))
        });
        if is_casting != casting {
            return None;
        }
        self.learning_members
            .iter_mut()
            .find(|row| row.actor == actor)?
            .member
            .record_use(catalogue)?;
        self.ledger.achievements[actor.index()].used_arte = true;
        let theft = |key: crate::ActionKey| {
            matches!(&self.prepared.actions[key].execution, crate::ActionExecution::Attack(attack)
                if attack.events.iter().any(|(_, event)| matches!(event, crate::AttackEvent::Steal(_))))
        };
        if theft(action) {
            let uses = self.prepared.actor_setup[actor.index()]
                .techniques
                .iter()
                .filter(|row| theft(row.action))
                .map(|row| self.technique_uses(actor, row.catalogue).unwrap_or(0))
                .fold(0u16, u16::saturating_add);
            self.ledger.achievements[actor.index()].qualify(
                crate::TitleMilestone::Theft(uses),
                self.actors[actor.index()].control,
            );
        }
        Some(catalogue)
    }

    /// Unison records the selected arte at launch, without rolling a new technique.
    pub(crate) fn record_unison_use(
        &mut self,
        actor: ActorId,
        action: crate::ActionKey,
    ) -> Result<()> {
        // Elemental variants track ordinary uses for permanent learning.
        if let Some(id) = self.technique_catalogue_for_action(actor, action) {
            if self.prepared.elemental_base(id).is_some() {
                return Ok(());
            }
            self.ledger.achievements[actor.index()]
                .admit_technique(id, self.actors[actor.index()].control);
        }
        let casting = matches!(
            &self.prepared.actions[action].execution,
            crate::ActionExecution::Casting(_)
        );
        ensure!(
            self.record_technique_use(actor, action, casting).is_some(),
            "Unison arte has no learning member"
        );
        Ok(())
    }

    pub(crate) fn record_immediate_spell_use(
        &mut self,
        actor: ActorId,
        action: crate::ActionKey,
    ) -> Result<()> {
        let Some(id) = self.record_technique_use(actor, action, true) else {
            anyhow::bail!("immediate spell has no learning member")
        };
        self.ledger.achievements[actor.index()]
            .admit_technique(id, self.actors[actor.index()].control);
        Ok(())
    }

    fn learn_after_use(
        &mut self,
        actor: ActorId,
        current_catalogue: Option<TechniqueId>,
        mode: crate::learning::LearningMode,
        cues: &mut Vec<crate::Cue>,
    ) -> Result<Option<crate::ActionKey>> {
        if self.phase() != crate::BattlePhase::Combat {
            return Ok(None);
        }
        let Some(row) = self.learning_members.iter().find(|row| row.actor == actor) else {
            return Ok(None);
        };
        let owner = &self.actors[actor.index()];
        let attempt = crate::learning::LearningAttempt {
            mode,
            current: current_catalogue,
            airborne: owner.airborne(),
        };
        // A free learning use must obey the same scene lock as a command.
        let block_finishers = self.martial_finisher_blocked();
        let resources = &self.prepared;
        let setup = &resources.actor_setup[actor.index()];
        let selected = row.member.select_after_count(
            attempt,
            |id| {
                // A form already knows its base artes. Only variants can be learned by use.
                (!setup.battle_form || resources.elemental_base(id).is_some())
                    && setup.technique_by_id(id).is_some_and(|&row| {
                        resources.meets_activation_requirements(owner, row)
                            && !(block_finishers && row.is_martial_finisher())
                    })
            },
            || u32::from(self.random.next_u16()),
        )?;
        selected
            .map(|selected| {
                self.with_command_cues(cues, |battle| {
                    battle.record_technique_acquisition(actor, selected)
                })
            })
            .transpose()
    }

    /// A successful acquisition replaces this admitted attack's first use.
    pub(crate) fn commit_martial_use(
        &mut self,
        actor: ActorId,
        action: crate::ActionKey,
        cues: &mut Vec<crate::Cue>,
    ) -> Result<Option<crate::ActionKey>> {
        let current = self.record_technique_use(actor, action, false);
        self.learn_after_use(actor, current, crate::learning::LearningMode::Martial, cues)
    }

    /// Return only the acquisition selected by this completed chant.
    pub(crate) fn commit_cast_use(
        &mut self,
        sequence: &crate::action::Sequence,
        cues: &mut Vec<crate::Cue>,
    ) -> Result<Option<crate::ActionKey>> {
        let actor = sequence.actor;
        // Both uses commit together. Only the spell actually cast gets a learning roll.
        if sequence.elemental_change {
            self.record_technique_use(actor, sequence.tp_action, true);
            self.snapshot_technique_proficiency(actor, sequence.action);
        }
        let current = self.record_technique_use(actor, sequence.action, true);
        self.learn_after_use(actor, current, crate::learning::LearningMode::Casting, cues)
    }

    pub(crate) fn snapshot_technique_proficiency(
        &mut self,
        actor: ActorId,
        action: crate::ActionKey,
    ) {
        let Some(catalogue) = self.technique_catalogue_for_action(actor, action) else {
            return;
        };
        let catalogue = self.prepared.elemental_base(catalogue).unwrap_or(catalogue);
        self.actors[actor.index()].proficiency =
            (self.technique_uses(actor, catalogue).unwrap_or(0) / 50).min(5) as u8;
    }
}

#[cfg(test)]
mod tests;
