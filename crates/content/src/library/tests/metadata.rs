//! Retained ownership/layer regressions, expressed through actual resource files.
use super::*;
use crate::{items, resources::NativeBindings};
use serde_json::{Value, json};

fn item(f: &Fixture, layer: &str, name: &str, price: u32, text: Value) {
    f.publish(
        layer,
        &format!("items/{name}/item.jsonc"),
        json!({"category":"gel", "price":price,"text":text}),
    );
}
fn patch(f: &Fixture, layer: &str, path: &str, source: &str) {
    f.write(&format!("{layer}/{path}"), source.as_bytes());
}

#[test]
fn empty_collections_open_with_captured_and_validated_bindings() -> Result<()> {
    let f = Fixture::new();
    f.publish("base", "bindings/items.jsonc", json!({}));
    let library = f.open(&[])?;
    let mut snapshot = library.snapshot();
    assert_eq!(library.catalogue::<items::Entry>()?.len(), 0);
    assert!(
        snapshot
            .document::<NativeBindings<items::Entry>>("bindings/items.jsonc")?
            .is_empty()
    );
    for bytes in [
        b"invalid JSON".as_slice(),
        br#"{"unexpected":true}"#,
        b"{ /* missing member */ , }",
    ] {
        f.write("base/bindings/items.jsonc", bytes);
        assert!(f.open(&[]).is_err());
        assert!(
            snapshot
                .document::<NativeBindings<items::Entry>>("bindings/items.jsonc")?
                .is_empty()
        );
    }
    f.write("base/bindings/items.jsonc", b"{}");
    f.write(
        "base/ui/boot/sequence.jsonc",
        b"[ /* missing element */ , ]",
    );
    assert!(f.open(&[]).is_err());
    f.write(
        "base/ui/boot/sequence.jsonc",
        b"[{\"image\":\"logo.ktx2\",\"size\":[4,4,],\"fade_out_at\":180,}, // end\r]",
    );
    assert_eq!(
        f.open(&[])?
            .document::<crate::startup::boot::Sequence>(crate::startup::BOOT)?
            .0
            .len(),
        1
    );
    Ok(())
}

#[test]
fn named_scenery_tracks_are_editable_in_animation_patches() -> Result<()> {
    use crate::field::document::script::{Animation, ScenerySection};
    let f = Fixture::new();
    f.publish(
        "base",
        "animations/water/animation.jsonc",
        json!({"scenery": {"main": {"motion": "animations/water/calm.glb"}}}),
    );
    patch(
        &f,
        "mod",
        "animations/water/animation.patch.sym",
        r#"
        script assets; use assets::Animation;
        pub fn patch(original: Animation) -> Animation {
            let mut bank = original;
            bank.scenery["main"].motion = "animations/water/ripples.glb";
            return bank;
        }
    "#,
    );
    let library = f.open(&["mod"])?;
    let bank = &library.catalogue::<Animation>()?.entry(0)?.1;
    assert_eq!(
        bank.scenery[&ScenerySection::Main].motion,
        "animations/water/ripples.glb"
    );
    Ok(())
}

#[test]
fn independent_item_rules_text_and_additions_resolve_once_at_startup() -> Result<()> {
    let f = Fixture::new();
    item(&f, "base", "apple-gel", 100, json!({"name":"Apple Gel"}));
    patch(
        &f,
        "balance",
        "items/apple-gel/item.patch.sym",
        r#"
        script assets; use assets::Item;
        pub fn patch(original: Item) -> Item {
            let mut item = original; item.price = 250; return item;
        }
    "#,
    );
    item(
        &f,
        "translation",
        "translated-label",
        0,
        json!({"name":"Appelgel"}),
    );
    patch(
        &f,
        "translation",
        "overlay.sym",
        r#"
        script assets; use assets::Library; use std;
        pub fn patch(original: Library) -> Library {
            let mut library = original;
            library.items["items/apple-gel"].text = original.items["items/translated-label"].text;
            library.items = std::map::remove(library.items, "items/translated-label");
            return library;
        }
    "#,
    );
    item(&f, "addition", "mod-berry", 5, json!({"name":"Berry"}));
    let library = f.open(&["balance", "translation", "addition"])?;
    let key = items::Key::new("items/apple-gel")?;
    let entries = library.catalogue::<items::Entry>()?;
    assert_eq!(entries.len(), 2);
    assert_eq!(entries.get(&key)?.price, 250);
    assert_eq!(entries.get(&key)?.text["name"], "Appelgel");
    fs::remove_dir_all(f.0.path().join("translation"))?;
    fs::remove_dir_all(f.0.path().join("base"))?;
    assert_eq!(
        library.snapshot().capture_resource(&key)?.text["name"],
        "Appelgel"
    );
    Ok(())
}

