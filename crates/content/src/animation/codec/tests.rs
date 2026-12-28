use super::*;

fn motion() -> (Skeleton, Motion) {
    let skeleton = Skeleton::single("root");
    let mut node = NodeTrack::new(Transform::default());
    node.translation = Some(Channel {
        interpolation: Interpolation::CubicSpline,
        times: vec![0., 1.],
        values: vec![
            [0.; 3],
            [0.; 3],
            [0., 12., 0.],
            [0.; 3],
            [8., 0., 0.],
            [0.; 3],
        ],
    });
    let motion = Motion {
        duration_frames: 30.,
        tracks: vec![Track {
            bone: 0,
            nodes: vec![node.into()],
        }],
    };
    (skeleton, motion)
}

#[test]
fn named_clips_share_a_rig_but_keep_their_own_curves_and_duration() -> Result<()> {
    let (skeleton, run) = motion();
    let idle = Motion {
        duration_frames: 60.,
        tracks: vec![],
    };
    let stop = Motion {
        duration_frames: 45.,
        ..run.clone()
    };
    let mut writer = BankWriter::default();
    let group = writer.push("idle", &idle, &skeleton)?;
    assert_eq!(writer.push("run", &run, &skeleton)?, group);
    assert_eq!(writer.push("stop", &stop, &skeleton)?, group);
    let other = writer.push("jump", &run, &Skeleton::single("hips"))?;
    assert_ne!(other, group);
    let files = writer.finish()?;
    assert_eq!(files.len(), 2);
    let bank = Bank::parse(&files[group])?;
    assert_eq!(bank.motion(Some("idle"))?, idle);
    assert_eq!(bank.for_skeleton(Some("stop"), &skeleton)?, stop);
    let named = bank.named(Some("run"))?;
    assert_eq!(named.bind(&["root".into()], &Default::default())?, run);
    assert!(bank.motion(None).is_err());
    assert!(bank.named(Some("jump")).is_err());
    assert_eq!(Bank::parse(&files[other])?.motion(None)?, run);
    #[cfg(feature = "media-export")]
    {
        // The last clip shares a timeline with run and adds its own hold.
        let standalone = crate::media::export::clip(&files[group], "stop")?;
        assert_eq!(Motion::decode(&standalone)?, stop);
        assert!(Bank::parse(&standalone)?.named(Some("run")).is_err());
        let binary = |bytes: &[u8]| -> Result<usize> {
            Ok(resonance_asset_writer::gltf::Glb::read(bytes)?
                .binary()?
                .len())
        };
        assert!(binary(&standalone)? < binary(&files[group])?);
    }
    Ok(())
}

#[test]
fn standard_channels_and_editor_node_reordering() -> Result<()> {
    let (skeleton, motion) = motion();
    let bytes = motion.encode(&skeleton)?;
    let glb = gltf::binary::Glb::from_slice(&bytes)?;
    let mut json: Value = serde_json::from_slice(&glb.json)?;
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
    let bytes = resonance_asset_writer::gltf::pack_glb(&json, glb.bin.as_deref().unwrap())?;
    let decoded = Motion::decode_for_skeleton(&bytes, &skeleton)?;
    let p = skeleton.sample_point(&decoded, 15., 0, [0.; 3])?;
    assert_eq!(p, [4., 1.5, 0.]);
    assert_eq!(decoded.duration_frames, 30.);
    Ok(())
}

#[test]
fn independent_timelines_clamp_and_quaternion_cubics_normalize() -> Result<()> {
    let mut channel = Channel {
        interpolation: Interpolation::Linear,
        times: vec![0.5, 1.],
        values: vec![[2., 0., 0.], [4., 0., 0.]],
    };
    assert_eq!(channel.sample(0., false)?, [2., 0., 0.]);
    assert_eq!(channel.sample(2., false)?, [4., 0., 0.]);
    channel.interpolation = Interpolation::Step;
    assert_eq!(channel.sample(0.99, false)?, [2., 0., 0.]);
    assert_eq!(channel.sample(1., false)?, [4., 0., 0.]);
    let channel = Channel {
        interpolation: Interpolation::CubicSpline,
        times: vec![0., 1.],
        values: vec![
            [0.; 4],
            [0., 0., 0., 1.],
            [0.; 4],
            [0.; 4],
            [0., 0., 1., 0.],
            [0.; 4],
        ],
    };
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
    parent.translation = Some(Channel {
        interpolation: Interpolation::Step,
        times: vec![0., 1.],
        values: vec![[3., 4., 5.]; 2],
    });
    let child = NodeTrack::new(Transform {
        rotation: glam::Quat::from_rotation_z(std::f32::consts::FRAC_PI_4).to_array(),
        ..Default::default()
    });
    let motion = Motion {
        duration_frames: 30.,
        tracks: vec![Track {
            bone: 0,
            nodes: vec![parent.into(), child.into()],
        }],
    };
    let bytes = motion.encode(&skeleton)?;
    let decoded = Motion::decode_for_skeleton(&bytes, &skeleton)?;
    assert!(decoded.tracks[0].is_affine());
    let a = skeleton.sample_point(&motion, 15., 0, [1., 2., 3.])?;
    let b = skeleton.sample_point(&decoded, 15., 0, [1., 2., 3.])?;
    assert!(a.into_iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5));
    Ok(())
}

