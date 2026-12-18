use super::*;
use crate::library::tests::Fixture;

#[test]
fn named_initial_ex_bindings_and_defaults_are_explicit() -> Result<()> {
    let f = Fixture::new();
    f.menu()?;
    let owner = crate::characters::Key::new("characters/lloyd")?;
    let strong = Key::new("ex-skills/strong")?;
    let compound = Key::new("ex-skills/ex-attack")?;
    f.publish(
        "base",
        &strong.entry_path(),
        serde_json::json!({
            "tendency":"strike","text":{"name":"Strong","description":"Power"}
        }),
    );
    f.publish(
        "base",
        &compound.entry_path(),
        serde_json::json!({
            "text":{"name":"EX Attack","description":"Guard"},
            "combinations":[{"characters":[owner],"requires":[strong]}]
        }),
    );
    let mut choices = vec![strong.clone()];
    for index in 1..16 {
        let key = Key::new(format!("ex-skills/choice-{index}"))?;
        f.publish("base", &key.entry_path(), serde_json::json!({}));
        choices.push(key);
    }
    let mut character = f
        .open(&[])?
        .catalogue::<crate::characters::Entry>()?
        .get(&owner)?
        .clone();
    character.ex = Some(Character {
        levels: (1..=4)
            .map(|level| {
                (
                    level,
                    std::array::from_fn(|slot| choices[usize::from(level - 1) * 4 + slot].clone()),
                )
            })
            .collect(),
        compounds: [compound.clone()].into(),
    });
    f.publish(
        "base",
        &owner.entry_path(),
        serde_json::to_value(&character)?,
    );
    let files = f.files(Diagnostics::new(false))?;
    let data = prepare(&files, &crate::items::load(&files)?.menu)?;
    assert!(data.skills.contains_key(&strong));
    assert!(data.characters[&owner].compounds.contains_key(&compound));
    assert!(!data.skills.contains_key(&Key::new("ex-skills/missing")?));
    assert!(
        !data
            .characters
            .contains_key(&crate::characters::Key::new("characters/colette")?)
    );
    f.publish(
        "base",
        "bindings/compound-ex-skills.jsonc",
        serde_json::json!({owner.as_str():{"0":compound}}),
    );
    f.open(&[])?;
    f.publish(
        "mod",
        "bindings/compound-ex-skills.jsonc",
        serde_json::json!({owner.as_str():{"0":strong}}),
    );
    assert!(f.open(&["mod"]).is_err());
    let strong = files.catalogue::<Skill>()?.get(&strong)?;
    assert!(strong.stat_bonuses.is_empty());
    assert_eq!(strong.activation, runtime::ExActivation::Constant);
    let json = serde_json::to_value(strong)?;
    assert!(
        json.get("activation").is_none()
            && json.get("stat_bonuses").is_none()
            && json.get("combinations").is_none()
    );
    Ok(())
}
