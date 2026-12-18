//! Title control uses the ordinary field resources without a playable party.
use resonance_content::field::FieldAssets;
use resonance_events::EventRuntime;
use std::sync::Arc;

pub fn start(
    program: Arc<symphonia_script::Program>,
    assets: &FieldAssets,
    files: &resonance_content::prepared::Files,
) -> anyhow::Result<EventRuntime> {
    assets.validate()?;
    let mut resources = crate::field::prepare_resource(assets, files)?;
    for model in resources.models.values_mut() {
        // The title draws actors before scripts read their bone matrices.
        model.attachment_pose_delay = 1;
    }
    resources
        .particles
        .insert(10, resonance_events::ParticleKind::Glow);
    EventRuntime::new(program, Arc::new(resources))
}
