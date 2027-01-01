use super::*;
use crate::{animation::fixture::*, check::edit_glb};
use Interpolation::*;
use glam::Quat;

fn motion() -> (Skeleton, Motion) {
    let curve = cubic(1., [0.; 3], [0., 12., 0.], [8., 0., 0.]);
    let node = NodeTrack {
        translation: Some(curve),
        ..Default::default()
    };
    (Skeleton::single("root"), clip(30., [node]))
}

crate::scenarios! {
    setup { let (skeleton,motion) = motion(); }

    named_clips_share_a_rig_but_keep_their_own_curves_and_duration {
        let idle = clip(60., []);
        let stop = Motion {
            duration_frames: 45.,
            ..motion.clone()
        };
        let mut writer = BankWriter::default();
        let group = writer.push("idle", &idle, &skeleton)?;
        assert_eq!(writer.push("run", &motion, &skeleton)?, group);
        assert_eq!(writer.push("stop", &stop, &skeleton)?, group);
        let other = writer.push("jump", &motion, &Skeleton::single("hips"))?;
        assert_ne!(other, group);
        let files = writer.finish()?;
        assert_eq!(files.len(), 2);
        let mut bank = Bank::parse(&files[group])?;
        assert_eq!(bank.motion(Some("idle"))?, idle);
        assert_eq!(bank.for_skeleton(Some("stop"), &skeleton)?, stop);
        let named = bank.named(Some("run"))?;
        assert_eq!(named.bind(&["root".into()], &Default::default())?, motion);
        assert!(bank.motion(None).is_err());
        assert!(bank.named(Some("jump")).is_err());
        assert_eq!(Bank::parse(&files[other])?.motion(None)?, motion);
        #[cfg(feature = "media-export")]
        {
            // The last clip shares a timeline with run and adds its own hold.
            let standalone = crate::media::export::clip(&files[group], "stop")?;
            assert_eq!(Motion::decode(&standalone)?, stop);
            assert!(Bank::parse(&standalone)?.named(Some("run")).is_err());
            let binary = |bytes: &[u8]| -> Result<usize> {
                Ok(resonance_formats::gltf::glb_chunks(bytes)?.1.unwrap().len())
            };
            assert!(binary(&standalone)? < binary(&files[group])?);
        }
    }

    standard_channels_and_editor_node_reordering {
        let bytes = motion.encode(&skeleton)?;
        let bytes = edit_glb(&bytes, |json| {
            assert!(json["animations"][0]["extras"].is_null());
            assert!(json["nodes"][0]["extras"].is_null());
            // A normal exporter can insert an object and reorder its node array.
            json["nodes"]
                .as_array_mut()
                .unwrap()
                .insert(0, json!({"name":"Editor object"}));
            json["scenes"][0]["nodes"] = json!([0, 1]);
            json["skins"][0]["joints"] = json!([1]);
            json["animations"][0]["channels"][0]["target"]["node"] = 1.into();
        })?;
        let decoded = Motion::decode_for_skeleton(&bytes, &skeleton)?;
        let p = skeleton.sample_point(&decoded, 15., 0, [0.; 3])?;
    } => [
        p => [4., 1.5, 0.],
        decoded.duration_frames => 30.,
    ];
}

