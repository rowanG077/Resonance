//! Elemental scene initializers and their active-tick callbacks.
use super::*;

pub(super) fn read(image: &PeImage, init: u32) -> Result<Option<PatternSpell>> {
    let pulse = |timer, projectile, hit| image.strike(image.small(timer)?, projectile, hit);
    // Each spell sets its lifetime and adjusts the scene origin as needed
    // before starting the first effect.
    let mut pattern = PatternSpell::new(GROUND);
    let member = match init {
        // Explosion
        0x410aa0 => {
            pattern.contacts.extend([
                pulse(0x410b53, 0x410ba9, 0)?,
                pulse(0x410bd2, 0x410c22, 0x410c37)?,
            ]);
            0x410b13
        }
        // Flame Lance
        0x410c60 => {
            pattern.contacts.extend([
                pulse(0x410d13, 0x410d6b, 0)?,
                pulse(0x410d94, 0x410dde, 0x410df3)?,
            ]);
            0x410cd3
        }
        // Spark Wave starts moving on the update after its strike.
        0x411900 => {
            pattern.origin = PatternOrigin::SceneTargetPlane {
                height: image.load_float(0x411942)?,
                toward_caster: 1.,
                body_center: false,
            };
            let strike = pulse(0x4119da, 0x411a2c, 0)?;
            pattern.policy = PatternPolicy::TrackGround {
                start: strike.tick + 1,
                end: image.small(0x411a5d)?,
                speed: image.load_double(0x411a7e)?,
            };
            pattern.contacts.push(strike);
            0x41197b
        }
        // Indignation uses a wide timer immediate.
        0x411ae0 => {
            let tick = image.narrow(0x411b90)?;
            pattern.contacts.push(PatternContact::new(tick, 0, Some(0)));
            0x411b53
        }
        // Thunder Blade
        0x411c40 => {
            pattern.contacts.extend([
                PatternContact::new(image.small(0x411cf3)?, 0, Some(0)),
                pulse(0x411d6e, 0x411db9, 0x411dce)?,
            ]);
            0x411cb3
        }
        // Freeze Lancer builds the ring in two interleaved sweeps.
        0x411f80 => {
            pattern.origin = PatternOrigin::SceneCasterRing {
                distance: image.load_double(0x411fc8)?,
                minimum_height: image.load_float(0x412018)?,
            };
            let ticks = image.small(0x412104)?..image.small(0x41210e)?;
            let period = (image.word(0x41211a)? & 0x7fff_ffff) + 1;
            let sectors = [0x4120c8, 0x4120d0, 0x4120d8, 0x4120e3, 0x4120ee, 0x4120f9];
            let radians = image.load_double(0x412173)? * image.load_double(0x412179)?;
            let radius = image.load_double(0x412194)?;
            let projectile = image.projectile_row(0x412270)?;
            let aim = PatternAim::ForwardCone {
                minimum_dot: image.load_float(0x4122ef)?,
                vertical_limit: image.load_float(0x41234c)?,
            };
            for (tick, sector) in ticks.step_by(period as usize).zip(sectors) {
                let (sin, cos) = (image.word(sector)? as f32 * radians).sin_cos();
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
            pattern.heading_offset = image.load_double(0x4127f5)?;
            let tick = image.small(0x412872)?;
            let spacing = image.load_double(0x4128bf)?;
            let radians = image.load_double(0x4128c8)?;
            let radius = image.load_double(0x412917)?;
            let member = image.small(0x412987)?;
            for i in 0..image.byte(0x4129af)? {
                let angle = pattern.heading_offset + f32::from(i) * spacing;
                let (sin, cos) = (angle * radians).sin_cos();
                pattern.effects.push(effect(
                    tick,
                    member,
                    PatternPlacement::Scene([radius * sin, 0., radius * cos]),
                ));
            }
            pattern.contacts.push(pulse(0x4129ba, 0x412a05, 0)?);
            0x412830
        }
        // Absolute captures its recipient when the first ice effect begins.
        0x412c50 => {
            let mut first = pulse(0x412d13, 0x412e4e, 0)?;
            let mut second = pulse(0x412e85, 0x412f2a, 0x412f3f)?;
            pattern.policy = PatternPolicy::CaptureRecipient {
                at: first.tick,
                radius: image.load_float(0x412d9f)?,
            };
            first.effect_members.push(image.small(0x412df1)?);
            second.effect_members.push(image.small(0x412eca)?);
            pattern.contacts.extend([first, second]);
            0x412cc3
        }
        _ => return Ok(None),
    };
    pattern.startup_member = image.small(member)?;
    Ok(Some(pattern))
}
