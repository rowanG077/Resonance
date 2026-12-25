//! Compile scene-local support schedules into the ordinary released spell clock.
use super::{ActionResources, EffectResource, stored_spells};
use anyhow::{Context, Result};
use resonance_battle::{
    PreparedSpell, RecoveryTargets, SpellBenefit, SpellEffect, SpellEffectPlacement, SpellOrigin,
    SpellRecovery, SpellStartup,
    conditions::{Buff, Cure},
};
use resonance_content::battle_scene::{RecipientEffect, Recovery, RecoveryBenefit, RecoveryOrigin};

const INITIALIZATION: u16 = stored_spells::TRANSITION_TICKS + 1;

pub(super) fn origin(rule: &Recovery) -> SpellOrigin {
    match rule.origin {
        RecoveryOrigin::Center => SpellOrigin::SceneFixed { position: [0.; 3] },
        RecoveryOrigin::CasterRoot => SpellOrigin::SceneCasterRoot,
        RecoveryOrigin::Ground => SpellOrigin::SceneGround { toward_caster: 0. },
        // Purify places its artwork at body height but tests the radius from the feet.
        RecoveryOrigin::RecipientCenter if matches!(rule.targets, RecoveryTargets::Area { .. }) => {
            SpellOrigin::SceneGround { toward_caster: 0. }
        }
        RecoveryOrigin::RecipientCenter => SpellOrigin::SceneTarget { minimum_height: 0. },
    }
}

pub(super) fn attach(
    spell: &mut PreparedSpell,
    rule: &Recovery,
    bank: &EffectResource,
    common: &EffectResource,
    techniques: &EffectResource,
    resources: &mut ActionResources,
) -> Result<()> {
    spell.aid_response = rule.aid_response;
    if let Some(member) = rule.startup_member {
        let appearance = resources.effect_member(bank, member)?;
        let placement = match rule.origin {
            RecoveryOrigin::RecipientCenter => SpellEffectPlacement::RecipientCenter,
            RecoveryOrigin::CasterRoot => SpellEffectPlacement::CasterRoot,
            _ => SpellEffectPlacement::Scene([0.; 3]),
        };
        spell.effects.push(SpellEffect {
            at: INITIALIZATION,
            appearance,
            placement,
            deferred: true,
            captured_heading_offset: Some(0.),
        });
        spell.effects.sort_by_key(|event| event.at);
    }
    if let Some(ring) = rule.ring {
        let mut member = |slot| {
            resources.effect_member(
                bank,
                ring.first_member
                    .checked_add(slot)
                    .context("invalid ring member")?,
            )
        };
        spell.startup = Some((
            INITIALIZATION,
            SpellStartup::AllyRing {
                effects: [member(0)?, member(1)?, member(2)?, member(3)?],
                first_heading: ring.first_heading,
                heading_step: ring.heading_step,
            },
        ));
    }
    let effect = rule
        .recipient
        .map(|source| {
            let (source, member) = match source {
                RecipientEffect::Scene { member } => (bank, member),
                RecipientEffect::Techniques { member } => (techniques, member),
                RecipientEffect::Common { member } => (common, member),
            };
            resources.effect_member(source, member)
        })
        .transpose()?;
    let mut barrier = None;
    let benefit = match rule.benefit {
        RecoveryBenefit::Hp {
            percent,
            lucky: true,
        } => SpellBenefit::Hp(percent),
        RecoveryBenefit::Hp {
            percent,
            lucky: false,
        } => SpellBenefit::HpWithoutLuck(percent),
        RecoveryBenefit::Revive { fallen_hp } => SpellBenefit::Revive { fallen_hp },
        RecoveryBenefit::Resurrect { percent } => SpellBenefit::Resurrect(percent),
        RecoveryBenefit::HolySong { duration } => SpellBenefit::Buff(Buff::HolySong { duration }),
        RecoveryBenefit::Sacrifice(healing) => SpellBenefit::ReviveByDistance(healing),
        RecoveryBenefit::Cure {
            magical,
            barrier_ticks,
        } => {
            barrier = barrier_ticks.map(|ticks| {
                let duration = Some(ticks);
                if magical {
                    Buff::MagicalBarrier { duration }
                } else {
                    Buff::PhysicalBarrier { duration }
                }
            });
            SpellBenefit::Cure(if magical {
                Cure::AntiMagic
            } else {
                Cure::Physical
            })
        }
        RecoveryBenefit::Stat {
            condition,
            percent,
            duration,
        } => SpellBenefit::Stat {
            condition,
            percent,
            duration,
        },
        RecoveryBenefit::DefenseDown {
            amount,
            chance,
            duration,
            tint,
        } => SpellBenefit::DefenseDown {
            amount,
            chance,
            duration,
            tint,
        },
        RecoveryBenefit::FairyCircle { percent, stats } => {
            SpellBenefit::FairyCircle { percent, stats }
        }
    };
    for &tick in &rule.ticks {
        let pulse = SpellRecovery {
            at: INITIALIZATION
                .checked_add(tick)
                .context("recovery tick overflow")?,
            duration: rule.duration,
            benefit,
            targets: rule.targets,
            effect: effect.map(|appearance| (appearance, Default::default())),
            effect_placement: rule.placement,
            flash: rule.flash,
        };
        if matches!(benefit, SpellBenefit::ReviveByDistance(_)) {
            // The caster pays first. Only the recipients get artwork and a flash.
            spell.recovery.push(SpellRecovery {
                benefit: SpellBenefit::Sacrifice,
                targets: RecoveryTargets::Caster,
                effect: None,
                flash: None,
                ..pulse
            });
        }
        spell.recovery.push(pulse);
        if let Some(buff) = barrier {
            spell.recovery.push(SpellRecovery {
                benefit: SpellBenefit::Buff(buff),
                effect: None,
                flash: None,
                ..pulse
            });
        }
    }
    spell.recovery.sort_by_key(|pulse| pulse.at);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle::recoil;
    const SCENE: u16 = 279;
    #[test]
    #[ignore = "requires cooked Fairy Circle at RESONANCE_TEST_ASSETS"]
    fn fairy_circle_prepares_healing_attack_and_four_moving_emitters() -> Result<()> {
        let (files, selected) = super::super::pattern_spells::tests::cooked_scene(SCENE)?;
        let mut resources = ActionResources::default();
        let spell = stored_spells::prepare(
            &files,
            &recoil::Parameters::load(&files)?,
            &selected,
            &selected.bank,
            &selected.bank,
            &mut resources,
        )?;
        assert_eq!(spell.effect_paths.len(), 4);
        assert!(
            spell
                .effect_paths
                .iter()
                .all(|path| path.at == 61 && path.positions.len() == 361)
        );
        assert!(matches!(
            spell.recovery.as_slice(),
            [SpellRecovery {
                at: 242,
                targets: RecoveryTargets::LivingAllies,
                benefit: SpellBenefit::FairyCircle { percent: 75, .. },
                ..
            }]
        ));
        assert_eq!(spell.projectiles.len(), 1);
        assert_eq!(spell.projectiles[0].at, 253);
        resources.prepare_effects(
            &Default::default(),
            &mut |_| Ok(None),
            &resonance_content::diagnostics::Diagnostics::new(true),
        )?;
        Ok(())
    }
}
