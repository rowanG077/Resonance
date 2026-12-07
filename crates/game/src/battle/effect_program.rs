//! Bind selected effect timelines to shared particle and audio resources.
use anyhow::{Context, Result, ensure};
use resonance_content::{
    battle_effect::{EffectOperation, SourceBank, TINTS_PATH, Tints},
    prepared::Files,
};

use std::sync::Arc;

pub fn load(files: &Files, path: &str) -> Result<Option<Arc<SourceBank>>> {
    let result = resonance_content::battle_effect::document::read(path, files.diagnostics(), files);
    files.diagnostics().attempt(path, result.map(Arc::new))
}

pub fn load_tints(files: &Files) -> Result<Option<Arc<Tints>>> {
    files
        .diagnostics()
        .attempt(TINTS_PATH, files.document_arc(TINTS_PATH))
}

pub(super) fn validate_owner(
    resource: &super::EffectResource,
    model: Option<&resonance_battle::ModelDefinition>,
) -> Result<()> {
    let Some(bank) = &resource.bank else {
        return Ok(());
    };
    for &member in &resource.members {
        for event in bank.program(usize::from(member))? {
            if let EffectOperation::Spawn {
                particle, birth, ..
            } = &event.operation
            {
                let template = bank.particle(usize::from(*particle))?;
                for bone in [
                    birth.origin_bone,
                    birth
                        .attachment_bone
                        .or(template.follow_bone)
                        .or(template.owner_bone),
                ]
                .into_iter()
                .flatten()
                {
                    let model = model.context("effect attachment owner has no prepared body")?;
                    let bones = model
                        .weapons
                        .iter()
                        .find(|weapon| {
                            weapon.slot.is_some_and(|slot| u16::from(slot.0) == member)
                                && weapon.effect_interval.is_some()
                        })
                        .map_or(model.skeleton.bones.len(), |weapon| weapon.bone_count());
                    ensure!(
                        usize::from(bone) < bones,
                        "effect {}:{member} bone {bone} is outside owner model",
                        resource.resource
                    );
                }
            }
        }
    }
    Ok(())
}
