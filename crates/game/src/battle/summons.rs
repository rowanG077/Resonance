//! Ordinary summons prepare their scene, contacts and party blessing together.
use super::{ActionResources, EffectResource, recoil, stored_spells, voice};
use anyhow::{Context, Result, bail, ensure};
use resonance_battle::{
    EffectAppearance, PreparedSpell, PreparedSummon, Sound, SpellOrigin, SummonBlessing,
    SummonContact, SummonEffect, SummonEntryDefinition, SummonHeading, SummonOrigin, SummonPoint,
};
use resonance_content::prepared::Files;
use std::sync::Arc;
use symphonia_constants::BattleCue;
use symphonia_constants::BattleStream;
use symphonia_constants::CommonEffect;
use symphonia_constants::TechniqueEffect;
use symphonia_constants::{BattleSequenceId, TechniqueId};

const ACTIVE_START: u16 = 1;
// Summon contacts enter the next projectile update after their scene callback.
const PROJECTILE_VISIT_DELAY: u16 = 1;
const BLESSING_RADIUS: f32 = 512.;
const CELSIUS_ICE_SOUND_TICKS: [u16; 6] = [126, 134, 142, 150, 158, 166];
const PATTERN_HEADING: f32 = 20.;
const PATTERN_FIRST_STRIKE: u16 = 140;

const SCENES: [(TechniqueId, BattleSequenceId); 10] = [
    (TechniqueId::SummonFire, BattleSequenceId::SummonFire),
    (TechniqueId::SummonWater, BattleSequenceId::SummonWater),
    (TechniqueId::SummonWind, BattleSequenceId::SummonWind),
    (TechniqueId::SummonLight, BattleSequenceId::SummonLight),
    (TechniqueId::SummonEarth, BattleSequenceId::SummonEarth),
    (TechniqueId::SummonIce, BattleSequenceId::SummonIce),
    (
        TechniqueId::SummonLightning,
        BattleSequenceId::SummonLightning,
    ),
    (
        TechniqueId::SummonDarkness,
        BattleSequenceId::SummonDarkness,
    ),
    (TechniqueId::SummonOrigin, BattleSequenceId::SummonOrigin),
    (TechniqueId::SummonBirth, BattleSequenceId::SummonBirth),
];

pub fn scene(catalogue: u16) -> Option<u16> {
    let catalogue = TechniqueId::try_from(catalogue).ok()?;
    SCENES
        .iter()
        .find_map(|&(key, scene)| (key == catalogue).then_some(scene.raw()))
}

pub struct EffectBanks<'a> {
    pub common: &'a EffectResource,
    pub techniques: &'a EffectResource,
}

