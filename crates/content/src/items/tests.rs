use super::*;
use crate::library::tests::Fixture;
use serde_json::json;

fn key(name: &str) -> Key {
    Key::new(format!("items/{name}")).unwrap()
}
fn description(name: &str) -> DescriptionKey {
    DescriptionKey::new(format!("equipment-descriptions/{name}")).unwrap()
}
fn document() -> Fixture {
    let f = Fixture::new();
    for name in ["lloyd", "kratos"] {
        f.publish(
            "base",
            &format!("characters/{name}/character.jsonc"),
            json!({"name":name}),
        );
    }
    for (name, row) in [
        ("no-item", json!({"category":"unclassified"})),
        (
            "apple-gel",
            json!({"category":"gel", "field_usable":true,
            "field_use":{"kind":"recover","hp":30}, "transforms_to":key("key"),
            "text":{"name":"Apple Gel","details":"Restores 30% HP."}}),
        ),
        (
            "blade",
            json!({"category":"dual_blades","characters":["characters/lloyd","characters/kratos"],
            "stats":{"slash":12,"accuracy":-3},"properties":{"attack_element":"fire"}}),
        ),
        (
            "key",
            json!({"category":"key_item","battle_usable":true,"characters":"all"}),
        ),
    ] {
        f.publish("base", &key(name).entry_path(), row);
    }
    f
}
fn prepared(f: &Fixture) -> Result<Prepared> {
    load(&f.files(Diagnostics::new(false))?)
}
fn row(f: &Fixture, name: &str) -> Result<Entry> {
    Ok(f.open(&[])?.catalogue::<Entry>()?.get(&key(name))?.clone())
}
fn publish(f: &Fixture, name: &str, entry: &Entry) -> Result<()> {
    f.publish(
        "base",
        &key(name).entry_path(),
        serde_json::to_value(entry)?,
    );
    Ok(())
}

#[test]
fn named_items_bind_independent_rules_and_shared_captions() -> Result<()> {
    let f = document();
    let prepared = prepared(&f)?;
    assert_eq!(prepared.inventory[&key("apple-gel")].stack_limit, 20);
    assert_eq!(prepared.inventory[&key("key")].stack_limit, 1);
    assert_eq!(
        prepared.inventory[&key("blade")].equipment_kind,
        Some(symphonia_constants::EquipmentClass::Weapon)
    );
    let allowed = &prepared.inventory[&key("blade")].allowed_characters;
    assert!(allowed.contains(&crate::characters::Key::new("characters/lloyd")?));
    assert!(allowed.contains(&crate::characters::Key::new("characters/kratos")?));
    assert!(matches!(
        prepared.inventory[&key("key")].allowed_characters,
        Characters::Group(CharacterGroup::All)
    ));
    assert_eq!(
        prepared.menu[&key("blade")].equipment_stats,
        [12, 0, 0, 0, -3, 0, 0]
    );
    assert!(
        prepared.menu[&key("apple-gel")].field_usable
            && !prepared.menu[&key("apple-gel")].battle_usable
    );
    assert!(prepared.menu[&key("key")].battle_usable && !prepared.menu[&key("key")].field_usable);
    assert_eq!(
        prepared.menu[&key("apple-gel")].transforms_to.as_ref(),
        Some(&key("key"))
    );
    let strict = Diagnostics::new(true);
    assert_eq!(
        prepared.entries.names(&strict)?[&key("apple-gel")],
        "Apple Gel"
    );
    assert_eq!(
        prepared.entries.captions(&strict)?[&key("apple-gel")]
            .as_ref()
            .unwrap()
            .description,
        menu_data::MenuText::default()
    );
    let mut blade = row(&f, "blade")?;
    blade.category = Category::try_from("unclassified".to_owned())?;
    blade.stack_limit = Some(7);
    publish(&f, "blade", &blade)?;
    let mut apple = row(&f, "apple-gel")?;
    apple.field_usable = false;
    publish(&f, "apple-gel", &apple)?;
    let modified = self::prepared(&f)?;
    assert!(modified.menu[&key("apple-gel")].field_use.is_none());
    assert_eq!(modified.inventory[&key("blade")].equipment_kind, None);
    assert!(
        modified.inventory[&key("blade")]
            .allowed_characters
            .contains(&crate::characters::Key::new("characters/lloyd")?)
    );
    assert_eq!(modified.inventory[&key("blade")].stack_limit, 7);
    Ok(())
}

