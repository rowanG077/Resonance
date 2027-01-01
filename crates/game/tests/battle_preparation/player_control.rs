use super::*;
use resonance_battle::{
    ArteFamily, Element, TechniqueId,
    learning::{LearningEntry, Training},
};
use resonance_content::arte;
use std::collections::BTreeMap;

#[test]
fn technique_metadata_shares_identity_and_validates_player_and_ai_ranges() -> Result<()> {
    let character = menu_fixture::character(1);
    let technique = menu_fixture::arte(1);
    let guard_key = menu_fixture::arte(2);
    let allowed = vec![technique.clone(), menu_fixture::arte(34), guard_key.clone()];
    let entry = arte::document::Entry {
        action: resonance_content::action::Key::new("battle/artes/test")?,
        skill: None,
        rules: Default::default(),
        menu: Default::default(),
        text: Default::default(),
    };
    let mut entries: BTreeMap<_, _> = allowed
        .iter()
        .cloned()
        .map(|key| (key, entry.clone()))
        .collect();
    let catalogue = |entries: &BTreeMap<_, _>| -> Result<arte::Catalogue> {
        arte::Catalogue::new(
            resonance_content::resources::Catalogue::new(entries.clone())?,
            [(character.clone(), allowed.clone().into())].into(),
        )
    };
    let ids = catalogue(&entries)?;
    let id = TechniqueId(u16::try_from(ids.entries().resolve(&technique)?)?);
    let guard_id = u16::try_from(ids.entries().resolve(&guard_key)?)?;
    let actions = BTreeMap::from([(id.0, ActionKey(0))]);
    let training = |catalogue: arte::Catalogue, owner: &resonance_content::characters::Key| {
        let catalogue = std::sync::Arc::new(catalogue);
        Training::new(
            &catalogue,
            catalogue.learned_by(owner)?,
            LearningEntry {
                level: 1,
                balance: 0,
                angel_progress: 0,
                learn_elemental_artes: false,
                learn_both_arte_paths: false,
                current: Default::default(),
                counts: Default::default(),
            },
        )
    };
    let prepare = |entries: &BTreeMap<_, _>, actions: &BTreeMap<u16, ActionKey>| {
        battle::control::techniques(
            &training(catalogue(entries)?, &character)?,
            Some(&guard_key),
            |arte| Ok(actions.get(&arte.id).copied()),
        )
    };
    for (uses_weapon_reach, maximum, ai_minimum) in
        [(true, 50., 0.), (false, 800., 700.), (false, 8000., 500.)]
    {
        let rules = &mut entries.get_mut(&technique).unwrap().rules;
        rules.capabilities = arte::TechniqueCapabilities {
            target: arte::TechniqueTarget::Enemy,
            uses_weapon_reach,
            ..Default::default()
        };
        rules.action_range = maximum;
        rules.element = Some(Element::Fire);
        let rows = prepare(&entries, &actions)?;
        assert_eq!(rows.len(), 1);
        let row = rows[0];
        observe!(format_args!("maximum {maximum}, weapon reach {uses_weapon_reach}");
            row.catalogue => id;
            row.action => ActionKey(0);
            row.element => Some(Element::Fire);
            row.player_range => [0., maximum];
            row.ai_range => [ai_minimum, maximum];
            row.capabilities.uses_weapon_reach => uses_weapon_reach;
        );
    }
    // A reassigned guard changes targeting but keeps its activation requirements.
    let caps = &mut entries.get_mut(&guard_key).unwrap().rules.capabilities;
    caps.target = arte::TechniqueTarget::Enemy;
    caps.requires_overlimit = true;
    caps.hp_below_percent = Some(30);
    let guard = prepare(&entries, &[(guard_id, ActionKey(1))].into())?[0];
    observe!("reassigned guard";
        guard.player_range => guard.ai_range;
        guard.capabilities.family => Some(ArteFamily::Arcane);
        !guard.capabilities.uses_weapon_reach;
        guard.player_range => [0.; 2];
        guard.capabilities.target => arte::TechniqueTarget::SelfTarget;
        guard.capabilities.requires_overlimit;
        guard.capabilities.hp_below_percent => Some(30);
    );
    assert!(prepare(&entries, &BTreeMap::new())?.is_empty());
    let other = menu_fixture::character(2);
    assert!(training(ids.clone(), &other).is_err());
    // Unknown keys fail before the action binder can receive a handle.
    assert!(battle::control::Arte::resolve(&ids, &menu_fixture::arte(99)).is_err());
    for maximum in [-1., 0., f32::NAN, f32::INFINITY] {
        entries.get_mut(&technique).unwrap().rules.action_range = maximum;
        assert!(prepare(&entries, &actions).is_err());
    }
    let rules = &mut entries.get_mut(&technique).unwrap().rules;
    rules.action_range = 100.;
    rules.capabilities.target = arte::TechniqueTarget::Unavailable;
    assert!(prepare(&entries, &actions).is_err());
    entries.remove(&technique);
    assert!(prepare(&entries, &actions).is_err());
    Ok(())
}
