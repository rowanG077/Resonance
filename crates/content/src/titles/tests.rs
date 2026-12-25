use super::*;
use crate::diagnostics::Diagnostics;
use crate::library::tests::Fixture;
use crate::menu::Captioned;
use serde_json::json;

fn character(id: u8) -> crate::characters::Key {
    crate::characters::Key::new(format!("characters/character-{id}")).unwrap()
}
fn title(id: u8) -> Key {
    Key::new(format!("titles/character-{id}/shared")).unwrap()
}
fn fixture() -> Fixture {
    let f = Fixture::new();
    for id in 1..=9 {
        crate::check::install! { f, "base";
            character(id).entry_path() => json {"name":format!("Name{id}")};
            title(id).entry_path() => json {
                "character":character(id), "growth":{"hp":2,"strength":0.2},
                "text":{"name":"Shared","description":"A title"}
            };
        }
    }
    f.base(
        "items/wooden-blade/item.jsonc",
        json!({"category":"dual_blades"}),
    );
    f
}
fn prepared(f: &Fixture) -> Result<crate::resources::Catalogue<Entry>> {
    Ok(f.open(&[])?.catalogue::<Entry>()?.clone())
}
crate::scenarios! {
    setup { let f = fixture(); }

    shared_titles_use_stat_points_without_changing_character_ids {
        let library = f.open(&[])?;
        let prepared = library.catalogue::<Entry>()?;
        assert!(
            prepared
                .values()
                .all(|r| r.growth == [2, 0, 2, 0, 0, 0, 0])
        );
        prepared.validate_captions(&library, &Diagnostics::new(true))?;
        assert_eq!(prepared.len(), 9);
        assert_eq!(prepared[&title(9)].text.as_ref().unwrap().name, "Shared");
        assert_eq!(prepared[&title(9)].character, character(9));
        let entry = f.row(&title(1))?;
        for stat in Statistic::ALL {
            for value in 0..=255u8 {
                let mut changed = serde_json::to_value(&entry)?;
                changed["growth"][serde_json::to_value(stat)?.as_str().unwrap()] =
                    json!(f64::from(value) / stat.scale());
                let title: Entry = serde_json::from_value(changed)?;
                assert_eq!(title.growth[stat as usize], value);
                assert_eq!(serde_json::from_value::<Entry>(serde_json::to_value(&title)?)?.growth, title.growth);
            }
        }
    }

    title_costumes_resolve_modded_outfits_by_key {
        let costume = crate::costumes::Key::new("costumes/character-1/mod-outfit")?;
        let mut entry = f.row(&title(1))?;
        entry.costume = Some(costume.clone());
        crate::check::install! { f, "base";
            costume.entry_path() => json {"character":character(1)};
            crate::costumes::Entry::BINDINGS => json {character(1).as_str(): {"255": costume}};
        }
        f.replace(&title(1), &entry);
    } => [prepared(&f)?[&title(1)].costume => Some(costume)];

    named_awards_preserve_order_recipients_slots_and_item_alternatives {
        let requirements =
            json!([{"slots":["accessory1", "accessory2"], "items":["items/wooden-blade"]}]);
        for (id, order, condition) in [
            (9, 0, Condition::Level { minimum: 40 }),
            (1, 1, Condition::Level { minimum: 20 }),
            (2, 0, Condition::Combo { minimum: 30 }),
            (
                6,
                0,
                Condition::Equipment {
                    check_leader: true,
                    requirements: serde_json::from_value(requirements.clone())?,
                },
            ),
        ] {
            let mut entry = f.row(&title(id))?;
            entry
                .awards
                .insert("award".into(), Award { order, condition });
            f.replace(&title(id), &entry);
        }
        assert_eq!(
            serde_json::to_value(awards(&prepared(&f)?))?,
            json!([
                {"character": character(9), "title": title(9), "priority": null, "award": {"order": 0, "kind": "level", "minimum": 40}},
                {"character": character(1), "title": title(1), "priority": null, "award": {"order": 1, "kind": "level", "minimum": 20}},
                {"character": character(2), "title": title(2), "priority": null, "award": {"order": 0, "kind": "combo", "minimum": 30}},
                {"character": character(6), "title": title(6), "priority": null, "award": {"order": 0, "kind": "equipment", "check_leader": true, "requirements": requirements}}
            ])
        );
        let entry = f.row(&title(6))?;
        let encoded = serde_json::to_value(&entry)?;
        crate::observe!("title ownership and awards";
            encoded["character"] => json!(character(6));
            encoded["awards"]["award"]["requirements"][0]["slots"] => json!(["accessory1", "accessory2"]);
        );
        let mut typo = encoded;
        typo["awards"]["award"]["minimun"] = 1.into();
        f.base(&title(6).entry_path(), typo);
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
        f.replace(&title(6), &invalid);
    } => [f.open(&[]).is_err()];

    bad_captions_are_optional_but_invalid_rules_and_references_are_errors {
        for id in 1..=9 {
            let mut entry = f.row(&title(id))?;
            entry.text = serde_json::from_value(json!({"name":"Shared","description":false}))?;
            f.replace(&title(id), &entry);
        }
        let library = f.open(&[])?;
        let prepared = library.catalogue::<Entry>()?;
        let diagnostics = Diagnostics::new(false);
        prepared.validate_captions(&library, &diagnostics)?;
        crate::observe!("admitted title names and captions";
            prepared.values().all(|title| title.text.as_ref().is_none());
            diagnostics.has_errors();
            prepared.validate_captions(&library, &Diagnostics::new(true)).is_err();
            prepared.get(&title(1))?.display_name() => Some("Shared");
        );
        let mut entry = f.row(&title(1))?;
        for value in [-1., 0.05, 25.6, f64::NAN] {
            let mut invalid = serde_json::to_value(&entry)?;
            invalid["growth"]["strength"] = json!(value);
            assert!(serde_json::from_value::<Entry>(invalid).is_err());
        }
        entry.growth = [0; 7];
        entry.costume = Some(crate::costumes::Key::new("costumes/unknown")?);
        f.replace(&title(1), &entry);
        assert!(f.open(&[]).is_err());
        // A binding to a removed title cannot survive admission.
        let f = fixture();
        let bindings = |owner: Key| {
            f.base(
                "bindings/titles.jsonc",
                json!({character(1).as_str():{"1":owner}}),
            )
        };
        bindings(Key::new("titles/missing")?);
        assert!(f.open(&[]).is_err());
        // An owner cannot be awarded another character's title, even when both exist.
        bindings(title(2));
        f.rejects(
            &[],
            &[
                r#"bindings/titles.jsonc$["characters/character-1"]["1"]"#,
                &title(2).entry_path(),
            ],
        );
    }
}
