//! Field controllers can retain the displayed pose or rebuild it from rest.
use super::*;
use resonance_content::{animation::Skeleton, field::document, library::Library};

pub(super) fn rig(skeleton: &Skeleton) -> Rig {
    let mut world = World::new();
    Rig::new(
        skeleton
            .bones
            .iter()
            .map(|bone| {
                let rest = Transform {
                    translation: Vec3::from_array(bone.bind.translation),
                    rotation: Quat::from_array(bone.bind.rotation),
                    scale: Vec3::from_array(bone.bind.scale),
                };
                (world.spawn_empty().id(), rest)
            })
            .collect(),
    )
}

#[test]
#[ignore = "requires locally cooked Triet seal; no devices"]
fn triet_barrier_stays_raised_between_its_open_and_close_animations() -> anyhow::Result<()> {
    let root = std::path::PathBuf::from(std::env::var_os("RESONANCE_TEST_ASSETS").unwrap());
    let library = Library::open(&root, &[])?;
    let key = library.native_key::<document::Definition>(221)?;
    let (_, assets) = document::capture_scene(&mut library.snapshot(), &key, || false)?;
    let barrier = *assets
        .model_bindings
        .get(&0xffee_000b)
        .ok_or_else(|| anyhow::anyhow!("Triet barrier native model binding"))?;
    let model = &assets
        .actors
        .iter()
        .find(|a| a.resource == barrier)
        .unwrap()
        .parts[0];
    let skeleton = Skeleton::from_glb(&std::fs::read(root.join(&model.mesh))?)?;
    let mut rig = rig(&skeleton);
    let tube = usize::from(skeleton.bone("Tube25").unwrap());
    let cylinder = usize::from(skeleton.bone("Cylinder02").unwrap());
    // FIR_D03 plays 80 (rise), 84 (hold), then 88 (lower). Clip 84
    // animates only the orbiting effects; its omitted cylinders stay raised.
    let mut raised = None;
    let mut output = Sample::default();
    for slot in [80, 84, 88] {
        let clip = model
            .clips
            .iter()
            .find(|c| c.animation_resource.is_none() && c.resource_slot == slot)
            .unwrap();
        let motion =
            clip.decode_for_skeleton(&std::fs::read(root.join(&clip.motion))?, &skeleton)?;
        let animation = Animation::new(barrier, slot, 0, 0);
        for frame in 0..=motion.duration_frames as usize {
            let sample = SampledClip {
                animation: &animation,
                motion: &motion,
                time: frame as f32,
                roots: &[],
                echo_weight: None,
            };
            rig.sample_layers([sample], model.reset_pose, &rig.from, 1., &mut output);
            rig.presented.clone_from(&output.poses);
            if slot == 84 {
                assert_eq!(
                    rig.presented[tube].pose.global().translation().z,
                    raised.unwrap(),
                    "barrier dropped during its hold animation"
                );
                assert!(
                    (rig.presented[cylinder]
                        .pose
                        .global()
                        .affine()
                        .matrix3
                        .z_axis
                        .length()
                        - 1.)
                        .abs()
                        < 0.001,
                    "barrier collapsed during its hold animation"
                );
            }
        }
        if slot == 80 {
            raised = Some(rig.presented[tube].pose.global().translation().z);
        }
    }
    assert!(
        rig.presented[cylinder]
            .pose
            .global()
            .affine()
            .matrix3
            .z_axis
            .length()
            < 0.001
    );
    Ok(())
}
