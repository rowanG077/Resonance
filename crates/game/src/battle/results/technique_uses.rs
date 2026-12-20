//! Learned assignments are available on the next input. Usage counts and AI
//! toggles are copied at menu and result boundaries.
use super::*;

impl Candidate {
    /// Repeating a snapshot must never restore a shortcut the player cleared.
    pub(in crate::battle) fn project_learning(
        battle: &Battle,
        roster: &[(ActorId, CharacterKey)],
        party: &mut Party,
    ) -> Result<()> {
        for &(actor, ref owner) in roster {
            let Some(training) = battle.training(actor) else {
                continue;
            };
            let index = party.member_index(owner).map_err(anyhow::Error::msg)?;
            for key in training.forgotten() {
                if party.members[index]
                    .active_training()
                    .techniques
                    .contains(key)
                {
                    party.remove_active_technique(index, key);
                }
            }
            let member = &mut party.members[index];
            for key in training.acquired() {
                // Starting doll artes remain on the form, outside its permanent progress.
                if member
                    .battle_form()
                    .is_none_or(|form| form.learnable.contains(key))
                    && member.active_training_mut().techniques.insert(key.clone())
                {
                    member.disabled_techniques.remove(key);
                    member.active_training_mut().fill_empty_shortcut(key);
                }
            }
        }
        Ok(())
    }

    pub(super) fn project_techniques(
        session: &SessionData,
        battle: &Battle,
        roster: &[(ActorId, CharacterKey)],
        party: &mut Party,
    ) -> Result<()> {
        Self::project_learning(battle, roster, party)?;
        let catalogue = session.catalogue::<ArteEntry>()?;
        for (actor, owner) in roster {
            let index = party.member_index(owner).map_err(anyhow::Error::msg)?;
            let member = &mut party.members[index];
            if let Some(training) = battle.training(*actor) {
                let doll = member.doll.is_some();
                let uses = &mut member.active_training_mut().technique_uses;
                for (key, count) in training.uses() {
                    if !doll || count > 0 {
                        uses.insert(key.clone(), count);
                    }
                }
            }
            for technique in battle.prepared_techniques(*actor) {
                let key = catalogue.key(usize::from(technique.catalogue.0))?;
                // A linked output has no toggle here. Keep the saved choice for other forms.
                if member
                    .battle_form()
                    .is_some_and(|form| form.hidden.contains(key))
                {
                    continue;
                }
                if member.active_arte(key) && !battle.technique_enabled(*actor, technique.action) {
                    member.disabled_techniques.insert(key.clone());
                } else {
                    member.disabled_techniques.remove(key);
                }
            }
        }
        Ok(())
    }
}