#[test]
fn named_item_actions_use_stat_points_and_named_encounter_auras() -> Result<()> {
    for (authored, expected) in [
        (
            json!({"kind":"herb","stat":"strength","amount":1.5}),
            ItemUse::Herb {
                stat: 2,
                amount: 15,
                percent: false,
            },
        ),
        (
            json!({"kind":"herb","stat":"max_hp","amount":5}),
            ItemUse::Herb {
                stat: 0,
                amount: 5,
                percent: false,
            },
        ),
        (
            json!({"kind":"herb","stat":"max_tp","amount":5,"percent":true}),
            ItemUse::Herb {
                stat: 1,
                amount: 5,
                percent: true,
            },
        ),
        (
            json!({"kind":"encounter_rate","aura":"holy"}),
            ItemUse::EncounterRate { rate: 1 },
        ),
        (
            json!({"kind":"encounter_rate","aura":"dark"}),
            ItemUse::EncounterRate { rate: 2 },
        ),
    ] {
        let action: Action = serde_json::from_value(authored)?;
        assert_eq!(
            serde_json::to_value(Action::try_from(expected)?)?,
            serde_json::to_value(action)?
        );
        assert_eq!(
            serde_json::to_value(ItemUse::from(action))?,
            serde_json::to_value(expected)?
        );
    }
    Ok(())
}

#[test]
fn invalid_item_rules_fail_without_discarding_other_optional_captions() -> Result<()> {
    let f = document();
    let mut apple = row(&f, "apple-gel")?;
    apple.text["description"] = false.into();
    publish(&f, "apple-gel", &apple)?;
    let prepared = prepared(&f)?;
    assert!(prepared.entries.captions(&Diagnostics::new(true)).is_err());
    let diagnostics = Diagnostics::new(false);
    assert!(prepared.entries.captions(&diagnostics)?[&key("apple-gel")].is_none());
    assert_eq!(
        prepared.entries.names(&diagnostics)?[&key("apple-gel")],
        "Apple Gel"
    );
    assert!(prepared.menu[&key("apple-gel")].field_usable);
    apple.transforms_to = Some(key("missing"));
    publish(&f, "apple-gel", &apple)?;
    assert!(f.open(&[]).is_err());
    assert!(serde_json::from_value::<Entry>(json!({"category":"not-a-category"})).is_err());
    assert!(
        serde_json::from_value::<Entry>(json!({"category":"gel","stats":{"not-a-stat":4}}))
            .is_err()
    );
    // Missing native targets are still rejected at the explicit adapter boundary.
    let f = document();
    f.publish("base", "bindings/items.jsonc", json!({"2":key("missing")}));
    assert!(f.open(&[]).is_err());
    Ok(())
}

#[test]
fn equipment_descriptions_have_named_rules_and_independent_optional_text() -> Result<()> {
    let f = document();
    f.publish(
        "base",
        &description("small-recovery").entry_path(),
        json!("Small recovery"),
    );
    f.publish(
        "base",
        &description("large-recovery").entry_path(),
        json!({"text":"Large recovery","suppresses":[description("small-recovery")]}),
    );
    let mut blade = row(&f, "blade")?;
    blade.properties.descriptions = vec![description("large-recovery")];
    publish(&f, "blade", &blade)?;
    let prepared = prepared(&f)?;
    prepared.status.validate(&prepared.menu)?;
    assert_eq!(
        prepared.status.equipment_effects[&description("large-recovery")].suppresses,
        [description("small-recovery")]
    );
    assert_eq!(
        prepared.description_text(&Diagnostics::new(true))?[&description("small-recovery")],
        "Small recovery"
    );
    f.publish(
        "base",
        &description("large-recovery").entry_path(),
        json!({"text":false,"suppresses":[description("small-recovery")]}),
    );
    let prepared = self::prepared(&f)?;
    prepared.status.validate(&prepared.menu)?;
    let labels = prepared.description_text(&Diagnostics::new(false))?;
    assert!(
        labels.contains_key(&description("small-recovery"))
            && !labels.contains_key(&description("large-recovery"))
    );
    assert!(prepared.description_text(&Diagnostics::new(true)).is_err());
    blade.properties.descriptions.push(description("missing"));
    publish(&f, "blade", &blade)?;
    assert!(f.open(&[]).is_err());
    for value in [
        json!({"text":"label","supresses":[]}),
        json!({"text":"label","suppresses":12}),
    ] {
        let f = document();
        f.publish("base", &description("invalid").entry_path(), value);
        assert!(self::prepared(&f).is_err());
    }
    Ok(())
}
