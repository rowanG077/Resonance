//! Resolve companion defaults and tactics from the owner's battle profile.
use anyhow::{Context, Result};
use resonance_battle::CompanionDefinition;
use resonance_content::{battle_profile, strategy::TechniqueStrategy};
use resonance_events::party::Member;
use std::collections::BTreeMap;

fn policies<K: Ord, V: Copy, const N: usize>(
    table: &BTreeMap<K, V>,
    keys: [K; N],
    name: &str,
) -> Result<[V; N]> {
    let rows = keys
        .into_iter()
        .map(|key| {
            table
                .get(&key)
                .copied()
                .with_context(|| format!("missing companion {name} policy"))
        })
        .collect::<Result<Vec<_>>>()?;
    rows.try_into()
        .map_err(|_| anyhow::anyhow!("invalid companion {name} policy count"))
}

pub fn prepare(profiles: &battle_profile::Table, member: &Member) -> Result<CompanionDefinition> {
    let profile = profiles.member(&member.character)?;
    let defaults = profile.default_strategy.choices()?;
    let targets = &profiles.target_strategies;
    let techniques = &profiles.technique_strategies;
    Ok(CompanionDefinition {
        tactics: profile.companion_tactics,
        initial_policy: member.strategy,
        defaults,
        target_strategies: policies(targets, resonance_battle::TargetPolicy::PARTY, "target")?,
        positioning: profiles.companion_positioning,
        normal_selection: profiles.companion_normal_selection,
        limits: policies(techniques, TechniqueStrategy::ALL, "technique")?,
    })
}
