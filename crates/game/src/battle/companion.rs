//! Resolve companion defaults by actual owner; native roles only enable native policy branches.
use super::party::Character;
use anyhow::{Context, Result};
use resonance_battle::CompanionDefinition;
use resonance_content::{battle_profile, strategy::TechniqueStrategy};
use resonance_events::party::Member;

pub fn prepare(
    profiles: &battle_profile::Table,
    native_role: Option<Character>,
    member: &Member,
) -> Result<CompanionDefinition> {
    let defaults = profiles
        .member(&member.character)?
        .default_strategy
        .choices()?;
    let target_strategies = resonance_battle::TargetPolicy::PARTY
        .into_iter()
        .map(|policy| {
            profiles
                .target_strategies
                .get(&policy)
                .copied()
                .context("missing companion target policy")
        })
        .collect::<Result<Vec<_>>>()?
        .try_into()
        .map_err(|_| anyhow::anyhow!("invalid companion target policy count"))?;
    let limits = TechniqueStrategy::ALL
        .into_iter()
        .map(|policy| {
            profiles
                .technique_strategies
                .get(&policy)
                .copied()
                .context("missing companion technique policy")
        })
        .collect::<Result<Vec<_>>>()?
        .try_into()
        .map_err(|_| anyhow::anyhow!("invalid companion technique policy count"))?;
    Ok(CompanionDefinition {
        character: native_role,
        initial_policy: member.strategy,
        defaults,
        target_strategies,
        positioning: profiles.companion_positioning,
        normal_selection: profiles.companion_normal_selection,
        limits,
    })
}
