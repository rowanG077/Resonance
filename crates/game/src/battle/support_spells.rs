//! Resident support spells share recipient selection and the released spell clock.
use super::{ActionResources, EffectResource};
use anyhow::{Context, Result};
use resonance_battle::{
    Element, PreparedSpell, RecoveryTargets, SpellBenefit, SpellEffect, SpellEffectPlacement,
    SpellOrigin, SpellPolicy, SpellRecovery,
    conditions::{Buff, Cure},
};
use resonance_content::{
    battle_effect::Tints,
    battle_projectile::{SupportBenefit, SupportSpell},
};

pub fn prepare(
    rule: &SupportSpell,
    element: Option<Element>,
    tints: Option<&Tints>,
    bank: &EffectResource,
    common: &EffectResource,
    resources: &mut ActionResources,
) -> Result<PreparedSpell> {
    let effect_bank = match rule.benefit {
        SupportBenefit::Resurrect { .. } => common,
        _ => bank,
    };
    let effect = resources.effect_member(effect_bank, rule.effect)?;
    // Immediate pulses select the recipient directly and need no retained point.
    let origin = if rule.at == 0 {
        SpellOrigin::Caster
    } else {
        SpellOrigin::Target
    };
    let mut prepared = PreparedSpell::new(origin, rule.duration);
    let mut tint = Default::default();
    let mut targets = RecoveryTargets::Target;
    let benefit = match rule.benefit {
        SupportBenefit::Inspect { scan_effect } => {
            // The lens helper and the scan each attach an effect.
            prepared.effects.push(SpellEffect {
                at: rule.at,
                appearance: resources.effect_member(bank, scan_effect)?,
                placement: SpellEffectPlacement::TargetCenter,
                deferred: true,
                captured_heading_offset: None,
            });
            targets = RecoveryTargets::OpponentTarget;
            SpellBenefit::Scan { location: true }
        }
        SupportBenefit::Cure { magical } => SpellBenefit::Cure(if magical {
            Cure::AntiMagic
        } else {
            Cure::Physical
        }),
        SupportBenefit::Stat {
            condition,
            percent,
            duration,
        } => SpellBenefit::Stat {
            condition,
            percent,
            duration,
        },
        SupportBenefit::Charge {
            amount,
            apex,
            speed,
        } => {
            prepared.policy = SpellPolicy::TransferRecovery {
                appearance: effect,
                apex,
                speed,
                benefit: SpellBenefit::Tp(amount),
            };
            return Ok(prepared);
        }
        SupportBenefit::Resurrect { percent } => SpellBenefit::Resurrect(percent),
        SupportBenefit::Enchant { duration } => {
            let element = element.context("missing enchantment element")?;
            tint = tints
                .and_then(|tints| tints.effect(element as usize + 1))
                .context("missing enchantment colors")?;
            SpellBenefit::Buff(Buff::Enchant { element, duration })
        }
        SupportBenefit::Hp { percent } => SpellBenefit::Hp(percent),
        SupportBenefit::HpByDistance {
            percent,
            distance_step,
            penalty_per_step,
            maximum_penalty,
        } => SpellBenefit::HpByDistance {
            percent,
            distance_step,
            penalty_per_step,
            maximum_penalty,
        },
    };
    prepared.aid_response = rule.aid_response;
    prepared.recovery.push(SpellRecovery {
        duration: 1,
        flash: rule.flash,
        at: rule.at,
        benefits: vec![benefit],
        targets,
        effect_placement: rule.placement,
        effect: Some((effect, tint)),
    });
    Ok(prepared)
}
