mod common;
use anyhow::Result;
use common::gameplay;
use resonance_content::session::SessionData;
use resonance_events::party::Party;

#[test]
#[ignore = "requires current EX library; metadata-only mods"]
fn named_ex_combinations_starting_state_captions_and_foraging_are_editable() -> Result<()> {
    use resonance_content::{characters::Gem, resources::Key};
    let retained = gameplay(&common::library(), true)?;
    let original = SessionData::load(&retained)?;
    let strong_key = Key::<resonance_content::ex_skills::Skill>::new("ex-skills/strong")?;
    let dodge = Key::<resonance_content::ex_skills::Skill>::new("ex-skills/dodge")?;
    let compound = Key::<resonance_content::ex_skills::Skill>::new("ex-skills/ex-attack")?;
    let lloyd = common::original::<resonance_content::characters::Entry>(1);
    let sheena = common::original::<resonance_content::characters::Entry>(5);
    let regal = common::original::<resonance_content::characters::Entry>(8);
    let presea = common::original::<resonance_content::characters::Entry>(7);
    let lemon = Key::<resonance_content::items::Entry>::new("items/lemon")?;
    let mut strong = retained
        .catalogue::<resonance_content::ex_skills::Skill>()?
        .get(&strong_key)?
        .clone();
    strong.stat_bonuses[0].percent = 10;
    strong.text["name"] = "Mighty".into();
    let mut skill = retained
        .catalogue::<resonance_content::ex_skills::Skill>()?
        .get(&compound)?
        .clone();
    let shared = skill
        .combinations
        .iter_mut()
        .find(|c| c.characters.contains(&lloyd))
        .unwrap();
    assert_eq!(
        shared.characters,
        [lloyd.clone(), sheena.clone(), regal.clone()].into()
    );
    shared.requires = vec![strong_key.clone(), dodge.clone()];
    let mut character = retained
        .catalogue::<resonance_content::characters::Entry>()?
        .get(&lloyd)?
        .clone();
    let initial = character.initial.as_mut().unwrap();
    initial.ex_gems = [
        (
            1,
            Gem {
                level: 5,
                skill: Some(strong_key.clone()),
            },
        ),
        (
            2,
            Gem {
                level: 5,
                skill: Some(dodge.clone()),
            },
        ),
    ]
    .into();
    initial.compound_ex_skills = vec![compound.clone()];
    initial.recent_compound_ex_skills = vec![compound.clone()];
    let mut forage = retained
        .document::<resonance_content::foraging::Document>(resonance_content::foraging::PATH)?
        .clone();
    forage
        .pools
        .insert("lemon-grove".into(), vec![lemon.clone()]);
    let field = forage.fields.keys().next().unwrap().clone();
    forage
        .fields
        .insert(field.clone(), vec!["lemon-grove".into()]);
    let berry = Key::<resonance_content::items::Entry>::new("items/wild-berry")?;
    forage
        .pools
        .insert("berry-grove".into(), vec![berry.clone(), lemon.clone()]);
    let second_field = forage
        .fields
        .keys()
        .find(|key| *key != &field)
        .unwrap()
        .clone();
    forage.fields.insert(
        second_field.clone(),
        vec!["lemon-grove".into(), "berry-grove".into()],
    );
    let edits = tempfile::tempdir()?;
    common::write_mod(
        edits.path(),
        &berry.entry_path(),
        retained.catalogue()?.get(&lemon)?,
    )?;
    common::write_mod(edits.path(), &strong_key.entry_path(), &strong)?;
    common::write_mod(edits.path(), &compound.entry_path(), &skill)?;
    common::write_mod(edits.path(), &lloyd.entry_path(), &character)?;
    common::write_mod(edits.path(), resonance_content::foraging::PATH, &forage)?;
    let files = gameplay(&common::mod_library("EX edits", edits.path())?, true)?;
    let data = SessionData::load(&files)?;
    let menu = data.rules.as_ref().unwrap();
    assert_eq!(menu.ex_skill_text()?.skills[&strong_key].name, "Mighty");
    for character in [&lloyd, &sheena, &regal] {
        assert_eq!(
            menu.ex_skills.characters[character].compounds[&compound].required,
            [strong_key.clone(), dodge.clone()]
        );
    }
    let mut party = Party::new(&data, Default::default())?;
    for _ in 0..511 {
        party
            .step_field_ex(&data, &field, &mut || panic!("early foraging draw"))
            .map_err(anyhow::Error::msg)?;
    }
    party.validate(&data)?;
    assert_eq!(
        party.members[0].active_compound_ex(&menu.ex_skills),
        std::slice::from_ref(&compound)
    );
    assert_eq!(
        party.members[0].recent_compound_ex_skills,
        [compound].into()
    );
    assert_eq!(party.members[0].stats(menu).strength, 48);
    party.formation = vec![presea.clone()];
    party.field_leader = Some(presea.clone());
    let index = party.member_index(&presea).map_err(anyhow::Error::msg)?;
    party.members[index].ex_gems[0] = 2;
    party.members[index].ex_skills[0] =
        Some(common::original::<resonance_content::ex_skills::Skill>(44));
    let mut draws = 0;
    let found = party
        .step_field_ex(&data, &field, &mut || {
            draws += 1;
            0
        })
        .map_err(anyhow::Error::msg)?;
    assert_eq!((draws, found), (1, Some(lemon.clone())));
    // Two distinct draws select the pool and its item. The berry has no native selector.
    for (steps, pool, item, expected) in [
        (3583, 1, 0, &berry),
        (511, 1, 1, &lemon),
        (3583, 0, 1, &lemon),
    ] {
        for _ in 0..steps {
            party
                .step_field_ex(&data, &second_field, &mut || panic!("early foraging draw"))
                .map_err(anyhow::Error::msg)?;
        }
        let mut draws = [pool, item].into_iter();
        let found = party
            .step_field_ex(&data, &second_field, &mut || {
                draws.next().expect("extra draw")
            })
            .map_err(anyhow::Error::msg)?;
        assert_eq!(found.as_ref(), Some(expected));
        assert_eq!(draws.next(), None);
    }
    let mut gathered: Party = serde_json::from_slice(&serde_json::to_vec(&party)?)?;
    gathered.recover(&data)?;
    assert_eq!(gathered.items[&berry], 1);
    assert!(gathered.found_items.contains(&berry));
    let mut saved: Party = serde_json::from_slice(&serde_json::to_vec(&Party::new(
        &original,
        Default::default(),
    )?)?)?;
    saved.bind_rules(&data);
    saved.validate(&data)?;
    assert_eq!(saved.members[0].ex_skills, std::array::from_fn(|_| None));
    assert_eq!(
        SessionData::load(&retained)?
            .rules
            .unwrap()
            .ex_skill_text()?
            .skills[&strong_key]
            .name,
        "Strong"
    );
    Ok(())
}
