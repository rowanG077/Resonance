//! Compile scene-local support schedules into the ordinary released spell clock.
use super::{ActionResources, EffectResource, stored_spells};
use anyhow::{Context, Result};
use resonance_battle::{
    PreparedSpell, RecoveryTargets, SpellBenefit, SpellEffect, SpellEffectPlacement, SpellRecovery,
    SpellStartup,
    conditions::{Buff, Cure},
};
use resonance_content::battle_scene::{RecipientEffect, Recovery, RecoveryBenefit, RecoveryOrigin};

const INITIALIZATION: u16 = stored_spells::TRANSITION_TICKS + 1;

/// Scenes specify each pulse's recipients. Single-target spells follow the arte's aim.
pub(super) fn recipient(aim: resonance_content::arte::TechniqueTarget) -> RecoveryTargets {
    use resonance_content::arte::TechniqueTarget;
    match aim {
        TechniqueTarget::SelfTarget => RecoveryTargets::Caster,
        TechniqueTarget::Enemy => RecoveryTargets::OpponentTarget,
        TechniqueTarget::Ally | TechniqueTarget::Unavailable => RecoveryTargets::Target,
    }
}

pub(super) fn timeline(
    spell: &resonance_content::action::Spell,
    aim: resonance_content::arte::TechniqueTarget,
) -> Vec<SpellRecovery> {
    spell
        .benefits
        .iter()
        .map(|&(at, source)| SpellRecovery {
            at,
            duration: 1,
            targets: recipient(aim),
            benefits: vec![benefit(source)],
            effect: None,
            effect_placement: Default::default(),
            flash: None,
        })
        .collect()
}

