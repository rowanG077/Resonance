use super::*;
use crate::observe;
use crate::{
    animation::{
        Interpolation, NodeTrack, Skeleton,
        fixture::{clip, keys},
        transform_point,
    },
    check::mesh,
    library::tests::{Fixture, expect_failure},
    prepared::Files,
};
use serde_json::json;

#[test]
fn costume_animation_groups_share_edits_and_keep_independent_parts_explicit() -> Result<()> {
    let idle =
        json!({"resource_slot":0,"motion":"idle.glb","pose_chains":["cape-left","cape-right"]});
    let source = json!({
        "parts":[
            {"mesh":"body.glb","clips":[idle]},
            {"mesh":"outline.glb","resource":1,"clips":[idle]},
            {"mesh":"accessory.glb","resource":2,"clips":[{"resource_slot":0,"motion":"accessory.glb"}]}
        ],
        "victory":{"file":"victory.json","costume":"formal"}
    });
    let mut definition: PartyDefinition = crate::check::compare(source.clone())?;
    let before = definition.parts.clone();
    for part in &mut definition.parts[..2] {
        part.clips[0].motion = "edited.glb".into();
        part.clips[0].pose_chains = vec!["hair".into()];
    }
    let published: PartyDefinition = crate::check::decoded(crate::check::wire(&definition)?)?;
    for (old, part) in before.iter().zip(&published.parts).take(2) {
        assert_eq!(old.clips[0].motion, "idle.glb");
        assert_eq!(part.clips[0].motion, "edited.glb");
        assert_eq!(part.clips[0].pose_chains, ["hair"]);
    }
    assert_eq!(published.parts[0].clips, published.parts[1].clips);
    assert_eq!(published.parts[2].clips, before[2].clips);
    assert_eq!(published.parts.len(), 3);
    // Each binding now has a structural owner. An extra grouping section
    // cannot redirect a clip or add another declaration of the same slot.
    crate::check::reject_changes::<PartyDefinition>(
        &source,
        [
            ("/parts/0/clips", json!([idle, idle])),
            ("/parts/1/clips/0/resource_slot", json!(65536)),
            ("/parts/2/clips", json!([{}])),
            ("/animations", json!([{"parts":[0,1],"clips":[idle]}])),
        ],
    );

    // The selected wings are a complete admitted field Model, including owner
    // metadata; battle projects its parts without reparsing a smaller wire.
    let f = Fixture::new();
    let wings = crate::field::document::ModelKey::new("models/field/test-wings")?;
    let party = PartyKey::new("battle/party/test")?;
    crate::check::install! { f, "base";
        "characters/test/character.jsonc" => json {"name":"Test"};
        party.entry_path() => json {
            "parts":[{"mesh":"body.glb"}], "wings":wings,
            "victory":{"file":"victory.jsonc","costume":"default"}
        };
        wings.entry_path() => json {
            "character":"characters/test", "native_resource":131428,
            "parts":[{"mesh":"wings.glb","clips":([12,36,40].map(|slot|json!({
                "motion":"wings-motion.glb","resource_slot":slot,"duration_seconds":99
            })))}]
        };
    }
    let geometry = mesh(&["root"])?;
    for path in ["base/body.glb", "base/wings.glb"] {
        f.write(path, &geometry);
    }
    f.write(
        "base/wings-motion.glb",
        clip(30., []).encode(&Skeleton::single("root"))?,
    );
    let mut snapshot = f.open(&[])?.prepare(Diagnostics::new(true), &|| false);
    let captured = capture_party(&mut snapshot, &party)?;
    let wing = captured.wings.context("selected wings were not prepared")?;
    assert_eq!(wing.bone_names, ["root"]);
    let slots: Vec<_> = wing
        .clips
        .iter()
        .map(|clip| (clip.resource_slot, clip.duration_seconds))
        .collect();
    observe!(slots => [(12, 1.), (36, 1.), (40, 1.)], snapshot.contains_key(&wings.entry_path()));
    Ok(())
}

