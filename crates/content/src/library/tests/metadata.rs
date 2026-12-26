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
            let motion = "animations/water#ripples";
            bank.scenery["main"].motion = motion;
            return bank;
        }
    "#,
    );
    let error = format!("{:#}", f.open(&["mod"]).unwrap_err());
    assert!(
        error.contains("animation.patch.sym")
            && error.contains(r#"$["scenery"]["main"]["motion"]"#)
            && error.contains("animations/water#ripples"),
        "{error}"
    );
    f.write("late/media/animations/water/ripples.glb", b"unopened");
    let library = f.open(&["mod", "late"])?;
    let bank = &library.catalogue::<Animation>()?.entry(0)?.1;
    assert_eq!(
        bank.scenery[&ScenerySection::Main].motion,
        "animations/water#ripples"
    );
    Ok(())
}

#[test]
fn named_recordings_use_the_selected_member_and_the_playback_role() -> Result<()> {
    let f = Fixture::new();
    item(&f, "base", "gel", 1, json!({"name":"review#take"}));
    let path = "audio/sounds/review/sound.jsonc";
    f.publish("base", path, json!({"kind":"voice","source":"review#take"}));
    let missing = format!("{:#}", f.open(&[]).unwrap_err());
    assert!(
        missing.contains(r#"sound.jsonc$["source"]"#) && missing.contains("review#take"),
        "{missing}"
    );
    f.write("wrong/media/review/take.glb", b"unopened");
    let wrong = format!("{:#}", f.open(&["wrong"]).unwrap_err());
    assert!(
        wrong.contains("flac") && wrong.contains("media/review/take.glb"),
        "{wrong}"
    );
    f.publish(
        "silent",
        "voices.collection.jsonc",
        json!({
            "review#take":{"silence":{"frames":80,"sample_rate":8000,"channels":1}}
        }),
    );
    let library = f.open(&["silent"])?;
    assert_eq!(library.asset_usage("review#take").1, [path]);
    f.publish(
        "effect",
        path,
        json!({"kind":"effect","file":"review#take"}),
    );
    let silent = format!("{:#}", f.open(&["silent", "effect"]).unwrap_err());
    assert!(
        silent.contains("silence") && silent.contains("review#take"),
        "{silent}"
    );
    f.write("recorded/media/review/take.flac", b"unopened");
    f.open(&["silent", "effect", "recorded"])?;
    f.publish(
        "effect",
        "audio/sounds/review/recipe.jsonc",
        json!({"kind":"wave", "audio":"review#take",
            "alternatives":[{"chance_percent":50,"audio":"review#alternate"}]}),
    );
    let error = format!("{:#}", f.open(&["effect", "recorded"]).unwrap_err());
    assert!(
        error.contains(r#"["alternatives"][0]["audio"]"#) && error.contains("review#alternate"),
        "{error}"
    );
    Ok(())
}

#[test]
fn direct_media_checks_use_the_final_inventory_and_the_declared_role() -> Result<()> {
    let f = Fixture::new();
    let music = "audio/music/intro/music.jsonc";
    f.write("base/bad.ktx2", b"unopened");
    f.publish("base", music, json!({"file":"bad.ktx2"}));
    let error = format!("{:#}", f.open(&[]).unwrap_err());
    assert!(
        error.contains(r#"music.jsonc$["file"]"#)
            && error.contains("flac")
            && error.contains("bad.ktx2"),
        "{error}"
    );

    f.publish("base", music, json!({"file":"intro.flac"}));
    f.write("base/intro.flac", b"unopened");
    let sound = "audio/sounds/review/sound.jsonc";
    f.publish(
        "base",
        sound,
        json!({"kind":"voice","source":"missing.flac"}),
    );
    let error = format!("{:#}", f.open(&[])?.check_media_references().unwrap_err());
    assert!(
        error.contains(r#"sound.jsonc$["source"]"#) && error.contains("missing.flac"),
        "{error}"
    );
    f.write("late/missing.flac", b"unopened");
    f.open(&["late"])?.check_media_references()?;

    f.publish("effect", sound, json!({"kind":"effect","file":music}));
    assert!(f.open(&["effect"])?.check_media_references().is_err());
    let recipe = "audio/sounds/review/recipe.jsonc";
    f.publish("effect", sound, json!({"kind":"effect","file":recipe}));
    f.publish("effect", recipe, json!({"kind":"wave", "audio":""}));
    assert!(f.open(&["effect"]).is_err());
    f.publish(
        "effect",
        recipe,
        json!({"kind":"wave","audio":"intro.flac"}),
    );
    f.open(&["effect"])?.check_media_references()?;

    let icon = |image: &str| {
        f.publish(
            "base",
            "items/gel/item.jsonc",
            json!({"category":"gel","icon":{"image":image,"size":[8,8],"rect":[0,0,8,8]}}),
        );
    };
    for path in ["_packed/glint.ktx2", "media/ui/glint.ktx2", "intro.flac"] {
        icon(path);
        let error = format!("{:#}", f.open(&["late"]).unwrap_err());
        assert!(
            error.contains(r#"item.jsonc$["icon"]["image"]"#) && error.contains(path),
            "{error}"
        );
    }
    icon("glint.ktx2");
    f.publish(
        "base",
        "movies/opening/movie.jsonc",
        json!({"file":"opening.m1v","audio":"opening.flac"}),
    );
    for (property, path) in [
        (r#"item.jsonc$["icon"]["image"]"#, "glint.ktx2"),
        (r#"movie.jsonc$["file"]"#, "opening.m1v"),
        (r#"movie.jsonc$["audio"]"#, "opening.flac"),
    ] {
        let error = format!(
            "{:#}",
            f.open(&["late"])?.check_media_references().unwrap_err()
        );
        assert!(error.contains(property) && error.contains(path), "{error}");
        f.write(&format!("late/{path}"), b"unopened");
    }
    // Field overlays are catalogue members, unlike standalone sound recipes.
    let overlay = "overlays/review/overlay.jsonc";
    f.publish(
        "base",
        "fields/review/scene.jsonc",
        json!({"parts":[],"settings":"fields/review/settings.jsonc","overlays":{"1":overlay}}),
    );
    let missing = f.open(&["late"])?.check_media_references().unwrap_err();
    assert!(format!("{missing:#}").contains(overlay));
    f.publish(
        "late",
        overlay,
        json!([{"images":["glint.ktx2"],"size":[8,8]}]),
    );
    f.open(&["late"])?.check_media_references()?;
    Ok(())
}

#[test]
fn field_dependencies_are_checked_against_the_final_inventory() -> Result<()> {
    let f = Fixture::new();
    f.field("base", "review");
    let broken = |mods: &[&str], property: &str, target: &str| -> Result<()> {
        let error = format!("{:#}", f.open(mods)?.check_media_references().unwrap_err());
        assert!(
            error.contains(&format!("fields/review/field.jsonc$[{property:?}]"))
                && error.contains(target),
            "{error}"
        );
        Ok(())
    };
    broken(&[], "script", "fields/review/scenario.sym")?;
    f.write("late/fields/review/scenario.sym", b"unopened");
    broken(&["late"], "scene", "fields/review/scene.jsonc")?;
    f.publish(
        "late",
        "fields/review/scene.jsonc",
        json!({"parts":[], "settings":crate::field::settings::PATH}),
    );
    broken(&["late"], "actors", "fields/review/actors.jsonc")?;
    f.publish("late", "fields/review/actors.jsonc", json!({}));
    f.open(&["late"])?.check_media_references()?;

    patch(
        &f,
        "wrong",
        "fields/review/field.patch.sym",
        r#"
        script assets; use assets::Field;
        pub fn patch(original: Field) -> Field {
            let mut field = original; field.scene = field.actors; return field;
        }
        "#,
    );
    broken(&["late", "wrong"], "scene", "fields/review/actors.jsonc")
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
        json!({"/price":8, "/icon":{"image":"ui/berry.ktx2","rect":[0,0,16,16],"size":[16,16]}}),
    );
    // This layer's overlay sees the original price even for its own full item.
    patch(
        &f,
        "dutch",
        "overlay.sym",
        r#"script assets; use assets::Library;
        pub fn patch(original: Library) -> Library {
            let mut library = original;
            library.items["items/apple-gel"].price = original.items["items/berry"].price * 20;
            return library;
        }"#,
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
    for name in [
        "dutch", "edit", "swap", "replace", "pear", "rename", "remove",
    ] {
        init_mod(&root.join(name))?;
    }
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
        assert_eq!(berry["price"], if id == "nl" { 8 } else { 5 });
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
    #[cfg(feature = "media-export")]
    {
        let base = root.join("base");
        let error = editable::check_mods(&base, &mods, false, |_| Ok(())).unwrap_err();
        let error = format!("{error:#}");
        assert!(
            error.contains("nl") && error.contains("ui/berry.ktx2"),
            "{error}"
        );
        f.write("dutch/ui/berry.ktx2", b"unopened");
        f.write("base/welcome.flac", b"unopened");
        f.write("dutch/localization/japanese/welcome.flac", b"unopened");
        let mut selections = Vec::new();
        editable::check_mods(&base, &mods, false, |lib| {
            selections.push(format!("{}/{}", lib.language(), lib.audio_language()));
            Ok(())
        })?;
        assert_eq!(
            selections,
            ["english/english", "english/japanese", "nl/english"]
        );

        selections.clear();
        editable::check_mods(&base, &mods, true, |lib| {
            selections.push(format!("{}/{}", lib.language(), lib.audio_language()));
            Ok(())
        })?;
        assert!(selections.iter().any(|pair| pair == "nl/japanese"));

        // A table diff must be checked even when the script has no diff of its own.
        let table = "localization/nl/scripts/shop.messages.patch";
        patch(&f, "dutch", table, "invalid diff");
        let error = editable::check_mods(&base, &mods, false, |_| Ok(())).unwrap_err();
        assert!(format!("{error:#}").contains(table), "{error:#}");
    }
    Ok(())
}

#[test]
fn collection_members_are_independent_across_layers_and_languages() -> Result<()> {
    let f = Fixture::new();
    let bank = "audio/sounds/speech/battle/guy.collection.jsonc";
    let voice = "audio/sounds/speech/battle/guy/line-498/sound.jsonc";
    let apple = "items/apple/item.jsonc";
    f.publish(
        "base",
        bank,
        json!({
            (voice): {"kind":"voice", "source":"audio/498.flac"},
            "audio/sounds/speech/battle/guy/line-499/sound.jsonc": {"kind":"voice", "source":"audio/499.flac"},
        }),
    );
    f.publish(
        "base",
        "items.collection.jsonc",
        json!({
            (apple): {"category":"gel","price":100,"text":{"name":"Apple","description":"Fruit"}},
            "localization/english/items/apple/item.jsonc": {"/text/description":"Fresh fruit"},
            "bindings/items.jsonc": {"1":"items/apple"},
        }),
    );
    f.publish(
        "base",
        "localization/french/items.collection.jsonc",
        json!({
            "localization/french/items/apple/item.jsonc": {"/text/name":"Pomme"}
        }),
    );
    f.publish(
        "mod",
        voice,
        json!({"kind":"voice", "source":"audio/mod.flac"}),
    );
    patch(
        &f,
        "mod",
        "items/apple/item.patch.sym",
        r#"
        script assets; use assets::Item;
        pub fn patch(original: Item) -> Item {
            let mut item = original; item.price = 250; return item;
        }
    "#,
    );
    for (base, modification) in f.layered_sources("mod")? {
        let library = Library::from_sources_with_languages(
            base,
            &[("mod".into(), modification)],
            "french",
            "english",
        )?;
        let mut snapshot = library.snapshot();
        assert!(!library.contains_key(bank));
        assert_eq!(
            snapshot.json::<Value>(voice, 4096)?["source"],
            "audio/mod.flac"
        );
        assert_eq!(
            snapshot.json::<Value>(&voice.replace("498", "499"), 4096)?["source"],
            "audio/499.flac"
        );
        let value = snapshot.json::<Value>(apple, 4096)?;
        assert_eq!(value["price"], 250);
        assert_eq!(value["text"]["name"], "Pomme");
        assert_eq!(
            library
                .provenance(apple, r#"$["text"]["name"]"#)
                .unwrap()
                .path,
            "localization/french/items.collection.jsonc"
        );
        assert_eq!(
            library.provenance(apple, r#"$["price"]"#).unwrap().path,
            "items/apple/item.patch.sym"
        );
    }

    // Line-based translation edits still see the standalone importer's text.
    let before = resonance_asset_writer::json::to_vec(&json!({"/text/name":"Pomme"}))?;
    let before = std::str::from_utf8(&before)?;
    let after = before.replace("Pomme", "Fruit");
    let diff = diffy::create_patch(before, &after);
    patch(
        &f,
        "edit",
        &format!("localization/french/{apple}.patch"),
        &diff.to_string(),
    );
    f.publish(
        "mod",
        &format!("localization/english/{voice}"),
        json!({"/source":"audio/english.flac"}),
    );
    let root = f.0.path();
    init_mod(&root.join("edit"))?;
    init_mod(&root.join("mod"))?;
    let library = Library::open_paths_with_languages(
        &root.join("base"),
        &[root.join("edit"), root.join("mod")],
        "french",
        "english",
    )?;
    assert_eq!(
        library.snapshot().json::<Value>(apple, 4096)?["text"]["name"],
        "Fruit"
    );
    #[cfg(feature = "media-export")]
    {
        use crate::media::export::translation;
        let base = root.join("base");
        let mods = [root.join("edit"), root.join("mod")];
        let names = editable::list(&base, &mods)?;
        let french = format!("localization/french/{apple}");
        assert!(names.contains(&french));
        assert!(!names.contains("items/apple/item.patch.sym"));
        // A full English export must preserve the input to an inactive French diff.
        let early = root.join("early");
        init_mod(&early)?;
        let stack = [early.clone(), root.join("edit")];
        let english = editable::Asset::open(&base, &stack, apple)?;
        let disabled = editable::Asset::open(&base, &[], apple)?;
        for (asset, target) in [
            (&english, &early),
            (&english, &mods[0]),
            (&disabled, &mods[0]),
        ] {
            let conflict = asset.destination(target).unwrap_err();
            assert!(
                conflict.to_string().contains(&format!("{french}.patch")),
                "{conflict}"
            );
        }

        let item = editable::Asset::open(&base, &mods, apple)?;
        let error = item.destination(&mods[1]).unwrap_err();
        assert!(error.to_string().contains("item.patch.sym"));
        let localized = editable::Asset::open(&base, &mods, &french)?;
        assert!(localized.destination(&mods[0]).is_err());
        assert_eq!(localized.destination(&mods[1])?, mods[1].join(&french));
        // The French patch changes only the name. The English description
        // and the shared price patch must not pin those fields in French.
        assert_eq!(
            translation(&library, apple)?.bytes.as_ref(),
            after.as_bytes()
        );
        assert_eq!(
            decode::<Value>(&translation(&library, voice)?.bytes)?,
            json!({"/source":"audio/english.flac"})
        );
        let english = f.open(&["edit", "mod"])?;
        assert_eq!(
            decode::<Value>(&translation(&english, apple)?.bytes)?,
            json!({"/text/description":"Fresh fruit"})
        );
    }
    Ok(())
}

#[test]
fn collections_reject_ambiguous_or_unsafe_owners() {
    let f = Fixture::new();
    let row = json!({"category":"gel","price":100,"text":{"name":"Apple"}});
    f.publish(
        "base",
        "items.collection.jsonc",
        json!({"items/apple/item.jsonc":row}),
    );
    item(&f, "base", "apple", 80, json!({"name":"Apple"}));
    let err = format!("{:#}", f.open(&[]).unwrap_err());
    assert!(
        err.contains("items/apple/item.jsonc") && err.contains("items.collection.jsonc"),
        "{err}"
    );
    for key in [
        "../escape.jsonc",
        "content.jsonc",
        "nested.collection.jsonc",
        "localization/french/language.jsonc",
        "items/.hidden/item.jsonc",
        "apple",
    ] {
        let f = Fixture::new();
        f.publish("base", "items.collection.jsonc", json!({(key):row}));
        assert!(f.open(&[]).is_err(), "{key}");
    }
    let f = Fixture::new();
    f.write("base/_packed/pages.ktx2", b"unopened");
    f.publish(
        "base",
        "sprites.collection.jsonc",
        json!({
            "sparks#blue": {"source":"_packed/pages.ktx2"},
            "Sparks#red": {"source":"_packed/pages.ktx2"}
        }),
    );
    let err = format!("{:#}", f.open(&[]).unwrap_err());
    assert!(err.contains("case-conflicting content paths"), "{err}");
}
