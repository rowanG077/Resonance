//! Named profiles and common combat rules for party members.
use crate::output;
use anyhow::{Context, Result};
use resonance_content::{
    action,
    battle_normal::{
        Attack,
        document::{Choices, Role},
    },
    battle_profile::{self as profile, VoicePolicy},
    battle_rules,
};
use std::{collections::BTreeMap, path::Path};
use symphonia_constants::{BattleSequenceId, BattleStream, PartyCharacterId};

/// Colette has shorter lines for Holy Song and Judgment in both releases.
pub fn colette_fallbacks(
    policy: &mut VoicePolicy,
    ticks: impl Fn(BattleStream) -> Result<u16>,
) -> Result<()> {
    for (sequence, stream) in [
        (
            BattleSequenceId::HolySong,
            BattleStream::ColetteHolySongFallback,
        ),
        (
            BattleSequenceId::Judgment,
            BattleStream::ColetteJudgmentFallback,
        ),
    ] {
        let row = policy
            .techniques
            .entry(sequence.raw())
            .or_insert(policy.default);
        row.fallback = Some(stream.into());
        row.fallback_ticks = ticks(stream)?;
    }
    Ok(())
}

/// Profiles keep the input policy while the action owns the timeline.
pub type Normals = BTreeMap<PartyCharacterId, BTreeMap<Role, battle_rules::Normal>>;

pub struct Normal {
    pub track: Attack,
    pub continuation: Choices,
    pub reach: [u16; 2],
    pub chain_retry_at: Option<u16>,
}

impl Normal {
    pub fn publish(
        self,
        library: &Path,
        original: PartyCharacterId,
        role: Role,
    ) -> Result<battle_rules::Normal> {
        let action = action::Key::new(format!(
            "battle/artes/normals/{}/{}",
            original
                .resource_name()
                .context("unnamed normal attack owner")?,
            role.name()
        ))?;
        output::resource(
            library,
            &action,
            &action::Definition {
                motions: BTreeMap::new(),
                execution: action::Execution::Normal {
                    track: Box::new(self.track),
                },
            },
        )?;
        Ok(battle_rules::Normal {
            action,
            continuation: self.continuation,
            reach: self.reach,
            chain_retry_at: self.chain_retry_at,
        })
    }
}

/// Resonance's fixed envelope for model-less movement, framing and shadows.
/// Steam uses posed MO and DM markers for collision, with no standing capsule.
pub fn body_collider(original: PartyCharacterId) -> profile::StandingCollider {
    if matches!(original, PartyCharacterId::Genis | PartyCharacterId::Presea) {
        profile::StandingCollider {
            radius: 24.,
            height: 110.,
        }
    } else {
        profile::StandingCollider {
            radius: 30.,
            height: 150.,
        }
    }
}

/// Include elemental variants in the casting policy of their primary arte.
pub fn casting_artes(
    library: &Path,
) -> Result<impl Fn(u32, u16) -> Result<Vec<resonance_content::arte::document::Key>>> {
    use resonance_content::resources::NativeBindings;
    let arte_bindings: NativeBindings<resonance_content::arte::document::Entry> =
        crate::authoring::read_json(library, resonance_content::arte::document::BINDINGS)?;
    let mut artes = BTreeMap::new();
    for (_, key) in arte_bindings.iter() {
        if !artes.contains_key(key) {
            artes.insert(
                key.clone(),
                crate::authoring::read_json::<resonance_content::arte::document::Entry>(
                    library,
                    &key.entry_path(),
                )?,
            );
        }
    }
    Ok(move |owner: u32, magic: u16| {
        let canonical = arte_bindings
            .target(magic.into())
            .with_context(|| format!("native casting policy {owner}/{magic}"))?;
        Ok(artes
            .iter()
            .filter(|(key, entry)| {
                canonical == *key
                    || entry
                        .menu
                        .elemental_base
                        .as_ref()
                        .is_some_and(|key| canonical == key)
            })
            .map(|(key, _)| key.clone())
            .collect())
    })
}

/// Emit named profiles referencing the published directional actions.
pub fn profile_files(table: &profile::Table) -> Result<Vec<(String, Vec<u8>)>> {
    let mut files = Vec::new();
    for original in PartyCharacterId::ALL {
        let name = original.resource_name().unwrap();
        let profile = table.member(&crate::characters::source_key(original.into())?)?;
        files.push(output::resource_file(
            &battle_rules::ProfileKey::new(format!("battle/profiles/{name}"))?,
            profile,
        )?);
    }
    Ok(files)
}
