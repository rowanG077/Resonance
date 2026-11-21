//! Spell scenes that reuse one origin for a sequence of projectile births.
use super::*;

pub(super) fn read(image: &PeImage, init: u32) -> Result<Option<PatternSpell>> {
    // Each spell selects a startup effect and a pulse sequence.
    // Several spells share the same sequence.
    let (origin, member, callback) = match init {
        // Spread, Gravity Well, Grave and the other spells here keep the
        // initial ground point one unit from the target toward the caster.
        0x4103e0 | 0x4108e0 | 0x411000 | 0x411330 | 0x411550 | 0x411690 | 0x411ee0 | 0x412390
        | 0x4124d0 | 0x412a40 => (GROUND, 0x73, 0x95),
        0x410480 => (CENTER, 0x7d, 0x9f),
        0x4105d0 | 0x411140 | 0x412610 => (
            PatternOrigin::SceneCasterAhead {
                distance: image.load_double(init + 0x48)?,
                height: image.load_float(init + 0x9e)?,
            },
            0xcb,
            0xed,
        ),
        0x410f20 => (
            PatternOrigin::SceneTarget {
                minimum_height: image.load_float(init + 0x42)?,
            },
            0xa4,
            0xc8,
        ),
        0x412b80 => (
            PatternOrigin::SceneTargetPlane {
                height: image.load_float(init + 0x42)?,
                toward_caster: 0.,
                body_center: true,
            },
            0x97,
            0xbb,
        ),
        0x412f60 => (
            PatternOrigin::SceneTargetPlane {
                height: image.load_float(init + 0x42)?,
                toward_caster: 1.,
                body_center: false,
            },
            0x7b,
            0x9d,
        ),
        0x415a00 => (PatternOrigin::FollowingTarget, 0x94, 0xb8),
        _ => return Ok(None),
    };
    // Photon and Dark Sphere select a second tint before loading the timer.
    let mut pattern = PatternSpell::new(origin);
    pattern.startup_member = image.byte(init + member)?.into();
    pattern.contacts = contacts(image, image.word(init + callback)?, origin)?;
    Ok(Some(pattern))
}

fn contacts(image: &PeImage, update: u32, origin: PatternOrigin) -> Result<Vec<PatternContact>> {
    // Scene age determines when each pulse fires. Projectile and hit
    // rows use byte offsets, with zero selecting the first row.
    let tick = |at| image.byte(update + at).map(u16::from);
    let word = |at| image.word(update + at);
    let pulse =
        |tick, row, hit| image.strike(tick, update + row, if hit == 0 { 0 } else { update + hit });
    Ok(match update {
        // Eruption branches on the quotient only when the remainder is zero.
        0x410980 => {
            let period = word(0x36)? as usize;
            ensure!(period > 0, "zero Eruption interval");
            let alternate = usize::from(image.byte(update + 0x52)?);
            read_rows(
                (tick(0x1f)?..tick(0x29)?).step_by(period).enumerate(),
                |(index, age)| {
                    if index == alternate {
                        pulse(age, 0xe3, 0xf8)
                    } else {
                        pulse(age, 0x97, 0)
                    }
                },
            )?
        }
        // Stalagmite
        0x4113d0 => vec![
            PatternContact::new(tick(0x13)?, 0, Some(0)),
            pulse(tick(0x8e)?, 0xd7, 0xec)?,
            pulse(tick(0x103)?, 0x14d, 0x162)?,
        ],
        // Grave's four comparisons branch to the same contact.
        0x411730 => {
            let mut rows = vec![PatternContact::new(tick(0x13)?, 0, Some(0))];
            for at in [0x91, 0x97, 0x9d, 0xa3] {
                rows.push(pulse(tick(at)?, 0xee, 0x103)?);
            }
            rows
        }
        // Earth Bite zeroes Y on a copy of the scene point for later pulses.
        0x413010 => {
            let PatternOrigin::SceneTargetPlane { height, .. } = origin else {
                bail!("Earth Bite is missing its target plane")
            };
            let mut rows = vec![pulse(tick(0x1f)?, 0x6d, 0)?];
            for at in [0x89, 0x8f] {
                let mut row = pulse(tick(at)?, 0xe4, 0xfc)?;
                row.height_offset = -height;
                rows.push(row);
            }
            rows
        }
        // Photon and Dark Sphere
        0x415ad0 => vec![pulse(tick(0xd)?, 0x6e, 0)?, pulse(tick(0x9a)?, 0xe8, 0xfd)?],
        _ => {
            ensure!(
                image.slice(update + 9, 4)? == [0x66, 0x83, 0x79, 0x36]
                    && image.slice(update + 0x6c, 2)? == [0x8d, 0x86],
                "unknown Steam spell pulse callback {update:#x}"
            );
            vec![pulse(tick(0xd)?, 0x6e, 0)?]
        }
    })
}
