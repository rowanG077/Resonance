use super::*;
use battle::party::Character;
use resonance_content::arte;
use std::collections::BTreeMap;

#[test]
fn technique_metadata_shares_identity_and_validates_player_and_ai_ranges() -> Result<()> {
    let (_root, library) = recoil::native_source::library_with(|root| {
        let rules = arte::Definition::default();
        recoil::native_source::write(
            root,
            &recoil::native_source::arte(34).entry_path(),
            &serde_json::json!({"action":"battle/artes/test", "rules":rules}),
        )?;
        recoil::native_source::write(
            root,
            "bindings/artes.jsonc",
            &(1..=12)
                .chain([34])
                .map(|id| (id.to_string(), recoil::native_source::arte(id)))
                .collect::<BTreeMap<_, _>>(),
        )
    })?;
    let files = recoil::native_source::files(&library)?;
    let character = recoil::native_source::character(1);
    let technique = recoil::native_source::arte(1);
    let guard_key = recoil::native_source::arte(34);
    let id = technique_id(&files, 1)?;
    let guard_id = technique_id(&files, 34)?;
    let mut entries = BTreeMap::new();
    let original = files.catalogue::<arte::document::Entry>()?;
    let allowed = vec![technique.clone(), recoil::native_source::arte(2), guard_key];
    for key in &allowed {
        let mut entry = original.get(key)?.clone();
        entry.rules = Default::default();
        entries.insert(key.clone(), entry);
    }
    let catalogue = |entries: &BTreeMap<_, _>| -> Result<arte::Catalogue> {
        arte::Catalogue::new(
            resonance_content::resources::Catalogue::new(entries.clone())?,
            [(character.clone(), allowed.clone())].into(),
        )
    };
    let actions = BTreeMap::from([(id.0, resonance_battle::ActionKey(0))]);
    let prepare = |entries: &BTreeMap<_, _>,
                   actions: &BTreeMap<u16, resonance_battle::ActionKey>| {
        battle::control::techniques(
            &files,
            &catalogue(entries)?,
            &character,
            Some(Character::Lloyd),
            actions,
        )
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
    let guard = prepare(
        &entries,
        &BTreeMap::from([(guard_id.0, resonance_battle::ActionKey(1))]),
    )?[0];
    assert_eq!(guard.player_range, guard.ai_range);
    assert_eq!(
        guard.capabilities.family,
        Some(resonance_battle::ArteFamily::Arcane)
    );
    assert!(!guard.capabilities.uses_weapon_reach);
    assert_eq!(guard.player_range, [0.; 2]);
    assert_eq!(guard.capabilities.target, arte::TechniqueTarget::SelfTarget);
    assert!(prepare(&entries, &BTreeMap::new())?.is_empty());
    assert!(
        battle::control::techniques(
            &files,
            &catalogue(&entries)?,
            &recoil::native_source::character(2),
            Some(Character::Colette),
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
