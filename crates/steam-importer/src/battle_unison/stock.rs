//! Measured participant tracks and shared callbacks for the original Unison scenes.
use super::{effect, owner, projectile, role};
use anyhow::{Result, bail};
use resonance_content::battle_unison::{
    Callback, Execution, Feedback, Origin, PairVoice, Role, RolePlacement, TemporaryWeapons,
};
use resonance_importer::battle_unison::NativeCombination;
use symphonia_constants::{BattleCue, BattleSequenceId, BattleStream, UnisonRecipeId};

const ANGLED: [f32; 3] = [0.9063078, 0., 0.42261818];
const NORTH: [f32; 3] = [0., 0., 1.];
const SWORDS: &[(&str, u8)] = &[("zelos", 0), ("kratos", 1)];
const CASTERS: &[(&str, u8)] = &[("genis", 1), ("zelos", 1), ("kratos", 1)];

fn directed(phases: &[(&str, u8)], direction: [f32; 3], distance: f32) -> Role {
    Role {
        placement: Some(RolePlacement {
            direction,
            distance,
        }),
        ..role(phases, 0., distance)
    }
}

fn hidden(phases: &[(&str, u8)]) -> Role {
    Role {
        visible: false,
        placement: None,
        ..role(phases, 0., 0.)
    }
}

fn feedback(roles: &mut [Role; 2], at: u16, duration: u16, limit: u8) {
    for role in roles {
        role.events
            .push((at, Callback::Feedback(Feedback { duration, limit })));
    }
}

