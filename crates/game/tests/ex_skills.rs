//! Gem transactions, stat changes and save restoration with the cooked rules.
mod common;
use resonance_content::{menu_data::MenuData, session::SessionData};
use resonance_events::{SavedProgress, party::Party};
use std::sync::Arc;

#[test]
#[ignore = "requires locally cooked EX skill definitions; no devices"]
fn gems_stats_compounds_and_save_restore() {
    let menu: MenuData = common::menu();
    let mut data: SessionData = common::session();
    data.rules = Some(Arc::new(menu.clone()));
    let mut party = Party::new(&data, Default::default()).unwrap();
    let skill = |id| common::original::<resonance_content::ex_skills::Skill>(id);
    let item = |id| common::original::<resonance_content::items::Entry>(id);
    let owner = party.members[0].character.clone();
    let compound = resonance_content::ex_skills::Key::new("ex-skills/ex-attack").unwrap();
    let baseline = serde_json::to_value(&party).unwrap();
    assert!(!party.set_ex_gem(&data, 0, 0, 1).unwrap());
    assert_eq!(serde_json::to_value(&party).unwrap(), baseline);
    for (id, count) in [(40, 3), (41, 2), (42, 1), (43, 1), (496, 1)] {
        party.change_item(&data, &item(id), count).unwrap();
    }
    let mut without_ex = data.clone();
    Arc::make_mut(without_ex.rules.as_mut().unwrap())
        .ex_skills
        .characters
        .remove(&owner);
    let before = serde_json::to_value(&party).unwrap();
    assert!(!party.set_ex_gem(&without_ex, 0, 0, 1).unwrap());
    assert_eq!(serde_json::to_value(&party).unwrap(), before);
    let equipped = ["strong", "tough", "taunt", "dodge"].map(|name| {
        Some(resonance_content::ex_skills::Key::new(format!("ex-skills/{name}")).unwrap())
    });
    assert_eq!(
        menu.ex_skills.characters[&owner]
            .equipped_compounds(&equipped)
            .map(|(key, _)| key.as_str())
            .collect::<Vec<_>>(),
        [
            "ex-skills/ex-attack",
            "ex-skills/t-guard",
            "ex-skills/t-cancel"
        ]
    );
    assert!(party.set_ex_gem(&data, 0, 0, 1).unwrap());
    assert!(party.set_ex_skill(&data, 0, 0, &skill(1)).unwrap());
    assert_eq!(party.members[0].stats(&menu).strength, 46);
    assert!(party.set_ex_gem(&data, 0, 1, 1).unwrap());
    let before = serde_json::to_value(&party).unwrap();
    assert!(!party.set_ex_gem(&data, 0, 1, 1).unwrap());
    assert!(!party.set_ex_skill(&data, 0, 1, &skill(1)).unwrap());
    assert!(!party.set_ex_skill(&data, 0, 1, &skill(7)).unwrap());
    assert!(party.set_ex_gem(&data, 0, 4, 1).is_err());
    assert_eq!(serde_json::to_value(&party).unwrap(), before);
    assert!(party.set_ex_skill(&data, 0, 1, &skill(2)).unwrap());
    assert!(
        party.members[0]
            .active_compound_ex(&menu.ex_skills)
            .is_empty()
    );
    party.members[0].compound_ex_skills.insert(compound.clone());
    party.members[0]
        .recent_compound_ex_skills
        .insert(compound.clone());
    assert_eq!(
        party.members[0].active_compound_ex(&menu.ex_skills),
        std::slice::from_ref(&compound)
    );

    assert!(party.set_ex_gem(&data, 0, 0, 2).unwrap());
    assert_eq!(
        party.items[&item(40)],
        1,
        "replacement destroys the old gem"
    );
    assert_eq!(party.items[&item(41)], 1);
    assert_eq!(party.members[0].ex_skills[0], None);
    assert_eq!(party.members[0].stats(&menu).strength, 44);
    assert!(
        party.members[0]
            .active_compound_ex(&menu.ex_skills)
            .is_empty()
    );
    assert!(party.set_ex_gem(&data, 0, 0, 5).unwrap());
    assert!(!party.items.contains_key(&item(496)));
    assert!(party.set_ex_skill(&data, 0, 0, &skill(7)).unwrap());
    assert!(party.set_ex_gem(&data, 0, 2, 3).unwrap());
    assert!(party.set_ex_skill(&data, 0, 2, &skill(10)).unwrap());
    assert_eq!(party.members[0].maximum_vitals(), [210, 27]);
    party.members[0].hp = 210;
    party.members[0].tp = 27;
    party.validate(&data).unwrap();

    let progress = SavedProgress {
        script_assets: Default::default(),
        script_state: Default::default(),
        script_globals: vec![0; 256],
        party,
        event_flags: Default::default(),
        event_records: Default::default(),
        random_state: 42,
        gameplay_random: Default::default(),
        tick: 0,
    };
    let json = serde_json::to_value(&progress).unwrap();
    assert!(json["party"]["members"][0].get("rules").is_none());
    let restored: SavedProgress = serde_json::from_value(json).unwrap();
    let mut party = restored.into_state(&data).unwrap().party.unwrap();
    assert_eq!(
        party.members[0].recent_compound_ex_skills,
        [compound.clone()].into()
    );
    assert_eq!(party.members[0].maximum_vitals(), [210, 27]);
    assert!(party.set_ex_skill(&data, 0, 0, &skill(1)).unwrap());
    assert!(party.set_ex_gem(&data, 0, 2, 4).unwrap());
    assert_eq!([party.members[0].hp, party.members[0].tp], [200, 26]);
    assert_eq!(
        party.members[0].active_compound_ex(&menu.ex_skills),
        std::slice::from_ref(&compound)
    );
    party.validate(&data).unwrap();
    party.members[0].ex_skills[2] = Some(skill(1));
    assert!(
        party.validate(&data).is_err(),
        "invalid saved selection must fail"
    );

    // Named recipes have no byte-sized ceiling; their saved references remain checked.
    let mut rules = menu.clone();
    let recipe = rules.ex_skills.characters[&owner].compounds[&compound].clone();
    rules
        .ex_skills
        .characters
        .get_mut(&owner)
        .unwrap()
        .compounds
        .clear();
    rules.ex_skills.validate_rules(&menu.items).unwrap();
    let edits = tempfile::tempdir().unwrap();
    resonance_content::library::init_mod(edits.path()).unwrap();
    let library = common::library();
    let mut character = library
        .catalogue::<resonance_content::characters::Entry>()
        .unwrap()
        .get(&owner)
        .unwrap()
        .clone();
    let mut definition = library
        .catalogue::<resonance_content::ex_skills::Skill>()
        .unwrap()
        .get(&compound)
        .unwrap()
        .clone();
    let keys: Vec<_> = (0..257)
        .map(|i| {
            resonance_content::ex_skills::Key::new(format!("ex-skills/expanded-{i:03}")).unwrap()
        })
        .collect();
    character.ex.as_mut().unwrap().compounds = keys.clone();
    for (index, key) in keys.iter().enumerate() {
        definition.combinations = vec![resonance_content::ex_skills::Combination {
            characters: [owner.clone()].into(),
            requires: if index == 255 {
                recipe.required.clone()
            } else {
                vec![skill(3), skill(4)]
            },
        }];
        common::write_mod(edits.path(), &key.entry_path(), &definition).unwrap();
    }
    let initial = character.initial.as_mut().unwrap();
    initial.compound_ex_skills = vec![keys[255].clone()];
    initial.recent_compound_ex_skills = vec![keys[255].clone()];
    initial.ex_gems = [
        (
            1,
            resonance_content::characters::Gem {
                level: 1,
                skill: Some(skill(1)),
            },
        ),
        (
            2,
            resonance_content::characters::Gem {
                level: 1,
                skill: Some(skill(2)),
            },
        ),
    ]
    .into();
    common::write_mod(edits.path(), &owner.entry_path(), &character).unwrap();
    let mut strong = library
        .catalogue::<resonance_content::ex_skills::Skill>()
        .unwrap()
        .get(&skill(1))
        .unwrap()
        .clone();
    strong.stat_bonuses = vec![
        resonance_content::menu_data::ExStatBonus {
            stat: resonance_content::menu_data::ExStat::Strength,
            percent: 1,
        };
        3
    ];
    common::write_mod(edits.path(), &skill(1).entry_path(), &strong).unwrap();
    let modified = resonance_content::library::Library::open_paths(
        &common::asset_root(),
        &[edits.path().into()],
    )
    .unwrap();
    let mut data = SessionData::load(&common::gameplay(&modified, true).unwrap()).unwrap();
    let mut rules = (**data.rules.as_ref().unwrap()).clone();
    rules.ex_skills.validate_rules(&menu.items).unwrap();
    assert_eq!(rules.ex_skills.characters[&owner].compounds.len(), 257);
    let expanded = Party::new(&data, Default::default()).unwrap();
    expanded.validate(&data).unwrap();
    assert_eq!(
        expanded.members[0].active_compound_ex(&rules.ex_skills),
        [keys[255].clone()]
    );
    let removed = rules
        .ex_skills
        .characters
        .get_mut(&owner)
        .unwrap()
        .compounds
        .shift_remove(&keys[255])
        .unwrap();
    data.rules = Some(Arc::new(rules.clone()));
    assert!(expanded.validate(&data).is_err());
    rules
        .ex_skills
        .characters
        .get_mut(&owner)
        .unwrap()
        .compounds
        .insert(keys[255].clone(), removed);
    assert!(rules.ex_skills.validate_rules(&menu.items).is_ok());
    rules
        .ex_skills
        .characters
        .get_mut(&owner)
        .unwrap()
        .compounds
        .get_mut(&keys[255])
        .unwrap()
        .required[0] = resonance_content::ex_skills::Key::new("ex-skills/missing").unwrap();
    assert!(rules.ex_skills.validate_rules(&menu.items).is_err());
}
