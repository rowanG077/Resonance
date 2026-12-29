//! Learned assignments are available on the next input. Usage counts and AI
//! toggles are copied at menu and result boundaries.
use super::*;

impl Candidate {
    /// Project membership changes into the party's bindings. Re-projecting
    /// the same battle must never restore a slot the player has cleared.
    pub(in crate::battle) fn project_learning(
        session: &SessionData,
        battle: &Battle,
        roster: &[(ActorId, CharacterKey)],
        party: &mut Party,
    ) -> Result<()> {
        let catalogue = session.catalogue::<ArteEntry>()?;
        for (actor, owner) in roster {
            let Some(current) = battle.current_techniques(*actor) else {
                continue;
            };
            let index = party.member_index(owner).map_err(anyhow::Error::msg)?;
            let member = &party.members[index];
            // The doll supplies base artes. Only elemental variants and
            // learnable victory rewards belong to its permanent progress.
            let form = member.battle_form();
            let previous = member
                .doll_progress
                .as_ref()
                .map_or(&member.techniques, |p| &p.learned);
            let mut learned = BTreeSet::new();
            for id in current {
                let key = catalogue.key(usize::from(id.0))?;
                if form.is_none_or(|form| form.learnable.contains(key)) {
                    learned.insert(key.clone());
                }
            }
            if previous == &learned {
                continue;
            }
            let mut added = learned
                .difference(previous)
                .cloned()
                .collect::<BTreeSet<_>>();
            let forgotten = previous.difference(&learned).cloned().collect::<Vec<_>>();
            for key in forgotten {
                party.remove_active_technique(index, &key);
            }
            let member = &mut party.members[index];
            if let Some(progress) = &mut member.doll_progress {
                progress.learned = learned;
            } else {
                member.techniques = learned;
            }
            // Acquisitions can arrive together. Fill slots in the order
            // the player learned them, independent of catalogue order.
            for acquired in battle
                .technique_acquisitions()
                .iter()
                .filter(|a| a.actor == *actor)
            {
                let key = catalogue.key(usize::from(acquired.catalogue.0))?;
                if added.remove(key) {
                    member.disabled_techniques.remove(key);
                    member.fill_empty_shortcut(key);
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
        Self::project_learning(session, battle, roster, party)?;
        let catalogue = session.catalogue::<ArteEntry>()?;
        let key = |id: TechniqueId| catalogue.key(usize::from(id.0)).cloned();
        for (actor, owner) in roster {
            let index = party.member_index(owner).map_err(anyhow::Error::msg)?;
            let member = &mut party.members[index];
            if let Some(counts) = battle.technique_counts(*actor) {
                for (id, count) in counts {
                    if let Some(progress) = &mut member.doll_progress {
                        if *count > 0 {
                            progress.uses.insert(key(*id)?, *count);
                        }
                    } else {
                        member.technique_uses.insert(key(*id)?, *count);
                    }
                }
            }
            for technique in battle.prepared_techniques(*actor) {
                let key = key(technique.catalogue)?;
                // A linked output has no toggle here. Keep the saved choice for other forms.
                if member
                    .battle_form()
                    .is_some_and(|form| form.hidden.contains(&key))
                {
                    continue;
                }
                if member.active_arte(&key) && !battle.technique_enabled(*actor, technique.action) {
                    member.disabled_techniques.insert(key);
                } else {
                    member.disabled_techniques.remove(&key);
                }
            }
        }
        Ok(())
    }
}
