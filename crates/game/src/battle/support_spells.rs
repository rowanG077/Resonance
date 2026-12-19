//! Resident support spells share recipient selection and the released spell clock.
use super::{ActionResources, EffectResource};
use anyhow::{Context, Result};
use resonance_battle::{
    PreparedSpell, RecoveryEffectPlacement, RecoveryTargets, SpellBenefit, SpellOrigin,
    SpellPolicy, SpellRecovery, conditions::Condition,
};
use resonance_content::battle_projectile::Table;
use symphonia_constants::SupportSpellId;
use symphonia_constants::TechniqueEffect;

pub fn prepare(
    spell: SupportSpellId,
    parameters: &Table,
    bank: &EffectResource,
    resources: &mut ActionResources,
) -> Result<PreparedSpell> {
    let limit = if spell == SupportSpellId::PurgatorySeal {
        // Revival is immediate and occupies only the release visit.
        0
    } else {
        *parameters
            .support_durations
            .get(&spell.raw())
            .context("missing support spell duration")?
    };
    let buff = |condition| SpellBenefit::Stat {
        condition,
        percent: 10,
        duration: Some(1800),
    };
    let distance_healing = |percent| SpellBenefit::HpByDistance {
        percent,
        distance_step: 200,
        penalty_per_step: 5,
        maximum_penalty: 25,
    };
    let (member, at, benefit) = match spell {
        SupportSpellId::Recover => (
            Some(TechniqueEffect::Recover),
            0,
            SpellBenefit::Cure(resonance_battle::conditions::Cure::Physical),
        ),
        SupportSpellId::Dispel => (
            Some(TechniqueEffect::Dispel),
            0,
            SpellBenefit::Cure(resonance_battle::conditions::Cure::AntiMagic),
        ),
        SupportSpellId::Sharpness => (
            Some(TechniqueEffect::Sharpness),
            0,
            buff(Condition::AttackUp),
        ),
        SupportSpellId::Barrier => (
            Some(TechniqueEffect::Barrier),
            0,
            buff(Condition::DefenseUp),
        ),
        SupportSpellId::Charge => (Some(TechniqueEffect::Charge), 0, SpellBenefit::Tp(15)),
        SupportSpellId::PurgatorySeal => (None, 0, SpellBenefit::Resurrect(0)),
        SupportSpellId::Healer => (Some(TechniqueEffect::Healing), 11, distance_healing(25)),
        SupportSpellId::ChiHealer => (Some(TechniqueEffect::Healing), 11, SpellBenefit::Hp(35)),
        SupportSpellId::GrandHealer => (Some(TechniqueEffect::Healing), 11, distance_healing(45)),
    };
    let effect = member
        .map(|member| resources.effect_member(bank, member.raw()))
        .transpose()?;
    let delayed = at != 0;
    let transfer = spell == SupportSpellId::Charge;
    Ok(PreparedSpell {
        policy: if transfer {
            SpellPolicy::TransferRecovery {
                appearance: effect.context("missing transfer artwork")?,
                apex: 1100.,
                speed: 15.,
                benefit,
            }
        } else {
            Default::default()
        },
        recovery: if transfer {
            vec![]
        } else {
            vec![SpellRecovery {
                duration: 1,
                flash: None,
                at,
                benefit,
                targets: RecoveryTargets::Target,
                effect_placement: match spell {
                    SupportSpellId::Recover => RecoveryEffectPlacement::RecipientRoot,
                    SupportSpellId::Dispel => RecoveryEffectPlacement::CasterFacingCenter,
                    SupportSpellId::Barrier => RecoveryEffectPlacement::RecipientFacingCenter,
                    _ => Default::default(),
                },
                effect: effect.map(|effect| (effect, Default::default())),
            }]
        },
        ..super::resident_spells::release(
            // Immediate pulses select the recipient directly and need no retained point.
            if delayed {
                SpellOrigin::Target
            } else {
                SpellOrigin::Caster
            },
            limit,
        )?
    })
}
