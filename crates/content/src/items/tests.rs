use super::*;
use crate::library::tests::Fixture;
use crate::menu::Captioned;
use serde_json::json;

fn key(name: &str) -> Key {
    Key::new(format!("items/{name}")).unwrap()
}
fn description(name: &str) -> DescriptionKey {
    DescriptionKey::new(format!("equipment-descriptions/{name}")).unwrap()
}
fn document() -> Fixture {
    let f = Fixture::new();
    crate::check::install! { f, "base";
        "characters/lloyd/character.jsonc" => json {"name":"lloyd"};
        "characters/kratos/character.jsonc" => json {"name":"kratos"};
        key("no-item").entry_path() => json {"category":"unclassified"};
        key("apple-gel").entry_path() => json {
            "category":"gel","field_usable":true,
            "field_use":{"kind":"recover","hp":30},"transforms_to":key("key"),
            "text":{"name":"Apple Gel","details":"Restores 30% HP."}
        };
        key("blade").entry_path() => json {
            "category":"dual_blades","characters":["characters/lloyd","characters/kratos"],
            "stats":{"slash":12,"accuracy":-3},"properties":{"attack_element":"fire"}
        };
        key("key").entry_path() => json {"category":"key_item","battle_usable":true,"characters":"all"};
    }
    f
}
fn prepared(f: &Fixture) -> Result<menu_data::MenuItems> {
    Ok(f.open(&[])?.catalogue::<Entry>()?.clone())
}
crate::scenarios! {
    named_items_bind_independent_rules_and_shared_captions(f = document()) {
        {
            let item = key("key");
            let gel = key("apple-gel");
            let sword = key("blade");
            let strict = Diagnostics::new(true);
            let library = f.open(&[])?;
            let stock = library.catalogue::<Entry>()?;
            let weapon = &stock[&sword];
            let lloyd = crate::characters::Key::new("characters/lloyd")?;
            let kratos = crate::characters::Key::new("characters/kratos")?;
            stock.validate_captions(&library, &strict)?;
        } => [
            stock[&gel].stack_limit() => 20,
            stock[&item].stack_limit() => 1,
            weapon.equipment_kind() => Some(symphonia_constants::EquipmentClass::Weapon),
            weapon.characters.contains(&lloyd),
            weapon.characters.contains(&kratos),
            matches!(stock[&item].characters, Characters::Group(CharacterGroup::All)),
            weapon.stats.slash => 12,
            weapon.stats.accuracy => -3,
            weapon.stats.thrust => 0,
            serde_json::to_value(weapon.stats)? => json!({"slash":12,"accuracy":-3}),
            stock[&gel].field_usable,
            !stock[&gel].battle_usable,
            stock[&item].battle_usable,
            !stock[&item].field_usable,
            stock[&gel].transforms_to.as_ref() => Some(&item),
            stock.get(&gel)?.display_name() => Some("Apple Gel"),
            stock[&gel].text.as_ref().unwrap().description => menu_data::MenuText::default()
        ];
        {
            let mut blade = f.row(&sword)?;
            blade.category = Category::try_from("unclassified".to_owned())?;
            blade.stack_limit = Some(7);
            f.replace(&sword, &blade);
            let mut apple = f.row(&gel)?;
            apple.field_usable = false;
            f.replace(&gel, &apple);
            let modified = prepared(f)?;
            let weapon = &modified[&sword];
        } => [
            modified[&gel].field_action().is_none(),
            weapon.equipment_kind() => None,
            weapon.characters.contains(&lloyd),
            weapon.stack_limit() => 7
        ];
    }
}

#[test]
fn named_item_actions_use_stat_points_and_named_encounter_auras() -> Result<()> {
    for (authored, expected) in [
        (
            json!({"kind":"herb","stat":"strength","amount":1.5}),
            (2, 15, false),
        ),
        (
            json!({"kind":"herb","stat":"max_hp","amount":5.0}),
            (0, 5, false),
        ),
        (
            json!({"kind":"herb","stat":"max_tp","amount":5.0,"percent":true}),
            (1, 5, true),
        ),
    ] {
        let action: Action = serde_json::from_value(authored.clone())?;
        let Action::Herb {
            stat,
            amount,
            percent,
        } = action
        else {
            unreachable!()
        };
        crate::observe!(
            (stat as usize, stat.units(amount,percent), percent) => expected,
            serde_json::to_value(action)? => authored,
        );
    }
    for (name, rate) in [("holy", 1), ("dark", 2)] {
        let authored = json!({"kind":"encounter_rate","aura":name});
        let action: Action = serde_json::from_value(authored.clone())?;
        let Action::EncounterRate { aura } = action else {
            unreachable!()
        };
        crate::observe!(aura as u8 => rate, serde_json::to_value(action)? => authored);
    }
    Ok(())
}