#[test]
fn empty_and_hold_clips_have_standard_timing_without_bone_channels() -> Result<()> {
    for frames in [0., 30.] {
        let skeleton = Skeleton::single("root");
        let motion = Motion {
            duration_frames: frames,
            tracks: vec![],
        };
        let bytes = motion.encode(&skeleton)?;
        let decoded = Motion::decode_for_skeleton(&bytes, &skeleton)?;
        assert_eq!(decoded.duration_frames, frames);
        assert!(decoded.tracks.is_empty());
    }
    assert!(Motion::decode(br#"{"version":1,"duration_frames":30,"tracks":[]}"#).is_err());
    let (skeleton, motion) = motion();
    let bytes = motion.encode(&skeleton)?;
    assert!(Motion::decode_for_bones(&bytes, &["missing".into()]).is_err());
    for length in [0, 4, bytes.len() / 2, bytes.len() - 1] {
        assert!(Motion::decode(&bytes[..length]).is_err());
    }
    Ok(())
}

#[test]
fn unselected_nodes_still_require_valid_hierarchies_and_transforms() -> Result<()> {
    let (skeleton, motion) = motion();
    let bytes = motion.encode_nodes(&skeleton)?;
    let glb = gltf::binary::Glb::from_slice(&bytes)?;
    let original: Value = serde_json::from_slice(&glb.json)?;
    let mut cyclic = original.clone();
    cyclic["nodes"].as_array_mut().unwrap().extend([
        json!({"name":"unused-a","children":[2]}),
        json!({"name":"unused-b","children":[1]}),
    ]);
    let bytes = resonance_asset_writer::gltf::pack_glb(&cyclic, glb.bin.as_deref().unwrap())?;
    assert!(Motion::decode_for_bones(&bytes, &["root".into()]).is_err());
    assert!(NamedMotion::decode(&bytes).is_err());
    let mut shear = original;
    shear["nodes"].as_array_mut().unwrap().push(json!({
        "name":"unused-shear", "matrix":[1,0,0,0, 1,1,0,0, 0,0,1,0, 0,0,0,1]
    }));
    let bytes = resonance_asset_writer::gltf::pack_glb(&shear, glb.bin.as_deref().unwrap())?;
    assert!(NamedMotion::decode(&bytes).is_err());
    Ok(())
}

#[test]
fn relative_motion_resolves_a_local_pose_without_changing_interpolation() -> Result<()> {
    let mut skeleton = Skeleton::single("root");
    skeleton.bones[0].bind.translation = [2., 3., 4.];
    skeleton.bones[0].bind.scale = [2., 0., 4.];
    let mut child = Skeleton::single("unkeyed").bones.remove(0);
    child.parent = Some(0);
    child.bind.translation = [0., 5., 0.];
    skeleton.bones.push(child);
    let reference = Motion {
        duration_frames: 30.,
        tracks: vec![Track {
            bone: 0,
            nodes: vec![std::sync::Arc::new(NodeTrack {
                rotation: Some(Channel {
                    interpolation: Interpolation::Linear,
                    times: vec![0., 1.],
                    values: vec![
                        glam::Quat::IDENTITY.to_array(),
                        glam::Quat::from_rotation_y(1.2).to_array(),
                    ],
                }),
                ..NodeTrack::new(skeleton.bones[0].bind)
            })],
        }],
    };
    let relative = Motion {
        duration_frames: 30.,
        tracks: vec![Track {
            bone: 0,
            nodes: vec![std::sync::Arc::new(NodeTrack {
                bind: Transform::default(),
                visibility: Some(Box::new(Channel {
                    interpolation: Interpolation::Step,
                    times: vec![0., 0.5],
                    values: vec![[1.], [0.]],
                })),
                translation: Some(Channel {
                    interpolation: Interpolation::CubicSpline,
                    times: vec![0., 1.],
                    values: vec![[1.; 3], [0.; 3], [1.; 3], [1.; 3], [1.; 3], [1.; 3]],
                }),
                rotation: Some(Channel {
                    interpolation: Interpolation::Linear,
                    times: vec![0., 1.],
                    values: vec![
                        glam::Quat::IDENTITY.to_array(),
                        glam::Quat::from_rotation_x(0.9).to_array(),
                    ],
                }),
                scale: Some(Channel {
                    interpolation: Interpolation::Linear,
                    times: vec![0., 1.],
                    values: vec![[0.; 3], [1.; 3]],
                }),
            })],
        }],
    };
    let mut flat = skeleton.clone();
    for bone in &mut flat.bones {
        bone.parent = None;
        bone.bind = Transform::default();
    }
    let relative = Motion::decode_for_skeleton(&relative.encode_nodes(&flat)?, &skeleton)?;
    let restored = relative.resolve_reference(&skeleton, &reference, 15.)?;
    assert_eq!(
        restored.tracks[0].nodes[0]
            .translation
            .as_ref()
            .unwrap()
            .interpolation,
        Interpolation::CubicSpline
    );
    let output = Motion::decode_for_skeleton(&restored.encode(&skeleton)?, &skeleton)?;
    assert_eq!(output.duration_frames, 30.);
    for frame in [0., 7.5, 15., 30.] {
        assert_eq!(output.tracks[0].hidden(frame), frame >= 15.);
        let fraction = frame / 30.;
        let actual = skeleton.sample(&output, frame)?.local;
        let expected = Transform {
            translation: [2. + fraction, 3. + fraction, 4. + fraction],
            rotation: (glam::Quat::from_rotation_y(0.6)
                * glam::Quat::from_rotation_x(0.9 * fraction))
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
