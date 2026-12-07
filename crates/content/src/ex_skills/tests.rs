use super::*;
use crate::library::tests::Fixture;
use serde_json::json;

#[test]
fn named_initial_ex_bindings_and_defaults_are_explicit() -> Result<()> {
    let f = Fixture::new();
    f.menu()?;
    let owner = crate::characters::Key::new("characters/lloyd")?;
    let strong = Key::new("ex-skills/strong")?;
    let compound = Key::new("ex-skills/ex-attack")?;
    crate::check::install! { f, "base";
        strong.entry_path() => json {"tendency":"strike","text":{"name":"Strong","description":"Power"}};
        compound.entry_path() => json {
            "text":{"name":"EX Attack","description":"Guard"},
            "combinations":[{"characters":[owner],"requires":[strong]}]
        };
    }
    let mut choices = vec![strong.clone()];
    for index in 1..16 {
        let key = Key::new(format!("ex-skills/choice-{index}"))?;
        f.base(&key.entry_path(), json!({}));
        choices.push(key);
    }
    let mut character = f.row(&owner)?;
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
    f.replace(&owner, &character);
    let files = f.files(Diagnostics::new(false))?;
    let data = prepare(&files, &crate::items::load(&files)?.menu)?;
    crate::observe!("skill ownership";
        data.skills.contains_key(&strong);
        data.characters[&owner].compounds.contains_key(&compound);
        !data.skills.contains_key(&Key::new("ex-skills/missing")?);
        !data.characters.contains_key(&crate::characters::Key::new("characters/colette")?);
    );
    let bindings = "bindings/compound-ex-skills.jsonc";
    f.base(bindings, json!({owner.as_str():{"0":compound}}));
    f.open(&[])?;
    f.publish("mod", bindings, json!({owner.as_str():{"0":strong}}));
    assert!(f.open(&["mod"]).is_err());
    let strong = files.catalogue::<Skill>()?.get(&strong)?;
    assert!(strong.stat_bonuses.is_empty());
    assert_eq!(strong.activation, runtime::ExActivation::Constant);
    let json = serde_json::to_value(strong)?;
    for key in ["activation", "stat_bonuses", "combinations"] {
        assert!(json.get(key).is_none(), "unexpected {key}");
    }
    Ok(())
}