#[test]
fn trail_edits_follow_named_joints_and_shared_or_inline_materials() -> Result<()> {
    let mut definition = json!({
        "parts":{"0":{"layers":[{
            "resource":0,"mesh":"blade.glb","textures":[],"materials":[],
            "animation":null,"attached_to":null,"additive":false
        }]}},
        "trails":{"0":{"joints":["blade-base","blade-tip"],"material":"blue"}}
    });
    let mut files = Files::default();
    let palette = |color| serde_json::to_vec(&json!({"blue":{"color":color}})).map(Into::into);
    files.insert("blade.glb".into(), mesh(&["blade-tip", "blade-base"])?);
    files.insert(trails::MATERIALS.into(), palette([0.25, 0.25, 0.75])?);
    let load = |definition: &serde_json::Value, files: &Files, diagnostics: &Diagnostics| {
        read_weapon(
            serde_json::from_value(definition.clone())?,
            diagnostics,
            files,
        )
    };
    let strict = Diagnostics::new(true);
    let before = load(&definition, &files, &strict)?;
    assert_eq!(before.trails[&0].bones, [1, 0]);
    assert_eq!(before.trails[&0].material.color, [0.25, 0.25, 0.75]);
    files.insert("blade.glb".into(), mesh(&["blade-base", "blade-tip"])?);
    files.insert(trails::MATERIALS.into(), palette([1., 0., 0.])?);
    let edited = load(&definition, &files, &strict)?;
    observe!(edited.trails[&0].bones => [0, 1], edited.trails[&0].material.color => [1., 0., 0.]);

    // An inline custom material needs no palette file. Ordered repeated points
    // remain useful for a tapered ribbon and must not be sorted or deduplicated.
    files.remove(trails::MATERIALS);
    definition["trails"]["0"]["material"] = json!({"color":[0,1,0],"additive":false});
    definition["trails"]["0"]["joints"] = json!(["blade-tip", "blade-base", "blade-tip"]);
    let custom = load(&definition, &files, &strict)?;
    observe!(custom.trails[&0].bones => [1, 0, 1], !custom.trails[&0].material.additive);
    definition["trails"]["0"]["joints"][0] = "missing".into();
    let tolerant = Diagnostics::default();
    let broken = load(&definition, &files, &tolerant)?;
    assert!(broken.trails.is_empty() && !broken.parts.is_empty());
    assert!(tolerant.has_errors());
    let reject = |files: &Files, definition: &serde_json::Value, reason: &str| {
        expect_failure(load(definition, files, &strict), &[reason]);
    };
    reject(&files, &definition, "absent joint missing");
    let trail = &mut definition["trails"]["0"];
    trail["joints"] = json!(["blade-tip", "blade-tip"]);
    files.insert("blade.glb".into(), mesh(&["blade-tip", "blade-tip"])?);
    reject(&files, &definition, "ambiguous joint blade-tip");
    files.insert("blade.glb".into(), mesh(&["blade-base", "blade-tip"])?);
    definition["trails"]["0"]["material"] = "unknown".into();
    files.insert(trails::MATERIALS.into(), (&b"{}"[..]).into());
    reject(&files, &definition, "unknown trail material unknown");
    let tolerant = load(&definition, &files, &Diagnostics::default())?;
    assert!(tolerant.trails.is_empty());
    Ok(())
}