#[test]
fn learning_registrations_compose_with_explicit_order_and_removal() -> Result<()> {
    let f = Fixture::new();
    f.publish(
        "base",
        "characters/hero/character.jsonc",
        json!({"name":"Hero", "growth":{}, "initial":{
            "costume":"costumes/hero", "title":"titles/hero", "stats":{"hp":1}
        }}),
    );
    for path in ["costumes/hero/costume.jsonc", "titles/hero/title.jsonc"] {
        f.publish("base", path, json!({"character":"characters/hero"}));
    }
    f.publish(
        "base",
        "battle/artes/action/action.jsonc",
        json!({
            "execution":{"kind":"martial","duration":1,"recovery":1,"events":[]}
        }),
    );
    for name in ["demon-fang", "sword-rain", "flame/blade", "frost/blade"] {
        f.publish(
            "base",
            &format!("battle/artes/{name}/arte.jsonc"),
            json!({"action":"battle/artes/action", "rules":{}}),
        );
    }
    f.publish(
        "base",
        "characters/hero/learning.jsonc",
        json!({
            "battle/artes/demon-fang": 0,
            "battle/artes/sword-rain": 1000
        }),
    );
    // Both mods use the same local name and order. The full path breaks the tie.
    for (layer, name) in [("first", "frost/blade"), ("second", "flame/blade")] {
        patch(
            &f,
            layer,
            "characters/hero/learning.patch.sym",
            &format!(
                r#"
            script assets; use assets::Learning; use std;
            pub fn patch(original: Learning) -> Learning {{
                return std::map::insert(original, "battle/artes/{name}", 5000);
            }}
        "#
            ),
        );
    }
    patch(
        &f,
        "removal",
        "characters/hero/learning.patch.sym",
        r#"
        script assets; use assets::Learning; use std;
        pub fn patch(original: Learning) -> Learning {
            return std::map::remove(original, "battle/artes/demon-fang");
        }
    "#,
    );
    let library = f.open(&["first", "second", "removal"])?;
    let prepared = crate::arte::document::load_namespace(&library)?;
    let entries = prepared
        .catalogue
        .learned_by(&crate::characters::Key::new("characters/hero")?)?;
    assert_eq!(
        entries.iter().map(|key| key.as_str()).collect::<Vec<_>>(),
        [
            "battle/artes/sword-rain",
            "battle/artes/flame/blade",
            "battle/artes/frost/blade"
        ]
    );
    patch(
        &f,
        "dangling",
        "characters/hero/learning.patch.sym",
        r#"
        script assets; use assets::Learning; use std;
        pub fn patch(original: Learning) -> Learning {
            return std::map::insert(original, "battle/artes/missing", 100);
        }
    "#,
    );
    let error = f.open(&["dangling"]).unwrap_err();
    assert!(
        format!("{error:#}").contains("missing arte resource battle/artes/missing"),
        "{error:#}"
    );
    patch(
        &f,
        "fixed",
        "overlay.sym",
        r#"script assets; use assets::Library; use std;
        pub fn patch(original: Library) -> Library {
            return std::map::remove(original, "characters");
        }"#,
    );
    let error = f.open(&["fixed"]).unwrap_err();
    assert!(
        format!("{error:#}").contains("requires a map or list"),
        "{error:#}"
    );
    Ok(())
}

