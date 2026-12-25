//! Retained ownership/layer regressions, expressed through actual resource files.
use super::*;
use crate::{items, resources::NativeBindings};

fn item(f: &Fixture, layer: &str, name: &str, price: u32, text: Value) {
    f.publish(
        layer,
        &format!("items/{name}/item.jsonc"),
        json!({"category":"gel", "price":price,"text":text}),
    );
}
crate::scenarios! {
    setup { let f = Fixture::new(); }

    empty_collections_open_with_captured_and_validated_bindings {
        const BINDINGS: &str = "bindings/items.jsonc";
        f.base(BINDINGS, json!({}));
        let mut snapshot = f.snapshot(&[])?;
        assert_eq!(snapshot.catalogue::<items::Entry>()?.len(), 0);
        for invalid in [
            None,
            Some("invalid JSON"),
            Some(r#"{"unexpected":true}"#),
            Some("{ /* missing member */ , }"),
        ] {
            if let Some(bytes) = invalid {
                f.put("base", BINDINGS, bytes);
                assert!(f.open(&[]).is_err());
            }
            let bindings = snapshot.document::<NativeBindings<items::Entry>>(BINDINGS)?;
            assert!(bindings.is_empty());
        }
        f.put("base", BINDINGS, b"{}");
        f.put("base", crate::startup::BOOT,
            b"[ /* missing element */ , ]",
        );
        assert!(f.open(&[]).is_err());
        f.put("base", crate::startup::BOOT,
            b"[{\"image\":\"logo.ktx2\",\"size\":[4,4,],\"fade_out_at\":180,}, // end\r]",
        );
    } => [
        f.open(&[])?.document::<crate::startup::boot::Sequence>(crate::startup::BOOT)?.0.len() => 1,
    ];

    named_scenery_tracks_are_editable_in_animation_patches {
        use crate::field::document::script::{Animation, ScenerySection};
        crate::check::install! { f;
            "base" {
                "animations/water/animation.jsonc" => json {
                    "scenery":{"main":{"motion":"animations/water/calm.glb"}}
                };
            }
            "mod" {
                "animations/water/animation.patch.sym" => change("Animation", r#"
                    let motion = "animations/water#ripples";
                    value.scenery["main"].motion = motion;
                "#);
            }
        }
        f.rejects(
            &["mod"],
            &[
                "animation.patch.sym",
                r#"$["scenery"]["main"]["motion"]"#,
                "animations/water#ripples",
            ],
        );
        f.write("late/media/animations/water/ripples.glb", b"unopened");
        let library = f.open(&["mod", "late"])?;
        let bank = library.catalogue::<Animation>()?.entry(0)?.1;
    } => [bank.scenery[&ScenerySection::Main].motion => "animations/water#ripples"];

    named_recordings_use_the_selected_member_and_the_playback_role {
        item(&f, "base", "gel", 1, json!({"name":"review#take"}));
        let path = "audio/sounds/review/sound.jsonc";
        f.voice("base", "review", "review#take");
        f.rejects(&[], &[r#"sound.jsonc$["source"]"#, "review#take"]);
        f.write("wrong/media/review/take.glb", b"unopened");
        f.rejects(&["wrong"], &["flac", "media/review/take.glb"]);
        let take = "review#take";
        let silence = json!({"silence":{"frames":80,"sample_rate":8000,"channels":1}});
        let library = f.admit("silent", "voices.collection.jsonc", json!({(take):silence}))?;
        assert_eq!(library.asset_usage(take).1, [path]);
        f.sound("effect", "review", json!({"kind":"effect","file":take}));
        f.rejects(&["silent", "effect"], &["silence", "review#take"]);
        f.write("recorded/media/review/take.flac", b"unopened");
        f.open(&["silent", "effect", "recorded"])?;
        f.sound("effect", "review", json!({
            "kind":"effect", "file":take,
            "alternatives":[{"chance_percent":50,"audio":"review#alternate"}]
        }));
        f.rejects(
            &["effect", "recorded"],
            &[r#"["alternatives"][0]["audio"]"#, "review#alternate"],
        );
    }

    direct_media_checks_use_the_final_inventory_and_the_declared_role {
        let music = "audio/music/intro/music.jsonc";
        f.write("base/bad.ktx2", b"unopened");
        f.base(music, json!({"file":"bad.ktx2"}));
        f.rejects(&[], &[r#"music.jsonc$["file"]"#, "flac", "bad.ktx2"]);

        let sound = "audio/sounds/review/sound.jsonc";
        f.base(music, json!({"file":"intro.flac"}));
        f.voice("base", "review", "missing.flac");
        f.put("base", "intro.flac", b"unopened");
        f.missing_media(&[], &[r#"sound.jsonc$["source"]"#, "missing.flac"])?;
        f.write("late/missing.flac", b"unopened");
        f.open(&["late"])?.check_media_references()?;

        // A reference to another document cannot masquerade as an audio recording.
        let effect = |file: &str| f.admit("effect", sound, json!({"kind":"effect","file":file}));
        crate::check::cases! { effect;
            music => ["flac",music];
            "" => [];
        }
        effect("intro.flac")?.check_media_references()?;

        let icon = |image: &str| json!({"category":"gel","icon":{"image":image,"size":[8,8],"rect":[0,0,8,8]}});
        let item = "items/gel/item.jsonc";
        for path in ["_packed/glint.ktx2", "media/ui/glint.ktx2", "intro.flac"] {
            f.base(item, icon(path));
            f.rejects(&["late"], &[r#"item.jsonc$["icon"]["image"]"#, path]);
        }
        crate::check::install! { f, "base";
            item => value(icon("glint.ktx2"));
            "movies/opening/movie.jsonc" => json {"file":"opening.m1v","audio":"opening.flac"};
        }
        for (property, path) in [
            (r#"item.jsonc$["icon"]["image"]"#, "glint.ktx2"),
            (r#"movie.jsonc$["file"]"#, "opening.m1v"),
            (r#"movie.jsonc$["audio"]"#, "opening.flac"),
        ] {
            f.missing_media(&["late"], &[property, path])?;
            f.put("late", path, b"unopened");
        }
        // Field overlays are catalogue members, unlike standalone sound recipes.
        let overlay = "overlays/review/overlay.jsonc";
        f.base(
            "fields/review/scene.jsonc",
            json!({"parts":[],"settings":"fields/review/settings.jsonc","overlays":{"1":overlay}}),
        );
        f.missing_media(&["late"], &[overlay])?;
        let images = json!([{"images":["glint.ktx2"],"size":[8,8]}]);
        f.admit("late",overlay,images)?.check_media_references()?;
    }

    field_dependencies_are_checked_against_the_final_inventory {
        f.field("base", "review");
        let broken = |mods: &[&str], property: &str, file: &str| {
            let path = format!("fields/review/field.jsonc$[{property:?}]");
            f.missing_media(mods, &[&path, &format!("fields/review/{file}")])
        };
        broken(&[], "script", "scenario.sym")?;
        f.write("late/fields/review/scenario.sym", b"unopened");
        for (property,doc) in [
            ("scene",json!({"parts":[], "settings":crate::field::settings::PATH})),
            ("actors",json!({})),
        ] {
            let file = format!("{property}.jsonc");
            broken(&["late"],property,&file)?;
            f.publish("late",&format!("fields/review/{file}"),doc);
        }
        let library = f.open(&["late"])?;
        library.check_media_references()?;
        let path = "fields/review/actors.jsonc";
        let actors = library.document_arc::<crate::field::document::Actors>(path)?;
        assert!(Arc::ptr_eq(&actors, &library.snapshot().selected_json(path, JSON_LIMIT)?));

        let field = "fields/review/field.patch.sym";
        f.change("wrong", field, "Field", "value.scene = value.actors;");
        broken(&["late", "wrong"], "scene", "actors.jsonc")?;
    }

    independent_item_rules_text_and_additions_resolve_once_at_startup {
        item(&f, "base", "apple-gel", 100, json!({"name":"Apple Gel"}));
        f.change(
            "balance",
            "items/apple-gel/item.patch.sym",
            "Item",
            "value.price = 250;",
        );
        item(
            &f,
            "translation",
            "translated-label",
            0,
            json!({"name":"Appelgel"}),
        );
        f.overlay(
            "translation",
            r#"
        library.items["items/apple-gel"].text = original.items["items/translated-label"].text;
        library.items = std::map::remove(library.items, "items/translated-label");
    "#,
        );
        item(&f, "addition", "mod-berry", 5, json!({"name":"Berry"}));
        let library = f.open(&["balance", "translation", "addition"])?;
        let key = items::Key::new("items/apple-gel")?;
        let entries = library.catalogue::<items::Entry>()?;
        assert_eq!(entries.len(), 2);
        assert_eq!(entries.get(&key)?.price, 250);
        assert_eq!(entries.get(&key)?.text.as_ref().unwrap().name, "Appelgel");
        let path = key.entry_path();
        let mut snapshot = library.snapshot();
        let selected = snapshot.read(&path, JSON_LIMIT)?;
        let original = f.snapshot(&[])?.read(&path, JSON_LIMIT)?;
        let reader = &mut snapshot;
        crate::observe!("reader selection and alternate inputs";
            decode_selected::<items::Entry>(&reader, &path, &selected)?.price => 250;
            decode_selected::<items::Entry>(&reader, &path, &original)?.price => 100;
            decode_selected::<Value>(&reader, &path, &selected)?["price"] => 250;
        );
        fs::remove_dir_all(f.path("translation"))?;
        fs::remove_dir_all(f.path("base"))?;
    } => [library.snapshot().capture_resource(&key)?.text.as_ref().unwrap().name => "Appelgel"];

    jsonc_patches_merge_in_layer_order_and_track_each_property {
        let key = items::Key::new("items/wooden-blade")?;
        let path = key.entry_path();
        let patch = "items/wooden-blade/item.patch.jsonc";
        let french = format!("localization/french/{patch}");
        let script = "items/wooden-blade/item.patch.sym";
        crate::check::install! { f;
            "base" {
                path => json {
                    "category":"sword", "price":80, "text":{"name":"Blade","description":"Wood"},
                    "stats":{"slash":12,"thrust":7,"accuracy":-3},
                    "properties":{"stat_bonuses":[{"stat":"luck","percent":3}]}
                };
            }
            "balance" {
                patch => bytes(br#"{
                    // Improve slash and remove the accuracy penalty.
                    "price":120, "stats":{"slash":15,"accuracy":null},
                    "properties":{"stat_bonuses":[]},
                }"#);
                french => json {"text":{"name":"Lame"}};
            }
            "markup" { script => change("Item", "value.price = original.price * 2;"); }
        }
        let mods = f.packages(["balance", "markup"])?;
        let library = f.localized(&mods, "french", "english")?;
        let blade = library.entry(&key)?;
        let selected = library.snapshot().json::<Value>(&path, 4096)?;
        crate::observe!("French blade";
            library.document_paths().eq([path.as_str()]);
            !library.contains_key(patch);
            blade.price => 240;
            blade.stats.slash => 15;
            blade.stats.thrust => 7;
            blade.stats.accuracy => 0;
            blade.properties.stat_bonuses.is_empty();
            selected["text"] => json!({"name":"Lame","description":"Wood"});
        );
        for (property, source) in [
            (r#"$["stats"]["accuracy"]"#, patch),
            (r#"$["stats"]["thrust"]"#, path.as_str()),
            (r#"$["text"]["name"]"#, french.as_str()),
            (r#"$["price"]"#, script),
        ] {
            assert_eq!(library.provenance(&path, property).unwrap().path, source, "{property}");
        }
        let reversed = f.open(&["markup", "balance"])?;
        let blade = reversed.entry(&key)?;
    } => [
        blade.price => 120,
        blade.text.as_ref().unwrap().name => "Blade",
    ];

    jsonc_patches_require_one_writer_and_a_valid_inherited_document {
        let path = "items/gel/item.jsonc";
        let patch = "items/gel/item.patch.jsonc";
        let collection = "prices.collection.jsonc";
        f.publish("prices", collection, json!({(patch):{"price":20}}));
        f.rejects(&["prices"], &["inherited document", path]);
        item(&f, "base", "gel", 10, Value::Null);
        let library = f.open(&["prices"])?;
        assert_eq!(library.provenance(path, r#"$["price"]"#).unwrap().path, collection);
        crate::check::cases! { |row| f.admit("edit", patch, row);
            json!({}) => ok;
            json!([]) => [patch, "object"];
            json!({"price":false}) => [patch, "price"];
            json!({"stats":{"slahs":12}}) => ["edit", patch, path, "stats", "slahs"];
            json!({"category":null}) => [patch, "category"];
            json!({"prcie":null}) => [patch, "prcie"];
            json!({"transforms_to":"items/missing"}) => [patch, "transforms_to", "items/missing"];
        }
        f.change("prices", "items/gel/item.patch.sym", "Item", "value.price = 30;");
        f.rejects(&["prices"], &["supplies both", collection, "item.patch.sym"]);
        item(&f, "whole", "gel", 30, Value::Null);
        f.publish("whole", patch, json!({}));
        f.rejects(&["whole"], &["supplies both", path, patch]);
        f.publish("localized", &format!("localization/french/{patch}"), json!({}));
        f.publish("localized", &format!("localization/french/{path}"), json!({}));
        f.rejects(&["localized"], &["supplies both", "item.jsonc", "item.patch.jsonc"]);
        f.put("stale", &format!("localization/french/{path}.patch"), b"");
        f.rejects(&["stale"], &["item.jsonc.patch", "item.patch.jsonc"]);
    }

    learning_registrations_compose_with_explicit_order_and_removal {
        let learning = "characters/hero/learning.patch.sym";
        crate::check::install! { f, "base";
            "characters/hero/character.jsonc" => json {"name":"Hero", "growth":{}, "initial":{
                    "costume":"costumes/hero", "title":"titles/hero", "stats":{"hp":1}
                }};
            "costumes/hero/costume.jsonc" => json {"character":"characters/hero"};
            "titles/hero/title.jsonc" => json {"character":"characters/hero"};
            "battle/artes/action/action.jsonc" => json {
                "execution":{"kind":"martial","duration":1,"recovery":1,"events":[]}
            };
            "characters/hero/learning.jsonc" => json {
                "battle/artes/demon-fang": 0, "battle/artes/sword-rain": 1000
            };
        }
        for name in ["demon-fang", "sword-rain", "flame/blade", "frost/blade"] {
            f.base(
                &format!("battle/artes/{name}/arte.jsonc"),
                json!({"action":"battle/artes/action", "rules":{}}),
            );
        }
        // Both mods use the same local name and order. The full path breaks the tie.
        for (layer, name, order) in [
            ("first", "frost/blade", 5000),
            ("second", "flame/blade", 5000),
            ("dangling", "missing", 100),
        ] {
            f.patch(
                layer,
                learning,
                "Learning",
                &format!(r#"return std::map::insert(original, "battle/artes/{name}", {order});"#),
            );
        }
        f.patch(
            "removal",
            learning,
            "Learning",
            r#"return std::map::remove(original, "battle/artes/demon-fang");"#,
        );
        let library = f.open(&["first", "second", "removal"])?;
        let prepared = library.artes()?;
        let entries = prepared.learned_by(&crate::characters::Key::new("characters/hero")?)?;
        assert_eq!(
            entries.iter().map(|key| key.as_str()).collect::<Vec<_>>(),
            [
                "battle/artes/sword-rain",
                "battle/artes/flame/blade",
                "battle/artes/frost/blade"
            ]
        );
        f.rejects(
            &["dangling"],
            &["missing arte resource battle/artes/missing"],
        );
        f.patch(
            "fixed",
            "overlay.sym",
            "Library",
            r#"return std::map::remove(original, "characters");"#,
        );
        f.rejects(&["fixed"], &["requires a map or list"]);
    }

    ownership_roundtrip_preserves_empty_values_and_literal_names {
        let cases = [
            ("collection", Value::Null),
            ("A/B.glb", json!({})),
            ("a%2Fb", json!([])),
            ("日本語", json!(false)),
        ];
        for (name, text) in &cases {
            item(&f, "base", name, 0, text.clone());
        }
        let library = f.open(&[])?;
        for (name, text) in cases {
            let key = items::Key::new(format!("items/{name}"))?;
            assert_eq!(serde_json::to_value(&library.entry(&key)?.text)?, text);
            assert!(f.path("base").join(key.entry_path()).is_file());
        }
        for path in ["items/..", "items/../outside", "items/\0"] {
            assert!(items::Key::new(path).is_err());
        }
    }

    partial_ui_patch_keeps_inherited_settings_and_requires_its_document {
        crate::check::install! { f;
            "base" {
                crate::startup::BOOT => json [{"image":"ui/old.ktx2","size":[16,16],"fade_out_at":100}];
            }
            "mod" {
                "ui/boot/sequence.patch.sym" => change("BootSequence", r#"value[0].image = "ui/new.ktx2";"#);
            }
        }
        let library = f.open(&["mod"])?;
        let logos = library.document::<crate::startup::boot::Sequence>(crate::startup::BOOT)?;
        let first = &logos.0[0];
        crate::observe!("inherited logo";
            first.image => "ui/new.ktx2";
            first.size => [16, 16];
            first.fade_out_at => 100;
            first.fade_ticks => 64;
        );
        f.publish("mod", DESCRIPTOR, library.descriptor());
        expect_failure(
            Library::open_paths(&f.path("mod"), &[]),
            &["inherited document"],
        );
    }

    ambiguous_sources_and_unresolved_bindings_fail_at_startup {
        item(&f, "base", "gel", 0, Value::Null);
        let patch = "items/gel/item.patch.sym";
        f.patch("base", patch, "Item", "return original;");
        f.rejects(&[], &["supplies both"]);
        fs::remove_file(f.path("base").join(patch))?;
        crate::check::cases! { |row| f.admit("bad", "bindings/items.jsonc",row);
            json!({"1":"items/missing"}) => [];
            json!({"01":"items/gel"}) => [];
        }
        let unknown = "items/gel/misspelled.jsonc";
        assert!(f.admit("misspelled", unknown, json!({})).is_err());
        f.publish("bad-price","items/gel/item.jsonc",json!({"category":"gel","price":false}));
        item(&f, "replacement", "gel", 30, Value::Null);
        f.rejects(
            &["bad-price", "replacement"],
            &["bad-price", "items/gel/item.jsonc", r#"["price"]"#],
        );
    }

    an_overlay_retires_dropped_entries_and_clears_optional_settings {
        let gel = "items/gel/item.jsonc";
        let item_value =
            |limit: u32| json!({"category":"gel","stack_limit":limit,"transforms_to":"items/drifter"});
        f.base(gel, item_value(8));
        item(&f, "base", "drifter", 0, Value::Null);
        let bindings = json!({"1":"items/gel", "2":"items/drifter"});
        let table = "bindings/items.jsonc";
        let base = f.admit("base", table, &bindings)?;
        assert_eq!(base.native_key::<items::Entry>(2)?, items::Key::new("items/drifter")?);
        f.overlay("mod",r#"
            library.items["items/gel"].stack_limit = None;
            library.items["items/gel"].transforms_to = None;
            library.items = std::map::remove(library.items, "items/drifter");
        "#);
        // A full replacement and its root overlay both contribute, but belong to one layer.
        crate::check::install! { f;
            "mod" { gel => value(item_value(6)); }
            "binding-owner" { table => value(bindings); }
            "unrelated-bindings" {
                "bindings/items.patch.sym" => change("ItemBindings", r#"value[3] = "items/gel";"#);
            }
        }
        let layers = ["binding-owner", "mod", "unrelated-bindings"];
        let error = format!("{:#}",f.open(&layers).unwrap_err());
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
        let library = f.admit("mod", table, json!({"1":"items/gel"}))?;
        let mut snapshot = library.snapshot();
        snapshot.read(gel, JSON_LIMIT)?;
        let history = snapshot.overrides();
        crate::observe!("metadata override chain";
            history.len() => 1;
            (&*history[0].previous, &*history[0].replacement) => ("base", "mod");
        );
        let source = library.provenance(gel, r#"$["stack_limit"]"#).unwrap();
        assert_eq!(source.path, "overlay.sym");
        let entries = library.catalogue::<items::Entry>()?;
        assert_eq!(entries.len(), 1);
        let value = entries.get(&items::Key::new("items/gel")?)?;
        crate::observe!("surviving overlay entries and bindings";
            value.stack_limit.is_none() && value.transforms_to.is_none();
            entries.get(&items::Key::new("items/drifter")?).is_err();
            library.native_key::<items::Entry>(1)? => items::Key::new("items/gel")?;
            library.native_key::<items::Entry>(2).is_err();
        );
    }

    mod_language_patches_inherited_messages_and_named_resources {
        let path = "items/apple-gel/item.jsonc";
        let translation = "localization/nl/items/apple-gel/item.jsonc";
        let table = "localization/nl/scripts/shop.messages";
        let english = "localization/english/scripts/shop.messages";
        for (layer, id, price, name, description) in [
            ("base","apple-gel",100,"Apple Gel","Fruit"),
            ("dutch","berry",5,"Berry","Fresh"),
        ] {
            item(&f,layer,id,price,json!({"name":name,"description":description}));
        }
        // The mod supplies a translated icon for an item that omits its default icon.
        crate::check::install! { f, "dutch";
            "localization/nl/language.jsonc" => json {"label":"Nederlands"};
            "localization/nl/items/berry/item.jsonc" => json {
                "/price":8, "/icon":{"image":"ui/berry.ktx2","rect":[0,0,16,16],"size":[16,16]}
            };
        }
        // This layer's overlay sees the original price even for its own full item.
        f.overlay("dutch", r#"
            library.items["items/apple-gel"].price = original.items["items/berry"].price * 20;
        "#);
        f.overlay("swap", r#"
            library.items["items/berry"].text = original.items["items/apple-gel"].text;
            library.items["items/apple-gel"].text = original.items["items/berry"].text;
        "#);
        let message = |caption: &str| format!("message sold = \"{caption}\";\n");
        crate::check::install! { f;
            "base" {
                "ui/sign.bin" => bytes("English");
                "scripts/shop.sym" => bytes("script field;\n// localized messages\n");
                english => bytes(message("Sold!"));
            }
            "dutch" { "localization/nl/ui/sign.bin" => bytes("Winkel"); }
        }
        f.diff("dutch", table, &message("Sold!"), &message("Verkocht!"));
        f.put("edit", english, message("Sold out!"));

        let edit = "localization/nl/items/apple-gel/item.patch.jsonc";
        f.publish("dutch", translation, json!({"/text/name":"Appel","/text/description":"Vrucht"}));
        f.publish("edit", edit, json!({"text":{"name":"Appelgel"}}));
        let mods = f.packages(["dutch", "edit", "swap"])?;
        for (id, caption, sign, gel, copy) in [
            ("nl", "Verkocht!", "Winkel", "Berry", "Appelgel"),
            ("english", "Sold out!", "English", "Berry", "Apple Gel"),
        ] {
            let library = f.localized(&mods, id, "english")?;
            assert_eq!(library.languages()[1].label, "Nederlands");
            let mut snapshot = library.snapshot();
            let script = snapshot.read("scripts/shop.sym", 1024)?;
            assert!(std::str::from_utf8(&script)?.contains(caption));
            snapshot.verify("ui/sign.bin", 128, sign)?;
            let berry: Value = snapshot.json("items/berry/item.jsonc", 4096)?;
            let item: Value = snapshot.json(path, 4096)?;
            crate::observe!(id;
                berry["text"]["name"] => copy;
                berry["price"] => if id=="nl" {8} else {5};
                berry["icon"]["image"].as_str() => (id=="nl").then_some("ui/berry.ktx2");
                item["text"]["name"] => gel;
                item["text"]["description"] => "Fresh";
                item["price"] => 100;
            );
        }

        // A replacement discards the old translation. The next localized
        // change sees either that replacement or its new translated name.
        let [replace, rename] = f.packages(["replace", "rename"])?;
        item(&f, "replace", "apple-gel", 80, json!({"name":"Pear"}));
        f.publish("rename", edit, json!({"text":{"name":"Stoofpeer"}}));
        let stack = [mods[0].clone(), replace, rename];
        let check = |name: &str| -> Result<()> {
            let replaced = f.localized(&stack[..2], "nl", "english")?;
            let value: Value = replaced.snapshot().json(path, 4096)?;
            assert_eq!(value["text"], json!({"name":name}));
            let library = f.localized(&stack, "nl", "english")?;
            let value: Value = library.snapshot().json(path, 4096)?;
            assert_eq!(value["text"], json!({"name":"Stoofpeer"}));
            assert_eq!(value["price"], 80);
            let source = library.provenance(path, r#"$["text"]["name"]"#).unwrap();
            assert_eq!(source.path, edit);
            Ok(())
        };
        check("Pear")?;
        f.publish("replace", translation, json!({"/text/name":"Peer"}));
        check("Peer")?;
        #[cfg(feature = "media-export")]
        {
            expect_failure(f.check_packages(&mods, false), &["nl", "ui/berry.ktx2"]);
            for path in [
                "dutch/ui/berry.ktx2",
                "base/welcome.flac",
                "dutch/localization/japanese/welcome.flac",
            ] {
                f.write(path, b"unopened");
            }
            crate::observe!("language pair coverage";
                f.check_packages(&mods, false)? => ["english/english", "english/japanese", "nl/english"];
                f.check_packages(&mods, true)?.iter().any(|pair| pair == "nl/japanese");
            );

            // A table diff must be checked even when the script has no diff of its own.
            let patch = format!("{table}.patch");
            f.put("dutch", &patch, "invalid diff");
            expect_failure(f.check_packages(&mods, false), &[&patch]);
        }
    }

    collection_members_are_independent_across_layers_and_languages {
        let bank = "audio/sounds/speech/battle/guy.collection.jsonc";
        let voice = "audio/sounds/speech/battle/guy/line-498/sound.jsonc";
        let apple = "items/apple/item.jsonc";
        let other_voice = voice.replace("498", "499");
        let french = format!("localization/french/{apple}");
        let translation_bank = "localization/french/items.collection.jsonc";
        let price_patch = "items/apple/item.patch.sym";
        let pomme = json!({"/text/name":"Pomme"});
        crate::check::install! { f;
            "base" {
                bank => json {
                    (voice): {"kind":"voice", "source":"audio/498.flac"},
                    (other_voice.clone()): {"kind":"voice", "source":"audio/499.flac"}
                };
                "items.collection.jsonc" => json {
                    (apple): {"category":"gel","price":100,"text":{"name":"Apple","description":"Fruit"}},
                    "localization/english/items/apple/item.jsonc": {"/text/description":"Fresh fruit"},
                    "bindings/items.jsonc": {"1":"items/apple"}
                };
                translation_bank => json {(french.clone()):pomme};
            }
            "mod" {
                voice => json {"kind":"voice","source":"audio/mod.flac"};
                price_patch => change("Item", "value.price = 250;");
            }
        }
        for (base, modification) in f.layered_sources("mod")? {
            let library = Library::from_sources_with_languages(
                base,
                &[("mod".into(), modification)],
                "french",
                "english",
            )?;
            let mut snapshot = library.snapshot();
            assert!(!library.contains_key(bank));
            for (path, expected) in [
                (voice, "audio/mod.flac"),
                (other_voice.as_str(), "audio/499.flac"),
            ] {
                assert_eq!(
                    snapshot.json::<Value>(path, 4096)?["source"],
                    expected,
                    "{path}"
                );
            }
            let value = snapshot.json::<Value>(apple, 4096)?;
            assert_eq!(value["price"], 250);
            assert_eq!(value["text"]["name"], "Pomme");
            for (property, source) in [
                (r#"$["text"]["name"]"#, translation_bank),
                (r#"$["price"]"#, price_patch),
            ] {
                assert_eq!(
                    library.provenance(apple, property).unwrap().path,
                    source,
                    "{property}"
                );
            }
        }

        let edit = "localization/french/items/apple/item.patch.jsonc";
        f.publish("edit", edit, json!({"text":{"name":"Fruit"}}));
        f.publish(
            "mod",
            &format!("localization/english/{voice}"),
            json!({"/source":"audio/english.flac"}),
        );
        let mods = f.packages(["edit", "mod"])?;
        let library = f.localized(&mods, "french", "english")?;
        assert_eq!(
            library.snapshot().json::<Value>(apple, 4096)?["text"]["name"],
            "Fruit"
        );
        #[cfg(feature = "media-export")]
        {
            use crate::media::export::translation;
            let names = editable::list(&f.path("base"), &mods)?;
            assert!(names.contains(&french));
            assert!(!names.contains(price_patch));
            assert!(!names.contains(edit));
            use Destination::*;
            f.destinations(&[], &french, &[Conflict(&mods[0], edit)])?;
            f.destinations(&mods, apple, &[Conflict(&mods[1], "item.patch.sym")])?;
            f.destinations(
                &mods,
                &french,
                &[Conflict(&mods[0], edit), Write(&mods[1], &french)],
            )?;
            // The French patch changes only the name. The English description
            // and the shared price patch must not pin those fields in French.
            let translated =
                |library: &Library, path: &str| decode::<Value>(&translation(library, path)?.bytes);
            let english = f.open(&["edit", "mod"])?;
            crate::observe!("collection export";
                translated(&library,apple)?=>json!({"/text/name":"Fruit"});
                translated(&library,voice)?=>json!({"/source":"audio/english.flac"});
                translated(&english,apple)?=>json!({"/text/description":"Fresh fruit"});
            );
        }
    }

    collections_reject_ambiguous_or_unsafe_owners {
        let row = json!({"category":"gel","price":100,"text":{"name":"Apple"}});
        f.base(
            "items.collection.jsonc",
            json!({"items/apple/item.jsonc":row}),
        );
        item(&f, "base", "apple", 80, json!({"name":"Apple"}));
        f.rejects(&[], &["items/apple/item.jsonc", "items.collection.jsonc"]);
        for key in [
            "../escape.jsonc",
            "content.jsonc",
            "nested.collection.jsonc",
            "localization/french/language.jsonc",
            "items/.hidden/item.jsonc",
            "apple",
        ] {
            let f = Fixture::new();
            f.base("items.collection.jsonc", json!({(key):row}));
            assert!(f.open(&[]).is_err(), "{key}");
        }
        let f = Fixture::new();
        crate::check::install! { f, "base";
            "_packed/pages.ktx2" => bytes(b"unopened");
            "sprites.collection.jsonc" => json {
                "sparks#blue": {"source":"_packed/pages.ktx2"},
                "Sparks#red": {"source":"_packed/pages.ktx2"}
            };
        }
        f.rejects(&[], &["case-conflicting content paths"]);
    }
}