/// All release formats share the same benefit semantics.
pub(super) fn benefit(source: RecoveryBenefit) -> SpellBenefit {
    match source {
        RecoveryBenefit::Tp { amount } => SpellBenefit::Tp(amount),
        RecoveryBenefit::Stop { duration } => SpellBenefit::Stop(duration),
        RecoveryBenefit::Haste { percent, updates } => SpellBenefit::Haste { percent, updates },
        RecoveryBenefit::Invulnerable { duration } => {
            SpellBenefit::Buff(Buff::Invulnerable { duration })
        }
        RecoveryBenefit::CureAll => SpellBenefit::Cure(Cure::All),
        RecoveryBenefit::HpByDistance {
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
        RecoveryBenefit::Restore { percent } => SpellBenefit::Restore(percent),
        RecoveryBenefit::PhysicalBoost { percent, duration } => {
            SpellBenefit::Buff(Buff::PhysicalBoost { percent, duration })
        }
        RecoveryBenefit::ReviveByDistance(healing) => SpellBenefit::ReviveByDistance(healing),
        RecoveryBenefit::Cure { magical } => SpellBenefit::Cure(if magical {
            Cure::AntiMagic
        } else {
            Cure::Physical
        }),
        RecoveryBenefit::Barrier { magical, duration } => {
            let duration = Some(duration);
            SpellBenefit::Buff(if magical {
                Buff::MagicalBarrier { duration }
            } else {
                Buff::PhysicalBarrier { duration }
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
        RecoveryBenefit::Cleanse => SpellBenefit::Cure(Cure::Ailments),
    }
}

impl ActionResources {
    pub(super) fn recipient_effect(
        &mut self,
        effect: RecipientEffect,
        techniques: &EffectResource,
        common: &EffectResource,
        scene: Option<&EffectResource>,
    ) -> Result<resonance_battle::EffectAppearance> {
        match effect {
            RecipientEffect::Scene { member } => {
                self.effect_member(scene.context("missing scene for recipient effect")?, member)
            }
            RecipientEffect::Techniques { member } => self.effect_member(techniques, member),
            RecipientEffect::Common { member } => self.effect_member(common, member),
        }
    }
}

pub(super) fn attach(
    spell: &mut PreparedSpell,
    rules: &[Recovery],
    bank: &EffectResource,
    common: &EffectResource,
    techniques: &EffectResource,
    resources: &mut ActionResources,
) -> Result<()> {
    spell.aid_response = rules.first().is_some_and(|rule| rule.aid_response);
    for rule in rules {
        anyhow::ensure!(
            !matches!(
                rule.targets,
                RecoveryTargets::Area { .. } | RecoveryTargets::OpponentArea { .. }
            ) || spell.origin == rule.scene_origin(),
            "area recovery and its attack pattern must share a scene origin"
        );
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
            spell.startup.push((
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
            .map(|source| resources.recipient_effect(source, techniques, common, Some(bank)))
            .transpose()?;
        let benefits: Vec<_> = rule.benefits.iter().copied().map(benefit).collect();
        for &tick in &rule.ticks {
            let at = INITIALIZATION
                .checked_add(tick)
                .context("recovery tick overflow")?;
            if rule.defeat_caster {
                spell.defeat_caster_at = Some(spell.defeat_caster_at.map_or(at, |old| old.min(at)));
            }
            spell.recovery.push(SpellRecovery {
                at,
                duration: rule.duration,
                benefits: benefits.clone(),
                targets: rule.targets,
                effect_placement: rule.placement,
                effect: effect.map(|appearance| (appearance, Default::default())),
                flash: rule.flash,
            });
        }
    }
    spell.effects.sort_by_key(|event| event.at);
    spell.recovery.sort_by_key(|pulse| pulse.at);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle::pattern_spells::tests::{cooked_scene, prepare_cooked};
    const SCENE: u16 = 279;

    #[test]
    fn shared_and_local_benefits_follow_the_arte_target() -> Result<()> {
        use resonance_content::{arte::TechniqueTarget as Aim, battle_projectile::SupportBenefit};
        let json =
            serde_json::json!({"kind":"defense_down","amount":-20,"chance":100,"tint":[1,2,3]});
        let spell: resonance_content::action::Spell = serde_json::from_value(serde_json::json!({
            "cast_ticks": 1, "recovery_ticks": 2, "duration": 8, "origin": {"kind":"caster"},
            "benefits": [[4, json]]
        }))?;
        let SupportBenefit::Recovery(shared) = serde_json::from_value(json)? else {
            panic!("expected a recovery benefit");
        };
        assert_eq!(spell.benefits, [(4, shared)]);
        for (aim, targets) in [
            (Aim::Enemy, RecoveryTargets::OpponentTarget),
            (Aim::SelfTarget, RecoveryTargets::Caster),
            (Aim::Ally, RecoveryTargets::Target),
        ] {
            let pulses = timeline(&spell, aim);
            assert_eq!(pulses.len(), 1);
            let pulse = &pulses[0];
            assert_eq!((pulse.at, pulse.duration, pulse.targets), (4, 1, targets));
            assert!(matches!(
                pulse.benefits.as_slice(),
                [SpellBenefit::DefenseDown {
                    amount: -20,
                    chance: 100,
                    duration: None,
                    tint: [1, 2, 3]
                }]
            ));
        }
        Ok(())
    }

    #[test]
    fn recovery_keeps_pattern_startup_and_charges_the_caster_on_first_pulse() -> Result<()> {
        let schedules: Vec<Recovery> = serde_json::from_value(serde_json::json!([{
            "ticks": [8, 2],
            "duration": 3,
            "origin": "recipient_center",
            "targets": { "kind": "scene_target" },
            "benefits": [{ "kind": "resurrect", "percent": 30 }],
            "ring": { "first_member": 2, "first_heading": 0, "heading_step": 90 },
            "defeat_caster": true
        }, {
            "ticks": [8, 5],
            "duration": 1,
            "origin": "recipient_center",
            "targets": { "kind": "living_opponents" },
            "benefits": [{ "kind": "stop", "duration": 300 }],
            "defeat_caster": true
        }]))?;
        let bank = EffectResource::empty(1);
        let mut spell = PreparedSpell::new(schedules[0].scene_origin(), INITIALIZATION + 12);
        let mut resources = ActionResources::default();
        let emitter = resources.effect_member(&bank, 1)?;
        spell
            .startup
            .push((INITIALIZATION, SpellStartup::Effect(emitter)));
        attach(&mut spell, &schedules, &bank, &bank, &bank, &mut resources)?;
        assert!(matches!(
            spell.startup.as_slice(),
            [
                (INITIALIZATION, SpellStartup::Effect(_)),
                (INITIALIZATION, SpellStartup::AllyRing { .. })
            ]
        ));
        assert_eq!(spell.defeat_caster_at, Some(INITIALIZATION + 2));
        assert_eq!(spell.recovery.len(), 4);
        for (pulse, (tick, rule)) in spell.recovery.iter().zip([(2, 0), (5, 1), (8, 0), (8, 1)]) {
            assert_eq!(pulse.at, INITIALIZATION + tick);
            assert_eq!(pulse.duration, schedules[rule].duration);
            assert_eq!(pulse.targets, schedules[rule].targets);
        }
        assert!(matches!(
            spell.recovery[1].benefits.as_slice(),
            [SpellBenefit::Stop(300)]
        ));
        let area = [Recovery {
            targets: RecoveryTargets::Area {
                radius: 90.,
                inclusive: true,
            },
            origin: RecoveryOrigin::CasterRoot,
            ..schedules[0].clone()
        }];
        assert!(attach(&mut spell, &area, &bank, &bank, &bank, &mut resources).is_err());
        spell.origin = area[0].scene_origin();
        attach(&mut spell, &area, &bank, &bank, &bank, &mut resources)?;
        Ok(())
    }

    #[test]
    #[ignore = "requires cooked Fairy Circle at RESONANCE_TEST_ASSETS"]
    fn fairy_circle_prepares_healing_attack_and_four_moving_emitters() -> Result<()> {
        let (files, selected) = cooked_scene(SCENE)?;
        let mut resources = ActionResources::default();
        let spell = prepare_cooked(&files, &selected, &mut resources)?;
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
                benefits,
                ..
            }] if matches!(benefits.as_slice(), [SpellBenefit::Hp(75), SpellBenefit::Cure(Cure::Ailments),
            SpellBenefit::Stat{..}, SpellBenefit::Stat{..}, SpellBenefit::Stat{..}])
        ));
        assert_eq!(spell.projectiles.len(), 1);
        assert_eq!(spell.projectiles[0].at, 253);
        // A direct enemy spell with this mix of pulses and damage still
        // announces the attack's element when aimed at an opponent.
        use crate::battle::enemy::projectile_threat;
        use resonance_battle::{CastingThreat, Element, TechniqueTarget as Aim};
        assert_eq!(
            projectile_threat(Aim::Enemy, &spell),
            Some(CastingThreat {
                offensive: true,
                element: Some(Element::Light)
            })
        );
        assert_eq!(projectile_threat(Aim::SelfTarget, &spell), None);
        assert_eq!(projectile_threat(Aim::Ally, &spell), None);
        resources.prepare_effects(
            &Default::default(),
            &mut |_| Ok(None),
            &resonance_content::diagnostics::Diagnostics::new(true),
        )?;
        Ok(())
    }
}
