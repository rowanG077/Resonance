//! Resolve companion defaults and tactics from the owner's battle profile.
use anyhow::{Context, Result};
use resonance_battle::CompanionDefinition;
use resonance_content::{battle_profile, strategy::TechniqueStrategy};
use resonance_events::party::Member;

pub fn prepare(profiles: &battle_profile::Table, member: &Member) -> Result<CompanionDefinition> {
    let profile = profiles.member(&member.character)?;
    let defaults = profile.default_strategy.choices()?;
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
        tactics: profile.companion_tactics,
        initial_policy: member.strategy,
        defaults,
        target_strategies,
        positioning: profiles.companion_positioning,
        normal_selection: profiles.companion_normal_selection,
        limits,
    })
}
