//! Stored elemental spells share resource preparation and explicit contact schedules.
use super::{
    ActionResources, EffectResource,
    encounter::EncounterScene,
    recoil,
    stored_spells::{self, ACTIVE_START_TICKS, CONTACT_INITIALIZATION_TICKS, TRANSITION_TICKS},
};
use anyhow::{Result, bail};
use resonance_battle::{
    EffectAppearance, PreparedSpell, SpellEffect, SpellLaunch, SpellOrigin, SpellPolicy,
    SpellStartup,
};
use resonance_content::prepared::Files;
use symphonia_constants::{BattleSequenceId, TechniqueId};

pub(super) const SCENES: [(TechniqueId, BattleSequenceId); 15] = [
    (TechniqueId::Explosion, BattleSequenceId::Explosion),
    (TechniqueId::FlameLance, BattleSequenceId::FlameLance),
    (TechniqueId::SparkWave, BattleSequenceId::SparkWave),
    (TechniqueId::Indignation, BattleSequenceId::Indignation),
    (
        TechniqueId::ThunderBladeGenis,
        BattleSequenceId::ThunderBlade,
    ),
    (TechniqueId::IceTornado, BattleSequenceId::IceTornado),
    (TechniqueId::FreezeLancer, BattleSequenceId::FreezeLancer),
    (TechniqueId::SpiralFlare, BattleSequenceId::SpiralFlare),
    (TechniqueId::ThunderArrow, BattleSequenceId::ThunderArrow),
    (TechniqueId::Absolute, BattleSequenceId::Absolute),
    (TechniqueId::MeteorStorm, BattleSequenceId::MeteorStorm),
    (TechniqueId::Ray, BattleSequenceId::Ray),
    (
        TechniqueId::ThunderBladeZelosAndKratos,
        BattleSequenceId::ThunderBlade,
    ),
    (TechniqueId::SacredLight, BattleSequenceId::SacredLight),
    (
        TechniqueId::IndignationJudg,
        BattleSequenceId::IndignationJudg,
    ),
];

