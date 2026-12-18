//! Colette's angel spells use the shared release clock and party benefits.
use super::{ActionResources, EffectResource, recoil, stored_spells};
use anyhow::{Context, Result, bail, ensure};
use resonance_battle::{
    EffectAppearance, PreparedSpell, RecoveryTargets, SpellBenefit, SpellEffect,
    SpellEffectPlacement, SpellOrigin, SpellPolicy, SpellProjectile, SpellRecovery, SpellStartup,
    conditions::Buff,
};
use resonance_content::{battle_scene::Scene, prepared::Files};
use std::sync::Arc;
use symphonia_constants::{BattleSequenceId, TechniqueId};

pub(super) const SCENES: [(TechniqueId, BattleSequenceId); 4] = [
    (TechniqueId::HolySong, BattleSequenceId::HolySong),
    (
        TechniqueId::JudgmentColetteAndZelos,
        BattleSequenceId::Judgment,
    ),
    (TechniqueId::Sacrifice, BattleSequenceId::Sacrifice),
    (TechniqueId::HolyJudgment, BattleSequenceId::HolyJudgment),
];

pub(super) fn prepare(
    files: &Files,
    recoil: &recoil::Parameters,
    catalogue: TechniqueId,
    scene: &Scene,
    bank: &EffectResource,
    resources: &mut ActionResources,
) -> Result<PreparedSpell> {
    const SACRIFICE_BURST_AGE: u16 = 135;
    const SACRIFICE_LAST_CONTACT_AGE: u16 = 195;
    let active_ticks = match catalogue {
        TechniqueId::HolySong => 160,
        TechniqueId::JudgmentColetteAndZelos => 200,
        TechniqueId::Sacrifice => 330,
        TechniqueId::HolyJudgment => 380,
        _ => bail!("unknown angel spell {catalogue}"),
    };
    let appearance = |member| EffectAppearance {
        resource: bank.resource,
        member,
    };
    let mut artwork = bank.clone();
    artwork.members = match catalogue {
        TechniqueId::Sacrifice => vec![1, 2, 3, 4, 5],
        TechniqueId::HolyJudgment => vec![1, 2, 3, 4],
        _ => vec![1, 2],
    };
    resources.effect(artwork)?;
    let mut spell = PreparedSpell {
        startup: Some((
            stored_spells::TRANSITION_TICKS + 1,
            if catalogue == TechniqueId::HolySong {
                SpellStartup::DeferredEffect(appearance(1))
            } else {
                SpellStartup::Effect(appearance(1))
            },
        )),
        ..stored_spells::scene_spell(scene, SpellOrigin::CasterRoot, active_ticks)?
    };
    if matches!(catalogue, TechniqueId::HolySong | TechniqueId::Sacrifice) {
        const PRAYER_AGE: u16 = 15;
        spell.policy = SpellPolicy::CasterPose {
            at: at(PRAYER_AGE),
            pose: None,
            lift: (catalogue == TechniqueId::Sacrifice).then_some(resonance_battle::SpellLift {
                height: 120.,
                rise_until: at(SACRIFICE_BURST_AGE),
                fall_at: at(SACRIFICE_LAST_CONTACT_AGE),
            }),
        };
    }
    if matches!(catalogue, TechniqueId::HolySong | TechniqueId::HolyJudgment) {
        let benefit_age = if catalogue == TechniqueId::HolyJudgment {
            210
        } else {
            90
        };
        spell.recovery.push(SpellRecovery {
            duration: 1,
            effect_placement: resonance_battle::RecoveryEffectPlacement::RecipientFacingCenter,
            flash: None,
            at: at(benefit_age),
            benefit: SpellBenefit::Buff(Buff::HolySong),
            targets: RecoveryTargets::LivingAllies,
            effect: Some((appearance(2), Default::default())),
        });
    }
    if matches!(
        catalogue,
        TechniqueId::JudgmentColetteAndZelos | TechniqueId::HolyJudgment
    ) {
        const STRIKE_COUNT: usize = 17;
        const STRIKE_INTERVAL: u16 = 6;
        const PATTERN_HEADING: f32 = 20.;
        let (first_strike, strike_effect) = if catalogue == TechniqueId::HolyJudgment {
            (210, 3)
        } else {
            (30, 2)
        };
        ensure!(
            scene.strike_points.len() == STRIKE_COUNT,
            "Judgment scene has an incomplete strike pattern"
        );
        let projectile = contact(files, recoil, scene, bank, resources, 1, 0)?;
        spell.origin = SpellOrigin::SceneFixed { position: [0.; 3] };
        if catalogue == TechniqueId::HolyJudgment {
            const PORTRAIT_HOLD: u16 = 71;
            // Two invisible endpoints surround the 102 visible presentation updates.
            const PORTRAIT_DURATION: u16 = 104;
            spell.policy = SpellPolicy::Cutin {
                at: at(90),
                catalogue: resonance_battle::TechniqueId(catalogue.raw()),
                duration: PORTRAIT_DURATION,
                hold_ticks: PORTRAIT_HOLD,
                reveal: Some((at(150), "Holy Judgment")),
            };
            spell.startup = None;
            for (age, member) in [(130, 4), (150, 1)] {
                spell.effects.push(SpellEffect {
                    at: at(age),
                    appearance: appearance(member),
                    placement: SpellEffectPlacement::CasterGround,
                    deferred: true,
                    captured_heading_offset: None,
                });
            }
        }
        let (sin, cos) = PATTERN_HEADING.to_radians().sin_cos();
        for (index, &[x, y, z]) in scene.strike_points.iter().enumerate() {
            let at = at(first_strike + STRIKE_INTERVAL * index as u16);
            let offset = [cos * x + sin * z, y, -sin * x + cos * z];
            // The beam begins before its contact becomes active.
            let mut contact = SpellProjectile::new(at + 1, Arc::clone(&projectile));
            contact.origin_offset = offset;
            spell.projectiles.push(contact);
            spell.effects.push(SpellEffect {
                at,
                appearance: appearance(strike_effect),
                placement: SpellEffectPlacement::Scene(offset),
                deferred: true,
                captured_heading_offset: Some(PATTERN_HEADING),
            });
        }
    } else if catalogue == TechniqueId::Sacrifice {
        const BENEFIT_AGE: u16 = 150;
        spell.origin = SpellOrigin::SceneFixed { position: [0.; 3] };
        spell.startup = Some((
            stored_spells::TRANSITION_TICKS + 1,
            SpellStartup::CasterGroundEffect(appearance(1)),
        ));
        for (tick, member, placement) in [
            (
                stored_spells::TRANSITION_TICKS + 1,
                3,
                SpellEffectPlacement::CasterCenter,
            ),
            (
                at(SACRIFICE_BURST_AGE),
                5,
                SpellEffectPlacement::EnemyCenters,
            ),
            (
                at(SACRIFICE_BURST_AGE),
                4,
                SpellEffectPlacement::CasterCenter,
            ),
        ] {
            spell.effects.push(SpellEffect {
                at: tick,
                appearance: appearance(member),
                placement,
                deferred: true,
                captured_heading_offset: None,
            });
        }
        for (age, member, variant) in [(BENEFIT_AGE, 1, 0), (SACRIFICE_LAST_CONTACT_AGE, 2, 1)] {
            spell.projectiles.push(SpellProjectile::new(
                at(age) + 1,
                contact(files, recoil, scene, bank, resources, member, variant)?,
            ));
        }
        spell.recovery.push(SpellRecovery {
            duration: 1,
            effect_placement: Default::default(),
            flash: None,
            at: at(BENEFIT_AGE),
            benefit: SpellBenefit::Sacrifice(appearance(2)),
            targets: RecoveryTargets::Caster,
            effect: None,
        });
    }
    Ok(spell)
}

fn at(age: u16) -> u16 {
    stored_spells::TRANSITION_TICKS + stored_spells::ACTIVE_START_TICKS + age
}

fn contact(
    files: &Files,
    recoil: &recoil::Parameters,
    scene: &Scene,
    bank: &EffectResource,
    resources: &mut ActionResources,
    member: usize,
    variant: usize,
) -> Result<Arc<resonance_battle::ProjectileDefinition>> {
    let source = scene
        .projectiles
        .get(member)
        .context("angel scene has no requested contact")?;
    let rule = source.hit_variant(variant)?;
    resources.scene_projectile(
        files,
        &source.projectile,
        rule,
        recoil,
        bank,
        &[(0, bank), (2, bank), (6, bank)],
    )
}
