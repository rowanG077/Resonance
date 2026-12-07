//! Prepare optional feedback for a confirmed defeat.
use super::{feedback::Feedback, model::ModelSource, voice::Resolver};
use anyhow::Result;
use resonance_battle::{ActorId, Sound};
use resonance_content::requirements;
use symphonia_constants::BattleCue;

/// Ties follow the explicitly declared cohort order, independent of party rows.
fn closest<K>(affinities: impl IntoIterator<Item = (K, i32)>) -> Option<K> {
    affinities
        .into_iter()
        .enumerate()
        .max_by_key(|(index, (_, affinity))| (*affinity, std::cmp::Reverse(*index)))
        .map(|(_, (owner, _))| owner)
}

impl Feedback {
    /// Resolve each actor's lines once, then link mourners in roster order.
    pub fn prepare_defeat(
        &mut self,
        voices: &Resolver<'_>,
        actors: &[ModelSource],
        party: &resonance_events::party::Party,
        mut resolve: impl FnMut(Sound) -> Result<Option<Sound>>,
    ) -> Result<()> {
        requirements!("battle feedback roster mismatch" => self.actors.len() == actors.len());
        let table = voices.party_table();
        let pairs: std::collections::BTreeSet<_> = table
            .death_voice_pairs
            .iter()
            .map(|[a, b]| [a, b])
            .collect();
        requirements!("duplicate death voice pair" => pairs.len() == table.death_voice_pairs.len());
        let nearest = table.affinity_voice.as_ref().and_then(|policy| {
            closest(
                policy
                    .among
                    .iter()
                    .filter_map(|key| party.member(key).map(|member| (key, member.affinity))),
            )
        });
        for (profile, source) in self.actors.iter_mut().zip(actors) {
            profile.mourners.clear();
            profile.ally_defeated = if let Some(v) = voices.available_voices(source)? {
                [
                    voices.line(v.ally_defeated[0].as_ref(), &mut resolve)?,
                    voices.line(v.ally_defeated[1].as_ref(), &mut resolve)?,
                ]
            } else {
                [None; 2]
            };
            let ModelSource::Party(victim) = source else {
                continue;
            };
            for (index, recipient) in actors.iter().enumerate() {
                let ModelSource::Party(recipient) = recipient else {
                    continue;
                };
                let selected = match table.affinity_voice.as_ref() {
                    Some(policy) if victim == &policy.center => nearest == Some(recipient),
                    Some(policy) if recipient == &policy.center => nearest == Some(victim),
                    _ => pairs.contains(&[victim, recipient]),
                };
                if selected {
                    profile.mourners.push(ActorId::from_index(index)?);
                }
            }
        }
        self.defeat_sound = resolve(Sound::from(BattleCue::Defeat))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closest_companion_uses_affinity_then_character_order() {
        observe!("first surviving tie";
            closest((2..=9).map(|id| (id, 0))) => Some(2);
            closest([(2, 0), (3, 1), (4, 0), (5, 0), (6, 0), (7, 0), (8, 0), (9, 0)]) => Some(3);
        );
        // All companions participate, including those outside the active formation.
        observe!("affinity ordering";
            closest([(2, 4), (3, 4), (4, 9), (5, 0), (6, 0), (7, 0), (8, 0), (9, 0)]) => Some(4);
            closest([(2, -3), (3, -2), (4, -1), (5, 0), (6, 1), (7, 2), (8, 3), (9, 4)]) => Some(9);
        );
    }
}