crate::scenarios! {
    setup { let f = document(); }

    shared_icons_must_reach_an_image {
        f.base("items/pear/item.jsonc", json!({"category":"gel","icon":"items/apple-gel"}));
        f.rejects(&[], &["items/apple-gel has no icon"]);
        for target in ["items/apple-gel", "items/pear"] {
            f.base("items/apple-gel/item.jsonc", json!({"category":"gel","icon":target}));
            f.rejects(&[], &["cyclic item icon reference"]);
        }
        f.base("items/apple-gel/item.jsonc", json!({
            "category":"gel","icon":{"image":"ui/gel.ktx2","size":[8,8],"rect":[0,0,8,8]}
        }));
        f.overlay("copy", r#"
            let mut item = library.items["items/blade"];
            item.icon = library.items["items/pear"].icon;
            library.items["items/blade"] = item;
        "#);
        let library = f.open(&["copy"])?;
        let items = library.catalogue::<Entry>()?;
    } => [items[&key("blade")].resolved_icon(items)?.unwrap().image.as_str() => "ui/gel.ktx2"];

    invalid_item_rules_fail_without_discarding_other_optional_captions {
        let mut apple = f.row(&key("apple-gel"))?;
        apple.text = serde_json::from_value(json!({"name":"Apple Gel","description":false}))?;
        f.replace(&key("apple-gel"), &apple);
        let library = f.open(&[])?;
        let prepared = library.catalogue::<Entry>()?;
        assert!(prepared.validate_captions(&library, &Diagnostics::new(true)).is_err());
        let diagnostics = Diagnostics::new(false);
        prepared.validate_captions(&library, &diagnostics)?;
        crate::observe!("apple gel menu entry";
            diagnostics.has_errors();
            prepared[&key("apple-gel")].text.as_ref().is_none();
            prepared.get(&key("apple-gel"))?.display_name() => Some("Apple Gel");
            prepared[&key("apple-gel")].field_usable;
        );
        apple.transforms_to = Some(key("missing"));
        f.replace(&key("apple-gel"), &apple);
        crate::observe!("invalid item definitions";
            f.open(&[]).is_err();
            serde_json::from_value::<Entry>(json!({"category":"not-a-category"})).is_err();
            serde_json::from_value::<Entry>(json!({"category":"gel","stats":{"not-a-stat":4}})).is_err();
        );
        // Missing native targets are still rejected at the explicit adapter boundary.
        let f = document();
        f.base("bindings/items.jsonc", json!({"2":key("missing")}));
    } => [f.open(&[]).is_err()];

    equipment_descriptions_have_named_rules_and_independent_optional_text {
        let small = description("small-recovery");
        let large = description("large-recovery");
        let label = |text| {
            f.base(
                &large.entry_path(),
                json!({"text":text,"suppresses":[small]}),
            )
        };
        f.base(&small.entry_path(), "Small recovery");
        label(json!("Large recovery"));
        let mut blade = f.row(&key("blade"))?;
        blade.properties.descriptions = vec![large.clone()];
        f.replace(&key("blade"), &blade);
        let load = || -> Result<_> {
            let library = f.open(&[])?;
            let status = library.catalogue::<Description>()?;
            status.validate(library.catalogue()?)?;
            Ok(status.clone())
        };
        let prepared = load()?;
        prepared.validate_descriptions(&Diagnostics::new(true))?;
        crate::observe!("equipment metadata and descriptions";
            prepared[&large].suppresses() => [small.clone()];
            prepared[&small].text() => "Small recovery";
        );
        label(json!(false));
        let prepared = load()?;
        prepared.validate_descriptions(&Diagnostics::new(false))?;
        assert!(prepared[&small].text().is_string() && !prepared[&large].text().is_string());
        assert!(prepared.validate_descriptions(&Diagnostics::new(true)).is_err());
        blade.properties.descriptions.push(description("missing"));
        f.replace(&key("blade"), &blade);
        assert!(f.open(&[]).is_err());
        for value in [
            json!({"text":"label","supresses":[]}),
            json!({"text":"label","suppresses":12}),
        ] {
            let f = document();
            f.base(&description("invalid").entry_path(), value);
            assert!(self::prepared(&f).is_err());
        }
    }
}
