//! Stored scene initializers and their active-tick callbacks.
use super::*;

pub(super) fn read(image: &PeImage, init: u32) -> Result<Option<PatternSpell>> {
    use PatternOrigin::*;
    let pulse = |timer, projectile, hit| image.strike(image.small(timer)?, projectile, hit);
    // Each spell selects a startup effect and a pulse sequence.
    // Several spells share the same sequence.
    let sequence = |origin, member, callback| pulses::read(image, init, origin, member, callback);
    let plane = |body_center: bool| -> Result<_> {
        Ok(SceneTargetPlane {
            height: image.load_float(init + 0x42)?,
            toward_caster: if body_center { 0. } else { 1. },
            body_center,
        })
    };
    // Each spell sets its lifetime and adjusts the scene origin as needed
    // before starting the first effect.
    let mut pattern = PatternSpell::new(GROUND);
    let member = match init {
        // Spread, Gravity Well, Grave and the other spells here keep the
        // initial ground point one unit from the target toward the caster.
        0x4103e0 | 0x4108e0 | 0x411000 | 0x411330 | 0x411550 | 0x411690 | 0x411ee0 | 0x412390
        | 0x4124d0 | 0x412a40 => return sequence(GROUND, 0x73, 0x95),
        0x410480 => return sequence(CENTER, 0x7d, 0x9f),
        0x4105d0 | 0x411140 | 0x412610 => {
            let origin = SceneCasterAhead {
                distance: image.load_double(init + 0x48)?,
                height: image.load_float(init + 0x9e)?,
            };
            return sequence(origin, 0xcb, 0xed);
        }
        0x410f20 => {
            let minimum_height = image.load_float(init + 0x42)?;
            return sequence(SceneTarget { minimum_height }, 0xa4, 0xc8);
        }
        0x412b80 => return sequence(plane(true)?, 0x97, 0xbb),
        0x412f60 => return sequence(plane(false)?, 0x7b, 0x9d),
        0x415a00 => return sequence(FollowingTarget, 0x94, 0xb8),
        0x415f10 => return lances::lance(image).map(Some),
        0x413130 => return lances::prism_sword(image).map(Some),
        // Explosion, Flame Lance and Thunder Blade share two timed strikes.
        0x410aa0 | 0x410c60 | 0x411c40 => {
            let rows = match init {
                0x410aa0 => [[0xb3, 0x109, 0], [0x132, 0x182, 0x197]],
                0x410c60 => [[0xb3, 0x10b, 0], [0x134, 0x17e, 0x193]],
                _ => [[0xb3, 0, 0], [0x12e, 0x179, 0x18e]],
            };
            pattern.contacts = image.pulses(init, &rows)?;
            init + 0x73
        }
        // Spark Wave starts moving on the update after its strike.
        0x411900 => {
            pattern.origin = plane(false)?;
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
            native! { pe image;
                tick: small @ 0x412872;
                load_double { spacing: 0x4128bf, radians: 0x4128c8, radius: 0x412917 };
                member: small @ 0x412987;
            }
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
        // Angel Feathers builds three velocity vectors on the callback stack.
        0x417da0 => {
            let mut pattern = PatternSpell::new(PatternOrigin::SceneCasterCenter);
            pattern.startup_member = image.small(0x417e32)?;
            native! { pe image;
                load_float { down: 0x417ec1, forward: 0x417ed0, right: 0x417eeb };
            }
            let velocities = [
                [image.load_float(0x417eb2)?, down, forward],
                [image.load_float(0x417ee0)?, right, forward],
                [right, down, forward],
            ];
            let ticks = image.small(0x417f02)?..image.small(0x417f0c)?;
            let period = usize::from(image.byte(0x417f1b)?) + 1;
            for (tick, velocity) in ticks.step_by(period).zip(velocities) {
                pattern.contacts.push(PatternContact {
                    aim: PatternAim::CasterAbove {
                        center_height_scale: 2.,
                        height_offset: image.load_double(0x417f4f)?,
                    },
                    velocity: Some(velocity),
                    ..PatternContact::new(tick, 1, None)
                });
            }
            return Ok(Some(pattern));
        }
        // Corrine and Heart share a single returning projectile and model.
        0x41a910 => {
            let mut pattern = PatternSpell::new(PatternOrigin::SceneAboveTarget);
            pattern.startup_member = image.small(0x41a9a7)?;
            pattern.resident_banks = true;
            pattern.contacts.push(PatternContact {
                departure_animation: Some(resonance_content::battle_effect::ModelAnimation {
                    model: 0,
                    clip: 0,
                    frame: 0.,
                    rate: 0.5,
                    repeat: true,
                    blend_ticks: 4,
                }),
                ..PatternContact::new(image.small(0x41aa10)?, 1, None)
            });
            return Ok(Some(pattern));
        }
        _ => return Ok(None),
    };
    pattern.startup_member = image.small(member)?;
    Ok(Some(pattern))
}
