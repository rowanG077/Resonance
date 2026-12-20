use super::*;
use crate::library::tests::Fixture;
use crate::observe;
use serde_json::json;

#[test]
fn named_rosters_aliases_and_banks_preserve_order_targets_and_mod_capture() -> Result<()> {
    let f = Fixture::new();
    let bindings = json!({
        "1":"models/field/hero", "2":"models/field/story",
        "603979777":"models/field/local"
    });
    crate::check::install! { f, "base";
        MODELS => value(&bindings);
        MODEL_GROUPS => json {"party":[
                {"model":"models/field/hero","selector":1},
                {"model":"models/field/story","selector":2}
            ]};
        "media/hero/body.ktx2" => bytes(b"body");
    }
    for name in ["hero", "story", "zz-absent", "local"] {
        f.base(
            &format!("models/field/{name}/model.jsonc"),
            json!({"parts":[{"mesh":"body.glb","textures":["hero#body"],
                "clips":[{"motion":"base.glb","resource_slot":12,"animation_resource":77}]}]}),
        );
    }
    f.write("base/body.glb", crate::check::mesh(&["root"])?);
    f.write("base/media/hero/wave.glb", b"unopened");
    f.base(ANIMATIONS, json!({
        "rigs":{"body.glb":[{"id":0,"name":"root"}]},
        "joint_maps":{"hero/to/hero":{"root":"root"}},
        "banks": {
            "77":{"name":"greeting","source":{"resource":78},"bindings":[
                {"actors":["models/field/hero","models/field/zz-absent"],
                    "parts":[0],"motion":"hello.glb","joints":"hero/to/hero"},
                {"actors":["models/field/story"],"parts":[0],"motion":"story.glb","resource_slot":8},
                {"actors":["models/field/story"],"parts":[0],"motion":"story-later.glb",
                    "resource_slot":4}
            ]},
            "78":{"name":"Welcome: alternate","source":{"resource":79}},
            "79":{"name":"wave","source":{"motion":"hero#wave","tracks":[{"id":0,"name":"root"}]}}
        }
    }));
    let selection = json!({"models":[{"group":"party"},{"model":"models/field/local","selector":9}],
        "animations":["greeting"],
        "local_animations":{"88":[{"actors":["models/field/story"],"parts":[0],"motion":"local.glb"}]}});
    f.base("fields/fixture/actors.jsonc", selection);
    let assemble = |snapshot: &mut crate::library::Snapshot| -> Result<_> {
        let actors: Actors = snapshot.json("fields/fixture/actors.jsonc", 65536)?;
        actors.assemble(snapshot, None)
    };
    let library = f.open(&[])?;
    let mappings = library.document::<AnimationMappings>(ANIMATIONS)?;
    assert_eq!(mappings.target(77)?, "greeting");
    assert_eq!(mappings.resource(77)?, 79);
    assert_eq!(mappings.motion(77)?, "hero#wave");
    let handles = library.catalogue::<Model>()?;
    let handle = |name| -> Result<u32> {
        Ok(u32::try_from(handles.resolve(&ModelKey::new(
            format!("models/field/{name}"),
        )?)?)?)
    };
    let (hero, story, local) = (handle("hero")?, handle("story")?, handle("local")?);
    assert_eq!(hero, 0, "catalogue handle zero is a real model");
    let mut captured = library.snapshot();
    let (actors, routes) = assemble(&mut captured)?;
    let standalone = library.native_key::<Model>(model_selector(1))?;
    crate::observe!("local model routing";
        standalone.as_str() => "models/field/local";
        library.document::<ModelMappings>(MODELS)?.original(&standalone)? => model_selector(1);
        routes[&1] => hero;
        routes[&model_selector(1)] => local;
        actors.iter().map(|a| a.resource).collect::<Vec<_>>() => [hero, story, local];
        routes[&9] => local;
    );
    let texture = &actors[0].parts[0].textures[0];
    assert_eq!(texture, "hero#body");
    assert_eq!(&*captured.read(texture, 65536)?, b"body");
    assert_eq!(actors[0].parts[0].clips.len(), 1);
    assert_eq!(actors[0].parts[0].clips[0].motion, "hello.glb");
    let fallback = &actors[2].parts[0].clips[0];
    assert_eq!(fallback.animation_resource, Some(77));
    assert_eq!(fallback.motion, "hero#wave");
    assert_eq!(
        actors[0].parts[0].clips[0].joints.get("root"),
        Some(&Some("root".into()))
    );
    assert_eq!(
        actors[1].parts[0]
            .clips
            .iter()
            .map(|c| (c.animation_resource, c.resource_slot, c.motion.as_str()))
            .collect::<Vec<_>>(),
        [
            (Some(77), 8, "story.glb"),
            (Some(77), 4, "story-later.glb"),
            (Some(77), 12, "base.glb"),
            (Some(88), 12, "local.glb")
        ]
    );
    crate::check::install! { f, "actor edits";
        "models/field/story/model.jsonc" => json {"parts":[{"mesh":"body.glb","translation":[25,0,0]}]};
        MODEL_GROUPS => json {"party":[{"model":"models/field/story"},{"model":"models/field/hero"}]};
    }
    let modified = f.open(&["actor edits"])?;
    let after = assemble(&mut modified.snapshot())?.0;
    let original = assemble(&mut captured)?.0;
    crate::observe!("actor selection after rebinding";
        after.iter().map(|a| a.resource).collect::<Vec<_>>() => [story, hero, local];
        after[0].parts[0].translation => [25., 0., 0.];
        after[1].parts[0].translation => [0.; 3];
        original[0].resource => hero;
        original[1].parts[0].translation => [0.; 3];
    );
    // Visibility belongs to the selected model, while native routes remain explicit.
    let selected: Actors = serde_json::from_value(json!({"models":["models/field/hero",
        {"model":"models/field/hero","selector":0,"hidden_geometry":[]}]}))?;
    let (actors, routes) = selected.assemble(&mut modified.snapshot(), None)?;
    observe!(actors.len() => 1, routes[&0] => hero);
    Ok(())
}

