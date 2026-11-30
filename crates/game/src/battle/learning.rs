//! Immutable learning operands from the saved party, independent of executable
//! repertoire. Construct all rows before returning; no runtime owner is installed.
use anyhow::{Context, Result, ensure};
use resonance_battle::{
    Actor, ActorId, Side,
    learning::{LearningCatalogue, LearningEntry, TechniqueLearningMember},
};
use resonance_content::arte::Catalogue;
use resonance_events::party::Party;
use std::{collections::BTreeSet, sync::Arc};

/// Read saved learning prerequisites independently of executable repertoire.
pub fn read_inputs(
    catalogue: Arc<Catalogue>,
    menus: &resonance_content::menu_data::MenuData,
    party: &Party,
    prepared: &[Actor],
    roster: &[(ActorId, resonance_content::characters::Key)],
    colette_learning_unlocked: bool,
) -> Result<Vec<TechniqueLearningMember>> {
    let policy = LearningCatalogue::new(catalogue)?
        .with_elemental_artes(
            menus
                .techniques
                .iter()
                .filter(|(_, entry)| entry.elemental)
                .map(|(key, _)| key.clone()),
        )?
        .with_elemental_learning(party.settings.preferences.learn_elemental_artes)
        .with_both_arte_paths(party.settings.preferences.learn_both_arte_paths);
    ensure!(
        (1..=resonance_battle::PARTY_CAPACITY).contains(&roster.len()),
        "invalid learning roster size"
    );
    ensure!(
        roster
            .iter()
            .map(|(_, owner)| owner)
            .eq(party.formation.iter().take(4)),
        "learning roster differs from formation"
    );
    let (mut actors, mut owners) = (BTreeSet::new(), BTreeSet::new());
    roster
        .iter()
        .map(|(actor, owner)| {
            ensure!(
                actors.insert(*actor) && owners.insert(owner),
                "invalid learning roster identity"
            );
            let saved = party.member(owner).context("missing learning member")?;
            ensure!(
                saved.disabled_techniques.is_subset(&saved.techniques)
                    && saved
                        .shortcuts
                        .iter()
                        .flatten()
                        .all(|key| saved.techniques.contains(key)),
                "invalid current technique assignment"
            );
            let admitted = prepared
                .get(actor.index())
                .context("missing prepared learning actor")?;
            ensure!(
                admitted.side == Side::Party,
                "learning actor is not a party member"
            );
            let member = policy.prepare_member(LearningEntry {
                character: owner.clone(),
                level: saved.level,
                balance: admitted.equipment.contact.technique_balance,
                story_unlocked: colette_learning_unlocked,
                current: saved
                    .techniques
                    .iter()
                    .map(|key| policy.technique_id(key))
                    .collect::<Result<_>>()?,
                counts: saved
                    .technique_uses
                    .iter()
                    .filter(|(key, _)| menus.techniques.contains_key(*key))
                    .map(|(key, count)| Ok((policy.technique_id(key)?, *count)))
                    .collect::<Result<_>>()?,
            })?;
            Ok(TechniqueLearningMember {
                actor: *actor,
                member,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu_fixture as source;
    use resonance_battle::TechniqueId;
    use source::{arte, character};

    fn files() -> Arc<resonance_content::prepared::Files> {
        static SOURCE: std::sync::OnceLock<(
            tempfile::TempDir,
            resonance_content::library::Library,
        )> = std::sync::OnceLock::new();
        let (_, library) = SOURCE.get_or_init(|| source::library_with(|root| {
            for id in 1..=3 {
                let path = arte(id).entry_path();
                let mut row: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join(&path))?)?;
                if id == 1 {
                    row["rules"]["learning"] = serde_json::json!({"technical_successor":arte(2),"strike_successor":arte(3)});
                } else {
                    row["rules"]["required_level"] = serde_json::json!(1);
                    row["rules"]["learning"] = serde_json::json!({"parent":arte(1),"parent_uses":50});
                }
                source::write(root, &path, &row)?;
            }
            Ok(())
        }).unwrap());
        source::files(library).unwrap()
    }
    fn catalogue() -> Arc<Catalogue> {
        Arc::new(Catalogue::load(&files()).unwrap())
    }
    fn menus() -> resonance_content::menu_data::MenuData {
        resonance_content::menu_data::MenuData::load(&files()).unwrap()
    }
    fn id(number: u16) -> TechniqueId {
        LearningCatalogue::new(catalogue())
            .unwrap()
            .technique_id(&arte(number))
            .unwrap()
    }
    fn party() -> Party {
        let data = resonance_content::session::SessionData::load(&files()).unwrap();
        let mut party = Party::new(&data, Default::default()).unwrap();
        party.formation = (1..=4).map(character).collect();
        for member in &mut party.members {
            member.level = 50;
            member.experience = 0;
            member.base_stats = [100, 20, 1, 1, 1, 1, 1];
            member.techniques.clear();
            member.technique_uses.clear();
            member.shortcuts = std::array::from_fn(|_| None);
        }
        party
    }
    fn roster() -> Vec<(ActorId, resonance_content::characters::Key)> {
        (1..=4)
            .enumerate()
            .map(|(index, owner)| (ActorId::from_index(index).unwrap(), character(owner)))
            .collect()
    }
    fn actors() -> Vec<Actor> {
        let menus = menus();
        let party = party();
        party
            .formation
            .iter()
            .map(|owner| {
                let member = party.member(owner).unwrap();
                let loadout = crate::battle::party::loadout(&menus, member, None).unwrap();
                crate::battle::party::actor(
                    &loadout,
                    member,
                    resonance_battle::Control::Manual,
                    [0.; 3],
                    0.,
                )
                .unwrap()
            })
            .collect()
    }

    #[test]
    fn preparation_preserves_forgotten_technique_use_counts() {
        let mut party = party();
        party.members[0].techniques.insert(arte(1));
        party.members[0].shortcuts = [Some(arte(1)), None, None, None];
        party.members[0].technique_uses.insert(arte(2), 999);
        let roster = roster();
        let rows = read_inputs(catalogue(), &menus(), &party, &actors(), &roster, false).unwrap();
        assert_eq!(rows[0].member.counts()[&id(2)], 999);
        assert!(!rows[0].member.current().contains(&id(2)));
        assert_eq!(party.members[0].techniques, [arte(1)].into());
    }

    #[test]
    fn learning_uses_admitted_balance_when_drift_changes_route_and_probability() -> Result<()> {
        use resonance_battle::learning::{LearningAttempt, LearningMode};
        let mut party = party();
        party.formation = vec![character(1)];
        party.members[0].technique_balance = -1;
        party.members[0].techniques.insert(arte(1));
        party.members[0].technique_uses.insert(arte(1), 50);
        let mut admitted = actors();
        let attempt = LearningAttempt {
            mode: LearningMode::Martial,
            current: Some(id(1)),
            airborne: false,
        };
        admitted[0].equipment.contact.technique_balance = 20;
        let rows = read_inputs(
            catalogue(),
            &menus(),
            &party,
            &admitted,
            &roster()[..1],
            true,
        )?;
        assert_eq!(
            rows[0].member.select_after_count(attempt, |_| true, || 9)?,
            Some(id(3))
        );
        assert_eq!(party.members[0].technique_balance, -1);
        admitted[0].equipment.contact.technique_balance = -20;
        let rows = read_inputs(
            catalogue(),
            &menus(),
            &party,
            &admitted,
            &roster()[..1],
            true,
        )?;
        assert_eq!(
            rows[0].member.select_after_count(attempt, |_| true, || 9)?,
            Some(id(2))
        );
        party.settings.preferences.learn_both_arte_paths = true;
        party.members[0].techniques.insert(arte(2));
        let rows = read_inputs(
            catalogue(),
            &menus(),
            &party,
            &admitted,
            &roster()[..1],
            true,
        )?;
        assert_eq!(
            rows[0]
                .member
                .select_after_count(attempt, |_| true, || panic!("random roll"))?,
            Some(id(3))
        );
        assert_eq!(party.members[0].techniques, [arte(1), arte(2)].into());
        assert_eq!(party.members[0].technique_uses[&arte(1)], 50);
        Ok(())
    }
}
