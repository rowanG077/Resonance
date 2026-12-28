use super::*;
use crate::library::{Library, Mod};
use serde_json::{Value, json};
use std::{fs, path::Path};

fn write(root: &Path, path: &str, value: Value) -> Result<()> {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(path, serde_json::to_vec(&value)?)?;
    Ok(())
}

#[test]
fn named_rosters_aliases_and_banks_preserve_order_targets_and_mod_capture() -> Result<()> {
    let base = tempfile::tempdir()?;
    let edits = tempfile::tempdir()?;
    write(
        base.path(),
        crate::library::DESCRIPTOR,
        json!({"version":crate::library::VERSION,"game":crate::library::GAME}),
    )?;
    write(
        base.path(),
        MODELS,
        json!({"1":"models/field/hero","2":"models/field/story"}),
    )?;
    write(
        base.path(),
        MODEL_GROUPS,
        json!({"party":{
            "models":[{"model":"models/field/hero"},{"model":"models/field/story"}],
            "native_models":{"1":"models/field/hero","2":"models/field/story"}
        }}),
    )?;
    fs::create_dir_all(base.path().join("media/hero"))?;
    fs::write(base.path().join("media/hero/body.ktx2"), b"body")?;
    for name in ["hero", "story", "zz-absent", "local"] {
        write(
            base.path(),
            &format!("models/field/{name}/model.jsonc"),
            json!({"parts":[{"mesh":"body.glb","textures":["hero#body"],
                "clips":[{"motion":"base.glb","slots":[12],"banks":[77]}]}]}),
        )?;
    }
    fs::write(
        base.path().join("body.glb"),
        resonance_asset_writer::gltf::pack_glb(
            &json!({"asset":{"version":"2.0"},"nodes":[{"name":"root","extras":{"resonance_bone":0}}]}),
            &[],
        )?,
    )?;
    fs::write(base.path().join("media/hero/wave.glb"), b"unopened")?;
    write(
        base.path(),
        ANIMATIONS,
        json!({
            "77":{"name":"greeting","resource":78},
            "78":{"name":"Welcome: alternate","resource":79},
            "79":{"name":"wave","motion":"hero#wave"}
        }),
    )?;
    write(
        base.path(),
        ANIMATION_BINDINGS,
        json!({"rigs":{"body.glb":[{"id":0,"name":"root"}]},
            "tracks":{"79":[{"id":0,"name":"root"}]},
            "joint_maps":{"hero/to/hero":{"root":"root"}},"banks":{"77":[
            {"actors":["models/field/hero","models/field/zz-absent"],"parts":[0],"motion":"hello.glb","joint_map":"hero/to/hero"},
            {"actors":["models/field/story"],"parts":[0],"motion":"story.glb","resource_slot":8},
            {"actors":["models/field/story"],"parts":[0],"motion":"story-later.glb","resource_slot":4}
        ]}}),
    )?;
    let selection = json!({"models":[{"group":"party"},{"model":"models/field/local"}],
        "native_models":{"9":"models/field/local"},"animations":["greeting"],
        "local_animations":{"88":[{"actors":["models/field/story"],"parts":[0],"motion":"local.glb"}]}});
    write(
        base.path(),
        "fields/fixture/actors.jsonc",
        selection.clone(),
    )?;
    let assemble = |snapshot: &mut crate::library::Snapshot| -> Result<_> {
        let actors: Actors = snapshot.json("fields/fixture/actors.jsonc", 65536)?;
        let namespace = snapshot.library().clone();
        actors.assemble(&namespace, snapshot, None)
    };
    let library = Library::open(base.path(), &[])?;
    let mappings = library.document::<AnimationMappings>(ANIMATIONS)?;
    assert_eq!(mappings.target(77)?, "greeting");
    assert_eq!(mappings.resource(77)?, 79);
    assert_eq!(mappings.motion(77)?, "hero#wave");
    let handles = library.catalogue::<Model>()?;
    let hero = u32::try_from(handles.resolve(&ModelKey::new("models/field/hero")?)?)?;
    assert_eq!(hero, 0, "catalogue handle zero is a real model");
    let story = u32::try_from(handles.resolve(&ModelKey::new("models/field/story")?)?)?;
    let local = u32::try_from(handles.resolve(&ModelKey::new("models/field/local")?)?)?;
    let mut captured = library.snapshot();
    let (actors, routes) = assemble(&mut captured)?;
    assert_eq!(
        actors.iter().map(|a| a.resource).collect::<Vec<_>>(),
        [hero, story, local]
    );
    assert_eq!(routes[&9], local);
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
    write(
        edits.path(),
        "models/field/story/model.jsonc",
        json!({"parts":[{"mesh":"body.glb","translation":[25,0,0]}]}),
    )?;
    write(
        edits.path(),
        MODEL_GROUPS,
        json!({"party":{
            "models":[{"model":"models/field/story"},{"model":"models/field/hero"}]
        }}),
    )?;
    let modified = Library::open(
        base.path(),
        &[Mod {
            name: "actor edits".into(),
            root: edits.path().into(),
        }],
    )?;
    let after = assemble(&mut modified.snapshot())?.0;
    assert_eq!(
        after.iter().map(|a| a.resource).collect::<Vec<_>>(),
        [story, hero, local]
    );
    assert_eq!(after[0].parts[0].translation, [25., 0., 0.]);
    assert_eq!(after[1].parts[0].translation, [0.; 3]);
    assert_eq!(assemble(&mut captured)?.0[0].resource, hero);
    // Visibility belongs to the selected model, while native routes remain explicit.
    let selected: Actors = serde_json::from_value(json!({"models":["models/field/hero",
        {"model":"models/field/hero","hidden_geometry":[]}],"native_models":{"0":"models/field/hero"}}))?;
    let (actors, routes) = selected.assemble(&modified, &mut captured, None)?;
    assert_eq!(actors.len(), 1);
    assert_eq!(routes[&0], hero);
    Ok(())
}

