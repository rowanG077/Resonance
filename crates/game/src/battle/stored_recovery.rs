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

/// Scenes specify each pulse's recipients. Single-target spells follow the arte's aim.
pub(super) fn recipient(aim: resonance_content::arte::TechniqueTarget) -> RecoveryTargets {
    use resonance_content::arte::TechniqueTarget;
    match aim {
        TechniqueTarget::SelfTarget => RecoveryTargets::Caster,
        TechniqueTarget::Enemy => RecoveryTargets::OpponentTarget,
        TechniqueTarget::Ally | TechniqueTarget::Unavailable => RecoveryTargets::Target,
    }
}

/// All release formats share the same benefit semantics.
pub(super) fn benefit(source: RecoveryBenefit) -> SpellBenefit {
    match source {
        RecoveryBenefit::Tp { amount } => SpellBenefit::Tp(amount),
        RecoveryBenefit::Haste { percent, updates } => SpellBenefit::Haste { percent, updates },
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
    rule: &Recovery,
    bank: &EffectResource,
    common: &EffectResource,
    techniques: &EffectResource,
    resources: &mut ActionResources,
) -> Result<()> {
    anyhow::ensure!(
        !matches!(rule.targets, RecoveryTargets::Area { .. }) || spell.origin == origin(rule),
        "area recovery and its attack pattern must share a scene origin"
    );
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
    let first = spell.recovery.len();
    for &tick in &rule.ticks {
        let at = INITIALIZATION
            .checked_add(tick)
            .context("recovery tick overflow")?;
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
    if rule.defeat_caster {
        spell.defeat_caster_at = spell.recovery[first..].iter().map(|pulse| pulse.at).min();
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
    fn shared_and_local_benefits_follow_the_arte_target() -> Result<()> {
        use resonance_content::{arte::TechniqueTarget as Aim, battle_projectile::SupportBenefit};
        let json =
            serde_json::json!({"kind":"defense_down","amount":-20,"chance":100,"tint":[1,2,3]});
        let local: RecoveryBenefit = serde_json::from_value(json.clone())?;
        let SupportBenefit::Recovery(shared) = serde_json::from_value(json)? else {
            panic!("expected a recovery benefit");
        };
        assert_eq!(shared, local);
        assert_eq!(recipient(Aim::Enemy), RecoveryTargets::OpponentTarget);
        assert_eq!(recipient(Aim::SelfTarget), RecoveryTargets::Caster);
        assert_eq!(recipient(Aim::Ally), RecoveryTargets::Target);
        Ok(())
    }

    #[test]
    fn recovery_keeps_pattern_startup_and_charges_the_caster_on_first_pulse() -> Result<()> {
        let rule: Recovery = serde_json::from_value(serde_json::json!({
            "ticks": [8, 2],
            "duration": 3,
            "origin": "recipient_center",
            "targets": { "kind": "scene_target" },
            "benefits": [{ "kind": "resurrect", "percent": 30 }],
            "ring": { "first_member": 2, "first_heading": 0, "heading_step": 90 },
            "defeat_caster": true
        }))?;
        let bank = EffectResource {
            resource: resonance_battle::ResourceId(1),
            bank: None,
            members: Vec::new(),
            models: Default::default(),
        };
        let mut spell = PreparedSpell::new(origin(&rule), INITIALIZATION + 12);
        let mut resources = ActionResources::default();
        let emitter = resources.effect_member(&bank, 1)?;
        spell
            .startup
            .push((INITIALIZATION, SpellStartup::Effect(emitter)));
        attach(&mut spell, &rule, &bank, &bank, &bank, &mut resources)?;
        assert!(matches!(
            spell.startup.as_slice(),
            [
                (INITIALIZATION, SpellStartup::Effect(_)),
                (INITIALIZATION, SpellStartup::AllyRing { .. })
            ]
        ));
        assert_eq!(spell.defeat_caster_at, Some(INITIALIZATION + 2));
        assert_eq!(spell.recovery.len(), 2);
        for (pulse, tick) in spell.recovery.iter().zip([2, 8]) {
            assert_eq!(pulse.at, INITIALIZATION + tick);
            assert_eq!(pulse.duration, 3);
            assert_eq!(pulse.targets, RecoveryTargets::SceneTarget);
        }
        let area = Recovery {
            targets: RecoveryTargets::Area {
                radius: 90.,
                inclusive: true,
            },
            origin: RecoveryOrigin::CasterRoot,
            ..rule
        };
        assert!(attach(&mut spell, &area, &bank, &bank, &bank, &mut resources).is_err());
        spell.origin = SpellOrigin::SceneCasterRoot;
        attach(&mut spell, &area, &bank, &bank, &bank, &mut resources)?;
        Ok(())
    }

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
            &mut |sound| Ok(Some(sound)),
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
