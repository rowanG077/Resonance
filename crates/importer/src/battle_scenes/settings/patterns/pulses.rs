//! Spell scenes that reuse one origin for a sequence of projectile births.
use super::*;
use resonance_content::Required;

pub(super) fn read(
    image: &PeImage,
    init: u32,
    origin: PatternOrigin,
    member: u32,
    callback: u32,
) -> Result<Option<PatternSpell>> {
    // Photon and Dark Sphere select a second tint before loading the timer.
    Ok(Some(PatternSpell {
        startup_member: image.small(init + member)?,
        contacts: contacts(image, image.word(init + callback)?, origin)?,
        ..PatternSpell::new(origin)
    }))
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
            (period > 0).require("zero Eruption interval")?;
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
        0x4113d0 => image.pulses(
            update,
            &[[0x13, 0, 0], [0x8e, 0xd7, 0xec], [0x103, 0x14d, 0x162]],
        )?,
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
        0x415ad0 => image.pulses(update, &[[0xd, 0x6e, 0], [0x9a, 0xe8, 0xfd]])?,
        _ => {
            (image.matches(update + 9, &[0x66, 0x83, 0x79, 0x36])?
                && image.matches(update + 0x6c, &[0x8d, 0x86])?)
            .require_with(|| format!("unknown Steam spell pulse callback {update:#x}"))?;
            vec![pulse(tick(0xd)?, 0x6e, 0)?]
        }
    })
}