pub fn prepare(
    files: &Files,
    recoil: &recoil::Parameters,
    catalogue: u16,
    selected: &super::encounter::EncounterScene<EffectResource>,
    EffectBanks { common, techniques }: EffectBanks<'_>,
    resources: &mut ActionResources,
    sound: &mut impl FnMut(voice::Sound) -> Result<Option<Sound>>,
) -> Result<PreparedSpell> {
    let scene = &selected.choreography;
    let bank = &selected.bank;
    let healing = EffectAppearance {
        resource: techniques.resource,
        member: TechniqueEffect::Healing.raw(),
    };
    let catalogue = TechniqueId::try_from(catalogue)?;
    let recipe = recipe(catalogue, healing)?;
    let appearance = |member| EffectAppearance {
        resource: bank.resource,
        member,
    };
    let arrival = SummonPoint::Arrival([0.; 3]);
    let captured = SummonHeading::Captured(0.);
    let mut effects = vec![
        SummonEffect {
            at: 0,
            appearance: appearance(2),
            point: SummonPoint::World,
            heading: captured,
        },
        SummonEffect {
            at: 0,
            appearance: appearance(1),
            point: arrival,
            heading: captured,
        },
    ];
    if matches!(
        catalogue,
        TechniqueId::SummonLightning | TechniqueId::SummonDarkness | TechniqueId::SummonOrigin
    ) {
        effects.swap(0, 1);
    }
    const WAVES: [[f32; 3]; 4] = [
        [0., 0., 400.],
        [-300., 0., -250.],
        [300., 0., -250.],
        [0.; 3],
    ];
    if catalogue == TechniqueId::SummonWater {
        effects.remove(0);
        effects[0].point = SummonPoint::World;
        for (index, offset) in WAVES.into_iter().enumerate() {
            effects.push(SummonEffect {
                at: ACTIVE_START + 90 + 45 * index as u16,
                appearance: appearance(2),
                point: SummonPoint::Arrival(offset),
                heading: SummonHeading::Caster,
            });
        }
        resources.effect_member(techniques, healing.member)?;
    }
    const ICE_LANES: [f32; 4] = [45., 135., 225., 315.];
    let announcements: &[(u16, BattleStream)] = match catalogue {
        TechniqueId::SummonFire => &[(66, BattleStream::EfreetSummon)],
        TechniqueId::SummonWater => &[(105, BattleStream::UndineSummon)],
        TechniqueId::SummonWind => &[
            (54, BattleStream::SephieSummon),
            (113, BattleStream::YutisSummon),
            (187, BattleStream::FairessWindBlade),
        ],
        TechniqueId::SummonLight => &[(ACTIVE_START + 90, BattleStream::LunaSummon)],
        TechniqueId::SummonEarth => &[(37, BattleStream::GnomeSummon)],
        TechniqueId::SummonIce => &[(75, BattleStream::CelsiusSummon)],
        TechniqueId::SummonDarkness => &[(80, BattleStream::ShadowDarkSphere)],
        TechniqueId::SummonOrigin => &[(85, BattleStream::OriginSummon)],
        TechniqueId::SummonBirth => &[(ACTIVE_START + 90, BattleStream::MaxwellMeteorStorm)],
        _ => &[],
    };
    let mut voices = Vec::new();
    for &(at, stream) in announcements {
        if let Some(announcement) = sound(voice::Sound::from(stream))? {
            voices.push((at, announcement));
        }
    }
    let mut sounds = Vec::new();
    if catalogue == TechniqueId::SummonIce {
        if let Some(ice) = sound(voice::Sound::from(BattleCue::IceImpact))? {
            sounds.extend(CELSIUS_ICE_SOUND_TICKS.map(|at| (at, ice)));
        }
        effects.remove(0);
        for heading in ICE_LANES {
            effects.push(SummonEffect {
                at: ACTIVE_START + 150,
                appearance: appearance(2),
                point: arrival,
                heading: SummonHeading::Captured(heading),
            });
        }
    }
    let mut projectile = |row: usize| -> Result<Arc<resonance_battle::ProjectileDefinition>> {
        let source = scene
            .projectiles
            .get(row)
            .context("missing summon contact")?;
        let rule = source.hit()?;
        let mut definition = source.projectile.clone();
        // Summon birth and trail effects belong to the active scene.
        definition.bindings.birth_effect.bank = 6;
        definition.bindings.trail_effect.bank = 6;
        resources.scene_projectile(
            files,
            &definition,
            rule,
            recoil,
            bank,
            &[(0, common), (1, techniques), (2, bank), (6, bank)],
        )
    };
    let mut contacts = Vec::new();
    for (index, &(tick, row)) in recipe.pulses.iter().enumerate() {
        let projectile = projectile(row)?;
        let headings: &[f32] = if catalogue == TechniqueId::SummonIce {
            &ICE_LANES
        } else {
            &[0.]
        };
        for &heading in headings {
            contacts.push(SummonContact {
                at: ACTIVE_START + tick + PROJECTILE_VISIT_DELAY,
                projectile: Arc::clone(&projectile),
                point: if catalogue == TechniqueId::SummonWater {
                    SummonPoint::Arrival(WAVES[index])
                } else {
                    arrival
                },
                heading: if matches!(catalogue, TechniqueId::SummonWind | TechniqueId::SummonIce) {
                    SummonHeading::Captured(heading)
                } else {
                    SummonHeading::Caster
                },
            });
        }
    }
    if matches!(
        catalogue,
        TechniqueId::SummonLight | TechniqueId::SummonBirth
    ) {
        ensure!(
            !scene.strike_points.is_empty(),
            "missing summon strike pattern"
        );
        let projectile = projectile(1)?;
        let (interval, member) = if catalogue == TechniqueId::SummonLight {
            (6, 2)
        } else {
            (15, 3)
        };
        let heading = SummonHeading::Captured(PATTERN_HEADING);
        effects = vec![SummonEffect {
            at: 0,
            appearance: appearance(1),
            point: SummonPoint::World,
            heading,
        }];
        let (sin, cos) = PATTERN_HEADING.to_radians().sin_cos();
        for (index, &[x, y, z]) in scene.strike_points.iter().enumerate() {
            let at = ACTIVE_START + PATTERN_FIRST_STRIKE + interval * index as u16;
            let point = SummonPoint::Arrival([cos * x + sin * z, y, -sin * x + cos * z]);
            effects.push(SummonEffect {
                at,
                appearance: appearance(member),
                point,
                heading,
            });
            contacts.push(SummonContact {
                at: at + PROJECTILE_VISIT_DELAY,
                projectile: Arc::clone(&projectile),
                point,
                heading: if catalogue == TechniqueId::SummonLight {
                    SummonHeading::Caster
                } else {
                    heading
                },
            });
        }
    }
    let mut scene_effects = bank.clone();
    scene_effects.members = effects
        .iter()
        .map(|effect| effect.appearance.member)
        .collect();
    resources.effect(scene_effects)?;
    let entry_effect = resources.effect_member(common, CommonEffect::SummonEntry.raw())?;
    let summon = PreparedSummon {
        entry: SummonEntryDefinition {
            effect: entry_effect,
            sound: sound(voice::Sound::from(BattleCue::StoredSpellRelease))?,
        },
        origin: recipe.origin,
        effects,
        contacts,
        voices,
        sounds,
        scale: 1.,
        title: recipe.title.into(),
        focus_distance: recipe.focus_distance,
        focus_ticks: recipe.focus_ticks,
        focus_world: matches!(
            catalogue,
            TechniqueId::SummonWater
                | TechniqueId::SummonIce
                | TechniqueId::SummonLight
                | TechniqueId::SummonBirth
        ),
        blessing: recipe.blessing,
        blessing_radius: BLESSING_RADIUS,
    };
    Ok(PreparedSpell {
        summon: Some(Arc::new(summon)),
        stage_tint: stored_spells::stage_tint(
            Some(scene.stage_color.context("missing summon stage color")?),
            recipe.lifetime,
        )?,
        camera: stored_spells::scene_camera(
            Some(scene.camera.context("missing summon camera bounds")?),
            recipe.lifetime,
        )?,
        // Active(0) and cleanup follow the initialization update.
        ..PreparedSpell::new(SpellOrigin::CasterRoot, recipe.lifetime + 2)
    })
}

