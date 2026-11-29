//! Prepare optional feedback for a confirmed defeat.
use anyhow::{Result, ensure};
use resonance_battle::{ActorId, EffectAppearance, Sound};
use symphonia_constants::BattleCue;
use symphonia_constants::CommonEffect;

#[derive(Clone)]
pub struct Feedback {
    pub appearance: EffectAppearance,
    pub sound: Option<Sound>,
    pub allies: Vec<AllyReaction>,
}

#[derive(Clone)]
pub struct AllyReaction {
    pub victim: ActorId,
    pub recipient: ActorId,
    pub voices: [Option<Sound>; 2],
}

/// Ties follow the explicitly declared cohort order, independent of party rows.
fn closest<K>(affinities: impl IntoIterator<Item = (K, i32)>) -> Option<K> {
    affinities
        .into_iter()
        .enumerate()
        .max_by_key(|(index, (_, affinity))| (*affinity, std::cmp::Reverse(*index)))
        .map(|(_, (owner, _))| owner)
}

/// Prepare optional relationship voice lines and enemy defeat feedback.
pub fn feedback(
    voices: &super::voice::Resolver<'_>,
    actors: &[super::model::ModelSource],
    party: &resonance_events::party::Party,
    common_resource: resonance_battle::ResourceId,
    mut resolve: impl FnMut(super::voice::Sound) -> Result<Option<resonance_battle::Sound>>,
) -> Result<Feedback> {
    let table = voices.party_table();
    let pairs: std::collections::BTreeSet<_> = table.death_voice_pairs.iter().cloned().collect();
    ensure!(
        pairs.len() == table.death_voice_pairs.len(),
        "duplicate death voice pair"
    );
    let nearest = table.affinity_voice.as_ref().and_then(|policy| {
        closest(
            policy
                .among
                .iter()
                .filter_map(|key| party.member(key).map(|member| (key, member.affinity))),
        )
    });
    let lines = actors
        .iter()
        .cloned()
        .map(|actor| {
            Ok([
                voices.select(actor.clone(), |v| v.ally_defeated[0].clone(), &mut resolve)?,
                voices.select(actor, |v| v.ally_defeated[1].clone(), &mut resolve)?,
            ])
        })
        .collect::<Result<Vec<_>>>()?;
    let mut allies = Vec::new();
    for (victim_index, victim) in actors.iter().enumerate() {
        let super::model::ModelSource::Party(victim) = victim else {
            continue;
        };
        for (recipient_index, recipient) in actors.iter().enumerate() {
            let super::model::ModelSource::Party(recipient) = recipient else {
                continue;
            };
            let selected = match table.affinity_voice.as_ref() {
                Some(policy) if victim == &policy.center => nearest == Some(recipient),
                Some(policy) if recipient == &policy.center => nearest == Some(victim),
                _ => pairs.contains(&[victim.clone(), recipient.clone()]),
            };
            if selected {
                allies.push(AllyReaction {
                    victim: ActorId::from_index(victim_index)?,
                    recipient: ActorId::from_index(recipient_index)?,
                    voices: lines[recipient_index],
                });
            }
        }
    }
    Ok(Feedback {
        appearance: resonance_battle::EffectAppearance {
            resource: common_resource,
            member: CommonEffect::Defeat.raw(),
        },
        sound: resolve(super::voice::Sound::from(BattleCue::Defeat))?,
        allies,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closest_companion_uses_affinity_then_character_order() {
        assert_eq!(closest((2..=9).map(|id| (id, 0))), Some(2));
        assert_eq!(
            closest([
                (2, 0),
                (3, 1),
                (4, 0),
                (5, 0),
                (6, 0),
                (7, 0),
                (8, 0),
                (9, 0)
            ]),
            Some(3)
        );
        // All companions participate, including those outside the active formation.
        assert_eq!(
            closest([
                (2, 4),
                (3, 4),
                (4, 9),
                (5, 0),
                (6, 0),
                (7, 0),
                (8, 0),
                (9, 0)
            ]),
            Some(4)
        );
        assert_eq!(
            closest([
                (2, -3),
                (3, -2),
                (4, -1),
                (5, 0),
                (6, 1),
                (7, 2),
                (8, 3),
                (9, 4)
            ]),
            Some(9)
        );
    }
}
