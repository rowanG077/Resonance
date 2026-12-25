use super::*;
use crate::diagnostics::Diagnostics;
use crate::{library::tests::Fixture, resources::Resource};
use serde_json::json;

fn character(id: u8) -> crate::characters::Key {
    crate::characters::Key::new(format!("characters/character-{id}")).unwrap()
}
fn title(id: u8) -> Key {
    Key::new(format!("titles/character-{id}/shared")).unwrap()
}
fn fixture() -> Result<Fixture> {
    let f = Fixture::new();
    for id in 1..=9 {
        f.publish(
            "base",
            &character(id).entry_path(),
            json!({"name":format!("Name{id}")}),
        );
        f.publish(
            "base",
            &title(id).entry_path(),
            json!({
                "character":character(id), "growth":{"hp":2,"strength":0.2},
                "text":{"name":"Shared","description":"A title"}
            }),
        );
    }
    f.publish(
        "base",
        "items/wooden-blade/item.jsonc",
        json!({"category":"dual_blades"}),
    );
    Ok(f)
}
fn prepared(f: &Fixture) -> Result<Prepared> {
    load(&f.files(Diagnostics::new(false))?)
}
fn row(f: &Fixture, id: u8) -> Result<Entry> {
    Ok(f.open(&[])?.catalogue::<Entry>()?.get(&title(id))?.clone())
}
fn publish(f: &Fixture, id: u8, row: &Entry) -> Result<()> {
    f.publish("base", &title(id).entry_path(), serde_json::to_value(row)?);
    Ok(())
}

#[test]
fn shared_titles_use_stat_points_without_changing_character_ids() -> Result<()> {
    let f = fixture()?;
    let prepared = prepared(&f)?;
    assert!(
        prepared
            .rules
            .values()
            .all(|r| r.growth == [2, 0, 2, 0, 0, 0, 0])
    );
    let names = prepared.entries.captions(&Diagnostics::new(true))?;
    assert_eq!(names.len(), 9);
    assert_eq!(names[&title(9)].as_ref().unwrap().name, "Shared");
    assert_eq!(prepared.rules[&title(9)].character, character(9));
    let entry = row(&f, 1)?;
    for stat in Statistic::ALL {
        for value in 0..=255u8 {
            let mut changed = entry.clone();
            changed.growth.insert(stat, f64::from(value) / stat.scale());
            assert_eq!(changed.growth()?[stat as usize], value);
        }
    }
    Ok(())
}

#[test]
fn title_costumes_resolve_modded_outfits_by_key() -> Result<()> {
    let f = fixture()?;
    let costume = crate::costumes::Key::new("costumes/character-1/mod-outfit")?;
    let mut entry = row(&f, 1)?;
    entry.costume = Some(costume.clone());
    f.publish(
        "base",
        &costume.entry_path(),
        json!({"character":character(1)}),
    );
    f.publish(
        "base",
        crate::costumes::Entry::BINDINGS,
        json!({character(1).as_str(): {"255": costume}}),
    );
    publish(&f, 1, &entry)?;
    assert_eq!(prepared(&f)?.rules[&title(1)].costume, Some(costume));
    Ok(())
}

#[test]
fn named_awards_preserve_order_recipients_slots_and_item_alternatives() -> Result<()> {
    let f = fixture()?;
    let rules: menu_data::TitleAwardRules = serde_json::from_value(json!({
        "levels":[{"character":character(9),"title":title(9),"minimum":40},{"character":character(1),"title":title(1),"minimum":20}],
        "combos":[{"character":character(2),"title":title(2),"minimum":30}],
        "equipment":[{"character":character(6),"title":title(6),"check_leader":true,"requirements":[{"slots":["accessory1","accessory2"],"items":["items/wooden-blade"]}]}]
    }))?;
    for (id, order, condition) in [
        (9, 0, Condition::Level { minimum: 40 }),
        (1, 1, Condition::Level { minimum: 20 }),
        (2, 0, Condition::Combo { minimum: 30 }),
        (
            6,
            0,
            Condition::Equipment {
                check_leader: true,
                requirements: rules.equipment[0].requirements.clone(),
            },
        ),
    ] {
        let mut entry = row(&f, id)?;
        entry
            .awards
            .insert("award".into(), Award { order, condition });
        publish(&f, id, &entry)?;
    }
    assert_eq!(
        serde_json::to_value(prepared(&f)?.awards)?,
        serde_json::to_value(rules)?
    );
    let entry = row(&f, 6)?;
    let encoded = serde_json::to_value(&entry)?;
    assert_eq!(encoded["character"], json!(character(6)));
    assert_eq!(
        encoded["awards"]["award"]["requirements"][0]["slots"],
        json!(["accessory1", "accessory2"])
    );
    let mut typo = encoded;
    typo["awards"]["award"]["minimun"] = 1.into();
    f.publish("base", &title(6).entry_path(), typo);
    assert!(
        f.open(&[]).is_err(),
        "typed admission must keep award records closed"
    );
    let mut invalid = entry;
    let Condition::Equipment { requirements, .. } =
        &mut invalid.awards.get_mut("award").unwrap().condition
    else {
        unreachable!()
    };
    requirements[0].items[0] = crate::items::Key::new("items/missing")?;
    publish(&f, 6, &invalid)?;
    assert!(f.open(&[]).is_err());
    Ok(())
}

#[test]
fn bad_captions_are_optional_but_invalid_rules_and_references_are_errors() -> Result<()> {
    let f = fixture()?;
    for id in 1..=9 {
        let mut entry = row(&f, id)?;
        entry.text["description"] = false.into();
        publish(&f, id, &entry)?;
    }
    let prepared = prepared(&f)?;
    let diagnostics = Diagnostics::new(false);
    assert!(
        prepared
            .entries
            .captions(&diagnostics)?
            .values()
            .all(Option::is_none)
    );
    assert!(diagnostics.has_errors());
    assert!(prepared.entries.captions(&Diagnostics::new(true)).is_err());
    assert_eq!(
        prepared.entries.names(&Diagnostics::new(true))?[&title(1)],
        "Shared"
    );
    let mut entry = row(&f, 1)?;
    for value in [-1., 0.05, 25.6, f64::NAN] {
        entry.growth.insert(Statistic::Strength, value);
        assert!(entry.validate().is_err());
    }
    entry.growth.clear();
    entry.costume = Some(crate::costumes::Key::new("costumes/unknown")?);
    publish(&f, 1, &entry)?;
    assert!(f.open(&[]).is_err());
    // A binding to a removed title cannot survive admission.
    let f = fixture()?;
    f.publish(
        "base",
        "bindings/titles.jsonc",
        json!({character(1).as_str():{"1":"titles/missing"}}),
    );
    assert!(f.open(&[]).is_err());
    // Both targets exist, but a character cannot be awarded another owner's title.
    f.publish(
        "base",
        "bindings/titles.jsonc",
        json!({character(1).as_str():{"1":title(2)}}),
    );
    let error = format!("{:#}", f.open(&[]).unwrap_err());
    assert!(
        error.contains(r#"bindings/titles.jsonc$["characters/character-1"]["1"]"#)
            && error.contains(&title(2).entry_path()),
        "{error}"
    );
    Ok(())
}