#[test]
fn actor_documents_reject_ambiguous_names_recursion_and_old_numeric_selections() -> Result<()> {
    let aliases: ModelMappings =
        serde_json::from_str(r#"{"1":"models/field/hero","2":"models/field/hero"}"#)?;
    let hero = aliases.target(1)?;
    observe!(aliases.target(2)? => hero, aliases.original(hero).is_err());
    for invalid in [
        r#"{"1":"models/field/a","1":"models/field/b"}"#,
        r#"{"01":"models/field/hero"}"#,
        r#"{"1":"models/field/../outside"}"#,
        r#"{"1":{"name":"hero","model":"hero"}}"#,
    ] {
        assert!(
            serde_json::from_str::<ModelMappings>(invalid).is_err(),
            "{invalid}"
        );
    }
    crate::check::unreadable::<Actors>(&json!({"models":[1]}));
    crate::check::unreadable::<Actors>(&json!({"animations":[77]}));
    let bank = |source| json!({"name":"greeting","source":source});
    let alias = bank(json!({"resource":78}));
    let wave = |source| json!({"name":"wave","source":source});
    for invalid in [
        json!({"77":"greeting"}),
        json!({"77":alias}),
        json!({"77":alias,"78":wave(json!({"resource":77}))}),
        json!({"77":bank(json!({"resource":78,"motion":"wave.glb"})),
               "78":wave(json!({"motion":"wave.glb"}))}),
    ] {
        let doc = json!({"banks":invalid});
        crate::check::unreadable::<AnimationMappings>(&doc);
    }
    crate::observe!("actor mapping formats";
        serde_json::from_value::<AnimationBinding>(json!({"actors":[1],"parts":[0],"motion":"a.glb"})).is_err();
        serde_json::from_value::<ModelGroup>(json!([{"group":"party"}])).is_err();
    );
    let default: AnimationBinding = serde_json::from_value(
        json!({"actors":["models/field/hero"],"parts":[0],"motion":"a.glb"}),
    )?;
    crate::observe!("default animation resource slot";
        default.resource_slot => 12;
        serde_json::to_value(&default)?.get("resource_slot").is_none();
    );
    let explicit: AnimationBinding = serde_json::from_value(
        json!({"actors":["models/field/hero"],"parts":[0],"motion":"a.glb","resource_slot":8}),
    )?;
    assert_eq!(serde_json::to_value(explicit)?["resource_slot"], 8);
    let f = Fixture::new();
    f.base(MODEL_GROUPS, json!({}));
    let library = f.open(&[])?;
    let error = Actors {
        models: vec![ModelBinding::Group {
            group: "party".into(),
        }],
        ..Default::default()
    }
    .expand_models(&library)
    .unwrap_err();
    assert!(error.to_string().contains("unknown model group party"));
    Ok(())
}
