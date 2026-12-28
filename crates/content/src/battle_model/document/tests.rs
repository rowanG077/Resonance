use super::*;
use crate::{animation::transform_point, media::plain};
use serde_json::json;
use std::sync::Arc;

#[test]
fn costume_animation_groups_share_edits_and_keep_independent_parts_explicit() -> Result<()> {
    let mut definition: PartyDefinition = serde_json::from_value(json!({
        "parts": [
            {"resource":0,"mesh":"body.glb","textures":[],"materials":[]},
            {"resource":1,"mesh":"outline.glb","textures":[],"materials":[]},
            {"resource":2,"mesh":"accessory.glb","textures":[],"materials":[]}
        ],
        "animations":[
            {"parts":[0,1],"clips":[{"slots":[0],"motion":"idle.glb","pose_chains":["cape-left","cape-right"]}]},
            {"parts":[2],"clips":[{"slots":[0],"motion":"accessory.glb"}]}
        ],
        "victory":{"file":"victory.json","costume":"formal"}
    }))?;
    let before = definition.clone().take_model_parts()?;
    definition.animations[0].clips[0].motion = "edited.glb".into();
    definition.animations[0].clips[0].pose_chains = vec!["hair".into()];
    let after = definition.clone().take_model_parts()?;
    for index in [0, 1] {
        assert_eq!(before[index].clips[0].motion, "idle.glb");
        assert_eq!(after[index].clips[0].motion, "edited.glb");
        assert_eq!(after[index].clips[0].pose_chains, ["hair"]);
    }
    assert_eq!(after[2].clips, before[2].clips);
    let mut republished = after;
    let groups = take_part_animations(&mut republished);
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].parts, [0, 1]);
    assert!(republished.iter().all(|part| part.clips.is_empty()));
    definition.animations[1].parts.push(0);
    assert!(
        definition
            .clone()
            .take_model_parts()
            .unwrap_err()
            .to_string()
            .contains("multiple animation groups")
    );
    definition.animations[1].parts = vec![3];
    assert!(
        definition
            .clone()
            .take_model_parts()
            .unwrap_err()
            .to_string()
            .contains("missing party animation part")
    );
    definition.animations[1].parts.clear();
    assert!(definition.clone().take_model_parts().is_err());
    definition.animations[1].parts = vec![2];
    definition.parts[0].clips = before[0].clips.clone();
    assert!(
        definition
            .clone()
            .take_model_parts()
            .unwrap_err()
            .to_string()
            .contains("animations section")
    );

    // The selected wings are a complete admitted field Model, including owner
    // metadata; battle projects its parts without reparsing a smaller wire.
    let root = tempfile::tempdir()?;
    let wings = crate::field::document::ModelKey::new("models/field/test-wings")?;
    let party = PartyKey::new("battle/party/test")?;
    for (path, value) in [
        (
            crate::library::DESCRIPTOR.to_owned(),
            json!({
                "version":crate::library::VERSION,"game":crate::library::GAME
            }),
        ),
        (
            "characters/test/character.jsonc".into(),
            json!({"name":"Test"}),
        ),
        (
            party.entry_path(),
            json!({
            "parts":[{"mesh":"body.glb"}], "wings":wings,
                "victory":{"file":"victory.jsonc","costume":"default"}
            }),
        ),
        (
            wings.entry_path(),
            json!({
                "character":"characters/test", "native_resource":131428,
                "parts":[{"mesh":"wings.glb","clips":[{
                    "motion":"wings-motion.glb","slots":[12,36,40],"duration_seconds":99
                }]}]
            }),
        ),
    ] {
        let path = root.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, serde_json::to_vec(&value)?)?;
    }
    let geometry = resonance_asset_writer::gltf::pack_glb(
        &json!({"asset":{"version":"2.0"},"nodes":[{
            "name":"root","extras":{"resonance_bone":0}
        }]}),
        &[],
    )?;
    for mesh in ["body.glb", "wings.glb"] {
        std::fs::write(root.path().join(mesh), &geometry)?;
    }
    std::fs::write(
        root.path().join("wings-motion.glb"),
        crate::animation::Motion {
            duration_frames: 30.,
            tracks: vec![],
        }
        .encode(&crate::animation::Skeleton::single("root"))?,
    )?;
    let library = crate::library::Library::open(root.path(), &[])?;
    let mut snapshot = library.snapshot();
    let (_, captured) = capture_party(&mut snapshot, &party, &Diagnostics::new(true), &|| false)?;
    let wing = captured.wings.context("selected wings were not prepared")?;
    assert_eq!(wing.bone_names, ["root"]);
    assert_eq!(
        wing.clips
            .iter()
            .map(|clip| clip.resource_slot)
            .collect::<Vec<_>>(),
        [12, 36, 40]
    );
    assert!(wing.clips.iter().all(|clip| clip.duration_seconds == 1.));
    assert!(snapshot.contains_key(&wings.entry_path()));
    Ok(())
}