#[test]
fn ownership_roundtrip_preserves_empty_values_and_literal_names() -> Result<()> {
    let f = Fixture::new();
    for (name, text) in [
        ("collection", Value::Null),
        ("A/B.glb", json!({})),
        ("a%2Fb", json!([])),
        ("日本語", json!(false)),
    ] {
        item(&f, "base", name, 0, text.clone());
    }
    let library = f.open(&[])?;
    for (name, text) in [
        ("collection", Value::Null),
        ("A/B.glb", json!({})),
        ("a%2Fb", json!([])),
        ("日本語", json!(false)),
    ] {
        let key = items::Key::new(format!("items/{name}"))?;
        assert_eq!(library.catalogue::<items::Entry>()?.get(&key)?.text, text);
        assert!(f.0.path().join("base").join(key.entry_path()).is_file());
    }
    for path in ["items/..", "items/../outside", "items/\0"] {
        assert!(items::Key::new(path).is_err());
    }
    Ok(())
}

#[test]
fn partial_ui_patch_keeps_inherited_settings_and_requires_its_document() -> Result<()> {
    let f = Fixture::new();
    f.publish(
        "base",
        crate::startup::BOOT,
        json!([
            {"image":"ui/old.ktx2", "size":[16,16], "fade_out_at":100}
        ]),
    );
    patch(
        &f,
        "mod",
        "ui/boot/sequence.patch.sym",
        r#"
        script assets; use assets::BootSequence;
        pub fn patch(original: BootSequence) -> BootSequence {
            let mut logos = original; logos[0].image = "ui/new.ktx2"; return logos;
        }
    "#,
    );
    let library = f.open(&["mod"])?;
    let logos = library.document::<crate::startup::boot::Sequence>(crate::startup::BOOT)?;
    assert_eq!(logos.0[0].image, "ui/new.ktx2");
    assert_eq!(logos.0[0].size, [16, 16]);
    assert_eq!(logos.0[0].fade_out_at, 100);
    assert_eq!(logos.0[0].fade_ticks, 64);
    f.publish(
        "mod",
        DESCRIPTOR,
        serde_json::to_value(library.descriptor())?,
    );
    let error = Library::open_paths(&f.0.path().join("mod"), &[]).unwrap_err();
    assert!(format!("{error:#}").contains("inherited document"));
    Ok(())
}

