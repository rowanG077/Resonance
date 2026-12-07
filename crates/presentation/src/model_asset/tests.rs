use super::*;
use crate::test_support::{Install, TestApp};
use bevy::{
    gltf::{Gltf, GltfPlugin},
    world_serialization::WorldSerializationPlugin,
};
use resonance_content::observe;
use std::{
    collections::BTreeSet,
    path::Path,
    time::{Duration, Instant},
};

fn app(root: &Path, configure: impl FnOnce(&mut App)) -> App {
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
        GltfPlugin::default(),
    ));
    configure(&mut app);
    app.finish();
    app.cleanup();
    app
}

fn load(app: &mut App, path: &str) -> Result<Handle<Gltf>> {
    let server = app.read_resource::<AssetServer>().clone();
    let original: Handle<Gltf> = server.load(path.to_owned());
    let since = Instant::now();
    while !asset_ready(&server, original.id().untyped()).with_context(|| path.to_owned())? {
        app.update();
        ensure!(
            since.elapsed() < Duration::from_secs(30),
            "{path}: loading timed out"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    Ok(original)
}

// The stock loader owns every mesh. Compare the prepared projection with the
// very same scene; return the validated layout for the vertex/skin checks.
fn compare(app: &mut App, path: &str) -> Result<Arc<Data>> {
    let handle = load(app, path)?;
    let original = app.asset(&handle);
    let scene = app.asset(&original.scenes[0]);
    let model = prepared(scene)?;
    let source = &scene.world;
    let mut transforms = source.try_query::<&Transform>().unwrap();
    observe! {path;
        transforms.iter(source).count() => model.nodes.len();
        model.nodes.iter().filter(|node| node.parent.is_none()).count() => 1;
        model.meshes.len() => original.meshes.len();
    }
    for handle in &original.meshes {
        let mesh = app.asset(handle);
        let draws = mesh.primitives.iter().map(|p| &p.mesh);
        assert!(
            draws.eq(&model.meshes[mesh.index]),
            "{path}: GPU geometry was duplicated at mesh {}",
            mesh.index
        );
    }
    let draws: BTreeMap<_, _> = model.draws.iter().map(|draw| (draw.node, draw)).collect();
    assert_eq!(draws.len(), model.draws.len(), "{path}: repeated draw node");
    for (index, node) in model.nodes.iter().enumerate() {
        let entity = source.entity(node.source);
        let draw = draws.get(&index);
        observe! { format_args!("{path} node {index}");
            entity.get::<Name>() => node.name.as_ref();
            entity.get::<Transform>() => Some(&node.transform);
            entity.get::<ChildOf>().map(ChildOf::parent) =>
                node.parent.map(|i| model.nodes[i].source);
            entity.get::<Mesh3d>().map(|m| m.0.id()) => draw.map(|d| d.mesh.id());
            node.parent != Some(index);
        }
        let Some(draw) = draw else { continue };
        let skin = entity.get::<SkinnedMesh>();
        observe! { path;
            entity.get::<MaterialSlot>() => Some(&draw.slot);
            skin.is_some() => draw.skin.is_some();
        }
        if let Some(prepared) = &draw.skin {
            let skin = skin.unwrap();
            let joints = prepared
                .joints
                .iter()
                .map(|&i| model.nodes[i].source)
                .collect::<Vec<_>>();
            observe! { path;
                prepared.inverse_bindposes => skin.inverse_bindposes;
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
    // A separate app leaves Bevy's glTF loader unmodified for the reference.
    let mut stock = app(root.path(), |_| {});
    let original = load(&mut stock, "body.glb")?;
    let mut app = app(root.path(), crate::materials::install);
    let model = compare(&mut app, "body.glb")?;
    let skin = model
        .draws
        .iter()
        .find_map(|draw| draw.skin.as_ref())
        .unwrap();
    let original = stock.asset(&stock.asset(&original).meshes[0]);
    observe! { "body.glb";
        skin.joints.len() => 137;
        model.bones.len() => 137;
        original.primitives.len() => model.meshes[0].len();
    }
    for (expected, actual) in original.primitives.iter().zip(&model.meshes[0]) {
        let expected = stock.asset(&expected.mesh);
        let actual = app.asset(actual);
        observe! { "stock glTF";
            actual.primitive_topology() => expected.primitive_topology();
            actual.indices() => expected.indices();
            actual.count_vertices() => expected.count_vertices();
        }
        // Canonical padding may add channels, but every authored channel and
        // Bevy's generated fallback normals must retain their original values.
        for (attribute, values) in expected.attributes() {
            assert_eq!(
                actual.attribute(attribute.id),
                Some(values),
                "{}",
                attribute.name
            );
        }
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
    let mut snapshot = library.snapshot();
    let mut paths = BTreeSet::new();
    for id in [332, 340, 341, 376, 520, 374, 464] {
        let key = library.native_key::<resonance_content::field::document::Definition>(id)?;
        let (_, field) =
            resonance_content::field::document::capture_scene(&mut snapshot, &key, || false)?;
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
        let party = resonance_content::battle_model::document::capture_party(
            &mut snapshot,
            model,
            &Diagnostics::new(true),
            &|| false,
        )?;
        paths.extend(
            party
                .parts
                .iter()
                .chain(&party.wings)
                .map(|part| part.mesh.clone()),
        );
    }
    let mut app = app(root, crate::materials::install);
    for path in &paths {
        compare(&mut app, path)?;
    }
    println!(
        "Prepared model equivalence: {} distinct field/default-character meshes",
        paths.len()
    );
    Ok(())
}

fn bone(index: u16) -> bevy::gltf::GltfExtras {
    bevy::gltf::GltfExtras {
        value: serde_json::json!({"resonance_bone":index}).to_string(),
    }
}

fn fixture() -> (WorldAsset, Entity, Mat4, Mat4) {
    let mut world = World::new();
    let root = world.spawn_node(Transform::from_xyz(12., 3., -4.));
    let first = world.spawn_node((Transform::from_xyz(1., 2., 3.), ChildOf(root), bone(0)));
    let suffix = Transform::from_xyz(4., 5., 6.)
        .with_scale(Vec3::new(-2., 3., 1.))
        .with_rotation(Quat::from_rotation_z(0.3));
    let wrapper = world.spawn_node((suffix, ChildOf(first)));
    let second = world.spawn_node((Transform::from_xyz(7., 8., 9.), ChildOf(wrapper), bone(1)));
    let local = Transform::from_xyz(10., 11., 12.).with_rotation(Quat::from_rotation_x(0.5));
    world.spawn((
        local,
        ChildOf(second),
        Mesh3d::default(),
        crate::materials::MaterialSlot(0),
        SkinnedMesh {
            inverse_bindposes: Handle::default(),
            joints: vec![second, first],
        },
    ));
    // Reuse mesh 0 on the parent. Hiding joint 1 must leave this copy visible.
    for slot in [0, 1] {
        world.spawn((
            local,
            ChildOf(wrapper),
            Mesh3d::default(),
            crate::materials::MaterialSlot(slot),
        ));
    }
    // Neither this branch nor non-joint wrappers need live entities.
    world.spawn((Transform::from_xyz(99., 0., 0.), ChildOf(root)));
    (
        WorldAsset::new(world),
        root,
        local.to_matrix(),
        suffix.to_matrix() * local.to_matrix(),
    )
}

#[test]
fn prepared_layout_preserves_affine_suffixes_and_validates_ancestry() -> Result<()> {
    let (mut scene, root, local, nested) = fixture();
    let capture = |scene: &WorldAsset, root| Data::capture(&scene.world, root, vec![vec![]; 2]);
    let data = capture(&scene, root)?;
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
    let entity = data.nodes[data.draws[0].node].source;
    let data = Arc::new(data);
    let weak = Arc::downgrade(&data);
    scene.world.entity_mut(root).insert(Model(Ok(data.clone())));
    assert!(Arc::ptr_eq(&data, &prepared(&scene)?));
    drop(data);
    assert!(weak.upgrade().is_some(), "scene owns its layout");
    let parent = scene.world.spawn_node(Transform::default());
    scene.world.entity_mut(entity).insert(ChildOf(parent));
    scene.world.entity_mut(parent).insert(ChildOf(entity));
    assert!(capture(&scene, root).is_err(), "cyclic ancestry accepted");
    drop(scene);
    assert!(
        weak.upgrade().is_none(),
        "no global layout owner may retain a retired scene"
    );
    let (mut scene, root, _, _) = fixture();
    scene.world.spawn((Transform::default(), bone(0)));
    assert!(
        capture(&scene, root).is_err(),
        "duplicate cooked bone accepted"
    );
    let mut world = World::new();
    let root = world
        .spawn((Transform::default(), crate::materials::MaterialSlot(0)))
        .id();
    assert!(
        Data::capture(&world, root, vec![vec![]]).is_err(),
        "material slot without mesh accepted"
    );
    world.entity_mut(root).insert(Mesh3d::default());
    assert_eq!(Data::capture(&world, root, vec![vec![]])?.render.len(), 1);
    Ok(())
}

#[test]
fn prepared_scene_is_available_in_its_birth_update() {
    use crate::materials::MaterialSlot;
    let mut app = App::new();
    app.init_resource::<Assets<WorldAsset>>()
        .register_type::<Transform>()
        .register_type::<GlobalTransform>()
        .register_type::<ChildOf>()
        .register_type::<Children>()
        .register_type::<MaterialSlot>()
        .register_type::<Mesh3d>();
    let mut scene = World::new();
    let parent = scene.spawn(Transform::from_xyz(3., 0., 0.)).id();
    scene.spawn((
        ChildOf(parent),
        Transform::IDENTITY,
        MaterialSlot(0),
        Mesh3d::default(),
    ));
    let data = Arc::new(Data::capture(&scene, parent, vec![vec![]]).unwrap());
    scene.entity_mut(parent).insert(Model(Ok(data.clone())));
    let scene = app.add_asset(WorldAsset::new(scene));
    let root = app.world_mut().spawn_empty().id();
    let reserved = app.run_once(move |mut commands: Commands| {
        let live = instantiate(&mut commands, root, scene.clone(), data.clone());
        let (_, mesh, _) = live.draws().next().unwrap();
        mesh
    });
    let parent = app.component::<Children>(root)[0];
    let mesh = app.component::<Children>(parent)[0];
    observe! { "live scene";
        mesh => reserved, "Bevy remapped a reserved draw entity";
        app.component::<MaterialSlot>(mesh) => &MaterialSlot(0);
        app.component::<Transform>(parent).translation.x => 3.;
    }
    app.world_mut().despawn(root);
    assert!(app.world().get_entity(mesh).is_err());
}
