//! Stored healing and status effects share released-spell timing and recipients.
use super::{ActionResources, EffectResource, stored_spells};
use anyhow::{Context, Result};
use resonance_battle::{
    EffectAppearance, PreparedSpell, RecoveryEffectPlacement, RecoveryTargets, SpellBenefit,
    SpellOrigin, SpellRecovery, SpellStartup,
    conditions::{Buff, Condition, Cure},
};
use resonance_content::battle_scene::Scene;
use symphonia_constants::TechniqueId;

pub(super) fn prepare(
    catalogue: TechniqueId,
    scene: &Scene,
    bank: &EffectResource,
    techniques: &EffectResource,
    resources: &mut ActionResources,
) -> Result<PreparedSpell> {
    if catalogue == TechniqueId::AcidRain {
        return acid_rain(scene, bank, resources);
    }
    use RecoveryTargets::{Area, LivingAllies, SceneTarget, Target};
    let stat = |condition, percent| SpellBenefit::Stat {
        condition,
        percent,
        duration: 1800,
    };
    let (active_ticks, age, benefit, targets, secondary_member) = match catalogue {
        TechniqueId::Heal => (165, 0, SpellBenefit::Hp(60), Target, None),
        TechniqueId::Cure => (165, 0, SpellBenefit::Hp(100), Target, None),
        TechniqueId::Purify => (
            180,
            21,
            SpellBenefit::Cure(Cure::Physical),
            Area {
                radius: scene.recovery_radius.context("missing Purify radius")?,
                inclusive: true,
            },
            None,
        ),
        TechniqueId::Restore => (195, 0, SpellBenefit::Cure(Cure::Physical), Target, None),
        TechniqueId::Nullify => (
            195,
            31,
            SpellBenefit::Cure(Cure::AntiMagic),
            LivingAllies,
            None,
        ),
        TechniqueId::AntiMagic => (195, 0, SpellBenefit::Cure(Cure::AntiMagic), Target, None),
        TechniqueId::Acuteness => (195, 31, stat(Condition::AttackUp, 10), LivingAllies, None),
        TechniqueId::Keenness => (165, 0, stat(Condition::AttackUp, 15), Target, None),
        TechniqueId::FieldBarrier => (195, 31, stat(Condition::DefenseUp, 10), LivingAllies, None),
        TechniqueId::Permaguard => (195, 0, stat(Condition::DefenseUp, 15), Target, None),
        TechniqueId::HealingStream | TechniqueId::HealingWind => (
            215,
            31,
            SpellBenefit::Hp(if catalogue == TechniqueId::HealingStream {
                9
            } else {
                10
            }),
            Area {
                radius: scene
                    .recovery_radius
                    .context("missing healing area radius")?,
                inclusive: true,
            },
            None,
        ),
        TechniqueId::HealingCircle => (
            210,
            31,
            SpellBenefit::Hp(15),
            Area {
                radius: scene
                    .recovery_radius
                    .context("missing Healing Circle radius")?,
                inclusive: true,
            },
            None,
        ),
        TechniqueId::Resurrection => (225, 91, SpellBenefit::Resurrect(30), SceneTarget, None),
        TechniqueId::Revitalize => (235, 81, SpellBenefit::Hp(70), LivingAllies, Some(2)),
        TechniqueId::Revive => (225, 0, SpellBenefit::Buff(Buff::Revive), Target, None),
        _ => anyhow::bail!("unknown stored recovery spell {catalogue}"),
    };
    let effect = EffectAppearance {
        resource: bank.resource,
        member: 1,
    };
    let mut artwork = bank.clone();
    artwork.members = vec![effect.member];
    if let Some(member) = secondary_member {
        artwork.members.push(member);
    }
    resources.effect(artwork)?;
    let recipient_member = match catalogue {
        TechniqueId::Purify => Some(37),
        TechniqueId::Nullify => Some(42),
        TechniqueId::Acuteness => Some(41),
        TechniqueId::FieldBarrier => Some(22),
        _ => None,
    };
    let recipient_effect = if let Some(member) = recipient_member {
        Some(resources.effect_member(techniques, member)?)
    } else {
        secondary_member
            .map(|member| EffectAppearance { member, ..effect })
            .or_else(|| (age == 0).then_some(effect))
    };
    let mut recovery = vec![SpellRecovery {
        duration: if catalogue == TechniqueId::Purify {
            141
        } else {
            1
        },
        effect_placement: match catalogue {
            TechniqueId::Purify
            | TechniqueId::Restore
            | TechniqueId::Nullify
            | TechniqueId::Acuteness
            | TechniqueId::Keenness
            | TechniqueId::FieldBarrier
            | TechniqueId::Permaguard
            | TechniqueId::Revive => RecoveryEffectPlacement::RecipientFacingCenter,
            TechniqueId::AntiMagic => RecoveryEffectPlacement::RecipientFacingCenterUnscaled,
            _ => Default::default(),
        },
        flash: None,
        at: stored_spells::TRANSITION_TICKS + 1 + age,
        benefit,
        targets,
        effect: recipient_effect.map(|effect| (effect, Default::default())),
    }];
    let immunity = match catalogue {
        TechniqueId::Restore => Some(Buff::PhysicalBarrier { persistent: false }),
        TechniqueId::AntiMagic => Some(Buff::MagicalBarrier { persistent: false }),
        _ => None,
    };
    if let Some(buff) = immunity {
        recovery.push(SpellRecovery {
            benefit: SpellBenefit::Buff(buff),
            effect: None,
            ..recovery[0]
        });
    }
    let repeats: &[u16] = match catalogue {
        TechniqueId::HealingStream => &[25, 50, 75, 100],
        TechniqueId::HealingWind => &[35, 70],
        TechniqueId::HealingCircle => &[30, 60, 90],
        _ => &[],
    };
    if !repeats.is_empty() {
        let pulse = recovery[0];
        recovery.extend(repeats.iter().map(|delay| SpellRecovery {
            at: pulse.at + delay,
            ..pulse
        }));
    }
    Ok(PreparedSpell {
        recovery,
        startup: (age != 0).then_some((
            stored_spells::TRANSITION_TICKS + 1,
            SpellStartup::DeferredEffect(effect),
        )),
        ..stored_spells::scene_spell(
            scene, // Ground circles and their upper layers must share the same floor origin.
            match catalogue {
                TechniqueId::Resurrection => SpellOrigin::SceneGround { toward_caster: 0. },
                TechniqueId::HealingStream
                | TechniqueId::HealingWind
                | TechniqueId::HealingCircle => SpellOrigin::TargetGround,
                _ => SpellOrigin::Target,
            },
            active_ticks,
        )?
    })
}

