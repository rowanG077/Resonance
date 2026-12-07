use super::*;
use resonance_events::ScriptResult;

#[test]
#[ignore = "requires current EX library; metadata-only mods"]
fn named_ex_combinations_starting_state_captions_and_foraging_are_editable() -> Result<()> {
    use resonance_content::{characters::Entry, ex_skills::Key, items};
    let retained = gameplay(&common::library(), true)?;
    let original = SessionData::load(&retained)?;
    let strong_key = Key::new("ex-skills/strong")?;
    let dodge = Key::new("ex-skills/dodge")?;
    let compound = Key::new("ex-skills/ex-attack")?;
    let [lloyd, sheena, regal, presea] = [1, 5, 8, 7].map(common::original::<Entry>);
    let lemon = items::Key::new("items/lemon")?;
    let mut strong = retained.catalogue()?.get(&strong_key)?.clone();
    strong.stat_bonuses[0].percent = 10;
    strong.text["name"] = "Mighty".into();
    let mut skill = retained.catalogue()?.get(&compound)?.clone();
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
    let mut character = retained.catalogue()?.get(&lloyd)?.clone();
    starting_compound(
        &mut character,
        5,
        [strong_key.clone(), dodge.clone()],
        &compound,
    );
    let mut forage = retained
        .document::<resonance_content::foraging::Document>(resonance_content::foraging::PATH)?
        .clone();
    let berry = items::Key::new("items/wild-berry")?;
    let mut fields = forage.fields.keys().cloned();
    let field = fields.next().context("missing foraging field")?;
    let second_field = fields.next().context("missing second foraging field")?;
    forage
        .pools
        .insert("lemon-grove".into(), vec![lemon.clone()]);
    forage
        .pools
        .insert("berry-grove".into(), vec![berry.clone(), lemon.clone()]);
    forage
        .fields
        .insert(field.clone(), vec!["lemon-grove".into()]);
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
    let menu = data.rules.as_ref();
    assert_eq!(menu.ex_skill_text()?.skills[&strong_key].name, "Mighty");
    for character in [&lloyd, &sheena, &regal] {
        assert_eq!(
            menu.ex_skills.characters[character].compounds[&compound].required,
            [strong_key.clone(), dodge.clone()]
        );
    }
    let mut party = Party::new(&data, Default::default())?;
    let walk = |party: &mut Party, field, steps| -> Result<()> {
        for _ in 0..steps {
            party
                .step_field_ex(&data, field, &mut || panic!("early foraging draw"))
                .runtime()?;
        }
        Ok(())
    };
    walk(&mut party, &field, 511)?;
    party.validate(&data)?;
    resonance_content::observe!("compound skill selection";
        party.members[0].active_compound_ex(&menu.ex_skills) => std::slice::from_ref(&compound);
        party.members[0].recent_compound_ex_skills => [compound].into();
        party.members[0].stats(menu).strength => 48;
    );
    party.formation = vec![presea.clone()];
    party.field_leader = Some(presea.clone());
    let index = party.member_index(&presea).runtime()?;
    party.members[index].ex_gems[0] = 2;
    party.members[index].ex_skills[0] =
        Some(common::original::<resonance_content::ex_skills::Skill>(44));
    // After 511 steps the first field only draws an item. Two-pool fields draw a pool first.
    // The berry has no native selector.
    for (field, steps, sequence, expected) in [
        (&field, 0, &[0][..], &lemon),
        (&second_field, 3583, &[1, 0], &berry),
        (&second_field, 511, &[1, 1], &lemon),
        (&second_field, 3583, &[0, 1], &lemon),
    ] {
        walk(&mut party, field, steps)?;
        let mut draws = sequence.iter().copied();
        let found = party
            .step_field_ex(&data, field, &mut || draws.next().expect("extra draw"))
            .runtime()?;
        assert_eq!(found.as_ref(), Some(expected), "draws {sequence:?}");
        assert_eq!(draws.next(), None, "draws {sequence:?}");
    }
    let mut gathered: Party = serde_json::from_slice(&serde_json::to_vec(&party)?)?;
    gathered.recover(&data)?;
    observe!(gathered.items[&berry] => 1, gathered.found_items.contains(&berry));
    let saved = common::existing_save(&original, &data)?;
    observe!(
        saved.members[0].ex_skills => std::array::from_fn(|_| None),
        SessionData::load(&retained)?.rules.ex_skill_text()?.skills[&strong_key].name => "Strong",
    );
    Ok(())
}
