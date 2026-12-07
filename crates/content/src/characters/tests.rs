use super::*;
use crate::{
    diagnostics::Diagnostics,
    library::tests::Fixture,
    session::{GameText, PARTY_RULES, PartyRules},
};
use serde_json::json;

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
    crate::observe!("out-of-range growth gains";
        Gain::Fixed(1.5).prepare(Statistic::Hp, 0).is_err();
        Gain::Fixed(0.15).prepare(Statistic::Strength, 0).is_err();
        Gain::Range([0., 25.6]).prepare(Statistic::Strength, 0).is_err();
    );
    Ok(())
}

#[test]
fn named_initial_state_preserves_nondefault_values_and_sparse_slots() -> Result<()> {
    let initial: Initial = serde_json::from_value(json!({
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
    let equip = |key| crate::items::Key::new(key).map(Some);
    let skill = |key| crate::arte::document::Key::new(key).map(Some);
    let gem = crate::ex_skills::Key::new("ex-skills/strong")?;
    let recipe = |key| crate::cooking::Key::new(key).map(|key| result.initial.cooking[&key]);
    crate::observe!("initial character";
        result.base_stats => [250, 30, 441, 0, 0, 0, 705];
        result.initial.equipment() => [equip("items/blade")?,None,None,None,equip("items/ring")?,None];
        result.initial.shortcuts() => [None,skill("battle/artes/demon-fang")?,None,skill("battle/artes/sonic-thrust")?];
        result.initial.gem_slots().map(|g| g.map_or(0, |g| g.level)) => [1,0,0,3];
        result.initial.gem_slots().map(|g| g.and_then(|g| g.skill.clone())) => [Some(gem),None,None,None];
        recipe("cooking/recipes/sandwich")? => 2;
        recipe("cooking/recipes/paella")? => 8;
    );
    let rebuilt: Initial = serde_json::from_value(serde_json::to_value(&initial)?)?;
    crate::check::same_value(rebuilt.prepare()?, &result)?;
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
    let f = Fixture::new();
    f.menu()?;
    let key = Key::new("characters/lloyd")?;
    let mut entry = f.row(&key)?;
    let reject = |row: &Entry, fragments: &[&str]| {
        f.replace(&key, row);
        f.rejects(&[], fragments);
    };
    let weapon = crate::items::Key::new("items/missing")?;
    entry
        .initial
        .as_mut()
        .unwrap()
        .equipment
        .insert(Slot::Weapon, weapon);
    reject(&entry, &["items/missing"]);
    let state = entry.initial.as_mut().unwrap();
    state.equipment.clear();
    state
        .cooking
        .insert(crate::cooking::Key::new("cooking/recipes/missing")?, 1);
    reject(&entry, &["cooking/recipes/missing"]);
    let other = crate::titles::Key::new("titles/other/default")?;
    crate::check::install! { f, "base";
        "characters/other/character.jsonc" => json {"name":"Other"};
        other.entry_path() => json {"character":"characters/other"};
    }
    let state = entry.initial.as_mut().unwrap();
    state.cooking.clear();
    state.titles.insert(other.clone());
    reject(&entry, &[r#"$["initial"]["titles"][0]"#, other.as_str()]);
    Ok(())
}

#[test]
fn level_numbers_are_explicit_and_optional_full_names_are_isolated() -> Result<()> {
    let f = Fixture::new();
    f.menu()?;
    let lloyd = Key::new("characters/lloyd")?;
    let mut base = f.row(&lloyd)?;
    base.name = "Name1".into();
    f.replace(&lloyd, &base);
    let mut playable_names = BTreeMap::from([(lloyd.clone(), "{name}".to_owned())]);
    for id in 2..=10 {
        let owner = Key::new(format!("characters/character-{id}"))?;
        let mut row = base.clone();
        row.name = format!("Name{id}");
        if id == 10 {
            row.initial = None;
        } else {
            let costume = crate::costumes::Key::new(format!("costumes/character-{id}"))?;
            let title = crate::titles::Key::new(format!("titles/character-{id}"))?;
            for path in [costume.entry_path(), title.entry_path()] {
                f.base(&path, json!({"character":owner}));
            }

            row.initial.as_mut().unwrap().costume = costume;
            row.initial.as_mut().unwrap().title = title;
        }
        f.replace(&owner, &row);
    }
    let mut rules = f.open(&[])?.document::<PartyRules>(PARTY_RULES)?.clone();
    rules.experience = vec![0, 0, 107, 291];
    f.base(PARTY_RULES, &rules);
    let files = f.files(Diagnostics::new(true))?;
    let text = GameText::load(&files)?;
    let guest = Key::new("characters/character-10")?;
    for id in 2..=9 {
        playable_names.insert(
            Key::new(format!("characters/character-{id}"))?,
            "{name}".into(),
        );
    }
    crate::observe!("playable and guest names";
        files.document::<PartyRules>(PARTY_RULES)?.experience => vec![0,0,107,291];
        text.characters[&guest] => "Name10";
        full_names(&files)?.unwrap() => playable_names;
    );
    base.full_name = false.into();
    f.replace(&lloyd, &base);
    let relaxed = f.files(Diagnostics::new(false))?;
    assert!(full_names(&relaxed)?.is_none());
    assert!(full_names(&f.files(Diagnostics::new(true))?).is_err());
    assert_eq!(GameText::load(&relaxed)?.characters[&lloyd], "Name1");
    Ok(())
}
