//! Copy live technique state only when a Party snapshot is needed.
use super::*;

impl Candidate {
    pub(super) fn project_techniques(
        session: &SessionData,
        battle: &Battle,
        roster: &[(ActorId, CharacterKey)],
        party: &mut Party,
    ) -> Result<()> {
        let catalogue = session.catalogue::<ArteEntry>()?;
        let key = |id: TechniqueId| catalogue.key(usize::from(id.0)).cloned();
        for (actor, owner) in roster {
            let index = party.member_index(owner).map_err(anyhow::Error::msg)?;
            let member = &mut party.members[index];
            if let Some(current) = battle.current_techniques(*actor) {
                member.techniques = current.iter().map(|id| key(*id)).collect::<Result<_>>()?;
                member.unison_arte = member
                    .unison_arte
                    .take()
                    .filter(|id| member.techniques.contains(id));
                member
                    .disabled_techniques
                    .retain(|id| member.techniques.contains(id));
            }
            if let Some(shortcuts) = battle.shortcuts(*actor) {
                let choice = |id: Option<TechniqueId>| id.map(key).transpose();
                member.shortcuts = [
                    choice(shortcuts[0])?,
                    choice(shortcuts[1])?,
                    choice(shortcuts[2])?,
                    choice(shortcuts[3])?,
                ];
            }
            if let Some(counts) = battle.technique_counts(*actor) {
                for (id, count) in counts {
                    member.technique_uses.insert(key(*id)?, *count);
                }
            }
            for technique in battle.prepared_techniques(*actor) {
                let key = key(technique.catalogue)?;
                if member.techniques.contains(&key)
                    && !battle.technique_enabled(*actor, technique.action)
                {
                    member.disabled_techniques.insert(key);
                } else {
                    member.disabled_techniques.remove(&key);
                }
            }
        }
        Ok(())
    }
}
