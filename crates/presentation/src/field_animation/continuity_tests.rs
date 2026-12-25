//! Field controllers can retain the displayed pose or rebuild it from rest.
use super::*;
use crate::field_test::Scene;
use resonance_content::animation::Skeleton;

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
    let package = Scene::prepare(&root, 221)?;
    let mut entry = resonance_game::field::FieldEntry {
        available_fields: package.files.catalogue()?.clone(),
        ..Default::default()
    };
    entry.persistent.party = Some(resonance_events::party::Party::new(
        &package.data,
        Default::default(),
    )?);
    entry
        .persistent
        .memory
        .write(0x40, symphonia_script::Width::S32, 1_302_200)?;
    let mut scene = Scene::enter(&package, entry)?;
    let barrier = package.assets.model_bindings[&0xffee_000b];
    let spec = &package
        .assets
        .actors
        .iter()
        .find(|a| a.resource == barrier)
        .unwrap()
        .parts[0];
    let skeleton = Skeleton::from_glb(&package.files.read(&spec.mesh)?)?;
    let model = Part {
        spec: spec.clone(),
        motions: spec.prepared_motion_snapshot().unwrap(),
        has_eye_material: false,
        gltf: default(),
        scene: default(),
        layout: None,
        clips: vec![],
        materials: vec![],
    };
    let mut rig = rig(&skeleton);
    let tube = usize::from(skeleton.bone("TUBE25").unwrap());
    let cylinder = usize::from(skeleton.bone("CYLINDER02").unwrap());
    // Steam splits the barrier and the orbiting effects between two instances
    // of the same model. The first must hold the end of its rise throughout.
    let mut raised = None;
    let mut lowering = false;
    let mut output = Sample::default();
    let battles = scene.replay(|scene| {
        let world = &scene.events.world;
        let Some(actor) = world.field_model_actor(1005) else {
            return Ok(false);
        };
        let Some(animation) = actor.field_model_animation() else {
            return Ok(false);
        };
        let part = ActorPart::new(1005, actor, 0, 0, vec![]);
        assert_eq!(part.resource, barrier);
        rig.sample_pose(&part, &model, actor, world, None, &mut output, |_| {});
        rig.presented.clone_from(&output.poses);
        let height = rig.presented[tube].pose.global().translation().z;
        let scale = rig.presented[cylinder]
            .pose
            .global()
            .affine()
            .matrix3
            .z_axis
            .length();
        match animation.slot {
            80 => {
                let orbit = world.field_model_actor(1006).unwrap();
                if orbit.field_model_animation().is_some_and(|a| a.slot == 84) {
                    assert_eq!(orbit.model_resource(), Some(barrier));
                    assert!(height > rig.bones[tube].1.translation.z);
                    assert_eq!(height, *raised.get_or_insert(height));
                    assert!((scale - 1.).abs() < 0.001);
                }
            }
            88 => {
                assert!(raised.is_some());
                lowering = true;
            }
            92 if lowering => {
                assert!(height < raised.unwrap());
                assert!(scale < 0.001);
                return Ok(true);
            }
            _ => {}
        }
        Ok(false)
    })?;
    assert_eq!(battles, 1);
    Ok(())
}
