//! Bind authored contact rules to prepared battle resources.

use anyhow::{Context, Result};
use resonance_battle::{AttackEvent, HitRule, MeleeAnchor, MeleeDefinition, MeleeVolume, Sound};
use resonance_content::battle_action::{ActionHit, ContactAttachments, MeleeContact};

pub(super) fn volume<H>(
    contact: &MeleeContact<H>,
    anchors: impl FnOnce(&ContactAttachments) -> anyhow::Result<Vec<MeleeAnchor>>,
) -> anyhow::Result<MeleeVolume> {
    Ok(match &contact.attachments {
        ContactAttachments::BodyCenter {} => MeleeVolume::BodyCenter {
            shape: contact.shape,
            radius: contact.radius,
            half_height: contact.height,
        },
        attachments => attached(contact, anchors(attachments)?),
    })
}

pub(super) fn attached<H>(contact: &MeleeContact<H>, anchors: Vec<MeleeAnchor>) -> MeleeVolume {
    MeleeVolume::Attached {
        anchors,
        shape: contact.shape,
        radius: contact.radius,
        half_height: contact.height,
    }
}

pub(super) fn contact(duration: u16, volume: MeleeVolume, hit: HitRule) -> AttackEvent {
    AttackEvent::Contact {
        definition: std::sync::Arc::new(MeleeDefinition {
            volume,
            hit,
            trail: None,
        }),
        duration,
    }
}

impl super::ActionResources {
    pub(super) fn native_hit(
        &mut self,
        source: &ActionHit,
        recoil: &super::recoil::Parameters,
        sound: &mut dyn FnMut(Sound) -> Result<Option<Sound>>,
        bank: Option<&super::EffectResource>,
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

pub(super) fn rules<E, S>(
    source: &resonance_content::battle_action::ActionHit<E, S>,
    recoil: &super::recoil::Parameters,
) -> anyhow::Result<resonance_battle::HitRule> {
    Ok(resonance_battle::HitRule {
        kind: source.kind,
        arte: source.arte,
        effect: None,
        effect_on_guard: source.effect_on_guard,
        sound: None,
        overlimit_pause: true,
        power: source.power,
        element: source.element,
        prevents_defeat: source.prevents_defeat,
        finisher_grade: source.finisher_grade,
        hp_drain: source.hp_drain,
        guard: resonance_battle::GuardRule {
            enabled: !source.bypass_guard,
            suppress_sound: source.suppress_guard_sound,
            pressure: source.guard_pressure,
            breaks: source.breaks_guard,
            unbreakable: source.unbreakable_guard,
        },
        reaction: resonance_battle::ReactionRule {
            capture: source.capture,
            suppress: source.suppress_reaction,
            force: source.force_reaction,
            recoil: recoil.hit(source)?,
            direction: Default::default(),
            hitstun: source.hitstun,
            alternate_motion: source.alternate_motion,
            armor_damage: source.armor_damage,
            stun_chance: source.stun_chance,
            stagger: source.stagger,
            hits_down: source.hits_down,
        },
        condition: source.condition,
    })
}
