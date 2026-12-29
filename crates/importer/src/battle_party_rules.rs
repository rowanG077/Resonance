//! Named profiles and common combat rules for party members.
use anyhow::Result;
use resonance_content::battle_profile::{self as profile, VoicePolicy};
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
