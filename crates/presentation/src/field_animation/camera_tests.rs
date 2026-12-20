use super::*;
use crate::sparse_animation::affine::PoseFixture;
use crate::test_support::TestApp;
use bevy::math::Affine3A;

#[test]
fn camera_facing_preserves_affine_pose_translation_and_attachment_offsets() {
    let mut world = World::new();
    let parent = Transform::from_xyz(30., 40., 50.)
        .with_rotation(Quat::from_rotation_z(0.7))
        .with_scale(Vec3::new(2., 3., 4.));
    let root = world.spawn_node(parent);
    let [bone, tip] = world.hierarchy(root, [Transform::IDENTITY, Transform::from_xyz(0., 8., 0.)]);
    let local = Affine3A::from_cols(
        Vec3::new(2., 0., 0.).into(),
        Vec3::new(0.5, 3., 0.).into(),
        Vec3::Z.into(),
        Vec3::new(10., 20., 30.).into(),
    );
    let camera = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    world.set_local_matrix(bone, local);
    world
        .edit_component::<Locals>(root)
        .cell(bone)
        .face_camera(camera);
    world.run_once(move |helper: Helper| {
        let result = helper.local(bone).unwrap().global().affine();
        assert_eq!(result.translation, local.translation);
        for point in [Vec3::X, Vec3::Y, Vec3::Z] {
            assert!(
                result
                    .transform_vector3(point)
                    .distance(camera * local.transform_vector3(point))
                    < 0.0001
            );
        }
        let expected = parent.compute_affine().transform_point3(
            Vec3::from(local.translation) + camera * local.transform_vector3(Vec3::Y * 8.),
        );
        let actual = helper.compute_global_transform(tip).unwrap();
        assert!(actual.translation().distance(expected) < 0.0001);
    });
}

#[test]
#[ignore = "requires locally cooked Mana scenery; no devices"]
fn mana_flames_stand_at_the_lamps_and_follow_camera_changes() -> anyhow::Result<()> {
    use resonance_content::animation::Skeleton;
    let package = crate::test_support::Install::new()?.field(362)?;
    let manifest = &package.assets;
    let files = &package.menu().files;
    let part = manifest.parts.iter().find(|p| p.resource == 2).unwrap();
    let bytes = files.read(&part.mesh)?;
    let skeleton = Skeleton::from_glb(&bytes)?;
    let length = u32::from_le_bytes(bytes[12..16].try_into()?) as usize;
    let gltf: serde_json::Value = serde_json::from_slice(&bytes[20..20 + length])?;
    let motion = part.motion_for_skeleton(0, files.as_ref(), &skeleton)?;
    let entry = crate::field_test::model_entry(&package)?;
    let mut field = resonance_game::field::Prepared::new(
        manifest.clone(),
        crate::field_test::model_content(&package),
        package.program.clone(),
    )?
    .enter(entry)?;
    let mut camera = resonance_events::camera::CameraRig::default();
    camera.position = [0., -1000., 0.];
    field.events.world.field_camera = Some(camera);
    let mut app = crate::sparse_animation::affine::transform_app();
    app.insert_resource(crate::new_game::Session::from_field(field, package.into()));
    let root = app.spawn_node(Transform::IDENTITY);
    let model = Instance::spawn(app.world_mut(), root, &skeleton, Some(&gltf));
    let flame_bone = skeleton.bone("FIRE_12").unwrap();
    let expected = Vec3::from_array(skeleton.sample_point(&motion, 0., flame_bone, [0.; 3])?);
    let rig = Rig::new(model.clone());
    assert!(rig.model.facing().next().is_some());
    let mut poses = Vec::new();
    model.sample_poses(Some((&motion, 0.)), &mut poses)?;
    let sample = Sample {
        poses: poses.into_iter().map(|p| Frame::sample(p, 0)).collect(),
        animated: true,
    };
    app.world_mut().entity_mut(root).insert(rig);
    app.add_systems(
        Update,
        move |state: State, rigs: Query<&Rig>, mut locals: Query<&mut Locals>| {
            let camera = state
                .events
                .world
                .field_camera
                .as_ref()
                .map(|c| crate::field_view::camera_transform(c).rotation);
            let mut rig = locals.get_mut(root).unwrap();
            rigs.single().unwrap().write_pose(
                &sample,
                camera,
                None,
                |_| {},
                |joint, row| *rig.cell(joint) = row,
            );
        },
    );
    let flame = model.node(model.channels()[usize::from(flame_bone)]);
    for position in [[0., -1000., 0.], [1000., 0., 0.], [0., -1000., 0.]] {
        app.edit_resource::<crate::new_game::Session>()
            .events
            .world
            .field_camera
            .as_mut()
            .unwrap()
            .position = position;
        app.update();
        let pose = app.published(flame);
        assert!(
            pose.translation().distance(expected) < 0.001,
            "camera movement detached the flame"
        );
        let normal = pose.affine().transform_vector3(Vec3::Z).normalize();
        assert!(normal.dot(Vec3::from_array(position).normalize()) > 0.9999);
    }
    Ok(())
}
