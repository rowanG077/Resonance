//! Spell scenes that reuse one origin for a sequence of projectile births.
use super::*;

pub(super) fn read(image: &pe::Image, init: u32) -> Result<Option<PatternSpell>> {
    let word = |at| pe::word(image.slice(at, 4)?, 0);
    // The initializer pushes the effect member and installs the active callback
    // at scene + 0x14. Several initializers share the same callback.
    let (origin, member, callback) = match init {
        // 0x4282b0 takes a ground snapshot one unit toward the caster. These
        // initializers leave it intact, including Spread, Gravity Well and Grave.
        0x4103e0 | 0x4108e0 | 0x411000 | 0x411330 | 0x411550 | 0x411690 | 0x411ee0 | 0x412390
        | 0x4124d0 | 0x412a40 => (PatternOrigin::SceneGround { toward_caster: 1. }, 0x73, 0x95),
        0x410480 => (PatternOrigin::SceneFixed { position: [0.; 3] }, 0x7d, 0x9f),
        0x4105d0 | 0x411140 | 0x412610 => (
            PatternOrigin::SceneCasterAhead {
                distance: image.double_as_float(word(init + 0x48)?)?,
                height: image.float(word(init + 0x9e)?)?,
            },
            0xcb,
            0xed,
        ),
        0x410f20 => (
            PatternOrigin::SceneTarget {
                minimum_height: image.float(word(init + 0x42)?)?,
            },
            0xa4,
            0xc8,
        ),
        0x412b80 => (
            PatternOrigin::SceneTargetPlane {
                height: image.float(word(init + 0x42)?)?,
                toward_caster: 0.,
                body_center: true,
            },
            0x97,
            0xbb,
        ),
        0x412f60 => (
            PatternOrigin::SceneTargetPlane {
                height: image.float(word(init + 0x42)?)?,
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
    pattern.contacts = contacts(image, word(init + callback)?, origin)?;
    Ok(Some(pattern))
}

fn contacts(image: &pe::Image, update: u32, origin: PatternOrigin) -> Result<Vec<PatternContact>> {
    // Operands compare the scene age (+0x36) and index the projectile and
    // hit arrays by byte displacement. Direct base pointers select row zero.
    let tick = |at| image.byte(update + at).map(u16::from);
    let word = |at| pe::word(image.slice(update + at, 4)?, 0);
    let projectile = |at| -> Result<u8> { Ok((word(at)? / 0x190).try_into()?) };
    let hit = |at| -> Result<Option<u8>> { Ok(Some(image.byte(update + at)? / 0x1c)) };
    let pulse = PatternContact::new;
    Ok(match update {
        // Eruption branches on the quotient only when the remainder is zero.
        0x410980 => {
            let period = word(0x36)? as usize;
            ensure!(period > 0, "zero Eruption interval");
            let alternate = usize::from(image.byte(update + 0x52)?);
            (tick(0x1f)?..tick(0x29)?)
                .step_by(period)
                .enumerate()
                .map(|(index, age)| {
                    if index == alternate {
                        Ok(pulse(age, projectile(0xe3)?, hit(0xf8)?))
                    } else {
                        Ok(pulse(age, projectile(0x97)?, Some(0)))
                    }
                })
                .collect::<Result<_>>()?
        }
        // Stalagmite
        0x4113d0 => vec![
            pulse(tick(0x13)?, 0, Some(0)),
            pulse(tick(0x8e)?, projectile(0xd7)?, hit(0xec)?),
            pulse(tick(0x103)?, projectile(0x14d)?, hit(0x162)?),
        ],
        // Grave's four comparisons branch to the same contact.
        0x411730 => {
            let mut rows = vec![pulse(tick(0x13)?, 0, Some(0))];
            for at in [0x91, 0x97, 0x9d, 0xa3] {
                rows.push(pulse(tick(at)?, projectile(0xee)?, hit(0x103)?));
            }
            rows
        }
        // Earth Bite zeroes Y on a copy of the scene point for later pulses.
        0x413010 => {
            let PatternOrigin::SceneTargetPlane { height, .. } = origin else {
                anyhow::bail!("Earth Bite is missing its target plane")
            };
            let mut rows = vec![pulse(tick(0x1f)?, projectile(0x6d)?, Some(0))];
            for at in [0x89, 0x8f] {
                let mut row = pulse(tick(at)?, projectile(0xe4)?, hit(0xfc)?);
                row.height_offset = -height;
                rows.push(row);
            }
            rows
        }
        // Photon and Dark Sphere
        0x415ad0 => vec![
            pulse(tick(0xd)?, projectile(0x6e)?, Some(0)),
            pulse(tick(0x9a)?, projectile(0xe8)?, hit(0xfd)?),
        ],
        _ => {
            ensure!(
                image.slice(update + 9, 4)? == [0x66, 0x83, 0x79, 0x36]
                    && image.slice(update + 0x6c, 2)? == [0x8d, 0x86],
                "unknown Steam spell pulse callback {update:#x}"
            );
            vec![pulse(tick(0xd)?, projectile(0x6e)?, Some(0))]
        }
    })
}