#[test]
fn ambiguous_sources_and_unresolved_bindings_fail_at_startup() -> Result<()> {
    let f = Fixture::new();
    item(&f, "base", "gel", 0, Value::Null);
    patch(
        &f,
        "base",
        "items/gel/item.patch.sym",
        r#"
        script assets; use assets::Item;
        pub fn patch(original: Item) -> Item { return original; }
    "#,
    );
    assert!(format!("{:#}", f.open(&[]).unwrap_err()).contains("supplies both"));
    fs::remove_file(f.0.path().join("base/items/gel/item.patch.sym"))?;
    for bindings in [json!({"1":"items/missing"}), json!({"01":"items/gel"})] {
        f.publish("bad", "bindings/items.jsonc", bindings);
        assert!(f.open(&["bad"]).is_err());
    }
    f.publish("misspelled", "items/gel/misspelled.jsonc", json!({}));
    assert!(f.open(&["misspelled"]).is_err());
    f.publish(
        "bad-price",
        "items/gel/item.jsonc",
        json!({"category":"gel","price":false}),
    );
    item(&f, "replacement", "gel", 30, Value::Null);
    let error = format!("{:#}", f.open(&["bad-price", "replacement"]).unwrap_err());
    assert!(
        error.contains("bad-price")
            && error.contains("items/gel/item.jsonc")
            && error.contains(r#"["price"]"#),
        "{error}"
    );
    Ok(())
}

#[test]
fn an_overlay_retires_dropped_entries_and_clears_optional_settings() -> Result<()> {
    let f = Fixture::new();
    f.publish(
        "base",
        "items/gel/item.jsonc",
        json!({
            "category":"gel","stack_limit":8,"transforms_to":"items/drifter"
        }),
    );
    item(&f, "base", "drifter", 0, Value::Null);
    let bindings = json!({"1":"items/gel", "2":"items/drifter"});
    f.publish("base", "bindings/items.jsonc", bindings.clone());
    assert_eq!(
        f.open(&[])?.native_key::<items::Entry>(2)?,
        items::Key::new("items/drifter")?
    );
    patch(
        &f,
        "mod",
        "overlay.sym",
        r#"
        script assets; use assets::Library; use std;
        pub fn patch(original: Library) -> Library {
            let mut library = original;
            library.items["items/gel"].stack_limit = None;
            library.items["items/gel"].transforms_to = None;
            library.items = std::map::remove(library.items, "items/drifter");
            return library;
        }
    "#,
    );
    // A full replacement and its root overlay both contribute, but belong to one layer.
    f.publish(
        "mod",
        "items/gel/item.jsonc",
        json!({"category":"gel","stack_limit":6,"transforms_to":"items/drifter"}),
    );
    f.publish("binding-owner", "bindings/items.jsonc", bindings);
    patch(
        &f,
        "unrelated-bindings",
        "bindings/items.patch.sym",
        r#"
        script assets; use assets::ItemBindings;
        pub fn patch(original: ItemBindings) -> ItemBindings {
            let mut bindings = original; bindings[3] = "items/gel"; return bindings;
        }
    "#,
    );
    let error = format!(
        "{:#}",
        f.open(&["binding-owner", "mod", "unrelated-bindings"])
            .unwrap_err()
    );
    let (reference, removed) = error.split_once("; target source ").expect(&error);
    assert!(
        reference.contains(r#"bindings/items.jsonc$["2"]: missing item resource items/drifter"#)
            && reference.contains("binding-owner"),
        "{error}"
    );
    assert!(
        removed.contains(r#""mod""#) && removed.contains("overlay.sym"),
        "{error}"
    );
    assert!(!error.contains("unrelated-bindings"), "{error}");
    f.publish("mod", "bindings/items.jsonc", json!({"1":"items/gel"}));
    let library = f.open(&["mod"])?;
    let mut snapshot = library.snapshot();
    snapshot.read("items/gel/item.jsonc", crate::preparation::JSON_LIMIT)?;
    let history = snapshot.overrides();
    assert_eq!(history.len(), 1);
    assert_eq!(
        (&*history[0].previous, &*history[0].replacement),
        ("base", "mod")
    );
    assert_eq!(
        library
            .provenance("items/gel/item.jsonc", "$[\"stack_limit\"]")
            .unwrap()
            .path,
        "overlay.sym"
    );
    let entries = library.catalogue::<items::Entry>()?;
    assert_eq!(entries.len(), 1);
    let value = entries.get(&items::Key::new("items/gel")?)?;
    assert!(value.stack_limit.is_none() && value.transforms_to.is_none());
    assert!(entries.get(&items::Key::new("items/drifter")?).is_err());
    assert_eq!(
        library.native_key::<items::Entry>(1)?,
        items::Key::new("items/gel")?
    );
    assert!(library.native_key::<items::Entry>(2).is_err());
    Ok(())
}

#[test]
fn mod_language_patches_inherited_messages_and_named_resources() -> Result<()> {
    let f = Fixture::new();
    item(
        &f,
        "base",
        "apple-gel",
        100,
        json!({"name":"Apple Gel","description":"Fruit"}),
    );
    item(
        &f,
        "dutch",
        "berry",
        5,
        json!({"name":"Berry","description":"Fresh"}),
    );
    // The mod supplies a translated icon for an item that omits its default icon.
    f.publish(
        "dutch",
        "localization/nl/items/berry/item.jsonc",
        json!({"/icon":{"image":"ui/berry.ktx2","rect":[0,0,16,16],"size":[16,16]}}),
    );
    patch(&f, "base", "ui/sign.bin", "English");
    patch(
        &f,
        "base",
        "scripts/shop.sym",
        "script field;\n// localized messages\n",
    );
    patch(
        &f,
        "base",
        "localization/english/scripts/shop.messages",
        "message sold = \"Sold!\";\n",
    );
    patch(
        &f,
        "dutch",
        "localization/nl/language.jsonc",
        r#"{"label":"Nederlands"}"#,
    );
    patch(&f, "dutch", "localization/nl/ui/sign.bin", "Winkel");
    let original = r#"{"/text/name":"Appel","/text/description":"Vrucht"}"#;
    let corrected = r#"{"/text/name":"Appelgel","/text/description":"Vrucht"}"#;
    patch(
        &f,
        "dutch",
        "localization/nl/items/apple-gel/item.jsonc",
        &format!("{original}\n"),
    );
    patch(
        &f,
        "dutch",
        "localization/nl/scripts/shop.messages.patch",
        "--- a/shop.messages\n+++ b/shop.messages\n@@ -1 +1 @@\n-message sold = \"Sold!\";\n+message sold = \"Verkocht!\";\n",
    );
    patch(
        &f,
        "swap",
        "overlay.sym",
        r#"script assets; use assets::Library;
        pub fn patch(original: Library) -> Library {
            let mut library = original;
            library.items["items/berry"].text = original.items["items/apple-gel"].text;
            library.items["items/apple-gel"].text = original.items["items/berry"].text;
            return library;
        }"#,
    );
    patch(
        &f,
        "edit",
        "localization/english/scripts/shop.messages",
        "message sold = \"Sold out!\";\n",
    );
    let diff = "localization/nl/items/apple-gel/item.jsonc.patch";
    let edit = |layer: &str, before: &str, after: &str| {
        let text =
            format!("--- a/item.jsonc\n+++ b/item.jsonc\n@@ -1 +1 @@\n-{before}\n+{after}\n");
        patch(&f, layer, diff, &text);
    };
    edit("edit", original, corrected);
    let root = f.0.path();
    let mods = [root.join("dutch"), root.join("edit"), root.join("swap")];
    let path = "items/apple-gel/item.jsonc";
    for (id, caption, sign, gel, copy) in [
        ("nl", "Verkocht!", "Winkel", "Berry", "Appelgel"),
        ("english", "Sold out!", "English", "Berry", "Apple Gel"),
    ] {
        let library = Library::open_paths_with_languages(&root.join("base"), &mods, id, "english")?;
        assert_eq!(library.languages()[1].label, "Nederlands");
        let mut snapshot = library.snapshot();
        let script = snapshot.read("scripts/shop.sym", 1024)?;
        assert!(std::str::from_utf8(&script)?.contains(caption));
        assert_eq!(&*snapshot.read("ui/sign.bin", 128)?, sign.as_bytes());
        let berry: Value = snapshot.json("items/berry/item.jsonc", 4096)?;
        assert_eq!(berry["text"]["name"], copy);
        assert_eq!(
            berry["icon"]["image"].as_str(),
            (id == "nl").then_some("ui/berry.ktx2")
        );
        let item: Value = snapshot.json(path, 4096)?;
        assert_eq!(item["text"]["name"], gel);
        assert_eq!(item["text"]["description"], "Fresh");
        assert_eq!(item["price"], 100);
    }

    // A replacement discards the old translation. The next localized diff
    // targets the replacement itself, or its translation when one is present.
    let replacement = r#"{"category":"gel","price":80,"text":{"name":"Pear"}}"#;
    patch(&f, "replace", path, &format!("{replacement}\n"));
    edit("pear", replacement, &replacement.replace("Pear", "Peer"));
    let check = |mods: &[&str], name: &str| -> Result<()> {
        let paths = mods.iter().map(|name| root.join(name)).collect::<Vec<_>>();
        let library =
            Library::open_paths_with_languages(&root.join("base"), &paths, "nl", "english")?;
        let item: Value = library.snapshot().json(path, 4096)?;
        assert_eq!(item["text"], json!({"name":name}));
        assert_eq!(item["price"], 80);
        assert_eq!(
            library
                .provenance(path, r#"$["text"]["name"]"#)
                .unwrap()
                .path,
            diff
        );
        Ok(())
    };
    check(&["dutch", "replace", "pear"], "Peer")?;
    let translated = r#"{"/text/name":"Peer"}"#;
    patch(
        &f,
        "replace",
        "localization/nl/items/apple-gel/item.jsonc",
        &format!("{translated}\n"),
    );
    edit("rename", translated, r#"{"/text/name":"Stoofpeer"}"#);
    check(&["dutch", "replace", "rename"], "Stoofpeer")?;
    edit("remove", translated, "{}");
    check(&["dutch", "replace", "remove"], "Pear")?;
    Ok(())
}
