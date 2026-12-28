//! Native Wyrm Wrath through Purgatory Seal, expressed as shared choreography.
use super::{double, effect, execution, owner, projectile, role, scalar, voice};
use crate::{battle_scenes, battle_voices, pe};
use anyhow::{Context, Result};
use resonance_content::battle_unison::{Callback, Execution, Origin, PairVoice};

pub(super) fn read(image: &pe::Image, native: u16) -> Result<Execution> {
    let mut roles = match native {
        323 => [
            role(&[("lloyd", 0)], 0., scalar(image, 0x884080)?),
            role(&[("regal", 1)], 0., scalar(image, 0x8835c0)?),
        ],
        324 => [
            role(
                &[("colette", 1), ("zelos", 1), ("kratos", 1)],
                double(image, 0x884070)?,
                scalar(image, 0x882d94)?,
            ),
            role(&[("raine", 0)], 0., scalar(image, 0x882d94)?),
        ],
        325 => [
            role(
                &[("lloyd", 0), ("zelos", 1), ("kratos", 2)],
                0.,
                scalar(image, 0x882d94)?,
            ),
            role(
                &[("raine", 3)],
                double(image, 0x884078)?,
                scalar(image, 0x882d94)?,
            ),
        ],
        326 => [
            role(
                &[("sheena", 0)],
                double(image, 0x884070)?,
                scalar(image, 0x7a36d4)?,
            ),
            role(&[("raine", 1)], 0., scalar(image, 0x7a36d4)?),
        ],
        _ => unreachable!(),
    };
    let mut voices = Vec::new();
    match native {
        323 => {
            roles[0].events.push((0, voice(image, 0x423c19)?));
            roles[1].events.push((
                0,
                Callback::PositionFromTarget {
                    height: scalar(image, 0x8838a4)?,
                    retreat: scalar(image, 0x8835c0)?,
                },
            ));
            roles[0]
                .events
                .push((100, projectile(2, 1, Origin::TargetRoot)));
            roles[1]
                .events
                .push((24, projectile(1, 0, Origin::TargetRoot)));
        }
        324 => {
            roles[0]
                .events
                .push((0, effect(1, Origin::World([0.; 3]), false)));
            roles[1].events.push((30, voice(image, 0x424365)?));
            for at in (30..150).step_by(12) {
                roles[1]
                    .events
                    .push((at, projectile(1, 0, Origin::TargetAim)));
            }
            let points = battle_scenes::unison_points(image, native)?;
            for (index, offset) in points.into_iter().enumerate() {
                roles[1].events.push((
                    30 + 6 * index as u16,
                    effect(
                        2,
                        Origin::TargetAimOffset {
                            offset,
                            rotated: true,
                        },
                        false,
                    ),
                ));
            }
            roles[1].events.extend([
                (170, effect(3, Origin::TargetAim, false)),
                (170, projectile(1, 1, Origin::TargetAim)),
            ]);
        }
        325 => {
            roles[0].events.extend([
                (0, effect(1, Origin::World([0.; 3]), false)),
                (104, effect(3, Origin::TargetAim, false)),
                (104, projectile(1, 0, Origin::TargetAim)),
            ]);
            for (character, address) in [
                ("lloyd", 0x424844),
                ("zelos", 0x42486e),
                ("kratos", 0x424894),
            ] {
                voices.push(PairVoice {
                    characters: Some([owner(character), owner("raine")]),
                    speaker: 1,
                    sound: battle_voices::sound(pe::word(image.slice(address, 4)?, 0)?)?
                        .context("Gungnir pair voice is disabled")?,
                });
            }
        }
        326 => {
            roles[0].events.extend([
                (0, effect(2, Origin::TargetAim, false)),
                (0, voice(image, 0x424b6b)?),
            ]);
            roles[1].events.extend([
                (0, effect(1, Origin::World([0.; 3]), false)),
                (30, projectile(1, 0, Origin::TargetRoot)),
                (70, voice(image, 0x424f13)?),
                (84, projectile(2, 1, Origin::TargetRoot)),
            ]);
            // Both callback branches explicitly test character4 (Raine).
            // The seal owner initializes program2 but does not own these pulses.
            let points = battle_scenes::unison_points(image, native)?;
            for (index, offset) in points.into_iter().enumerate() {
                let at = 120 + 6 * index as u16;
                roles[1].events.extend([
                    (
                        at,
                        effect(
                            3,
                            Origin::WorldOffset {
                                offset,
                                rotated: true,
                            },
                            false,
                        ),
                    ),
                    (at, projectile(1, 2, Origin::TargetRoot)),
                ]);
            }
            roles[1].events.extend([
                (150, voice(image, 0x425205)?),
                (220, projectile(3, 3, Origin::TargetRoot)),
            ]);
        }
        _ => unreachable!(),
    }
    let feedback = match native {
        323 => (90, 120, 12),
        324 => (160, 50, 12),
        325 => (96, 70, 8),
        326 => (210, 60, 12),
        _ => unreachable!(),
    };
    let color_at = match native {
        323 => 0x423b58,
        324 => 0x423eb6,
        325 => 0x424677,
        326 => 0x424a96,
        _ => unreachable!(),
    };
    Ok(execution(
        roles,
        voices,
        image.slice(color_at, 3)?.try_into()?,
        feedback,
    ))
}
