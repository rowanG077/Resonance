use super::*;
use crate::observe;
use crate::{
    check::edit_glb,
    library::{Snapshot, tests::Fixture},
    preparation::JSON_LIMIT,
};
use serde_json::json;

fn keys() -> Vec<CameraKey> {
    vec![
        CameraKey::looking_at(0., [1., 2., 3.], [4., 5., 6.]),
        CameraKey::looking_at(150., [21., 42., 63.], [44., 55., 66.]),
    ]
}

#[test]
fn glb_camera_nodes_preserve_points_and_honor_editor_parent_transforms() -> Result<()> {
    let mut source = keys();
    for key in &mut source {
        let rotation = glam::Quat::from_array(key.orientation)
            * glam::Quat::from_rotation_z(150_f32.to_radians());
        key.orientation = rotation.to_array();
    }
    let motion = CameraMotion::from_keys(&source)?;
    let bytes = motion.encode()?;
    let glb = gltf::Gltf::from_slice(&bytes)?;
    crate::observe!("camera GLB topology";
        glb.skins().len() => 0;
        glb.nodes().map(|node| node.name().unwrap()).collect::<Vec<_>>() => NAMES;
    );
    let prepared = CameraMotion::decode(&bytes)?;
    assert_eq!(prepared.duration_frames(), 150.);
    let point = prepared.sample(75.)?;
    observe!(point.position => [11., 22., 33.], point.target => [24., 30., 36.]);
    let expected = glam::Quat::from_array(source[0].orientation)
        .slerp(glam::Quat::from_array(source[1].orientation), 0.5);
    assert!(
        expected
            .dot(glam::Quat::from_array(point.orientation))
            .abs()
            > 0.999999
    );
    let up = glam::Vec3::from_array(point.up());
    assert!(up.distance(expected * glam::Vec3::Y) < 0.00001);
    let edited = edit_glb(&bytes, |doc| {
        doc["nodes"]
            .as_array_mut()
            .unwrap()
            .push(json!({"name":"Move both paths", "children":[0,1],"translation":[10.,20.,30.]}));
        doc["scenes"][0]["nodes"] = json!([2]);
    })?;
    let point = CameraMotion::decode(&edited)?.sample(75.)?;
    observe!(point.position => [21., -8., 53.], point.target => [34., 0., 56.]);
    let missing = edit_glb(&bytes, |doc| doc["nodes"][0]["name"] = "missing".into())?;
    assert!(CameraMotion::decode(&missing).is_err());
    assert!(CameraMotion::decode(&serde_json::to_vec(&keys())?).is_err());
    Ok(())
}

#[test]
fn camera_edits_keep_step_cubic_and_static_target_behavior() -> Result<()> {
    let mut source = CameraMotion::from_keys(&keys())?;
    let curve = crate::animation::fixture::cubic(150., [0.; 3], [4. / 30., 0., 0.], [10., 0., 0.]);
    let [eye, target] = &mut source.0.tracks[..] else {
        panic!("camera rig")
    };
    std::sync::Arc::make_mut(&mut eye.nodes[0]).translation = Some(curve);
    let target = std::sync::Arc::make_mut(&mut target.nodes[0]);
    target.translation.as_mut().unwrap().interpolation = Interpolation::Step;
    let decoded = CameraMotion::decode(&source.encode()?)?;
    assert_eq!(decoded.sample(75.)?.position, [7.5, 0., 0.]);
    assert_eq!(decoded.sample(75.)?.target, keys()[0].target);
    assert_eq!(decoded.sample(150.)?.target, keys()[1].target);
    let static_target = edit_glb(&source.encode()?, |doc| {
        doc["animations"][0]["channels"]
            .as_array_mut()
            .unwrap()
            .retain(|channel| channel["target"]["node"] != 1);
        doc["nodes"][1]["translation"] = json!([7., 8., 9.]);
    })?;
    assert_eq!(
        CameraMotion::decode(&static_target)?.sample(75.)?.target,
        [7., -9., 8.]
    );
    Ok(())
}

#[test]
fn camera_mods_keep_captured_motion_and_follow_reordered_named_nodes() -> Result<()> {
    let files = Fixture::new();
    let mods = files.packages(["mod"])?;
    let source = CameraMotion::from_keys(&keys())?.encode()?;
    for layer in ["base", "mod"] {
        files.write(&format!("{layer}/camera.glb"), &source);
    }
    let library = files.open_packages(&mods)?;
    let mut retained = library.snapshot();
    let read = |s: &mut Snapshot| CameraMotion::decode(&s.read("camera.glb", JSON_LIMIT)?);
    let before = read(&mut retained)?.sample(75.)?;
    let mut changed = keys();
    changed[1].position[2] += 20.;
    let edit = edit_glb(&CameraMotion::from_keys(&changed)?.encode()?, |doc| {
        doc["nodes"].as_array_mut().unwrap().swap(0, 1);
        for channel in doc["animations"][0]["channels"].as_array_mut().unwrap() {
            channel["target"]["node"] = json!(1 - channel["target"]["node"].as_u64().unwrap());
        }
    })?;
    files.write("mod/camera.glb", edit);
    let after = read(&mut library.snapshot())?.sample(75.)?;
    assert_eq!(after.position, [11., 22., 43.]);
    assert_eq!(after.target, before.target);
    assert_eq!(read(&mut retained)?.sample(75.)?.position, before.position);
    Ok(())
}
