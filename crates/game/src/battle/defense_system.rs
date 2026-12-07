//! Resolve the Defense System's component identities and body attachments once.
use anyhow::{Context, Result, ensure};
use resonance_battle::{
    ActorId, DefenseArm, DefenseParts, DefenseSystemDefinition, ModelDefinition, Sound,
};
use resonance_content::{battle_defense_system::Definition, battle_enemy::document::Key};

#[cfg(test)]
mod tests;

pub fn definition<A: Clone>(
    content: &Definition<Key, A>,
    members: &[(ActorId, Key)],
    core_model: &ModelDefinition,
    sound: impl FnOnce(A) -> Result<Option<Sound>>,
) -> Result<DefenseSystemDefinition> {
    content.validate_rules()?;
    let instances = |enemy: &Key| {
        members
            .iter()
            .filter_map(|(id, key)| (key == enemy).then_some(*id))
            .collect::<Vec<_>>()
    };
    let parts = &content.parts;
    let arms = instances(&parts.arm);
    let orbits = instances(&parts.orbit);
    ensure!(
        arms.len() == 4
            && orbits.len() == usize::from(parts.orbit_count)
            && members.iter().all(|(_, enemy)| content.contains(enemy)),
        "Defense System members do not match its composition"
    );
    let mut anchors = Vec::new();
    for (actor, joint) in arms.into_iter().zip(&parts.arm_joints) {
        let mut bones = core_model
            .skeleton
            .bones
            .iter()
            .enumerate()
            .filter_map(|(index, bone)| (&bone.name == joint).then_some(index));
        let bone = bones
            .next()
            .filter(|_| bones.next().is_none())
            .with_context(|| format!("Defense System requires one attachment for {joint}"))?;
        anchors.push(DefenseArm {
            actor,
            anchor: core_model.body_anchor(u16::try_from(bone)?),
        });
    }
    let bound = content.clone().try_map(
        |key| match instances(&key).as_slice() {
            [actor] => Ok(*actor),
            _ => anyhow::bail!("Defense System requires one fixed member {key}"),
        },
        |audio| sound(audio)?.context("Defense System repair sound is not prepared"),
        |_| {
            Ok(DefenseParts {
                body: core_model.resource,
                components: members
                    .iter()
                    .filter_map(|(actor, enemy)| (enemy != &content.core.enemy).then_some(*actor))
                    .collect(),
                arms: anchors
                    .try_into()
                    .map_err(|_| anyhow::anyhow!("invalid Defense System arm count"))?,
                orbits,
            })
        },
    )?;
    ensure!(
        core_model.motions.contains_key(&bound.deployment.clip),
        "Defense System deployment motion is not prepared"
    );
    Ok(bound)
}
