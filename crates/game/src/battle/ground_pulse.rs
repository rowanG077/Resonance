//! Native spells whose contacts fire on a fixed schedule about one scene origin.
use super::{
    ActionResources, EffectResource,
    encounter::EncounterScene,
    recoil,
    stored_spells::{self, TRANSITION_TICKS},
};
use anyhow::{Result, bail};
use resonance_battle::{PreparedSpell, SpellOrigin, SpellStartup};
use resonance_content::prepared::Files;
use std::sync::Arc;
use symphonia_constants::TechniqueId;

pub(super) fn prepare(
    files: &Files,
    recoil: &recoil::Parameters,
    catalogue: TechniqueId,
    selected: &EncounterScene<EffectResource>,
    resources: &mut ActionResources,
) -> Result<PreparedSpell> {
    // Callback age, scene projectile, and optional hit variant (None uses the primary hit).
    let (lifetime, contacts): (_, &[(u16, usize, Option<usize>)]) = match catalogue {
        TechniqueId::Spread => (170, &[(45, 1, None)]),
        TechniqueId::TidalWave => (210, &[(25, 1, None)]),
        TechniqueId::AquaLaser | TechniqueId::AirBlade => (160, &[(30, 1, None)]),
        TechniqueId::EruptionGenis => {
            (210, &[(30, 2, Some(0)), (60, 3, Some(1)), (90, 2, Some(0))])
        }
        TechniqueId::AirThrustGenis => (150, &[(30, 1, None)]),
        TechniqueId::Cyclone => (220, &[(50, 1, None)]),
        TechniqueId::Stalagmite => (245, &[(44, 0, Some(0)), (60, 1, Some(1)), (90, 2, Some(2))]),
        TechniqueId::GroundDasher => (190, &[(40, 1, None)]),
        TechniqueId::GraveGenis => (
            215,
            &[
                (34, 0, Some(0)),
                (78, 1, Some(1)),
                (88, 1, Some(1)),
                (98, 1, Some(1)),
                (108, 1, Some(1)),
            ],
        ),
        TechniqueId::RagingMist => (220, &[(20, 1, None)]),
        TechniqueId::DreadedWave => (180, &[(35, 1, None)]),
        TechniqueId::GravityWell => (225, &[(45, 1, None)]),
        TechniqueId::Atlas => (170, &[(30, 1, None)]),
        TechniqueId::EarthBite => (265, &[(30, 1, None), (100, 2, None), (110, 2, None)]),
        TechniqueId::Photon | TechniqueId::DarkSphere => {
            (165, &[(10, 1, Some(0)), (60, 2, Some(1))])
        }
        _ => bail!("unknown pulse spell {catalogue}"),
    };
    let origin = match catalogue {
        TechniqueId::TidalWave => SpellOrigin::SceneFixed { position: [0.; 3] },
        TechniqueId::AirThrustGenis => SpellOrigin::SceneTarget {
            minimum_height: 176.,
        },
        TechniqueId::AquaLaser | TechniqueId::AirBlade => SpellOrigin::SceneCasterAhead {
            distance: 80.,
            height: 100.,
        },
        TechniqueId::Spread | TechniqueId::GravityWell | TechniqueId::GraveGenis => {
            SpellOrigin::GroundAtRelease { toward_caster: 1. }
        }
        TechniqueId::Atlas => SpellOrigin::SceneTargetPlane {
            height: 192.,
            toward_caster: 0.,
            body_center: true,
        },
        TechniqueId::EarthBite => SpellOrigin::SceneTargetPlane {
            height: 125.,
            toward_caster: 1.,
            body_center: false,
        },
        TechniqueId::Photon | TechniqueId::DarkSphere => SpellOrigin::FollowingTarget,
        _ => SpellOrigin::SceneGround { toward_caster: 1. },
    };
    let bank = &selected.bank;
    let banks: &[(u8, &EffectResource)] = match catalogue {
        TechniqueId::AquaLaser
        | TechniqueId::Photon
        | TechniqueId::DarkSphere
        | TechniqueId::EruptionGenis
        | TechniqueId::Stalagmite
        | TechniqueId::GraveGenis => &[(0, bank)],
        _ => &[(0, bank), (6, bank)],
    };
    let mut projectiles = selected.scheduled_projectiles(
        files,
        recoil,
        resources,
        contacts.iter().copied(),
        banks,
    )?;
    if catalogue == TechniqueId::EarthBite {
        // The second and third pulses erupt below the retained target plane.
        for pulse in &mut projectiles[1..] {
            Arc::make_mut(&mut pulse.definition).offset[1] -= 125.;
        }
    }
    let mut spell = stored_spells::scene_spell(&selected.choreography, origin, lifetime)?;
    spell.projectiles = projectiles;
    if catalogue != TechniqueId::AquaLaser {
        let startup = resources.effect_member(bank, 1)?;
        spell.startup = Some((
            TRANSITION_TICKS + 1,
            match catalogue {
                TechniqueId::AirThrustGenis
                | TechniqueId::Cyclone
                | TechniqueId::AirBlade
                | TechniqueId::EarthBite
                | TechniqueId::GraveGenis => SpellStartup::Effect(startup),
                _ => SpellStartup::DeferredEffect(startup),
            },
        ));
    }
    Ok(spell)
}
