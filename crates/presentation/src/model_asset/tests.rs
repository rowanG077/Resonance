use super::*;
use crate::test_support::prelude::*;
use bevy::{
    gltf::{Gltf, GltfPlugin},
    mesh::skinning::SkinnedMesh,
    world_serialization::WorldSerializationPlugin,
};

fn app(root: &Path, stock: bool) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin {
            file_path: root.to_string_lossy().into_owned(),
            ..default()
        },
        WorldSerializationPlugin,
        bevy::image::ImagePlugin::default(),
        bevy::mesh::MeshPlugin,
    ));
    if stock {
        app.add_plugins(GltfPlugin::default());
    } else {
        crate::materials::install(&mut app);
    }
    app.finish();
    app.cleanup();
    app
}

fn load<A: Asset>(app: &mut App, path: &str) -> Result<Handle<A>> {
    let server = app.read_resource::<AssetServer>().clone();
    let original: Handle<A> = server.load(path.to_owned());
    let since = Instant::now();
    while !asset_ready(&server, original.id().untyped()).with_context(|| path.to_owned())? {
        app.update();
        (since.elapsed() < Duration::from_secs(30))
            .require_with(|| format!("{path}: loading timed out"))?;
        std::thread::sleep(Duration::from_millis(1));
    }
    Ok(original)
}

// Separate asset servers prevent either implementation from satisfying the
// other's request from cache, even when mesh labels agree.
fn compare(stock: &mut App, app: &mut App, path: &str) -> Result<Arc<Data>> {
    let original = load::<Gltf>(stock, path)?;
    let handle = load::<Model>(app, path)?;
    let original = stock.asset(&original);
    let source = &stock.asset(&original.scenes[0]).world;
    let model = app.asset(&handle).0.clone();
    let mut transforms = source.try_query::<(Entity, &Transform)>().unwrap();
    let mut entities: Vec<_> = transforms.iter(source).map(|(entity, _)| entity).collect();
    entities.sort_unstable();
    observe! {path;
        entities.len() => model.nodes.len();
        model.nodes.iter().filter(|node| node.parent.is_none()).count() => 1;
        model.meshes.len() => original.meshes.len();
    }
    let mut meshes = std::collections::HashMap::new();
    for handle in &original.meshes {
        let mesh = stock.asset(handle);
        let actual = &model.meshes[mesh.index];
        assert_eq!(mesh.primitives.len(), actual.len());
        for (primitive, handle) in mesh.primitives.iter().zip(actual) {
            meshes.insert(primitive.mesh.id(), (MaterialSlot(mesh.index), handle.id()));
            let reference = stock.asset(&primitive.mesh);
            let loaded = app.asset(handle);
            observe! { path;
                loaded.primitive_topology() => reference.primitive_topology();
                loaded.indices() => reference.indices();
                loaded.count_vertices() => reference.count_vertices();
            }
            for (attribute, values) in reference.attributes() {
                assert_eq!(
                    loaded.attribute(attribute.id),
                    Some(values),
                    "{path} {}",
                    attribute.name
                );
            }
        }
    }
    let draws: BTreeMap<_, _> = model.draws.iter().map(|draw| (draw.node, draw)).collect();
    assert_eq!(draws.len(), model.draws.len(), "{path}: repeated draw node");
    for (index, node) in model.nodes.iter().enumerate() {
        let entity = source.entity(entities[index]);
        let draw = draws.get(&index);
        observe! {format_args!("{path} node {index}");
            entity.get::<Name>() => node.name.as_ref();
            entity.get::<Transform>() => Some(&node.transform);
            entity.get::<ChildOf>().map(ChildOf::parent) => node.parent.map(|i| entities[i]);
            entity.get::<Mesh3d>().map(|m|meshes[&m.0.id()]) => draw.map(|d|(d.slot,d.mesh.id()));
            node.parent != Some(index);
        }
        let Some(draw) = draw else { continue };
        let skin = entity.get::<SkinnedMesh>();
        assert_eq!(skin.is_some(), draw.skin.is_some(), "{path}");
        assert_eq!(
            entity.get::<bevy::camera::primitives::Aabb>().copied(),
            draw.bounds,
            "{path}"
        );
        if let Some(prepared) = &draw.skin {
            let skin = skin.unwrap();
            let joints = prepared
                .joints
                .iter()
                .map(|&i| entities[i])
                .collect::<Vec<_>>();
            observe! {path;
                &*prepared.inverse_bindposes => &**stock.asset(&skin.inverse_bindposes);
                joints => skin.joints;
            }
        }
    }
    Ok(model)
}

