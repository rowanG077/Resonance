//! Apply the selected statistics variant to the prepared actor and its AI.
use anyhow::{Context, Result};
use resonance_battle::{EnemyBehavior, EnemyDecisionDefinition, ModelDefinition};
use resonance_content::battle_enemy::rules::{Rules, VariantChange};

pub(super) fn changes(rules: &Rules, variant: usize) -> impl Iterator<Item = &VariantChange> {
    rules
        .variant_changes
        .iter()
        .filter(move |change| variant < usize::from(change.before_variant))
}

pub(super) fn apply(
    rules: &Rules,
    variant: usize,
    model: Option<&ModelDefinition>,
    decision: &mut EnemyDecisionDefinition,
) -> Result<()> {
    for change in changes(rules, variant) {
        for &row in &change.inactive_actions {
            let choice = decision
                .choices
                .get_mut(usize::from(row))
                .context("missing enemy variant action")?;
            choice.weight = 0;
            choice.chain_group = 0;
        }
        for name in &change.hidden_bones {
            let index = model
                .context("enemy variant requires a prepared body")?
                .skeleton
                .bones
                .iter()
                .position(|bone| bone.name == *name)
                .with_context(|| format!("missing enemy variant bone {name}"))?;
            let behavior = decision
                .behavior
                .get_or_insert_with(|| EnemyBehavior::ModelParts {
                    bone_scales: Vec::new(),
                });
            let EnemyBehavior::ModelParts { bone_scales } = behavior else {
                anyhow::bail!("enemy variant bone overrides require model-parts behavior");
            };
            bone_scales.push((u16::try_from(index)?, [0.; 3]));
        }
    }
    Ok(())
}
