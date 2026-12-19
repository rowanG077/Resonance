//! Elemental seals temporarily enchant an ally's weapon.
use super::{ActionResources, EffectResource};
use anyhow::{Context, Result};
use resonance_battle::{
    Element, PreparedSpell, RecoveryTargets, SpellBenefit, SpellOrigin, SpellRecovery,
    conditions::Buff,
};
use resonance_content::battle_effect::Tints;
use symphonia_constants::TechniqueEffect;
use symphonia_constants::TechniqueId;

pub(super) fn supports(technique: TechniqueId) -> bool {
    matches!(
        technique,
        TechniqueId::SSealFire
            | TechniqueId::SSealWater
            | TechniqueId::SSealWind
            | TechniqueId::SSealLight
            | TechniqueId::TSealEarth
            | TechniqueId::TSealIce
            | TechniqueId::TSealLightning
            | TechniqueId::TSealDarkness
    )
}

pub(super) fn prepare(
    element: Option<Element>,
    bank: &EffectResource,
    tints: &Tints,
    resources: &mut ActionResources,
) -> Result<PreparedSpell> {
    let element = element.context("elemental seal has no enchantment element")?;
    let effect = resources.effect_member(bank, TechniqueEffect::ElementalSeal.raw())?;
    let tint = tints
        .effect(element as usize + 1)
        .context("missing elemental seal colors")?;
    let [r, g, b, _] = tints.actors.buff;
    Ok(PreparedSpell {
        recovery: vec![SpellRecovery {
            duration: 1,
            effect_placement: Default::default(),
            flash: Some([r, g, b]),
            at: 0,
            benefit: SpellBenefit::Buff(Buff::Quartz(element)),
            targets: RecoveryTargets::Target,
            effect: Some((effect, tint)),
        }],
        ..super::resident_spells::release(SpellOrigin::Caster, 90)?
    })
}