#[test]
fn model_edits_supply_combat_rigs_and_named_attachments_without_sidecars() -> Result<()> {
    let mut geometry = json!({
        "asset":{"version":"2.0"}, "scenes":[{"nodes":[1]}], "scene":0,
        "nodes":[
            {"name":"blade-tip", "extras":{"resonance_bone":1},
                "matrix":[1,0,0,0, 0,1,0,0, 0,0,1,0, 2,0,0,1]},
            {"name":"hilt", "extras":{"resonance_bone":0}, "children":[0], "translation":[5,0,0]}
        ]
    });
    let glow = mesh(&["glow"])?;
    let mut definition = json!({
        "attachment_nodes":{"0":"blade-tip"}, "independent_layers":[3],
        "layers":[
            {"resource":2,"mesh":"blade.glb","textures":[],"materials":[],
             "animation":null,"attached_to":null,"additive":false},
            {"resource":3,"mesh":"glow.glb","textures":[],"materials":[],
             "animation":null,"attached_to":null,"additive":true}
        ]
    });
    let load =
        |definition: &serde_json::Value, geometry: &serde_json::Value| -> Result<ModelPart> {
            let mut files = Files::default();
            files.insert("model.json".into(), serde_json::to_vec(definition)?.into());
            files.insert(
                "blade.glb".into(),
                resonance_formats::gltf::pack_glb(geometry, &[])?.into(),
            );
            files.insert("glow.glb".into(), glow.clone());
            serde_json::from_value::<Model>(definition.clone())?.prepare(&files)
        };
    let original = load(&definition, &geometry)?;
    crate::observe!("base attachments and layer skeletons";
        original.rig.attachments[&0] => 1;
        original.layer_skeletons.keys().copied().collect::<Vec<_>>() => [3];
        original.layer_skeletons[&3].bones[0].name => "glow";
    );
    let position = |model: &ModelPart| -> Result<[f32; 3]> {
        Ok(transform_point(
            model.rig.skeleton.bind_pose()?.global[usize::from(model.rig.attachments[&0])],
            [0.; 3],
        ))
    };
    assert_eq!(position(&original)?, [7., 0., 0.]);
    geometry["nodes"][1]["translation"] = json!([25, 0, 0]);
    let edited = load(&definition, &geometry)?;
    assert_eq!(position(&edited)?, [27., 0., 0.]);
    let published = serde_json::to_value(Model::try_from(edited)?)?;
    crate::observe!("editable model has no prepared rig";
        published.get("model").is_none() && published.get("rig").is_none();
        published["attachment_nodes"] => definition["attachment_nodes"];
        published["independent_layers"] => json!([3]);
        !serde_json::to_string(&published)?.contains("bones");
    );

    // Ordinary editor group nodes stay in the hierarchy even though gameplay
    // indexes only the actual joints. Their transforms also survive animation.
    geometry["nodes"].as_array_mut().unwrap().extend([
        json!({"name":"Armature", "translation":[100,0,0], "children":[1]}),
        json!({"name":"Grip adjustment", "translation":[10,0,0], "children":[0]}),
    ]);
    geometry["nodes"][1]["children"] = json!([3]);
    geometry["scenes"][0]["nodes"] = json!([2]);
    let grouped = load(&definition, &geometry)?;
    assert_eq!(grouped.rig.skeleton.bones[1].parent, Some(0));
    assert_eq!(position(&grouped)?, [137., 0., 0.]);
    let motion = clip(
        30.,
        [NodeTrack {
            translation: Some(keys(
                Interpolation::Linear,
                [0., 1.],
                [[25., 0., 0.], [35., 0., 0.]],
            )),
            ..Default::default()
        }],
    );
    let skeleton = &grouped.rig.skeleton;
    crate::observe!("attachment point at frame 30";
        skeleton.sample_point(&motion, 30., 1, [0.; 3])? => [147., 0., 0.];
        transform_point(crate::animation::pose::Palette::sample(skeleton, &motion, 30.)?[1], [0.; 3]) => [147., 0., 0.];
    );
    for children in [[1, 2], [1, 0]] {
        let mut invalid = geometry.clone();
        invalid["nodes"][2]["children"] = json!(children);
        assert!(
            load(&definition, &invalid).is_err(),
            "accepted children {children:?}"
        );
    }
    definition["attachment_nodes"]["0"] = "missing".into();
    expect_failure(load(&definition, &geometry), &["absent joint missing"]);
    definition["attachment_nodes"]["0"] = "blade-tip".into();
    definition["independent_layers"] = json!([99]);
    expect_failure(
        load(&definition, &geometry),
        &["independent layer is absent"],
    );
    definition["independent_layers"] = json!([3]);
    geometry["nodes"][0]["matrix"][4] = 0.5.into();
    assert!(
        load(&definition, &geometry).is_err(),
        "unsupported shear must not silently change combat geometry"
    );
    Ok(())
}