pub(super) fn read(row: &NativeCombination) -> Result<Execution> {
    use BattleSequenceId::*;
    use Origin::{ActorAim, ActorRoot, TargetAim, TargetRoot, World};
    let Ok(scene) = BattleSequenceId::try_from(row.native_id) else {
        bail!("unknown Unison scene {}", row.native_id);
    };
    let mut voices = Vec::new();
    let mut color = [16; 3];
    let roles = match scene {
        PowBlade | PowDevastation | PowSpear => {
            let (mut first, second) = match scene {
                PowBlade => (role(&[("lloyd", 0)], 0., 130.), hidden(&[("colette", 1)])),
                PowDevastation => (role(&[("presea", 0)], 0., 100.), hidden(&[("colette", 1)])),
                _ => (role(SWORDS, 0., 50.), hidden(&[("colette", 2)])),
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
            [first, second]
        }
        CrossThrust => {
            let mut first = role(&[("lloyd", 0), ("zelos", 0), ("kratos", 0)], 0., 250.);
            let mut second = directed(&[("lloyd", 1), ("zelos", 1), ("kratos", 1)], NORTH, 250.);
            // Identical ingredients assign the two lanes in input order, including forms.
            first.form_phase = Some(0);
            second.form_phase = Some(1);
            first.forward_feedback = Some(Feedback {
                duration: 24,
                limit: 3,
            });
            for (a, b, sound) in [
                ("lloyd", "zelos", BattleStream::CrossThrustLloydZelos),
                ("lloyd", "kratos", BattleStream::CrossThrustLloydKratos),
                ("zelos", "kratos", BattleStream::CrossThrustZelosKratos),
            ] {
                for characters in [[owner(a), owner(b)], [owner(b), owner(a)]] {
                    voices.push(PairVoice {
                        characters: Some(characters),
                        speaker: 0,
                        sound: sound.into(),
                    });
                }
            }
            [first, second]
        }
        MirageThrustAndPowerThrust | DarkSerpent => {
            let mut first = role(&[("lloyd", 0), ("zelos", 1), ("kratos", 2)], 0., 250.);
            let mut second = directed(&[("sheena", 3)], ANGLED, 250.);
            first.forward_feedback = Some(Feedback {
                duration: 24,
                limit: 3,
            });
            let voice = if scene == DarkSerpent {
                color = [48; 3];
                second.events.push((0, effect(2, TargetRoot, true)));
                BattleStream::DarkSerpent
            } else if UnisonRecipeId::try_from(row.id) == Ok(UnisonRecipeId::MirageThrust) {
                BattleStream::MirageThrust
            } else {
                BattleStream::PowerThrust
            };
            second.opening_voice = Some(voice.into());
            [first, second]
        }
        StardustRain => {
            color = [0; 3];
            let mut roles = [
                role(&[("colette", 0)], 0., 250.),
                directed(&[("lloyd", 1)], ANGLED, 250.),
            ];
            roles[0].opening_voice = Some(BattleStream::StardustRain.into());
            roles[0].events.extend([
                (0, effect(1, World([0.; 3]), false)),
                (0, Callback::HideWeapons { slots: vec![0, 1] }),
            ]);
            // On tick 40 the feedback starts before that tick's projectile is emitted.
            feedback(&mut roles, 40, 140, 8);
            roles[0].events.push((
                30,
                Callback::Scatter {
                    members: vec![1, 2, 3],
                    hit_variant: 0,
                    offset: [0., 600., 0.],
                    step: [6., 2., 6.],
                    range: 100,
                    duration: 150,
                },
            ));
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
                    voices.push(PairVoice {
                        characters: Some([owner(first), owner("presea")]),
                        speaker: 1,
                        sound: sound.into(),
                    });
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
            let (mut roles, voice, at, release) = match scene {
                PhotonTempest => (
                    [
                        role(&[("lloyd", 0)], 0., 450.),
                        directed(&[("raine", 1)], ANGLED, 450.),
                    ],
                    BattleStream::PhotonTempest,
                    55,
                    60,
                ),
                PhotonBlast => (
                    [
                        role(&[("colette", 0)], 0., 100.),
                        directed(&[("raine", 1)], ANGLED, 300.),
                    ],
                    BattleStream::PhotonBlastOrPlasmaBlade,
                    70,
                    88,
                ),
                _ => (
                    [
                        role(SWORDS, 0., 200.),
                        directed(&[("raine", 2)], ANGLED, 300.),
                    ],
                    BattleStream::PhotonBlastOrPlasmaBlade,
                    70,
                    70,
                ),
            };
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
            let mut roles = [
                role(&[("colette", 0)], 0., 200.),
                directed(CASTERS, ANGLED, 200.),
            ];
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
        PrismStars => {
            color = [0; 3];
            let mut roles = [
                role(&[("genis", 0)], 0., 250.),
                directed(&[("raine", 1)], ANGLED, 250.),
            ];
            roles[0].opening_voice = Some(BattleStream::PrismStars.into());
            roles[0].events.push((0, effect(1, World([0.; 3]), false)));
            feedback(&mut roles, 30, 140, 12);
            roles[0].events.push((
                30,
                Callback::ProjectileRing {
                    member: 1,
                    hit_variant: 0,
                    velocity: [0., 0., 1.],
                    radius: 800.,
                    directions: 30,
                    duration: 120,
                    contact_interval: 4,
                },
            ));
            roles
        }
        LTigerBlade | FieryBeast | TTigerBlade => {
            let (distance, partners, at) = match scene {
                LTigerBlade => (200., CASTERS, 35),
                FieryBeast => (100., CASTERS, 66),
                _ => (100., &[("zelos", 1), ("kratos", 1)][..], 65),
            };
            let mut first = role(&[("lloyd", 0)], 0., distance);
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
            first.events.push((
                at,
                Callback::Projectile {
                    member: 1,
                    hit_variant: if scene == LTigerBlade { 1 } else { 2 },
                    origin: if scene == TTigerBlade {
                        TargetAim
                    } else {
                        TargetRoot
                    },
                    heading: (scene != TTigerBlade).then_some(0.),
                    height: (scene == TTigerBlade).then_some(0.),
                },
            ));
            [first, hidden(partners)]
        }
        _ => bail!("unsupported Unison scene {}", row.native_id),
    };
    let execution = Execution {
        roles,
        voices,
        color: None,
        fallback_color: Some(color),
    };
    execution.validate()?;
    Ok(execution)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_scene_keeps_the_recipe_voice_in_the_editable_execution() -> Result<()> {
        let mut row = NativeCombination {
            id: UnisonRecipeId::MirageThrust.raw(),
            native_id: BattleSequenceId::MirageThrustAndPowerThrust.raw(),
            name: String::new(),
            recipes: Vec::new(),
            duration: 0,
            camera_pitch: 0.,
        };
        let mut mirage = read(&row)?;
        row.id = UnisonRecipeId::PowerThrust.raw();
        let mut power = read(&row)?;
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
}