pub(super) fn prepare(
    files: &Files,
    recoil: &recoil::Parameters,
    catalogue: TechniqueId,
    selected: &EncounterScene<EffectResource>,
    resources: &mut ActionResources,
) -> Result<PreparedSpell> {
    let scene = &selected.choreography;
    let bank = &selected.bank;
    // Each tuple selects a callback age, a projectile, and its damage rule.
    let (lifetime, contacts): (_, &[(u16, usize, usize)]) = match catalogue {
        TechniqueId::Explosion => (190, &[(3, 1, 0), (65, 2, 1)]),
        TechniqueId::FlameLance => (190, &[(15, 1, 0), (90, 2, 1)]),
        TechniqueId::SparkWave => (180, &[(30, 1, 0)]),
        TechniqueId::Indignation => (290, &[(170, 0, 0)]),
        TechniqueId::IndignationJudg => (
            315,
            &[
                (15, 1, 0),
                (80, 2, 1),
                (150, 3, 2),
                (160, 1, 0),
                (220, 4, 3),
            ],
        ),
        TechniqueId::ThunderBladeGenis | TechniqueId::ThunderBladeZelosAndKratos => {
            (170, &[(10, 0, 0), (80, 2, 1)])
        }
        TechniqueId::IceTornado => (200, &[(45, 1, 0)]),
        TechniqueId::FreezeLancer => (
            210,
            &[
                (20, 1, 0),
                (28, 1, 0),
                (36, 1, 0),
                (44, 1, 0),
                (52, 1, 0),
                (60, 1, 0),
            ],
        ),
        TechniqueId::SpiralFlare => (160, &[(30, 1, 0)]),
        TechniqueId::ThunderArrow => (195, &[(60, 1, 0)]),
        TechniqueId::Absolute => (210, &[(62, 1, 0), (120, 2, 1)]),
        TechniqueId::SacredLight => (210, &[]),
        TechniqueId::MeteorStorm => (
            330,
            &[
                (15, 1, 0),
                (30, 1, 0),
                (45, 1, 0),
                (60, 1, 0),
                (75, 1, 0),
                (90, 1, 0),
                (105, 1, 0),
                (120, 1, 0),
                (135, 1, 0),
                (150, 1, 0),
                (165, 1, 0),
                (180, 1, 0),
                (195, 1, 0),
                (210, 1, 0),
            ],
        ),
        _ => bail!("unknown elemental spell {catalogue}"),
    };
    let appearance = |member| EffectAppearance {
        resource: bank.resource,
        member,
    };
    let mut required = bank.clone();
    required.members = match catalogue {
        TechniqueId::ThunderArrow => vec![1, 2],
        TechniqueId::MeteorStorm => vec![1, 3],
        TechniqueId::Absolute => vec![1, 2, 3],
        _ => vec![1],
    };
    resources.effect(required)?;
    let projectiles = selected.scheduled_projectiles(
        files,
        recoil,
        resources,
        contacts
            .iter()
            .map(|&(tick, row, variant)| (tick, row, Some(variant))),
        &[(0, bank), (2, bank), (6, bank)],
    )?;
    let mut spell = PreparedSpell {
        policy: if catalogue == TechniqueId::SparkWave {
            SpellPolicy::TrackGround {
                start: at(31),
                end: at(110),
                speed: 1.25,
            }
        } else {
            SpellPolicy::Static
        },
        projectiles,
        startup: Some((
            TRANSITION_TICKS + 1,
            // Initial particles wait for their next visit; later emissions keep their age.
            if matches!(
                catalogue,
                TechniqueId::Indignation
                    | TechniqueId::Absolute
                    | TechniqueId::Explosion
                    | TechniqueId::FreezeLancer
                    | TechniqueId::SparkWave
                    | TechniqueId::SacredLight
            ) {
                SpellStartup::DeferredEffect(appearance(1))
            } else {
                SpellStartup::Effect(appearance(1))
            },
        )),
        ..stored_spells::scene_spell(
            scene,
            match catalogue {
                TechniqueId::MeteorStorm | TechniqueId::SacredLight => {
                    SpellOrigin::SceneFixed { position: [0.; 3] }
                }
                TechniqueId::SparkWave => SpellOrigin::SceneTargetPlane {
                    height: 200.,
                    toward_caster: 1.,
                    body_center: false,
                },
                TechniqueId::SpiralFlare => SpellOrigin::SceneCasterAhead {
                    distance: 80.,
                    height: 100.,
                },
                TechniqueId::FreezeLancer => SpellOrigin::SceneCasterRing {
                    distance: 100.,
                    minimum_height: 170.,
                },
                _ => SpellOrigin::SceneGround { toward_caster: 1. },
            },
            lifetime,
        )?
    };
    if catalogue == TechniqueId::IndignationJudg {
        const PORTRAIT_DURATION: u16 = 64;
        const PORTRAIT_HOLD: u16 = 61;
        spell.policy = SpellPolicy::Cutin {
            at: at(185),
            catalogue: resonance_battle::TechniqueId(catalogue.raw()),
            duration: PORTRAIT_DURATION,
            hold_ticks: PORTRAIT_HOLD,
            reveal: None,
        };
    }
    if catalogue == TechniqueId::FreezeLancer {
        const RING_RADIUS: f32 = 150.;
        for (projectile, sector) in spell.projectiles.iter_mut().zip([0, 2, 4, 1, 3, 5]) {
            let (sin, cos) = (sector as f32 * std::f32::consts::PI / 3.).sin_cos();
            projectile.origin_offset = [RING_RADIUS * sin, RING_RADIUS * cos, 0.];
            projectile.launch = SpellLaunch::ForwardCone {
                minimum_dot: 0.5,
                vertical_limit: 0.35,
            };
        }
    }
    if catalogue == TechniqueId::Absolute {
        const CAPTURE_RADIUS: f32 = 300.;
        spell.policy = SpellPolicy::CaptureRecipient {
            at: at(62),
            radius: CAPTURE_RADIUS,
        };
        for (tick, member) in [(62, 2), (120, 3)] {
            spell.effects.push(SpellEffect {
                at: at(tick),
                appearance: appearance(member),
                placement: resonance_battle::SpellEffectPlacement::Scene([0.; 3]),
                deferred: true,
                captured_heading_offset: None,
            });
        }
    }
    if catalogue == TechniqueId::ThunderArrow {
        const HEADING_OFFSET: f32 = 22.5;
        const SATELLITE_RADIUS: f32 = 300.;
        // The central effect shares the captured caster heading; satellites face forward.
        spell.startup = None;
        spell.effects.push(SpellEffect {
            at: TRANSITION_TICKS + 1,
            appearance: appearance(1),
            placement: resonance_battle::SpellEffectPlacement::Scene([0.; 3]),
            deferred: true,
            captured_heading_offset: Some(HEADING_OFFSET),
        });
        for satellite in 0..3 {
            let angle = HEADING_OFFSET + satellite as f32 * 120.;
            let (sin, cos) = angle.to_radians().sin_cos();
            spell.effects.push(SpellEffect {
                at: at(10),
                appearance: appearance(2),
                placement: resonance_battle::SpellEffectPlacement::Scene([
                    SATELLITE_RADIUS * sin,
                    0.,
                    SATELLITE_RADIUS * cos,
                ]),
                deferred: true,
                captured_heading_offset: None,
            });
        }
    }
    if catalogue == TechniqueId::MeteorStorm {
        let (heading_offset, effect_member): (f32, _) = (45., 3);
        if scene.strike_points.len() != spell.projectiles.len() {
            bail!(
                "spell {catalogue} requires {} authored strike points",
                spell.projectiles.len()
            );
        }
        spell.startup = None;
        spell.effects.push(SpellEffect {
            at: TRANSITION_TICKS + 1,
            appearance: appearance(1),
            placement: resonance_battle::SpellEffectPlacement::Scene([0.; 3]),
            deferred: false,
            captured_heading_offset: Some(heading_offset),
        });
        let (sin, cos) = heading_offset.to_radians().sin_cos();
        for (projectile, &[x, y, z]) in spell.projectiles.iter_mut().zip(&scene.strike_points) {
            let offset = [x * cos + z * sin, y, z * cos - x * sin];
            projectile.origin_offset = offset;
            projectile.launch = SpellLaunch::Captured(heading_offset);
            spell.effects.push(SpellEffect {
                at: projectile.at - CONTACT_INITIALIZATION_TICKS,
                appearance: appearance(effect_member),
                placement: resonance_battle::SpellEffectPlacement::Scene(offset),
                deferred: true,
                captured_heading_offset: Some(heading_offset),
            });
        }
    }
    Ok(spell)
}

fn at(tick: u16) -> u16 {
    TRANSITION_TICKS + ACTIVE_START_TICKS + tick
}
