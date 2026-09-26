//! Elemental scene initializers and their active-tick callbacks.
use super::*;
use battle_scene::{PatternAim, PatternEffect, PatternPlacement, PatternPolicy};

pub(super) fn read(image: &pe::Image, init: u32) -> Result<Option<PatternSpell>> {
    let word = |at| pe::word(image.slice(at, 4)?, 0);
    let byte = |at| image.byte(at).map(u16::from);
    let scalar = |at| image.float(word(at)?);
    let double = |at| image.double_as_float(word(at)?);
    // The callbacks add byte displacements to the projectile and hit
    // tables. An unadjusted base pointer selects row zero.
    let row = |at| -> Result<u8> { Ok((word(at)? / 400).try_into()?) };
    let primary = |timer, projectile| -> Result<_> {
        Ok(PatternContact::new(byte(timer)?, row(projectile)?, Some(0)))
    };
    let secondary = |timer, projectile, hit| -> Result<_> {
        Ok(PatternContact::new(
            byte(timer)?,
            row(projectile)?,
            Some(image.byte(hit)? / 28),
        ))
    };
    // Each initializer passes the lifetime to 0x4282b0, then pushes the
    // startup member after applying any adjustments to the scene origin.
    let mut pattern = PatternSpell::new(PatternOrigin::SceneGround { toward_caster: 1. });
    let member = match init {
        // Explosion
        0x410aa0 => {
            pattern.contacts.extend([
                primary(0x410b53, 0x410ba9)?,
                secondary(0x410bd2, 0x410c22, 0x410c37)?,
            ]);
            0x410b13
        }
        // Flame Lance
        0x410c60 => {
            pattern.contacts.extend([
                primary(0x410d13, 0x410d6b)?,
                secondary(0x410d94, 0x410dde, 0x410df3)?,
            ]);
            0x410cd3
        }
        // Spark Wave starts moving on the update after its strike.
        0x411900 => {
            pattern.origin = PatternOrigin::SceneTargetPlane {
                height: scalar(0x411942)?,
                toward_caster: 1.,
                body_center: false,
            };
            let strike = primary(0x4119da, 0x411a2c)?;
            pattern.policy = PatternPolicy::TrackGround {
                start: strike.tick + 1,
                end: byte(0x411a5d)?,
                speed: double(0x411a7e)?,
            };
            pattern.contacts.push(strike);
            0x41197b
        }
        // Indignation uses a wide timer immediate.
        0x411ae0 => {
            let tick = word(0x411b90)?.try_into()?;
            pattern.contacts.push(PatternContact::new(tick, 0, Some(0)));
            0x411b53
        }
        // Thunder Blade
        0x411c40 => {
            pattern.contacts.extend([
                PatternContact::new(byte(0x411cf3)?, 0, Some(0)),
                secondary(0x411d6e, 0x411db9, 0x411dce)?,
            ]);
            0x411cb3
        }
        // Freeze Lancer builds the ring in two interleaved sweeps.
        0x411f80 => {
            pattern.origin = PatternOrigin::SceneCasterRing {
                distance: double(0x411fc8)?,
                minimum_height: scalar(0x412018)?,
            };
            let ticks = byte(0x412104)?..byte(0x41210e)?;
            let period = (word(0x41211a)? & 0x7fff_ffff) + 1;
            let sectors = [0x4120c8, 0x4120d0, 0x4120d8, 0x4120e3, 0x4120ee, 0x4120f9];
            let radians = double(0x412173)? * double(0x412179)?;
            let radius = double(0x412194)?;
            let projectile = row(0x412270)?;
            let aim = PatternAim::ForwardCone {
                minimum_dot: scalar(0x4122ef)?,
                vertical_limit: scalar(0x41234c)?,
            };
            for (tick, sector) in ticks.step_by(period as usize).zip(sectors) {
                let (sin, cos) = (word(sector)? as f32 * radians).sin_cos();
                let mut lance = PatternContact::new(tick, projectile, Some(0));
                lance.offset = [radius * sin, radius * cos, 0.];
                lance.aim = aim;
                pattern.contacts.push(lance);
            }
            0x412057
        }
        // Thunder Arrow rotates the central effect and leaves its satellites
        // facing forward at evenly spaced points around it.
        0x4127b0 => {
            pattern.heading_offset = double(0x4127f5)?;
            let tick = byte(0x412872)?;
            let spacing = double(0x4128bf)?;
            let radians = double(0x4128c8)?;
            let radius = double(0x412917)?;
            let member = byte(0x412987)?;
            for i in 0..image.byte(0x4129af)? {
                let angle = pattern.heading_offset + f32::from(i) * spacing;
                let (sin, cos) = (angle * radians).sin_cos();
                pattern.effects.push(PatternEffect {
                    tick,
                    member,
                    placement: PatternPlacement::Scene([radius * sin, 0., radius * cos]),
                    heading_offset: None,
                    deferred: true,
                });
            }
            pattern.contacts.push(primary(0x4129ba, 0x412a05)?);
            0x412830
        }
        // Absolute captures its recipient when the first ice effect begins.
        0x412c50 => {
            let mut first = primary(0x412d13, 0x412e4e)?;
            let mut second = secondary(0x412e85, 0x412f2a, 0x412f3f)?;
            pattern.policy = PatternPolicy::CaptureRecipient {
                at: first.tick,
                radius: scalar(0x412d9f)?,
            };
            first.effect_members.push(byte(0x412df1)?);
            second.effect_members.push(byte(0x412eca)?);
            pattern.contacts.extend([first, second]);
            0x412cc3
        }
        _ => return Ok(None),
    };
    pattern.startup_member = byte(member)?;
    Ok(Some(pattern))
}