#[test]
fn actor_documents_reject_ambiguous_names_recursion_and_old_numeric_selections() -> Result<()> {
    let aliases: ModelMappings =
        serde_json::from_str(r#"{"1":"models/field/hero","2":"models/field/hero"}"#)?;
    let hero = aliases.target(1)?;
    assert_eq!(aliases.target(2)?, hero);
    assert!(aliases.original(hero).is_err());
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
    assert!(serde_json::from_value::<Actors>(json!({"models":[1]})).is_err());
    assert!(serde_json::from_value::<Actors>(json!({"animations":[77]})).is_err());
    for invalid in [
        json!({"77":"greeting"}),
        json!({"77":{"name":"greeting","resource":78}}),
        json!({"77":{"name":"greeting","resource":78},"78":{"name":"wave","resource":77}}),
        json!({"77":{"name":"greeting","resource":78,"motion":"wave.glb"},
               "78":{"name":"wave","motion":"wave.glb"}}),
    ] {
        assert!(
            serde_json::from_value::<AnimationMappings>(invalid.clone()).is_err(),
            "{invalid}"
        );
    }
    assert!(
        serde_json::from_value::<AnimationBinding>(
            json!({"actors":[1],"parts":[0],"motion":"a.glb"})
        )
        .is_err()
    );
    assert!(serde_json::from_value::<ModelGroup>(json!({"models":[{"group":"party"}]})).is_err());
    let default: AnimationBinding = serde_json::from_value(
        json!({"actors":["models/field/hero"],"parts":[0],"motion":"a.glb"}),
    )?;
    assert_eq!(default.resource_slot, 12);
    assert!(
        serde_json::to_value(&default)?
            .get("resource_slot")
            .is_none()
    );
    let explicit: AnimationBinding = serde_json::from_value(
        json!({"actors":["models/field/hero"],"parts":[0],"motion":"a.glb","resource_slot":8}),
    )?;
    assert_eq!(serde_json::to_value(explicit)?["resource_slot"], 8);
    let root = tempfile::tempdir()?;
    write(
        root.path(),
        crate::library::DESCRIPTOR,
        json!({"version":crate::library::VERSION,"game":crate::library::GAME}),
    )?;
    write(root.path(), MODEL_GROUPS, json!({}))?;
    let library = Library::open(root.path(), &[])?;
    let error = Actors::expand_models(
        vec![ModelBinding::Group {
            group: "party".into(),
        }],
        ModelMappings::default(),
        &library,
    )
    .unwrap_err();
    assert!(error.to_string().contains("unknown model group party"));
    Ok(())
}
