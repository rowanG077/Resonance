//! Added native Unison callbacks 319–322 and Wyrm Wrath through Purgatory Seal.
//! Each scene defines both participant tracks alongside its shared choreography.
use super::stock::CASTERS;
use super::*;
use crate::battle_scenes;
use Origin::{TargetAim, TargetAimOffset, TargetRoot, TargetRootOffset, World, WorldOffset};

pub(super) fn read(image: &PeImage, combination: &NativeCombination) -> Result<Execution> {
    let native = combination.native_id;
    // Each role supplies character phases, a facing load and a distance load.
    // Zero facing is immediate. The other angles are double-precision constants.
    let lane = |phases: &[(&str, u8)], angle, distance| -> Result<_> {
        let angle = if angle == 0 {
            0.
        } else {
            image.double_as_float(angle)?
        };
        Ok(role(phases, angle, image.float(distance)?))
    };
    let voice = |at| voice(image, at);
    let points = || battle_scenes::unison_points(image, native);
    let mut voices = Vec::new();
    let (roles, color_at, feedback) = match native {
        319 => {
            let mut first = lane(&[("presea", 0)], 0, 0x882d94)?;
            let mut second = lane(&[("sheena", 1)], 0x884078, 0x882d94)?;
            first.events.extend([
                (0, effect(4, TargetAim, true)),
                (52, effect(3, TargetAim, false)),
            ]);
            // Native319 has two named combinations sharing the same scene.
            let line = if combination.id == 20 {
                0x422acf
            } else {
                0x422af4
            };
            second.events.push((0, voice(line)?));
            ([first, second], 0x42292e, (50, 60, 12))
        }
        320 => {
            let mut first = lane(&[("presea", 0)], 0, 0x882d94)?;
            let mut second = lane(CASTERS, 0x884088, 0x7a36d4)?;
            first
                .events
                .extend([(0, voice(0x422d09)?), (230, projectile(1, 0, TargetRoot))]);
            // Bank0/member7 is resident artwork, not local scene member7.
            second.events.push((
                210,
                Callback::CommonEffect {
                    member: 7,
                    origin: Origin::ActorAim,
                    scale: None,
                    follow: true,
                },
            ));
            ([first, second], 0x422c48, (218, 86, 8))
        }
        321 => {
            // Rock Pillar's three participant tracks use the same pose and timing.
            let phases = &[("genis", 0), ("zelos", 0), ("kratos", 0)];
            let mut first = lane(phases, 0, 0x884084)?;
            let second = lane(phases, 0x884070, 0x884084)?;
            for (index, offset) in points()?.into_iter().enumerate() {
                let origin = TargetRootOffset {
                    offset,
                    rotated: true,
                };
                first.events.extend([
                    (30 + 12 * index as u16, effect(2, origin, false)),
                    (60 + 12 * index as u16, effect(3, origin, false)),
                    (60 + 12 * index as u16, projectile(1, 0, origin)),
                ]);
            }
            first.events.extend([
                (170, effect(4, TargetRoot, false)),
                (200, effect(5, TargetRoot, false)),
                (200, projectile(2, 1, TargetRoot)),
            ]);
            // The actor occupying role0 speaks the line for this unordered pair.
            for (left, right, operand) in [
                ("genis", "zelos", 0x42310e),
                ("genis", "kratos", 0x4230e9),
                ("zelos", "kratos", 0x4230ae),
            ] {
                let sound = battle_voices::sound(image.word(operand)?)?
                    .context("Rock Pillar pair voice is disabled")?;
                voices.extend(both_orders(left, right, sound));
            }
            ([first, second], 0x422f8d, (190, 100, 12))
        }
        322 => {
            let mut first = lane(&[("regal", 0)], 0, 0x882d94)?;
            let mut second = lane(&[("sheena", 1)], 0x884070, 0x882d94)?;
            first.events.push((0, effect(6, TargetAim, true)));
            let line = if combination.id == 24 {
                0x4239ba
            } else {
                0x4239df
            };
            second
                .events
                .extend([(0, voice(line)?), (18, projectile(1, 0, TargetAim))]);
            ([first, second], 0x423809, (60, 90, 8))
        }
        323 => {
            let mut first = lane(&[("lloyd", 0)], 0, 0x884080)?;
            let mut second = lane(&[("regal", 1)], 0, 0x8835c0)?;
            first.events.push((0, voice(0x423c19)?));
            second.events.push((
                0,
                Callback::PositionFromTarget {
                    height: image.float(0x8838a4)?,
                    retreat: image.float(0x8835c0)?,
                },
            ));
            first.events.push((100, projectile(2, 1, TargetRoot)));
            second.events.push((24, projectile(1, 0, TargetRoot)));
            ([first, second], 0x423b58, (90, 120, 12))
        }
        324 => {
            let mut first = lane(
                &[("colette", 1), ("zelos", 1), ("kratos", 1)],
                0x884070,
                0x882d94,
            )?;
            let mut second = lane(&[("raine", 0)], 0, 0x882d94)?;
            first.events.push((0, effect(1, World([0.; 3]), false)));
            second.events.push((30, voice(0x424365)?));
            for at in (30..150).step_by(12) {
                second.events.push((at, projectile(1, 0, TargetAim)));
            }
            for (index, offset) in points()?.into_iter().enumerate() {
                let origin = TargetAimOffset {
                    offset,
                    rotated: true,
                };
                second
                    .events
                    .push((30 + 6 * index as u16, effect(2, origin, false)));
            }
            second.events.extend([
                (170, effect(3, TargetAim, false)),
                (170, projectile(1, 1, TargetAim)),
            ]);
            ([first, second], 0x423eb6, (160, 50, 12))
        }
        325 => {
            let mut first = lane(&[("lloyd", 0), ("zelos", 1), ("kratos", 2)], 0, 0x882d94)?;
            let second = lane(&[("raine", 3)], 0x884078, 0x882d94)?;
            first.events.extend([
                (0, effect(1, World([0.; 3]), false)),
                (104, effect(3, TargetAim, false)),
                (104, projectile(1, 0, TargetAim)),
            ]);
            for (character, address) in [
                ("lloyd", 0x424844),
                ("zelos", 0x42486e),
                ("kratos", 0x424894),
            ] {
                let sound = battle_voices::sound(image.word(address)?)?
                    .context("Gungnir pair voice is disabled")?;
                voices.push(pair_voice(character, "raine", 1, sound));
            }
            ([first, second], 0x424677, (96, 70, 8))
        }
        326 => {
            let mut first = lane(&[("sheena", 0)], 0x884070, 0x7a36d4)?;
            let mut second = lane(&[("raine", 1)], 0, 0x7a36d4)?;
            first
                .events
                .extend([(0, effect(2, TargetAim, false)), (0, voice(0x424b6b)?)]);
            second.events.extend([
                (0, effect(1, World([0.; 3]), false)),
                (30, projectile(1, 0, TargetRoot)),
                (70, voice(0x424f13)?),
                (84, projectile(2, 1, TargetRoot)),
            ]);
            // Both callback branches explicitly test character4 (Raine).
            // The seal owner initializes program2 but does not own these pulses.
            for (index, offset) in points()?.into_iter().enumerate() {
                let at = 120 + 6 * index as u16;
                let origin = WorldOffset {
                    offset,
                    rotated: true,
                };
                second.events.extend([
                    (at, effect(3, origin, false)),
                    (at, projectile(1, 2, TargetRoot)),
                ]);
            }
            second
                .events
                .extend([(150, voice(0x425205)?), (220, projectile(3, 3, TargetRoot))]);
            ([first, second], 0x424a96, (210, 60, 12))
        }
        _ => unreachable!(),
    };
    Ok(execution(
        roles,
        voices,
        *image.bytes::<3>(color_at)?,
        feedback,
    ))
}
