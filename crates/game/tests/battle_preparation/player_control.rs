use super::*;
use resonance_content::arte;
use std::collections::BTreeMap;

#[test]
fn technique_metadata_shares_identity_and_validates_player_and_ai_ranges() -> Result<()> {
    let character = crate::menu_fixture::character(1);
    let technique = crate::menu_fixture::arte(1);
    let guard_key = crate::menu_fixture::arte(2);
    let allowed = vec![
        technique.clone(),
        crate::menu_fixture::arte(34),
        guard_key.clone(),
    ];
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
            [(character.clone(), allowed.clone())].into(),
        )
    };
    let ids = catalogue(&entries)?;
    let id = resonance_battle::TechniqueId(u16::try_from(ids.entries().resolve(&technique)?)?);
    let guard_id = u16::try_from(ids.entries().resolve(&guard_key)?)?;
    let actions = BTreeMap::from([(id.0, resonance_battle::ActionKey(0))]);
    let prepare = |entries: &BTreeMap<_, _>,
                   actions: &BTreeMap<u16, resonance_battle::ActionKey>| {
        battle::control::techniques(&catalogue(entries)?, &character, Some(&guard_key), actions)
    };
    for (uses_weapon_reach, maximum, ai_minimum) in
        [(true, 50., 0.), (false, 800., 700.), (false, 8000., 500.)]
    {
        entries.get_mut(&technique).unwrap().rules.capabilities = arte::TechniqueCapabilities {
            target: arte::TechniqueTarget::Enemy,
            uses_weapon_reach,
            ..Default::default()
        };
        entries.get_mut(&technique).unwrap().rules.action_range = maximum;
        entries.get_mut(&technique).unwrap().rules.element = Some(resonance_battle::Element::Fire);
        let rows = prepare(&entries, &actions)?;
        assert_eq!(rows.len(), 1);
        let row = rows[0];
        assert_eq!(
            (row.catalogue, row.action, row.element),
            (
                id,
                resonance_battle::ActionKey(0),
                Some(resonance_battle::Element::Fire)
            )
        );
        assert_eq!(row.player_range, [0., maximum]);
        assert_eq!(row.ai_range, [ai_minimum, maximum]);
        assert_eq!(row.capabilities.uses_weapon_reach, uses_weapon_reach);
    }
    // A reassigned guard changes targeting but keeps its activation requirements.
    let caps = &mut entries.get_mut(&guard_key).unwrap().rules.capabilities;
    caps.target = arte::TechniqueTarget::Enemy;
    caps.requires_overlimit = true;
    caps.hp_below_percent = Some(30);
    let guard = prepare(
        &entries,
        &BTreeMap::from([(guard_id, resonance_battle::ActionKey(1))]),
    )?[0];
    assert_eq!(guard.player_range, guard.ai_range);
    assert_eq!(
        guard.capabilities.family,
        Some(resonance_battle::ArteFamily::Arcane)
    );
    assert!(!guard.capabilities.uses_weapon_reach);
    assert_eq!(guard.player_range, [0.; 2]);
    assert_eq!(guard.capabilities.target, arte::TechniqueTarget::SelfTarget);
    assert!(guard.capabilities.requires_overlimit);
    assert_eq!(guard.capabilities.hp_below_percent, Some(30));
    assert!(prepare(&entries, &BTreeMap::new())?.is_empty());
    assert!(
        battle::control::techniques(
            &catalogue(&entries)?,
            &crate::menu_fixture::character(2),
            None,
            &actions
        )
        .is_err()
    );
    assert!(
        prepare(
            &entries,
            &BTreeMap::from([(99, resonance_battle::ActionKey(0))])
        )
        .is_err()
    );
    for maximum in [-1., 0., f32::NAN, f32::INFINITY] {
        entries.get_mut(&technique).unwrap().rules.action_range = maximum;
        assert!(prepare(&entries, &actions).is_err());
    }
    entries.get_mut(&technique).unwrap().rules.action_range = 100.;
    entries
        .get_mut(&technique)
        .unwrap()
        .rules
        .capabilities
        .target = arte::TechniqueTarget::Unavailable;
    assert!(prepare(&entries, &actions).is_err());
    entries.remove(&technique);
    assert!(prepare(&entries, &actions).is_err());
    Ok(())
}
