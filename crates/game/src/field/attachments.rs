//! Prepare gameplay attachment queries from the same mesh and curves as drawing.
use anyhow::{Context, Result};
use resonance_content::field::{FieldAssets, attachments};
use resonance_events::AttachmentPose;
use std::collections::BTreeMap;

pub type Attachments = BTreeMap<u32, resonance_events::ModelAttachments>;

pub fn prepare(
    assets: &FieldAssets,
    mut read: impl resonance_content::media::Reader,
) -> Result<Attachments> {
    let mut poses = Attachments::new();
    let mut motions = BTreeMap::new();
    for (resource, model, _) in super::scene_parts(assets) {
        let model = model.context("attachment model is missing")?;
        let Some(inputs) = attachments::read(model, &mut motions, &mut read)? else {
            continue;
        };
        let skeleton = inputs.skeleton;
        let poses = poses.entry(resource).or_default();
        poses.mesh_bounds = inputs.mesh_bounds;
        poses.skeleton = Some(skeleton);
        // Following effects and scenario attachment queries can sample any live clip.
        for ((animation_resource, slot), motion) in inputs.clips {
            let (source, resource) = super::clip_source(resource, animation_resource);
            poses
                .clips
                .insert((source, resource, slot), AttachmentPose::from(motion));
        }
    }
    Ok(poses)
}
