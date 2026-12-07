//! Bind battle-scene aliases and attachment queries to their cooked actor poses.
use anyhow::{Context, Result, ensure};
use resonance_content::field::attachments::Inputs;
use resonance_content::{battle_event::Scene, prepared::Files};
use resonance_events::{ModelKind, ResourceLibrary};
use std::sync::Arc;

pub fn load(files: &Files, scene: Arc<Scene>) -> Result<crate::battle::event::Prepared> {
    let blink = scene
        .blink
        .clone()
        .context("battle event has no captured blink cycle")?;
    blink.validate()?;
    let program = scene.program.clone();
    let mut resources = ResourceLibrary {
        library: files.library().cloned(),
        text: Arc::new(resonance_content::session::GameText::load(files)?),
        joint_mappings: scene.joint_mappings.clone(),
        blink: Some(blink),
        ..Default::default()
    };
    for (&resource, model) in &scene.actors {
        let mut rig = Inputs::new(Arc::new(model.skeleton.clone()))?;
        let (part, rest) = model
            .parts
            .split_first()
            .context("battle event actor lacks body")?;
        ensure!(
            part.matches_skeleton(&model.skeleton),
            "battle event body bindings differ"
        );
        for (index, clip) in part.clips.iter().enumerate() {
            let motion = part.motion_for_skeleton(index, files, &rig.skeleton)?;
            rig.bind(clip.animation_resource, clip.resource_slot, motion)?;
        }
        resources
            .bind_model(resource, part, rest, ModelKind::Battle)?
            .attachments = Some(rig);
    }
    Ok(crate::battle::event::Prepared::new(program, Arc::new(resources)).with_scene(scene))
}