fn acid_rain(
    scene: &Scene,
    bank: &EffectResource,
    resources: &mut ActionResources,
) -> Result<PreparedSpell> {
    const ACTIVE_TICKS: u16 = 240;
    const APPLICATION_TICK: u16 = 120;
    const DEFENSE_AMOUNT: i16 = 15;
    const ACTOR_TINT: [u8; 3] = [32; 3];
    let effect = resources.effect_member(bank, 1)?;
    Ok(PreparedSpell {
        recovery: vec![SpellRecovery {
            duration: 1,
            effect_placement: Default::default(),
            flash: None,
            at: stored_spells::TRANSITION_TICKS
                + stored_spells::ACTIVE_START_TICKS
                + APPLICATION_TICK,
            benefit: SpellBenefit::DefenseDown {
                amount: DEFENSE_AMOUNT,
                duration: 0,
                tint: ACTOR_TINT,
            },
            targets: RecoveryTargets::LivingOpponents,
            effect: None,
        }],
        startup: Some((
            stored_spells::TRANSITION_TICKS + 1,
            SpellStartup::DeferredEffect(effect),
        )),
        ..stored_spells::scene_spell(
            scene,
            SpellOrigin::SceneFixed { position: [0.; 3] },
            ACTIVE_TICKS,
        )?
    })
}