#[test]
fn prepared_model_preserves_skin_palette_and_matches_stock_vertices() -> Result<()> {
    let root = tempfile::tempdir()?;
    let mut nodes: Vec<_> = (0..137).map(|index| serde_json::json!({"name":format!("bone{index}"),"extras":{"resonance_bone":index}})).collect();
    nodes[0]["children"] = serde_json::json!((1..138).collect::<Vec<_>>());
    nodes.push(serde_json::json!({"name":"draw","mesh":0,"skin":0}));
    let mut binary = Vec::new();
    let floats = |values: &[f32]| {
        values
            .iter()
            .copied()
            .flat_map(f32::to_le_bytes)
            .collect::<Vec<_>>()
    };
    binary.extend(floats(&[0., 0., 0., 1., 0., 0., 0., 1., 0.]));
    binary.extend(
        [0u16, 136, 1, 2]
            .repeat(3)
            .into_iter()
            .flat_map(u16::to_le_bytes),
    );
    binary.extend(floats(&[0.5, 0.25, 0.125, 0.125]).repeat(3));
    binary.extend(floats(&[0., 0., 1.]).repeat(3));
    for uv in [[0., 0., 1., 0., 0., 1.], [0.25, 0.5, 0.75, 0.5, 0.25, 1.]] {
        binary.extend(floats(&uv));
    }
    binary.extend([255u8, 128, 0, 255, 0, 255, 64, 128, 0, 32, 255, 64]);
    binary.extend([0u16, 1, 2].into_iter().flat_map(u16::to_le_bytes));
    let json = serde_json::json!({
        "asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":nodes,
        "skins":[{"joints":(0..137).collect::<Vec<_>>()}],"materials":[{}],
        "buffers":[{"byteLength":binary.len()}],
        "bufferViews":[{"buffer":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":24},
            {"buffer":0,"byteOffset":60,"byteLength":48},{"buffer":0,"byteOffset":108,"byteLength":36},
            {"buffer":0,"byteOffset":144,"byteLength":24},{"buffer":0,"byteOffset":168,"byteLength":24},
            {"buffer":0,"byteOffset":192,"byteLength":12},{"buffer":0,"byteOffset":204,"byteLength":6}],
        "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]},
            {"bufferView":1,"componentType":5123,"count":3,"type":"VEC4"},{"bufferView":2,"componentType":5126,"count":3,"type":"VEC4"},
            {"bufferView":3,"componentType":5126,"count":3,"type":"VEC3"},
            {"bufferView":4,"componentType":5126,"count":3,"type":"VEC2"},{"bufferView":5,"componentType":5126,"count":3,"type":"VEC2"},
            {"bufferView":6,"componentType":5121,"normalized":true,"count":3,"type":"VEC4"},
            {"bufferView":7,"componentType":5123,"count":3,"type":"SCALAR"}],
        "meshes":[{"primitives":[
            {"attributes":{"POSITION":0,"JOINTS_0":1,"WEIGHTS_0":2},"material":0},
            {"attributes":{"POSITION":0,"JOINTS_0":1,"WEIGHTS_0":2,"NORMAL":3,"TEXCOORD_0":4,"TEXCOORD_1":5,"COLOR_0":6},"indices":7,"material":0}
        ]}]
    });
    std::fs::write(
        root.path().join("body.glb"),
        resonance_formats::gltf::pack_glb(&json, &binary)?,
    )?;
    let mut stock = app(root.path(), true);
    let mut app = app(root.path(), false);
    let model = compare(&mut stock, &mut app, "body.glb")?;
    let skin = model
        .draws
        .iter()
        .find_map(|draw| draw.skin.as_ref())
        .unwrap();
    observe! {"body.glb";
        skin.joints.len() => 137;
        model.bones.len() => 137;
        model.meshes[0].len()=>2;
    }
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; compares prepared model geometry with the existing loader without a GPU"]
fn installed_models_match_gltf_assets() -> Result<()> {
    use resonance_content::diagnostics::Diagnostics;
    let install = Install::new()?;
    let root = install.root.as_path();
    let library = &install.base;
    let mut snapshot = library.prepare(Diagnostics::new(true), &|| false);
    let mut paths = BTreeSet::new();
    for id in [332, 340, 341, 376, 520, 374, 464] {
        let key = library.native_key::<resonance_content::field::document::Definition>(id)?;
        let (_, field) = resonance_content::field::document::capture_scene(&mut snapshot, &key)?;
        paths.extend(field.all_parts().map(|part| part.mesh.clone()));
    }
    for id in 1..=9 {
        let owner = library.native_key::<resonance_content::characters::Entry>(id)?;
        let costume = &library
            .catalogue::<resonance_content::characters::Entry>()?
            .get(&owner)?
            .initial
            .as_ref()
            .context("native character initial appearance")?
            .costume;
        let model = library
            .catalogue::<resonance_content::costumes::Entry>()?
            .get(costume)?
            .battle
            .as_ref()
            .context("native default battle model")?;
        let party = resonance_content::battle_model::document::capture_party(&mut snapshot, model)?;
        paths.extend(
            party
                .parts
                .iter()
                .chain(&party.wings)
                .map(|part| part.mesh.clone()),
        );
    }
    let mut stock = app(root, true);
    let mut app = app(root, false);
    for path in &paths {
        compare(&mut stock, &mut app, path)?;
    }
    println!(
        "Prepared model equivalence: {} distinct field/default-character meshes",
        paths.len()
    );
    Ok(())
}

fn fixture() -> (Data, Mat4, Mat4) {
    let suffix = Transform::from_xyz(4., 5., 6.)
        .with_scale(Vec3::new(-2., 3., 1.))
        .with_rotation(Quat::from_rotation_z(0.3));
    let local = Transform::from_xyz(10., 11., 12.).with_rotation(Quat::from_rotation_x(0.5));
    let mut data = Data {
        meshes: vec![vec![default()]; 2],
        ..default()
    };
    let joint = |parent, transform, bone| Node {
        parent,
        transform,
        bone,
        ..default()
    };
    data.nodes = vec![
        joint(None, Transform::from_xyz(12., 3., -4.), None),
        joint(Some(0), Transform::from_xyz(1., 2., 3.), Some(0)),
        joint(Some(1), suffix, None),
        joint(Some(2), Transform::from_xyz(7., 8., 9.), Some(1)),
        joint(Some(0), Transform::from_xyz(99., 0., 0.), None),
    ];
    // A shared mesh remains visible on the parent when the child is hidden.
    for (parent, slot) in [(3, 0), (2, 0), (2, 1)] {
        data.draws.push(Draw {
            node: data.nodes.len(),
            mesh: default(),
            slot: MaterialSlot(slot),
            skin: (parent == 3).then(|| {
                Arc::new(Skin {
                    joints: vec![3, 1],
                    inverse_bindposes: default(),
                })
            }),
            bounds: None,
            morphed: false,
        });
        data.nodes.push(joint(Some(parent), local, None));
    }
    (
        data,
        local.to_matrix(),
        suffix.to_matrix() * local.to_matrix(),
    )
}

#[test]
fn prepared_layout_preserves_affine_suffixes_and_validates_ancestry() -> Result<()> {
    let (layout, local, nested) = fixture();
    let data = layout.finish()?;
    data.check_bones(2)?;
    assert!(data.check_bones(1).is_err());
    assert!(data.check_bones(3).is_err());
    data.check_bones(0)?;
    assert_eq!(
        data.render.len(),
        5,
        "only draws and skin joints need live battle entities"
    );
    for draw in &data.draws {
        assert!(data.render.contains(&draw.node));
        let node = &data.nodes[draw.node];
        if let Some(skin) = &draw.skin {
            observe! { "skinned draw";
                draw.slot.0 => 0;
                node.bone => Some(1);
                data.bone_chain(node).eq([1, 0]);
                node.suffix.abs_diff_eq(local, 0.00001);
            }
            let mut joints = skin.joints.iter().map(|&index| &data.nodes[index]);
            assert!(
                joints
                    .clone()
                    .map(|joint| joint.bone)
                    .eq([Some(1), Some(0)])
            );
            assert!(joints.all(|joint| joint.suffix == Mat4::IDENTITY));
        } else {
            assert_eq!(node.bone, Some(0));
            assert!(data.bone_chain(node).eq([0]));
            assert!(node.suffix.abs_diff_eq(nested, 0.00001));
        }
    }
    let data = Arc::new(data);
    let weak = Arc::downgrade(&data);
    let model = Model(data.clone());
    assert!(Arc::ptr_eq(&data, &model.0));
    drop(data);
    assert!(weak.upgrade().is_some(), "model owns its layout");
    drop(model);
    assert!(
        weak.upgrade().is_none(),
        "no global owner may retain a retired model"
    );
    let (mut cyclic, _, _) = fixture();
    cyclic.nodes[1].parent = Some(3);
    assert!(cyclic.finish().is_err(), "cyclic ancestry accepted");
    let (mut duplicate, _, _) = fixture();
    duplicate.nodes[3].bone = Some(0);
    assert!(
        duplicate.finish().is_err(),
        "duplicate cooked bone accepted"
    );
    let (mut missing, _, _) = fixture();
    missing.meshes.pop();
    assert!(
        missing.finish().is_err(),
        "material slot without mesh accepted"
    );
    Ok(())
}

#[test]
fn prepared_scene_is_available_in_its_birth_update() {
    let mut app = crate::sparse_animation::affine::transform_app();
    let world = app.world_mut();
    let mut data = Data::fixture([0]);
    data.nodes[0].transform = Transform::from_xyz(3., 0., 0.);
    data.nodes[0].global = data.nodes[0].transform.to_matrix();
    let data = Arc::new(data);
    let root = world.spawn_node(Transform::IDENTITY);
    world.run_once(move |mut commands: Commands| {
        let mut part = Part::fixture(ScenePart::default());
        part.plan = Some(Plan {
            layout: data.clone(),
            ..default()
        });
        let live = part.instantiate(&mut commands, root, false);
        commands
            .entity(root)
            .insert(live.batch(vec![Slot::<TitleSurface>::new(default())]));
    });
    world.run_schedule(PostUpdate);
    let batch = world.component::<Batch>(root);
    let draw = &batch.data.draws[0];
    observe! { "live scene";
        batch.transforms[draw.node].translation().x => 3.;
        draw.slot => MaterialSlot(0);
        world.get::<Children>(root).is_none();
    }
    let retired = Arc::downgrade(&batch.data);
    world.despawn(root);
    assert!(retired.upgrade().is_none());
}
