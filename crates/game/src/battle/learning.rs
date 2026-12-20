//! Resolve one active training record when its fighter joins the encounter.
//! Learning history may include forgotten artes and unavailable actions.
use crate::prelude::*;
use resonance_battle::{
    Actor,
    learning::{LearningEntry, Training},
};
use resonance_content::arte::Catalogue;

pub(super) fn repertoire<'a>(
    policy: &'a Catalogue,
    member: &'a Member,
) -> Result<&'a [resonance_content::arte::document::Key]> {
    match member.battle_form() {
        Some(form) => Ok(&form.artes),
        None => policy.learned_by(&member.character),
    }
}

pub(super) fn training(
    policy: &Arc<Catalogue>,
    party: &Party,
    saved: &Member,
    admitted: &Actor,
    angel_progress: u32,
) -> Result<Training> {
    let preferences = &party.settings.preferences;
    saved
        .active_shortcuts()
        .iter()
        .flatten()
        .all(|key| saved.active_arte(key))
        .require("invalid current technique assignment")?;
    Training::new(
        policy,
        repertoire(policy, saved)?,
        LearningEntry {
            learn_elemental_artes: preferences.learn_elemental_artes,
            learn_both_arte_paths: preferences.learn_both_arte_paths,
            level: saved.level,
            balance: admitted.equipment.technique_balance,
            angel_progress,
            current: saved
                .active_artes()
                .map(|key| policy.technique_id(key))
                .collect::<Result<_>>()?,
            // Counts can outlive a removed catalogue entry.
            counts: saved
                .active_training()
                .technique_uses
                .iter()
                .filter_map(|(key, count)| Some((policy.technique_id(key).ok()?, *count)))
                .collect(),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu_fixture as source;
    use resonance_battle::TechniqueId;
    use source::{arte, character};

    fn library() -> &'static resonance_content::library::Library {
        static SOURCE: std::sync::OnceLock<resonance_content::library::Library> =
            std::sync::OnceLock::new();
        SOURCE.get_or_init(|| source::library_with(|root| {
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
        }).unwrap().1)
    }
    fn catalogue() -> Arc<Catalogue> {
        library().artes().unwrap()
    }
    fn menus() -> resonance_content::menu_data::MenuData {
        resonance_content::menu_data::MenuData::prepare(library(), &Default::default()).unwrap()
    }
    fn id(number: u16) -> TechniqueId {
        catalogue().technique_id(&arte(number)).unwrap()
    }
    fn party() -> Party {
        let data = resonance_content::session::SessionData::prepare(library(), &Default::default())
            .unwrap();
        let mut party = Party::new(&data, Default::default()).unwrap();
        party.formation = (1..=4).map(character).collect();
        for member in &mut party.members {
            member.level = 50;
            member.experience = 0;
            member.base_stats = [100, 20, 1, 1, 1, 1, 1];
            member.training.techniques.clear();
            member.training.technique_uses.clear();
            member.training.arte_bindings.clear();
        }
        party
    }
    fn admitted(party: &Party) -> Actor {
        let member = &party.members[0];
        let loadout = crate::battle::party::profile_loadout(
            &menus(),
            member,
            Default::default(),
            &mut Default::default(),
        )
        .unwrap();
        loadout.standing(member).unwrap()
    }

    fn prepared(party: &Party, actor: &Actor) -> Result<Training> {
        training(&catalogue(), party, &party.members[0], actor, 1)
    }

    #[test]
    fn preparation_preserves_forgotten_technique_use_counts() {
        let mut party = party();
        party.members[0].training.techniques.insert(arte(1));
        party.members[0].set_active_shortcuts([Some(arte(1)), None, None, None]);
        party.members[0]
            .training
            .technique_uses
            .insert(arte(2), 999);
        let row = prepared(&party, &admitted(&party)).unwrap();
        assert_eq!(row.counts()[&id(2)], 999);
        assert!(!row.current().contains(&id(2)));
        assert_eq!(party.members[0].training.techniques, [arte(1)].into());
    }

    #[test]
    fn learning_uses_admitted_balance_when_drift_changes_route_and_probability() -> Result<()> {
        use resonance_battle::learning::{LearningAttempt, LearningMode};
        let mut party = party();
        party.formation = vec![character(1)];
        party.members[0].training.technique_balance = -1;
        party.members[0].training.techniques.insert(arte(1));
        party.members[0].training.technique_uses.insert(arte(1), 50);
        let mut admitted = admitted(&party);
        let attempt = LearningAttempt {
            mode: LearningMode::Martial,
            current: Some(id(1)),
            airborne: false,
        };
        admitted.equipment.technique_balance = 20;
        let row = prepared(&party, &admitted)?;
        observe!("alternate technique learning";
            row.select_after_count(attempt, |_| true, || 9)? => Some(id(3));
            party.members[0].training.technique_balance => -1;
        );
        admitted.equipment.technique_balance = -20;
        let row = prepared(&party, &admitted)?;
        assert_eq!(
            row.select_after_count(attempt, |_| true, || 9)?,
            Some(id(2))
        );
        party.settings.preferences.learn_both_arte_paths = true;
        party.members[0].training.techniques.insert(arte(2));
        let row = prepared(&party, &admitted)?;
        resonance_content::observe!(
            row.select_after_count(attempt, |_| true, || panic!("random roll"))? => Some(id(3)),
            party.members[0].training.techniques => [arte(1), arte(2)].into(),
            party.members[0].training.technique_uses[&arte(1)] => 50,
        );
        Ok(())
    }
}