#[test]
fn trail_edits_follow_named_joints_and_shared_or_inline_materials() -> Result<()> {
    let geometry = |names: [&str; 2]| -> Result<Arc<[u8]>> {
        Ok(resonance_asset_writer::gltf::pack_glb(
            &json!({
                "asset":{"version":"2.0"},
                "nodes":[
                    {"name":names[0], "extras":{"resonance_bone":0}},
                    {"name":names[1], "extras":{"resonance_bone":1}}
                ]
            }),
            &[],
        )?
        .into())
    };
    let mut definition = json!({
        "parts":{"0":{"layers":[{
            "resource":0,"mesh":"blade.glb","textures":[],"materials":[],
            "animation":null,"attached_to":null,"additive":false
        }]}},
        "trails":{"0":{"joints":["blade-base","blade-tip"],"material":"blue"}}
    });
    let mut files = BTreeMap::from([
        ("blade.glb", geometry(["blade-tip", "blade-base"])?),
        (
            trails::MATERIALS,
            Arc::<[u8]>::from(serde_json::to_vec(&json!({
                "blue":{"color":[0.25,0.25,0.75]}
            }))?),
        ),
    ]);
    let load = |definition: &serde_json::Value,
                files: &BTreeMap<&str, Arc<[u8]>>,
                diagnostics: &Diagnostics| {
        read_weapon(
            serde_json::from_value(definition.clone())?,
            diagnostics,
            plain(|path| {
                files
                    .get(path)
                    .cloned()
                    .with_context(|| format!("missing file {path}"))
            }),
        )
    };
    let strict = Diagnostics::new(true);
    let before = load(&definition, &files, &strict)?;
    assert_eq!(before.trails[&0].bones, [1, 0]);
    assert_eq!(before.trails[&0].material.color, [0.25, 0.25, 0.75]);
    files.insert("blade.glb", geometry(["blade-base", "blade-tip"])?);
    files.insert(
        trails::MATERIALS,
        serde_json::to_vec(&json!({"blue":{"color":[1,0,0]}}))?.into(),
    );
    let edited = load(&definition, &files, &strict)?;
    assert_eq!(edited.trails[&0].bones, [0, 1]);
    assert_eq!(edited.trails[&0].material.color, [1., 0., 0.]);

    // An inline custom material needs no palette file. Ordered repeated points
    // remain useful for a tapered ribbon and must not be sorted or deduplicated.
    files.remove(trails::MATERIALS);
    definition["trails"]["0"]["material"] = json!({"color":[0,1,0],"additive":false});
    definition["trails"]["0"]["joints"] = json!(["blade-tip", "blade-base", "blade-tip"]);
    let custom = load(&definition, &files, &strict)?;
    assert_eq!(custom.trails[&0].bones, [1, 0, 1]);
    assert!(!custom.trails[&0].material.additive);
    definition["trails"]["0"]["joints"][0] = "missing".into();
    let tolerant = Diagnostics::default();
    let broken = load(&definition, &files, &tolerant)?;
    assert!(broken.trails.is_empty() && !broken.parts.is_empty());
    assert!(tolerant.has_errors());
    assert!(
        format!("{:#}", load(&definition, &files, &strict).unwrap_err())
            .contains("absent joint missing")
    );
    definition["trails"]["0"]["joints"] = json!(["blade-tip", "blade-tip"]);
    files.insert("blade.glb", geometry(["blade-tip", "blade-tip"])?);
    assert!(
        format!("{:#}", load(&definition, &files, &strict).unwrap_err())
            .contains("ambiguous joint blade-tip")
    );
    files.insert("blade.glb", geometry(["blade-base", "blade-tip"])?);
    definition["trails"]["0"]["material"] = "unknown".into();
    files.insert(trails::MATERIALS, Arc::from(&b"{}"[..]));
    assert!(
        format!("{:#}", load(&definition, &files, &strict).unwrap_err())
            .contains("unknown trail material unknown")
    );
    assert!(
        load(&definition, &files, &Diagnostics::default())?
            .trails
            .is_empty()
    );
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
    let glow = resonance_asset_writer::gltf::pack_glb(
        &json!({
            "asset":{"version":"2.0"}, "nodes":[{"name":"glow", "extras":{"resonance_bone":0}}]
        }),
        &[],
    )?;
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
            let files: BTreeMap<&str, Arc<[u8]>> = [
                ("model.json", serde_json::to_vec(definition)?.into()),
                (
                    "blade.glb",
                    resonance_asset_writer::gltf::pack_glb(geometry, &[])?.into(),
                ),
                ("glow.glb", glow.clone().into()),
            ]
            .into();
            serde_json::from_value::<Model>(definition.clone())?.prepare(plain(|path| {
                files
                    .get(path)
                    .cloned()
                    .with_context(|| format!("unexpected file {path}"))
            }))
        };
    let original = load(&definition, &geometry)?;
    assert_eq!(original.rig.attachments[&0], 1);
    assert_eq!(
        original.layer_skeletons.keys().copied().collect::<Vec<_>>(),
        [3]
    );
    assert_eq!(original.layer_skeletons[&3].bones[0].name, "glow");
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
    assert!(published.get("model").is_none() && published.get("rig").is_none());
    assert_eq!(
        published["attachment_nodes"],
        definition["attachment_nodes"]
    );
    assert_eq!(published["independent_layers"], json!([3]));
    assert!(!serde_json::to_string(&published)?.contains("bones"));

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
    use crate::animation::{Channel, Interpolation, Motion, NodeTrack, Track, Transform};
    let motion = Motion {
        duration_frames: 30.,
        tracks: vec![Track {
            bone: 0,
            nodes: vec![std::sync::Arc::new(NodeTrack {
                visibility: None,
                translation: Some(Channel {
                    interpolation: Interpolation::Linear,
                    times: vec![0., 1.],
                    values: vec![[25., 0., 0.], [35., 0., 0.]],
                }),
                ..NodeTrack::new(Transform::default())
            })],
        }],
    };
    assert_eq!(
        grouped
            .rig
            .skeleton
            .sample_point(&motion, 30., 1, [0.; 3])?,
        [147., 0., 0.]
    );
    assert_eq!(
        grouped
            .rig
            .skeleton
            .sample(&motion, 30.)?
            .point(1, [0.; 3])?,
        [147., 0., 0.]
    );

    let mut cyclic = geometry.clone();
    cyclic["nodes"][2]["children"] = json!([1, 2]);
    assert!(load(&definition, &cyclic).is_err());
    let mut multiple_parents = geometry.clone();
    multiple_parents["nodes"][2]["children"] = json!([1, 0]);
    assert!(load(&definition, &multiple_parents).is_err());

    definition["attachment_nodes"]["0"] = "missing".into();
    assert!(
        format!("{:#}", load(&definition, &geometry).unwrap_err()).contains("absent joint missing")
    );
    definition["attachment_nodes"]["0"] = "blade-tip".into();
    definition["independent_layers"] = json!([99]);
    assert!(
        format!("{:#}", load(&definition, &geometry).unwrap_err())
            .contains("independent layer is absent")
    );
    definition["independent_layers"] = json!([3]);
    geometry["nodes"][0]["matrix"][4] = 0.5.into();
    assert!(
        load(&definition, &geometry).is_err(),
        "unsupported shear must not silently change combat geometry"
    );
    Ok(())
}