struct Recipe {
    title: &'static str,
    lifetime: u16,
    origin: SummonOrigin,
    pulses: &'static [(u16, usize)],
    focus_distance: f32,
    focus_ticks: u16,
    blessing: SummonBlessing,
}

fn recipe(catalogue: TechniqueId, healing: EffectAppearance) -> Result<Recipe> {
    let direction = |distance| SummonOrigin::TargetDirection {
        height: 0.,
        distance,
    };
    let ground = |height| SummonOrigin::TargetGround {
        height,
        nudge: 1.,
        direction_threshold: 0.5,
    };
    Ok(match catalogue {
        TechniqueId::SummonFire => Recipe {
            title: "-Efreet-",
            lifetime: 315,
            origin: direction(-150.),
            pulses: &[(128, 2)],
            focus_distance: 2150.,
            focus_ticks: 120,
            blessing: SummonBlessing::Attack(15),
        },
        TechniqueId::SummonWater => Recipe {
            title: "-Undine-",
            lifetime: 385,
            origin: ground(0.),
            pulses: &[(115, 1), (160, 1), (205, 1), (250, 1)],
            focus_distance: 1850.,
            focus_ticks: 120,
            blessing: SummonBlessing::Heal {
                percent: 50,
                effect: healing,
            },
        },
        TechniqueId::SummonWind => Recipe {
            title: "-Sylph-",
            lifetime: 375,
            origin: direction(-150.),
            pulses: &[
                (103, 1),
                (166, 2),
                (170, 2),
                (174, 2),
                (178, 2),
                (182, 2),
                (235, 3),
            ],
            focus_distance: 2000.,
            focus_ticks: 150,
            blessing: SummonBlessing::Speed,
        },
        TechniqueId::SummonLight => Recipe {
            title: "-Luna-",
            lifetime: 335,
            origin: SummonOrigin::World,
            pulses: &[],
            focus_distance: 2150.,
            focus_ticks: 130,
            blessing: SummonBlessing::Magic(15),
        },
        TechniqueId::SummonEarth => Recipe {
            title: "-Gnome-",
            lifetime: 255,
            origin: ground(0.),
            pulses: &[(110, 1), (115, 2)],
            focus_distance: 2450.,
            focus_ticks: 120,
            blessing: SummonBlessing::Defense(15),
        },
        TechniqueId::SummonIce => Recipe {
            title: "-Celsius-",
            lifetime: 310,
            origin: SummonOrigin::World,
            pulses: &[(156, 1), (176, 2)],
            focus_distance: 2000.,
            focus_ticks: 150,
            blessing: SummonBlessing::Accuracy(15),
        },
        TechniqueId::SummonLightning => Recipe {
            title: "-Volt-",
            lifetime: 315,
            origin: ground(300.),
            pulses: &[(165, 1)],
            focus_distance: 2650.,
            focus_ticks: 120,
            blessing: SummonBlessing::PhysicalProtection,
        },
        TechniqueId::SummonDarkness => Recipe {
            title: "-Shadow-",
            lifetime: 330,
            origin: direction(-200.),
            pulses: &[(120, 1)],
            focus_distance: 1850.,
            focus_ticks: 120,
            blessing: SummonBlessing::MagicalProtection,
        },
        TechniqueId::SummonOrigin => Recipe {
            title: "-Origin-",
            lifetime: 315,
            origin: direction(-400.),
            pulses: &[(120, 1)],
            focus_distance: 2250.,
            focus_ticks: 120,
            blessing: SummonBlessing::AttackDefense(10),
        },
        TechniqueId::SummonBirth => Recipe {
            title: "-Maxwell-",
            lifetime: 445,
            origin: SummonOrigin::World,
            pulses: &[],
            focus_distance: 2150.,
            focus_ticks: 135,
            blessing: SummonBlessing::Magic(20),
        },
        _ => bail!("unknown summon {catalogue}"),
    })
}
