//! Resolve the Defense System's component identities and body attachments once.
use anyhow::{Context, Result, ensure};
use resonance_battle::{
    ActorId, DefenseArm, DefenseSystemDefinition, MeleeAnchor, ModelDefinition, Pose, Sound,
};
use resonance_content::{battle_defense_system::Definition, battle_enemy::document::Key};

#[cfg(test)]
mod tests;

pub fn definition(
    content: &Definition<Key, Sound>,
    members: &[(ActorId, Key)],
    core_model: &ModelDefinition,
    mut sound: impl FnMut(Sound) -> Result<Option<Sound>>,
) -> Result<DefenseSystemDefinition> {
    content.validate_rules()?;
    let instances = |enemy: &Key| {
        members
            .iter()
            .filter_map(|(id, key)| (key == enemy).then_some(*id))
            .collect::<Vec<_>>()
    };
    let cores = instances(&content.core.enemy);
    let arms = instances(&content.arm);
    let orbits = instances(&content.orbit);
    let repair = instances(&content.repair.enemy);
    ensure!(
        cores.len() == 1
            && arms.len() == 4
            && orbits.len() == usize::from(content.orbit_count)
            && repair.len() == 1
            && members.iter().all(|(_, enemy)| content.contains(enemy)),
        "Defense System members do not match its composition"
    );
    let mut anchors = Vec::new();
    for (actor, joint) in arms.into_iter().zip(&content.arm_joints) {
        let bones: Vec<_> = core_model
            .skeleton
            .bones
            .iter()
            .enumerate()
            .filter_map(|(index, bone)| (&bone.name == joint).then_some(index))
            .collect();
        ensure!(
            bones.len() == 1,
            "Defense System requires one attachment for {joint}"
        );
        anchors.push(DefenseArm {
            actor,
            anchor: MeleeAnchor {
                group: None,
                resource: core_model.resource,
                bone: u16::try_from(bones[0])?,
            },
        });
    }
    Ok(DefenseSystemDefinition {
        core: cores[0],
        core_position: content.core.position,
        core_heading: content.core.heading,
        repair: (repair[0], content.repair.position),
        repair_heading: content.repair.heading,
        orbits,
        repair_cycle: content.repair_cycle,
        repair_sound: sound(content.repair_sound)?
            .context("Defense System repair sound is not prepared")?,
        repair_sound_priority: content.repair_sound_priority,
        messages: content.messages.clone(),
        components: members
            .iter()
            .filter_map(|(actor, enemy)| (enemy != &content.core.enemy).then_some(*actor))
            .collect(),
        arms: anchors
            .try_into()
            .map_err(|_| anyhow::anyhow!("invalid Defense System arm count"))?,
        deployment: super::model::motion(Some(core_model), content.deployment.clip)
            .context("Defense System deployment motion is not prepared")?,
        deployment_ticks: content.deployment.ticks,
        deployment_hp_percent: content.deployment.hp_percent,
        deployment_pose: Pose {
            rate: content.deployment.rate,
            blend: content.deployment.blend,
            ..Default::default()
        },
    })
}
