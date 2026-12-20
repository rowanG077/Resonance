//! Gem transactions, stat changes and save restoration with the cooked rules.
use super::*;
use resonance_content::{
    ex_skills::{Combination, Key, Skill},
    menu_data::{ExStat, ExStatBonus},
};

#[test]
#[ignore = "requires locally cooked EX skill definitions; no devices"]
fn gems_stats_compounds_and_save_restore() -> Result<()> {
    let data = common::session();
    let menu = data.rules.as_ref();
    let mut party = Party::new(&data, Default::default())?;
    let skill = common::original::<Skill>;
    let item = common::original::<resonance_content::items::Entry>;
    let owner = party.members[0].character.clone();
    let compound = Key::new("ex-skills/ex-attack").unwrap();
    let active = |party: &Party| party.members[0].active_compound_ex(&menu.ex_skills);
    let baseline = serde_json::to_value(&party)?;
    observe!(!party.set_ex_gem(&data, 0, 0, 1).unwrap(), serde_json::to_value(&party)? => baseline);
    for (id, count) in [(40, 3), (41, 2), (42, 1), (43, 1), (496, 1)] {
        party.change_item(&data, &item(id), count).unwrap();
    }
    let mut without_ex = data.clone();
    Arc::make_mut(&mut without_ex.rules)
        .ex_skills
        .characters
        .remove(&owner);
    let before = serde_json::to_value(&party)?;
    assert!(!party.set_ex_gem(&without_ex, 0, 0, 1).unwrap());
    assert_eq!(serde_json::to_value(&party)?, before);
    let equipped = ["strong", "tough", "taunt", "dodge"]
        .map(|name| Some(Key::new(format!("ex-skills/{name}")).unwrap()));
    let available = menu.ex_skills.characters[&owner]
        .equipped_compounds(&equipped)
        .map(|(key, _)| key.as_str())
        .collect::<Vec<_>>();
    observe!(
        available => [ "ex-skills/ex-attack", "ex-skills/t-guard", "ex-skills/t-cancel" ],
        party.set_ex_gem(&data, 0, 0, 1).unwrap(),
        party.set_ex_skill(&data, 0, 0, &skill(1)).unwrap(),
        party.members[0].stats(menu).strength => 46,
        party.set_ex_gem(&data, 0, 1, 1).unwrap(),
    );
    let before = serde_json::to_value(&party)?;
    assert!(!party.set_ex_gem(&data, 0, 1, 1).unwrap());
    assert!(!party.set_ex_skill(&data, 0, 1, &skill(1)).unwrap());
    assert!(!party.set_ex_skill(&data, 0, 1, &skill(7)).unwrap());
    assert!(party.set_ex_gem(&data, 0, 4, 1).is_err());
    assert_eq!(serde_json::to_value(&party)?, before);
    assert!(party.set_ex_skill(&data, 0, 1, &skill(2)).unwrap());
    assert!(active(&party).is_empty());
    party.members[0]
        .training
        .compound_ex_skills
        .insert(compound.clone());
    party.members[0]
        .training
        .recent_compound_ex_skills
        .insert(compound.clone());
    assert_eq!(active(&party), std::slice::from_ref(&compound));

    resonance_content::observe!("changing equipped gems";
        party.set_ex_gem(&data, 0, 0, 2).unwrap();
        party.items[&item(40)] => 1, "replacement destroys the old gem";
        party.items[&item(41)] => 1;
        party.members[0].training.ex_skills[0] => None;
        party.members[0].stats(menu).strength => 44;
        active(&party).is_empty();
        party.set_ex_gem(&data, 0, 0, 5).unwrap();
        !party.items.contains_key(&item(496));
        party.set_ex_skill(&data, 0, 0, &skill(7)).unwrap();
        party.set_ex_gem(&data, 0, 2, 3).unwrap();
        party.set_ex_skill(&data, 0, 2, &skill(10)).unwrap();
        party.members[0].maximum_vitals() => [210, 27];
    );
    party.members[0].hp = 210;
    party.members[0].tp = 27;
    party.validate(&data)?;

    let mut progress = SavedProgress::new(party);
    progress.random_state = 42;
    let json = serde_json::to_value(&progress)?;
    assert!(json["party"]["members"][0].get("rules").is_none());
    let restored: SavedProgress = serde_json::from_value(json)?;
    let mut party = restored.into_state(&data)?.story.party.unwrap();
    resonance_content::observe!("restored compound skills";
        party.members[0].training.recent_compound_ex_skills => [compound.clone()].into();
        party.members[0].maximum_vitals() => [210, 27];
        party.set_ex_skill(&data, 0, 0, &skill(1)).unwrap();
        party.set_ex_gem(&data, 0, 2, 4).unwrap();
        [party.members[0].hp, party.members[0].tp] => [200, 26];
        active(&party) => std::slice::from_ref(&compound);
    );
    party.validate(&data)?;
    party.members[0].training.ex_skills[2] = Some(skill(1));
    assert!(
        party.validate(&data).is_err(),
        "invalid saved selection must fail"
    );

    // Named recipes have no byte-sized ceiling; their saved references remain checked.
    let mut rules = menu.ex_skills.clone();
    let recipes = &mut rules.characters.get_mut(&owner).unwrap().compounds;
    let recipe = recipes[&compound].clone();
    recipes.clear();
    rules.validate_rules(&menu.items)?;
    let edits = common::temporary_mod()?;
    let library = common::library();
    let mut character = library.entry(&owner)?.clone();
    let mut definition = library.entry(&compound)?.clone();
    let keys = (0..257)
        .map(|i| Key::new(format!("ex-skills/expanded-{i:03}")))
        .collect::<Result<Vec<_>>>()?;
    character.ex.as_mut().unwrap().compounds = keys.clone();
    for (index, key) in keys.iter().enumerate() {
        definition.combinations = vec![Combination {
            characters: [owner.clone()].into(),
            requires: if index == 255 {
                recipe.required.clone()
            } else {
                vec![skill(3), skill(4)]
            },
        }];
        common::write_mod(edits.path(), &key.entry_path(), &definition)?;
    }
    starting_compound(&mut character, 1, [skill(1), skill(2)], &keys[255]);
    common::write_mod(edits.path(), &owner.entry_path(), &character)?;
    let mut strong = library.entry(&skill(1))?.clone();
    strong.stat_bonuses = vec![
        ExStatBonus {
            stat: ExStat::Strength,
            percent: 1,
        };
        3
    ];
    common::write_mod(edits.path(), &skill(1).entry_path(), &strong)?;
    let modified = Library::open_paths(&common::asset_root(), &[edits.path().into()])?;
    let mut data = common::rules(&modified)?;
    let expanded = Party::new(&data, Default::default())?;
    expanded.validate(&data)?;
    let rules = &mut Arc::make_mut(&mut data.rules).ex_skills;
    rules.validate_rules(&menu.items)?;
    let learned = &keys[255];
    observe!(
        rules.characters[&owner].compounds.len() => 257,
        expanded.members[0].active_compound_ex(rules) => std::slice::from_ref(learned),
    );
    let compounds = &mut rules.characters.get_mut(&owner).unwrap().compounds;
    let removed = compounds.shift_remove(learned).unwrap();
    assert!(expanded.validate(&data).is_err());
    let rules = &mut Arc::make_mut(&mut data.rules).ex_skills;
    let restored = rules.characters.get_mut(&owner).unwrap();
    restored.compounds.insert(learned.clone(), removed);
    rules.validate_rules(&menu.items)?;
    rules.characters.get_mut(&owner).unwrap().compounds[learned].required[0] =
        Key::new("ex-skills/missing")?;
    assert!(rules.validate_rules(&menu.items).is_err());
    Ok(())
}
