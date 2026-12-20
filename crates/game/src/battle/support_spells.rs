//! Resident support spells share recipient selection and the released spell clock.
use super::EffectBanks;
use anyhow::{Context, Result};
use resonance_battle::{
    PreparedSpell, RecoveryBenefit, SpellEffect, SpellEffectPlacement, SpellOrigin, SpellPolicy,
    SpellRecovery,
};
use resonance_content::{
    battle_effect::Tints,
    battle_projectile::{SupportBenefit, SupportSpell},
};

pub fn prepare(
    rule: &SupportSpell,
    arte: &resonance_content::arte::Definition,
    tints: Option<&Tints>,
    bank: resonance_battle::ResourceId,
    common: resonance_battle::ResourceId,
    resources: &mut EffectBanks,
) -> Result<PreparedSpell> {
    let effect = resources.recipient_effect(rule.effect, bank, common, None)?;
    // Immediate pulses select the recipient directly and need no retained point.
    let origin = if rule.at == 0 {
        SpellOrigin::Caster
    } else {
        SpellOrigin::Target
    };
    let mut prepared = PreparedSpell::new(origin, rule.duration);
    let mut tint = Default::default();
    let targets = super::stored_recovery::recipient(arte.capabilities.target);
    let benefit = match rule.benefit {
        SupportBenefit::Inspect { scan_effect } => {
            // The lens helper and the scan each attach an effect.
            prepared.effects.push(SpellEffect {
                tick: rule.at,
                member: resources.effect_member(bank, scan_effect)?,
                placement: SpellEffectPlacement::TargetCenter,
                deferred: true,
                heading_offset: None,
            });
            RecoveryBenefit::Scan { location: true }
        }
        SupportBenefit::Charge {
            amount,
            apex,
            speed,
        } => {
            prepared.policy = SpellPolicy::TransferRecovery {
                appearance: effect,
                apex,
                speed,
                benefit: RecoveryBenefit::Tp { amount },
            };
            return Ok(prepared);
        }
        SupportBenefit::Enchant { duration } => {
            let element = arte.element.context("missing enchantment element")?;
            tint = tints
                .and_then(|tints| tints.effect(element as usize + 1))
                .context("missing enchantment colors")?;
            resonance_content::battle_conditions::Buff::Enchant { element, duration }.into()
        }
        SupportBenefit::Recovery(benefit) => benefit,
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

#[test]
fn changing_a_benefit_keeps_its_effect_and_aim() -> Result<()> {
    use resonance_battle::{RecoveryTargets, ResourceId};
    use resonance_content::arte::TechniqueTarget;
    let mut arte = resonance_content::arte::Definition::default();
    arte.capabilities.target = TechniqueTarget::Enemy;
    for benefit in [
        serde_json::json!({"kind":"resurrect","percent":30}),
        serde_json::json!({"kind":"revive","fallen_hp":5}),
    ] {
        let spell = serde_json::from_value(serde_json::json!({
            "at":0, "duration":1, "benefit":benefit,
            "effect":{"bank":"common","member":42}
        }))?;
        let prepared = prepare(
            &spell,
            &arte,
            None,
            resonance_battle::ResourceId(1),
            resonance_battle::ResourceId(2),
            &mut EffectBanks::mock([1, 2]),
        )?;
        assert_eq!(prepared.recovery.len(), 1);
        let pulse = &prepared.recovery[0];
        assert!(matches!(
            (benefit["kind"].as_str(), pulse.benefits.as_slice()),
            (
                Some("resurrect"),
                [RecoveryBenefit::Resurrect { percent: 30 }]
            ) | (Some("revive"), [RecoveryBenefit::Revive { fallen_hp: 5 }])
        ));
        assert_eq!(pulse.targets, RecoveryTargets::OpponentTarget);
        assert_eq!(pulse.effect.unwrap().0.resource, ResourceId(2));
    }
    Ok(())
}
