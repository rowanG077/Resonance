//! Measured participant tracks and shared callbacks for the original Unison scenes.
use super::{both_orders, directed, effect, feedback, pair_voice, projectile, role};
use crate::prelude::*;
use resonance_content::battle_unison::{
    Callback, Execution, Feedback, Origin, Role, TemporaryWeapons,
};
use symphonia_constants::{BattleCue, BattleSequenceId, BattleStream, UnisonRecipeId};

const ANGLED: [f32; 3] = [0.9063078, 0., 0.42261818];
const NORTH: [f32; 3] = [0., 0., 1.];
const SWORDS: &[(&str, u8)] = &[("zelos", 0), ("kratos", 1)];
pub(super) const CASTERS: &[(&str, u8)] = &[("genis", 1), ("zelos", 1), ("kratos", 1)];

fn lead(name: &str, distance: f32) -> Role {
    role(&[(name, 0)], 0., distance)
}

fn hidden(phases: &[(&str, u8)]) -> Role {
    Role {
        visible: false,
        placement: None,
        ..role(phases, 0., 0.)
    }
}

pub(super) fn read(native: u16, recipe: u8) -> Result<Execution> {
    use BattleSequenceId::*;
    use Origin::{ActorAim, ActorRoot, TargetAim, TargetRoot, World};
    let scene = BattleSequenceId::try_from(native)?;
    let mut voices = Vec::new();
    let mut color = [16; 3];
    let thrust = Some(Feedback {
        duration: 24,
        limit: 3,
    });
    let roles = match scene {
        PowBlade | PowDevastation | PowSpear => {
            let mut first = match scene {
                PowBlade => lead("lloyd", 130.),
                PowDevastation => lead("presea", 100.),
                _ => role(SWORDS, 0., 50.),
            };
            let spear = scene == PowSpear;
            first.events.push((
                0,
                Callback::Effect {
                    member: if spear { 5 } else { 2 },
                    origin: ActorRoot,
                    scale: (!spear).then_some(1.),
                    follow: true,
                },
            ));
            first.temporary_weapons = Some(TemporaryWeapons {
                duplicate: scene == PowBlade,
                release_bones: if scene == PowBlade {
                    vec!["kk00".into(), "kk01".into()]
                } else {
                    vec!["kk00".into()]
                },
                release_effect: if spear { 4 } else { 5 },
                release_sound: BattleCue::IceImpact.into(),
            });
            [first, hidden(&[("colette", if spear { 2 } else { 1 })])]
        }
        CrossThrust => {
            // Identical ingredients assign the two lanes in input order, including forms.
            let lane = |phase, direction| Role {
                form_phase: Some(phase),
                ..directed(
                    &[("lloyd", phase), ("zelos", phase), ("kratos", phase)],
                    direction,
                    250.,
                )
            };
            let mut first = lane(0, [1., 0., 0.]);
            first.forward_feedback = thrust;
            for (a, b, sound) in [
                ("lloyd", "zelos", BattleStream::CrossThrustLloydZelos),
                ("lloyd", "kratos", BattleStream::CrossThrustLloydKratos),
                ("zelos", "kratos", BattleStream::CrossThrustZelosKratos),
            ] {
                voices.extend(both_orders(a, b, sound.into()));
            }
            [first, lane(1, NORTH)]
        }
        MirageThrustAndPowerThrust | DarkSerpent => {
            let mut first = role(&[("lloyd", 0), ("zelos", 1), ("kratos", 2)], 0., 250.);
            let mut second = directed(&[("sheena", 3)], ANGLED, 250.);
            first.forward_feedback = thrust;
            let voice = if scene == DarkSerpent {
                color = [48; 3];
                second.events.push((0, effect(2, TargetRoot, true)));
                BattleStream::DarkSerpent
            } else if recipe == UnisonRecipeId::MirageThrust.raw() {
                BattleStream::MirageThrust
            } else {
                BattleStream::PowerThrust
            };
            second.opening_voice = Some(voice.into());
            [first, second]
        }
        StardustRain | PrismStars => {
            color = [0; 3];
            let (first, second, voice) = if scene == StardustRain {
                ("colette", "lloyd", BattleStream::StardustRain)
            } else {
                ("genis", "raine", BattleStream::PrismStars)
            };
            let mut roles = [lead(first, 250.), directed(&[(second, 1)], ANGLED, 250.)];
            roles[0].opening_voice = Some(voice.into());
            roles[0].events.push((0, effect(1, World([0.; 3]), false)));
            // The feedback starts before the projectile emitted on its tick.
            let shots = if scene == StardustRain {
                roles[0]
                    .events
                    .push((0, Callback::HideWeapons { slots: vec![0, 1] }));
                feedback(&mut roles, 40, 140, 8);
                Callback::Scatter {
                    members: vec![1, 2, 3],
                    hit_variant: 0,
                    offset: [0., 600., 0.],
                    step: [6., 2., 6.],
                    range: 100,
                    duration: 150,
                }
            } else {
                feedback(&mut roles, 30, 140, 12);
                Callback::ProjectileRing {
                    member: 1,
                    hit_variant: 0,
                    velocity: NORTH,
                    radius: 800.,
                    directions: 30,
                    duration: 120,
                    contact_interval: 4,
                }
            };
            roles[0].events.push((30, shots));
            roles
        }
        LPunishment | ArchWind => {
            let mut roles = if scene == LPunishment {
                color = [16, 16, 24];
                let mut second = role(&[("presea", 3)], 0., 50.);
                second.opening_voice = Some(BattleStream::LPunishment.into());
                [
                    directed(&[("genis", 0), ("zelos", 1), ("kratos", 2)], ANGLED, 250.),
                    second,
                ]
            } else {
                color = [24, 16, 16];
                for (first, sound) in [
                    ("zelos", BattleStream::ArchWindZelos),
                    ("kratos", BattleStream::ArchWindKratos),
                ] {
                    voices.push(pair_voice(first, "presea", 1, sound.into()));
                }
                [
                    directed(SWORDS, ANGLED, 250.),
                    role(&[("presea", 2)], 0., 50.),
                ]
            };
            roles[1].events.push((0, effect(1, ActorRoot, false)));
            feedback(&mut roles, 30, 130, 8);
            roles[1].events.push((30, projectile(1, 0, TargetAim)));
            roles
        }
        PhotonTempest | PhotonBlast | PlasmaBlade => {
            let raine = |phase, distance| directed(&[("raine", phase)], ANGLED, distance);
            let (first, second, at, release) = match scene {
                PhotonTempest => (lead("lloyd", 450.), raine(1, 450.), 55, 60),
                PhotonBlast => (lead("colette", 100.), raine(1, 300.), 70, 88),
                _ => (role(SWORDS, 0., 200.), raine(2, 300.), 70, 70),
            };
            let voice = if scene == PhotonTempest {
                BattleStream::PhotonTempest
            } else {
                BattleStream::PhotonBlastOrPlasmaBlade
            };
            let mut roles = [first, second];
            roles[1].opening_voice = Some(voice.into());
            roles[0].events.push((0, effect(1, ActorAim, true)));
            feedback(&mut roles, at, 40, 8);
            if scene == PlasmaBlade {
                roles[0].events.push((78, projectile(3, 2, TargetAim)));
            }
            roles[1].events.push((release, projectile(2, 1, TargetAim)));
            roles
        }
        Mjollnir => {
            let mut roles = [lead("colette", 200.), directed(CASTERS, ANGLED, 200.)];
            roles[0].opening_voice = Some(BattleStream::Mjollnir.into());
            roles[0].events.extend([
                (0, effect(1, ActorAim, true)),
                (42, projectile(1, 0, ActorRoot)),
            ]);
            roles[1].events.extend([
                (86, effect(4, TargetRoot, false)),
                (86, projectile(2, 1, TargetRoot)),
            ]);
            feedback(&mut roles, 90, 30, 8);
            roles
        }
        LTigerBlade | FieryBeast | TTigerBlade => {
            let (distance, partners, at) = match scene {
                LTigerBlade => (200., CASTERS, 35),
                FieryBeast => (100., CASTERS, 66),
                _ => (100., &[("zelos", 1), ("kratos", 1)][..], 65),
            };
            let mut first = lead("lloyd", distance);
            if scene == LTigerBlade {
                first.events.push((
                    at,
                    Callback::Effect {
                        member: 2,
                        origin: TargetRoot,
                        scale: None,
                        follow: true,
                    },
                ));
            } else {
                first.events.push((0, effect(1, ActorRoot, true)));
            }
            let aim = scene == TTigerBlade;
            first.events.push((
                at,
                Callback::Projectile {
                    member: 1,
                    hit_variant: if scene == LTigerBlade { 1 } else { 2 },
                    origin: if aim { TargetAim } else { TargetRoot },
                    heading: (!aim).then_some(0.),
                    height: aim.then_some(0.),
                },
            ));
            [first, hidden(partners)]
        }
        _ => bail!("unsupported Unison scene {native}"),
    };
    Ok(Execution {
        roles,
        voices,
        color: None,
        fallback_color: Some(color),
    })
}

#[test]
fn shared_scene_keeps_the_recipe_voice_in_the_editable_execution() -> Result<()> {
    let scene = BattleSequenceId::MirageThrustAndPowerThrust.raw();
    let mut mirage = read(scene, UnisonRecipeId::MirageThrust.raw())?;
    let mut power = read(scene, UnisonRecipeId::PowerThrust.raw())?;
    assert_eq!(
        mirage.roles[1].opening_voice.take(),
        Some(BattleStream::MirageThrust.into())
    );
    assert_eq!(
        power.roles[1].opening_voice.take(),
        Some(BattleStream::PowerThrust.into())
    );
    assert_eq!(mirage, power);
    Ok(())
}
