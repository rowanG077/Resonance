//! Sample springs at simulation ticks, then share the overlay with the outline.
use super::*;
use crate::{
    secondary_motion::Rig,
    sparse_animation::affine::{Helper, PoseEndpoint},
};

pub(super) fn shares_motion(body: &ScenePart, part: &ScenePart) -> bool {
    part.outline_color.is_some()
        && part.secondary_motion.has_active_chains()
        && part.secondary_motion == body.secondary_motion
        && part.bone_names == body.bone_names
        && part.clips == body.clips
        && part.translation == body.translation
}

#[derive(Component)]
pub(super) struct Layer {
    rig: Rig,
    source: Option<Entity>,
    origin: Option<Position>,
    overlay: Vec<(u16, PoseEndpoint)>,
}

impl Layer {
    pub(super) fn bind(
        root: Entity,
        part: &ScenePart,
        model: &crate::model_asset::Instance,
        source: Option<Entity>,
    ) -> Result<Self> {
        Ok(Self {
            rig: Rig::new(root, part, &model.named_bones())
                .context("cannot bind world secondary motion")?,
            source,
            origin: None,
            overlay: Vec::new(),
        })
    }

    pub(super) fn hide(&mut self) {
        self.origin = None;
        self.overlay.clear();
    }

    pub(super) fn sample(
        &mut self,
        helper: &Helper,
        scene: &Scene,
        future: Option<&Scene>,
        part: &ScenePart,
        cache: &interpolation::Cache,
    ) -> Result<()> {
        if self.source.is_some() {
            return Ok(());
        }
        // Travel publishes both endpoints in the committed tile's frame.
        // Cinematics instead subtract a moving camera from each endpoint.
        let tile = render_origin(scene);
        let origin = |scene: &Scene| {
            tile.unwrap_or_else(|| cinematic::origin(scene.session.cinematic.as_ref().unwrap()))
        };
        let anchor = origin(scene);
        if self.origin != Some(anchor) {
            self.rig.rebase(self.origin.map(|old| {
                let [x, y] = anchor.displacement_to(old);
                Vec3::new(x, y, 0.)
            }));
            self.origin = Some(anchor);
        }
        let solve = |rig: &mut Rig, scene: &Scene, next: bool| -> Result<()> {
            let pose = if next { &cache.to } else { &cache.from };
            let mut root = pose.transform;
            let [x, y] = anchor.displacement_to(origin(scene));
            root.translation += Vec3::new(x, y, 0.);
            let chains = part
                .clips
                .iter()
                .find(|clip| Some(clip.resource_slot) == pose.slot)
                .map_or(&[][..], |clip| clip.pose_chains.as_slice());
            let locals = cache
                .bones
                .iter()
                .map(|bone| {
                    let pose = if next { bone.poses.to } else { bone.poses.from };
                    (bone.entity, pose)
                })
                .collect();
            rig.advance_sample(helper, root, scene.session.events.tick(), chains, locals)
                .context("missing world secondary motion joint")
        };
        solve(&mut self.rig, scene, false)?;
        self.overlay = if let Some(next) = future {
            let mut branch = self.rig.clone();
            solve(&mut branch, next, true)?;
            self.rig.overlay_endpoints(&branch)
        } else {
            self.rig.overlay_endpoints(&self.rig)
        };
        Ok(())
    }
}

pub(super) fn collect(layers: &Query<&mut Layer, With<Instance>>, output: &mut Vec<PoseEndpoint>) {
    output.clear();
    for layer in layers {
        if let Some(source) = layer.source {
            if let Ok(body) = layers.get(source) {
                output.extend(layer.rig.bind_overlay(&body.overlay));
            }
        } else {
            output.extend(layer.overlay.iter().map(|&(_, pose)| pose));
        }
    }
}