#[test]
fn independent_timelines_clamp_and_quaternion_cubics_normalize() -> Result<()> {
    let mut translation = keys(Linear, [0.5, 1.], [[2., 0., 0.], [4., 0., 0.]]);
    for (mode, time, x) in [
        (Linear, 0., 2.),
        (Linear, 2., 4.),
        (Step, 0.99, 2.),
        (Step, 1., 4.),
    ] {
        translation.interpolation = mode;
        assert_eq!(
            translation.sample(time, false)?,
            [x, 0., 0.],
            "{mode:?} at {time}"
        );
    }
    let channel = cubic(1., Quat::IDENTITY.to_array(), [0.; 4], [0., 0., 1., 0.]);
    channel.validate(true)?;
    let q = channel.sample(0.5, true)?;
    assert!((q.iter().map(|v| v * v).sum::<f32>() - 1.).abs() < 1e-6);
    assert!((q[2] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
    Ok(())
}

#[test]
fn standard_transform_chain_preserves_affine_attachment() -> Result<()> {
    let skeleton = Skeleton::single("hand");
    let mut parent = NodeTrack::new(Transform {
        scale: [2., 1., 1.],
        ..Default::default()
    });
    parent.translation = Some(keys(Step, [0., 1.], [[3., 4., 5.]; 2]));
    let child = NodeTrack::new(Transform {
        rotation: Quat::from_rotation_z(std::f32::consts::FRAC_PI_4).to_array(),
        ..Default::default()
    });
    let motion = clip(30., [parent, child]);
    let bytes = motion.encode(&skeleton)?;
    let decoded = Motion::decode_for_skeleton(&bytes, &skeleton)?;
    assert!(decoded.tracks[0].is_affine());
    let a = skeleton.sample_point(&motion, 15., 0, [1., 2., 3.])?;
    let b = skeleton.sample_point(&decoded, 15., 0, [1., 2., 3.])?;
    assert!(a.into_iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5));
    Ok(())
}

crate::scenarios! {
    setup { let (skeleton,source) = motion(); }

    empty_and_hold_clips_have_standard_timing_without_bone_channels {
        for frames in [0., 30.] {
            let motion = clip(frames, []);
            let bytes = motion.encode(&skeleton)?;
            let decoded = Motion::decode_for_skeleton(&bytes, &skeleton)?;
            assert_eq!(decoded.duration_frames, frames);
            assert!(decoded.tracks.is_empty());
        }
        assert!(Motion::decode(br#"{"version":1,"duration_frames":30,"tracks":[]}"#).is_err());
        let bytes = source.encode(&skeleton)?;
        assert!(Motion::decode_for_bones(&bytes, &["missing".into()]).is_err());
        for length in [0, 4, bytes.len() / 2, bytes.len() - 1] {
            assert!(Motion::decode(&bytes[..length]).is_err());
        }
    }

    unselected_nodes_still_require_valid_hierarchies_and_transforms {
        let bytes = source.encode_nodes(&skeleton)?;
        let broken = |extra: &[Value]| {
            edit_glb(&bytes, |doc| {
                doc["nodes"]
                    .as_array_mut()
                    .unwrap()
                    .extend_from_slice(extra);
            })
        };
        let cycle = broken(&[
            json!({"name":"unused-a","children":[2]}),
            json!({"name":"unused-b","children":[1]}),
        ])?;
        assert!(Motion::decode_for_bones(&cycle, &["root".into()]).is_err());
        assert!(NamedMotion::decode(&cycle).is_err());
        let shear = broken(&[json!({
            "name":"unused-shear", "matrix":[1,0,0,0, 1,1,0,0, 0,0,1,0, 0,0,0,1]
        })])?;
    } => [NamedMotion::decode(&shear).is_err()];
}

#[test]
fn relative_motion_resolves_a_local_pose_without_changing_interpolation() -> Result<()> {
    let mut skeleton = Skeleton::roots(["root", "unkeyed"]);
    skeleton.bones_mut()[0].bind.translation = [2., 3., 4.];
    skeleton.bones_mut()[0].bind.scale = [2., 0., 4.];
    skeleton.bones_mut()[1].parent = Some(0);
    skeleton.bones_mut()[1].bind.translation = [0., 5., 0.];
    let reference = clip(
        30.,
        [NodeTrack {
            rotation: Some(rotation(Quat::from_rotation_y(1.2))),
            ..NodeTrack::new(skeleton.bones[0].bind)
        }],
    );
    let mut values = [[1.; 3]; 6];
    values[1] = [0.; 3];
    let relative = clip(
        30.,
        [NodeTrack {
            visibility: Some(Box::new(keys(Step, [0., 0.5], [[1.], [0.]]))),
            translation: Some(keys(CubicSpline, [0., 1.], values)),
            rotation: Some(rotation(Quat::from_rotation_x(0.9))),
            scale: Some(keys(Linear, [0., 1.], [[0.; 3], [1.; 3]])),
            ..Default::default()
        }],
    );
    let mut flat = skeleton.clone();
    for bone in flat.bones_mut() {
        bone.parent = None;
        bone.bind = Transform::default();
    }
    let relative = Motion::decode_for_skeleton(&relative.encode_nodes(&flat)?, &skeleton)?;
    let restored = relative.resolve_reference(&skeleton, &reference, 15.)?;
    let curve = restored.tracks[0].nodes[0].translation.as_ref().unwrap();
    assert_eq!(curve.interpolation, CubicSpline);
    let output = Motion::decode_for_skeleton(&restored.encode(&skeleton)?, &skeleton)?;
    assert_eq!(output.duration_frames, 30.);
    for frame in [0., 7.5, 15., 30.] {
        assert_eq!(output.tracks[0].hidden(frame), frame >= 15.);
        let fraction = frame / 30.;
        let actual = skeleton.sample_trs(&output, frame)?;
        let expected = Transform {
            translation: [2. + fraction, 3. + fraction, 4. + fraction],
            rotation: (Quat::from_rotation_y(0.6) * Quat::from_rotation_x(0.9 * fraction))
                .to_array(),
            scale: [2. + fraction, fraction, 4. + fraction],
        };
        assert!(
            actual[0]
                .matrix()
                .iter()
                .flatten()
                .zip(expected.matrix().iter().flatten())
                .all(|(actual, expected)| (actual - expected).abs() < 0.00001)
        );
        assert_eq!(actual[1], skeleton.bones[1].bind);
    }
    assert!(
        relative
            .resolve_reference(&skeleton, &reference, 31.)
            .is_err()
    );
    Ok(())
}
