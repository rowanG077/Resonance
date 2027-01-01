//! Bind authored contact rules to prepared battle resources.

use anyhow::{Context, Result};
use resonance_battle::{HitRule, MeleeAnchor, MeleeDefinition, MeleeVolume, Sound};
use resonance_content::battle_action::{ActionHit, ContactAttachments, MeleeContact};

pub(super) fn volume<H>(
    contact: &MeleeContact<H>,
    anchors: impl FnOnce(&ContactAttachments) -> anyhow::Result<Vec<MeleeAnchor>>,
) -> anyhow::Result<MeleeVolume> {
    Ok(match &contact.attachments {
        ContactAttachments::BodyCenter {} => MeleeVolume::BodyCenter,
        attachments => MeleeVolume::Attached(anchors(attachments)?),
    })
}

pub(super) fn contact<H>(
    source: &MeleeContact<H>,
    attachments: MeleeVolume,
    hit: HitRule,
) -> std::sync::Arc<MeleeDefinition> {
    std::sync::Arc::new(MeleeDefinition {
        attachments,
        hit,
        duration: source.duration,
        shape: source.shape,
        radius: source.radius,
        height: source.height,
        trail: source.trail,
    })
}

impl super::EffectBanks {
    pub(super) fn native_hit(
        &mut self,
        source: &ActionHit,
        recoil: &resonance_content::battle_recoil::Table,
        sound: &mut dyn FnMut(Sound) -> Result<Option<Sound>>,
        bank: Option<resonance_battle::ResourceId>,
    ) -> Result<HitRule> {
        let mut hit = rules(source, recoil)?;
        if let Some(cue) = source.sound {
            hit.sound = sound(Sound::Cue(cue))?;
        }
        if let Some(member) = source.effect {
            hit.effect = Some(
                self.effect_member(bank.context("hit effect requires an effect bank")?, member)?,
            );
        }
        Ok(hit)
    }
}

pub(super) fn rules<E: Clone, S: Clone>(
    source: &ActionHit<E, S>,
    recoil: &resonance_content::battle_recoil::Table,
) -> Result<HitRule> {
    source.clone().try_map(
        |_| Ok(None),
        |_| Ok(None),
        |request| resonance_battle::RecoilRule::resolve(recoil, request),
    )
}
