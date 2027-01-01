//! Bind selected effect timelines to shared particle and audio resources.
use crate::prelude::*;
use resonance_content::battle_effect::{
    EffectOperation, ParticleBirth, ScheduledEvent, SourceBank, TINTS_PATH, Tints,
    declaration::Declaration,
};

pub fn load(files: &Files, path: &str) -> Result<Option<Arc<SourceBank>>> {
    let result = resonance_content::battle_effect::document::read(path, files.diagnostics(), files);
    files.diagnostics().attempt(path, result.map(Arc::new))
}

pub fn load_tints(files: &Files) -> Result<Option<Arc<Tints>>> {
    files
        .diagnostics()
        .attempt(TINTS_PATH, files.document_arc(TINTS_PATH))
}

/// Missing bindings still go through SourceBank::program for ordered diagnostics.
pub(super) fn spawns<'a>(
    bank: &'a SourceBank,
    events: &'a [ScheduledEvent],
) -> impl Iterator<Item = (&'a Declaration, &'a ParticleBirth)> {
    events.iter().filter_map(|event| match &event.operation {
        EffectOperation::Spawn {
            particle, birth, ..
        } => Some((bank.actors.get(usize::from(*particle))?, birth.as_ref())),
        _ => None,
    })
}

pub(super) fn validate_owner(
    id: resonance_battle::ResourceId,
    resource: &super::EffectSelection,
    model: Option<&resonance_battle::ModelDefinition>,
) -> Result<()> {
    let Some(bank) = &resource.source else {
        return Ok(());
    };
    for &member in &resource.members {
        for (actor, birth) in spawns(bank, bank.program(member.into())?) {
            let template = actor.template()?;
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
                (usize::from(bone) < bones).require_with(|| {
                    format!("effect {id}:{member} bone {bone} is outside owner model")
                })?;
            }
        }
    }
    Ok(())
}
