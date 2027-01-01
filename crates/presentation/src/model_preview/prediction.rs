//! Disposable preview animation and dynamics, after the committed solver step.
use super::*;
use crate::sparse_animation::affine::{ActorFrame, PoseEndpoint, Poses};

#[derive(Default)]
pub(super) struct Cache {
    key: Option<(u64, Entity)>,
    poses: Vec<PoseEndpoint>,
}

pub(super) fn present(
    state: Option<Res<crate::new_game::Session>>,
    mut viewer: ResMut<Viewer>,
    mut prediction: Option<ResMut<crate::field_view::Prediction>>,
    rigs: Query<&crate::secondary_motion::Rig>,
    mut poses: Poses,
    mut surfaces: ResMut<Assets<Surface>>,
    batches: Query<&Batch>,
) {
    let Some(menu) = state.as_deref().and_then(|s| s.menu()) else {
        return;
    };
    let Some(current) = menu.preview() else {
        return;
    };
    let Some(prediction) = prediction.as_deref_mut() else {
        return;
    };
    if viewer.status != super::PreviewStatus::Ready {
        return;
    }
    let Some(next) = prediction
        .menu()
        .and_then(|m| m.preview())
        .filter(|p| p.id == current.id)
    else {
        return;
    };
    let (a, b) = (preview_camera(current), preview_camera(next));
    let alpha = prediction.alpha;
    let camera = crate::sparse_animation::affine::interpolate(a, b, alpha);
    let opacity = (f32::from(current.opacity)
        + (f32::from(next.opacity) - f32::from(current.opacity)) * alpha)
        / 255.;
    let Some(root) = viewer.parts().first().and_then(Part::root) else {
        return;
    };
    // A rebuilt preview has new entities even if the simulation endpoint is unchanged.
    let key = (prediction.counts()[0], root);
    if viewer.prediction.key != Some(key) {
        let helper = poses.actors.p0();
        let result = prediction.scratch_scene(|scene, _| -> Result<Vec<PoseEndpoint>> {
            let menu = scene.menu().context("preview prediction lost its menu")?;
            let next = menu
                .preview()
                .context("preview prediction lost its model")?;
            let overrides = evaluate_behavior(viewer.behavior.as_ref(), menu)?;
            let model = viewer
                .record
                .as_ref()
                .context("preview has no prepared model")?;
            let mut pose = ActorFrame::prediction();
            let mut poses = Vec::new();
            for (index, part) in model.parts.iter().enumerate() {
                let Some(instance) = &part.instance else {
                    continue;
                };
                let transform = part.sample_pose(next, model, &overrides, index, &mut poses)?;
                pose.write(instance.root, transform);
                for ((joint, _), &value) in instance.bones().zip(&poses) {
                    pose.write(joint, value);
                }
            }
            if let Some(primary) = model.parts.first()
                && let Some(root) = primary.root()
                && let Ok(rig) = rigs.get(root)
            {
                let roots = primary.art.pose_chains(primary.clip);
                if let Some(solved) = pose.predict(&helper, rig, menu.tick, None, None, roots) {
                    for root in viewer.roots() {
                        if let Ok(rig) = rigs.get(root) {
                            pose.bind(rig, &solved);
                        }
                    }
                }
            }
            let mut keys: Vec<_> = pose.rows.keys().copied().collect();
            keys.sort_unstable();
            Ok(helper
                .pose_endpoints(keys.into_iter(), &pose)
                .collect::<Result<_, _>>()?)
        });
        let output = match result.transpose() {
            Ok(Some(output)) => output,
            Ok(None) => return,
            Err(e) => {
                prediction.report_error(&e);
                return;
            }
        };
        // Copy out of scratch storage before retaining the cache across renders.
        viewer.prediction.poses.clone_from(&output);
        viewer.prediction.key = Some(key);
    }
    poses.apply(&viewer.prediction.poses, alpha);
    let (mut nodes, _) = poses.actors.p1();
    if let Ok(mut transform) = nodes.get_mut(viewer.camera) {
        *transform = camera;
    }
    for part in viewer.parts() {
        let Some(batch) = part.root().and_then(|root| batches.get(root).ok()) else {
            continue;
        };
        for (slot, material) in batch.slots.iter().zip(&part.art.spec.scene.materials) {
            if let Some(mut s) = surfaces.get_mut(&slot.material) {
                let alpha = opacity * part.art.outline_tint(material).w;
                crate::materials::update_surface!(s,tint:s.tint.truncate().extend(alpha));
            }
        }
    }
}
