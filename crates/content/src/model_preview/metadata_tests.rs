use super::*;
use crate::library::tests::Fixture;
use anyhow::Result;
use serde_json::{Value, json};

fn geometry() -> Value {
    json!({
        "asset":{"version":"2.0"},
        "nodes":[
            {"name":"root","extras":{"resonance_bone":0},"children":[1,4]},
            {"name":"coat","extras":{"resonance_bone":1},"children":[2]},
            {"name":"editor group","children":[3]},
            {"name":"cloth","mesh":0},
            {"name":"body","mesh":1},
            {"name":"skinned surface","mesh":2,"skin":0}
        ],
        "meshes":[{}, {}, {}]
    })
}
fn packed(value: &Value) -> Result<Vec<u8>> {
    resonance_formats::gltf::pack_glb(value, &[])
}
fn definition() -> Value {
    json!({"parts":[{"mesh":"models/previews/test/body.glb","materials":[{"draw_order":0},{"draw_order":1},{"draw_order":2}]}]})
}

crate::scenarios! {
    setup { let files = Fixture::new(); }

    preview_textures_resolve_whole_images_before_publication {
        files.write("base/models/previews/test/body.glb", &packed(&geometry())?);
        files.write("base/_packed/body.ktx2", b"shared");
        files.write("base/media/paint/idle.glb", b"motion");
        files.write("mod/media/paint/coat.ktx2", b"replacement");
        files.base(
            "paint.collection.jsonc",
            json!({
                "paint#coat": {"source":"_packed/body.ktx2"},
                "paint#shirt": {"source":"_packed/body.ktx2"},
                "paint#sprite": {"source":"_packed/body.ktx2", "region":[0,0,1,1]}
            }),
        );
        let mut source = definition();
        source["parts"][0]["textures"] = json!(["paint#coat", "paint#shirt"]);
        let key = Key::new("models/previews/test")?;
        files.base(&key.entry_path(), source.clone());
        source["parts"][0]["textures"] = json!(["paint#sprite"]);
        files.publish("crop", &key.entry_path(), source);
        files.rejects(&["crop"], &["paint#sprite", r#"["textures"][0]"#]);
        for layers in [&[][..], &["mod"][..]] {
            let mut snapshot = files.open(layers)?.snapshot();
            let declaration = snapshot.capture_resource(&key)?;
            let mut model = declaration.clone();
            document::prepare(&mut model, &mut snapshot)?;
            let images = &model.parts[0].scene.textures;
            assert_eq!(images, &["paint#coat", "paint#shirt"]);
            assert!(images.iter().all(|name| snapshot.contains_key(name)));
            let coat = snapshot.resolve(&images[0])?;
            assert_eq!(coat == snapshot.resolve(&images[1])?, layers.is_empty());
            assert_eq!(&*snapshot.read(&images[1], 65536)?, b"shared");
            if !layers.is_empty() {
                assert_eq!(&*snapshot.read(&images[0], 65536)?, b"replacement");
            }
            for invalid in [
                "paint#sprite",
                "paint#idle",
                "models/previews/test/body.glb",
                "_sources/0/_packed/body.ktx2",
            ] {
                let mut model = declaration.clone();
                model.parts[0].scene.textures[0] = invalid.into();
                assert!(
                    document::prepare(&mut model, &mut snapshot).is_err(),
                    "{invalid}"
                );
            }
        }
    }

    model_edits_use_flat_layers_and_glb_geometry_ownership_with_retained_snapshots {
        let key = Key::new("models/previews/test")?;
        let mut gltf = geometry();
        files.base(&key.entry_path(), definition());
        files.write("base/models/previews/test/body.glb", packed(&gltf)?);
        let load = |snapshot: &mut crate::library::Snapshot| -> Result<_> {
            let mut model = snapshot.capture_resource(&key)?;
            document::prepare(&mut model, snapshot)?;
            Ok(model)
        };
        let mut retained = files.snapshot(&[])?;
        let mut model = load(&mut retained)?;
        crate::observe!("preview model defaults";
            (model.scale, model.elevation) => (1., 0.);
            model.behavior.is_none() && model.hidden_geometry.is_empty();
            model.parts[0].scene.material_nodes => [vec![1], vec![0], vec![]];
            serde_json::to_value(&model)? => definition();
        );

        // Reparent geometry using an ordinary editor group, rename the joint and
        // reorder every GLB node. Only the hierarchy determines visibility ownership.
        gltf["nodes"][1]["name"] = "cape".into();
        gltf["nodes"][1]["children"] = json!([]);
        gltf["nodes"][0]["children"] = json!([1, 2, 4]);
        let order = [5, 3, 2, 1, 4, 0];
        let mut nodes = gltf["nodes"].take();
        let mut moved = Vec::new();
        for index in order {
            let mut node = nodes[index].take();
            if let Some(children) = node.get_mut("children").and_then(Value::as_array_mut) {
                for child in children {
                    let old = child.as_u64().unwrap() as usize;
                    *child = json!(order.iter().position(|&i| i == old).unwrap());
                }
            }
            moved.push(node);
        }
        gltf["nodes"] = Value::Array(moved);
        files.write(
            "geometry edit/models/previews/test/body.glb",
            packed(&gltf)?,
        );
        let edited = load(&mut files.snapshot(&["geometry edit"])?)?;
        crate::observe!("edited model nodes";
            edited.parts[0].scene.bone_names => ["root", "cape"];
            edited.parts[0].scene.material_nodes => [vec![0], vec![0], vec![]];
        );
        document::prepare(&mut model, &mut retained)?;
        crate::observe!("retained model nodes";
            model.parts[0].scene.material_nodes => [vec![1], vec![0], vec![]];
            model.parts[0].scene.bone_names => ["root", "coat"];
        );
    }
}

#[test]
fn geometry_visibility_handles_shared_meshes_and_rejects_invalid_hierarchies() -> Result<()> {
    let mut part: ScenePart = serde_json::from_value(definition()["parts"][0].clone())?;
    let mut gltf = geometry();
    gltf["nodes"][4]["mesh"] = 0.into();
    part.prepare_bones(packed(&gltf)?.into())?;
    assert_eq!(part.material_nodes, [vec![1, 0], vec![], vec![]]);
    for (node, field, value) in [
        (0, "children", json!([99])),
        (0, "children", json!([1, 3, 4])),
        (3, "mesh", json!(99)),
    ] {
        let mut broken = geometry();
        broken["nodes"][node][field] = value;
        assert!(part.prepare_bones(packed(&broken)?.into()).is_err());
    }
    let mut cycle = geometry();
    cycle["nodes"][1]["children"] = json!([]);
    cycle["nodes"][3]["children"] = json!([2]);
    assert!(part.prepare_bones(packed(&cycle)?.into()).is_err());
    Ok(())
}
