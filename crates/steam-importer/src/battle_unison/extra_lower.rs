//! Added native Unison319–322 callbacks, lowered into ordinary shared events.
use super::{double, effect, execution, projectile, role, scalar, voice};
use crate::{battle_scenes, battle_voices, pe};
use anyhow::{Context, Result};
use resonance_content::battle_unison::{Callback, Execution, NativeCombination, Origin, PairVoice};

pub(super) fn read(image: &pe::Image, combination: &NativeCombination) -> Result<Execution> {
    let native = combination.native_id;
    let mut roles = match native {
        319 => [
            role(&[("presea", 0)], 0., scalar(image, 0x882d94)?),
            role(
                &[("sheena", 1)],
                double(image, 0x884078)?,
                scalar(image, 0x882d94)?,
            ),
        ],
        320 => [
            role(&[("presea", 0)], 0., scalar(image, 0x882d94)?),
            role(
                &[("genis", 1), ("zelos", 1), ("kratos", 1)],
                double(image, 0x884088)?,
                scalar(image, 0x7a36d4)?,
            ),
        ],
        // Rock Pillar's three participant tracks use the same pose and timing.
        321 => {
            let phases = &[("genis", 0), ("zelos", 0), ("kratos", 0)];
            [
                role(phases, 0., scalar(image, 0x884084)?),
                role(phases, double(image, 0x884070)?, scalar(image, 0x884084)?),
            ]
        }
        322 => [
            role(&[("regal", 0)], 0., scalar(image, 0x882d94)?),
            role(
                &[("sheena", 1)],
                double(image, 0x884070)?,
                scalar(image, 0x882d94)?,
            ),
        ],
        _ => unreachable!(),
    };
    let mut voices = Vec::new();
    match native {
        319 => {
            roles[0].events.extend([
                (0, effect(4, Origin::TargetAim, true)),
                (52, effect(3, Origin::TargetAim, false)),
            ]);
            // Native319 has two named combinations sharing the same scene.
            roles[1].events.push((
                0,
                voice(
                    image,
                    if combination.id == 20 {
                        0x422acf
                    } else {
                        0x422af4
                    },
                )?,
            ));
        }
        320 => {
            roles[0].events.extend([
                (0, voice(image, 0x422d09)?),
                (230, projectile(1, 0, Origin::TargetRoot)),
            ]);
            // Bank0/member7 is resident artwork, not local scene member7.
            roles[1].events.push((
                210,
                Callback::CommonEffect {
                    member: 7,
                    origin: Origin::ActorAim,
                    scale: None,
                    follow: true,
                },
            ));
        }
        321 => {
            let points = battle_scenes::unison_points(image, native)?;
            for (index, offset) in points.into_iter().enumerate() {
                let origin = Origin::TargetRootOffset {
                    offset,
                    rotated: true,
                };
                roles[0].events.extend([
                    (30 + 12 * index as u16, effect(2, origin, false)),
                    (60 + 12 * index as u16, effect(3, origin, false)),
                    (60 + 12 * index as u16, projectile(1, 0, origin)),
                ]);
            }
            roles[0].events.extend([
                (170, effect(4, Origin::TargetRoot, false)),
                (200, effect(5, Origin::TargetRoot, false)),
                (200, projectile(2, 1, Origin::TargetRoot)),
            ]);
            // The actor occupying role0 speaks the line for this unordered pair.
            for (first, second, operand) in [
                ("genis", "zelos", 0x42310e),
                ("genis", "kratos", 0x4230e9),
                ("zelos", "kratos", 0x4230ae),
            ] {
                let sound = battle_voices::sound(pe::word(image.slice(operand, 4)?, 0)?)?
                    .context("Rock Pillar pair voice is disabled")?;
                for characters in [
                    [first.to_owned(), second.to_owned()],
                    [second.to_owned(), first.to_owned()],
                ] {
                    voices.push(PairVoice {
                        characters,
                        speaker: 0,
                        sound,
                    });
                }
            }
        }
        322 => {
            roles[0]
                .events
                .push((0, effect(6, Origin::TargetAim, true)));
            roles[1].events.extend([
                (
                    0,
                    voice(
                        image,
                        if combination.id == 24 {
                            0x4239ba
                        } else {
                            0x4239df
                        },
                    )?,
                ),
                (18, projectile(1, 0, Origin::TargetAim)),
            ]);
        }
        _ => unreachable!(),
    }
    let feedback = match native {
        319 => (50, 60, 12),
        320 => (218, 86, 8),
        321 => (190, 100, 12),
        322 => (60, 90, 8),
        _ => unreachable!(),
    };
    let color_at = match native {
        319 => 0x42292e,
        320 => 0x422c48,
        321 => 0x422f8d,
        322 => 0x423809,
        _ => unreachable!(),
    };
    Ok(execution(
        roles,
        voices,
        image.slice(color_at, 3)?.try_into()?,
        feedback,
    ))
}
