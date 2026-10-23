use super::*;

#[test]
fn inclusive_stat_ranges_preserve_fixed_point_steps_and_limits() -> Result<()> {
    for stat in Statistic::ALL {
        for base in [0, 1, 38, 255] {
            for random in [0, 1, 12, 255] {
                let gain = Gain::from_parts(stat, base, random);
                let prepared = gain.prepare(stat, 3)?;
                assert_eq!(
                    (prepared.base, prepared.random, prepared.title_bonus),
                    (base, random, 3)
                );
            }
        }
        assert!(Gain::Range([2., 1.]).prepare(stat, 0).is_err());
        assert!(Gain::Fixed(-1.).prepare(stat, 0).is_err());
        assert!(Gain::Fixed(f64::NAN).prepare(stat, 0).is_err());
    }
    assert!(Gain::Fixed(1.5).prepare(Statistic::Hp, 0).is_err());
    assert!(Gain::Fixed(0.15).prepare(Statistic::Strength, 0).is_err());
    assert!(
        Gain::Range([0., 25.6])
            .prepare(Statistic::Strength, 0)
            .is_err()
    );
    Ok(())
}

#[test]
fn named_initial_state_preserves_nondefault_values_and_sparse_slots() -> Result<()> {
    let initial: Initial = serde_json::from_value(serde_json::json!({
        "costume":"costumes/test","title":"titles/test",
        "stats":{"hp":250,"tp":30,"strength":44.1,"accuracy":70.5},
        "equipment":{"weapon":"items/blade","accessory2":"items/ring"},
        "level":3,"luck":61,"experience":300,"affinity":42,"overlimit":17,"technique_balance":-9,
        "techniques":["battle/artes/demon-fang","battle/artes/sonic-thrust"],
        "shortcuts":{"side":"battle/artes/sonic-thrust","up":"battle/artes/demon-fang"},
        "cooking":{"cooking/recipes/sandwich":2,"cooking/recipes/paella":8},
        "ex_gems":{"1":{"level":1,"skill":"ex-skills/strong"},"4":{"level":3}},
        "compound_ex_skills":["ex-skills/l-unison","ex-skills/over-limit"],
        "recent_compound_ex_skills":["ex-skills/over-limit"]
    }))?;
    let result = initial.prepare()?;
    assert_eq!(result.base_stats, [250, 30, 441, 0, 0, 0, 705]);
    assert_eq!(
        result.equipment,
        [
            Some(crate::items::Key::new("items/blade")?),
            None,
            None,
            None,
            Some(crate::items::Key::new("items/ring")?),
            None
        ]
    );
    assert_eq!(
        result.shortcuts,
        [
            None,
            Some(crate::arte::document::Key::new("battle/artes/demon-fang")?),
            None,
            Some(crate::arte::document::Key::new(
                "battle/artes/sonic-thrust"
            )?)
        ]
    );
    assert_eq!(result.ex_gems, [1, 0, 0, 3]);
    assert_eq!(
        result.ex_skills,
        [
            Some(crate::ex_skills::Key::new("ex-skills/strong")?),
            None,
            None,
            None
        ]
    );
    assert_eq!(
        (
            result.cooking[&crate::cooking::Key::new("cooking/recipes/sandwich")?],
            result.cooking[&crate::cooking::Key::new("cooking/recipes/paella")?]
        ),
        (2, 8)
    );
    let rebuilt: Initial = serde_json::from_value(serde_json::to_value(&initial)?)?;
    assert_eq!(
        serde_json::to_value(rebuilt.prepare()?)?,
        serde_json::to_value(&result)?
    );
    let mut bad = initial;
    bad.ex_gems.insert(
        0,
        Gem {
            level: 1,
            skill: None,
        },
    );
    assert!(bad.prepare().is_err());
    // Cross-resource references are admitted by the same typed Library as gameplay.
    let f = crate::library::tests::Fixture::new();
    f.menu()?;
    let key = Key::new("characters/lloyd")?;
    let mut entry = f.open(&[])?.catalogue::<Entry>()?.get(&key)?.clone();
    entry
        .initial
        .as_mut()
        .unwrap()
        .equipment
        .insert(Slot::Weapon, crate::items::Key::new("items/missing")?);
    f.publish("base", &key.entry_path(), serde_json::to_value(&entry)?);
    assert!(format!("{:#}", f.open(&[]).unwrap_err()).contains("items/missing"));
    entry.initial.as_mut().unwrap().equipment.clear();
    entry
        .initial
        .as_mut()
        .unwrap()
        .cooking
        .insert(crate::cooking::Key::new("cooking/recipes/missing")?, 1);
    f.publish("base", &key.entry_path(), serde_json::to_value(&entry)?);
    assert!(format!("{:#}", f.open(&[]).unwrap_err()).contains("cooking/recipes/missing"));
    let other = crate::titles::Key::new("titles/other/default")?;
    f.publish(
        "base",
        "characters/other/character.jsonc",
        serde_json::json!({"name":"Other"}),
    );
    f.publish(
        "base",
        &other.entry_path(),
        serde_json::json!({"character":"characters/other"}),
    );
    let initial = entry.initial.as_mut().unwrap();
    initial.cooking.clear();
    initial.titles.insert(other.clone());
    f.publish("base", &key.entry_path(), serde_json::to_value(&entry)?);
    let error = format!("{:#}", f.open(&[]).unwrap_err());
    assert!(
        error.contains(r#"$["initial"]["titles"][0]"#) && error.contains(other.as_str()),
        "{error}"
    );
    Ok(())
}

#[test]
fn level_numbers_are_explicit_and_optional_full_names_are_isolated() -> Result<()> {
    use crate::{diagnostics::Diagnostics, library::tests::Fixture};
    let f = Fixture::new();
    f.menu()?;
    let lloyd = Key::new("characters/lloyd")?;
    let mut base = f.open(&[])?.catalogue::<Entry>()?.get(&lloyd)?.clone();
    base.name = "Name1".into();
    f.publish("base", &lloyd.entry_path(), serde_json::to_value(&base)?);
    for id in 2..=10 {
        let owner = Key::new(format!("characters/character-{id}"))?;
        let mut row = base.clone();
        row.name = format!("Name{id}");
        if id == 10 {
            row.initial = None;
        } else {
            let costume = crate::costumes::Key::new(format!("costumes/character-{id}"))?;
            let title = crate::titles::Key::new(format!("titles/character-{id}"))?;
            f.publish(
                "base",
                &costume.entry_path(),
                serde_json::json!({"character":owner}),
            );
            f.publish(
                "base",
                &title.entry_path(),
                serde_json::json!({"character":owner}),
            );
            row.initial.as_mut().unwrap().costume = costume;
            row.initial.as_mut().unwrap().title = title;
        }
        f.publish("base", &owner.entry_path(), serde_json::to_value(row)?);
    }
    let mut rules = f
        .open(&[])?
        .document::<crate::session::PartyRules>(crate::session::PARTY_RULES)?
        .clone();
    rules.experience = vec![0, 0, 107, 291];
    f.publish(
        "base",
        crate::session::PARTY_RULES,
        serde_json::to_value(&rules)?,
    );
    let files = f.files(Diagnostics::new(true))?;
    assert_eq!(
        files
            .document::<crate::session::PartyRules>(crate::session::PARTY_RULES)?
            .experience,
        vec![0, 0, 107, 291]
    );
    let text = crate::session::GameText::load(&files)?;
    assert_eq!(
        text.characters[&Key::new("characters/character-10")?],
        "Name10"
    );
    let full = full_names(&files)?.unwrap();
    let mut playable_names = BTreeMap::from([(lloyd.clone(), "{name}".to_owned())]);
    for id in 2..=9 {
        playable_names.insert(
            Key::new(format!("characters/character-{id}"))?,
            "{name}".into(),
        );
    }
    assert_eq!(full, playable_names);
    base.full_name = false.into();
    f.publish("base", &lloyd.entry_path(), serde_json::to_value(base)?);
    assert!(full_names(&f.files(Diagnostics::new(false))?)?.is_none());
    assert!(full_names(&f.files(Diagnostics::new(true))?).is_err());
    assert_eq!(
        crate::session::GameText::load(&f.files(Diagnostics::new(false))?)?.characters[&lloyd],
        "Name1"
    );
    rules.experience = vec![0, 291, 107];
    f.publish(
        "base",
        crate::session::PARTY_RULES,
        serde_json::to_value(rules)?,
    );
    assert!(crate::session::SessionData::load(&f.files(Diagnostics::new(false))?).is_err());
    Ok(())
}
