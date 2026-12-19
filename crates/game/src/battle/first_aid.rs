//! First Aid restores one living ally and attaches its artwork to the recipient.
use super::{ActionResources, EffectResource};
use anyhow::Result;
use resonance_battle::{PreparedSpell, SpellOrigin, SpellRecovery};
use symphonia_constants::TechniqueEffect;

pub fn prepare(bank: &EffectResource, resources: &mut ActionResources) -> Result<PreparedSpell> {
    let effect = resources.effect_member(bank, TechniqueEffect::Healing.raw())?;
    Ok(PreparedSpell {
        recovery: vec![SpellRecovery {
            duration: 1,
            effect_placement: Default::default(),
            flash: None,
            at: 11,
            benefit: resonance_battle::SpellBenefit::Hp(30),
            targets: resonance_battle::RecoveryTargets::Target,
            effect: Some((effect, Default::default())),
        }],
        ..super::resident_spells::release(SpellOrigin::Target, 90)?
    })
}
