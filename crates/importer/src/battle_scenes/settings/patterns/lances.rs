//! Ground patterns selected by the stored spell initializer table.
use super::*;

pub(super) fn read(image: &PeImage, init: u32) -> Result<Option<PatternSpell>> {
    match init {
        0x415f10 => lance(image).map(Some),
        0x413130 => prism_sword(image).map(Some),
        _ => Ok(None),
    }
}

// Holy Lance and Bloody Lance share a pattern and choose their stage colors
// separately. Ground markers and elevated shots use the same ring.
fn lance(image: &PeImage) -> Result<PatternSpell> {
    let mut pattern = PatternSpell::new(GROUND);
    pattern.startup_member = image.small(0x415fa2)?;
    let effect = |tick, member, offset| effect(tick, member, PatternPlacement::Scene(offset));

    let marker_period = image.word(0x416052)? as usize;
    let period = image.word(0x416183)? as usize;
    ensure!(marker_period > 0 && period > 0, "zero Lance interval");
    let markers = (0..image.small(0x416048)?).step_by(marker_period);
    let launches = (image.small(0x41616c)?..image.small(0x416176)?).step_by(period);
    let radians = image.load_double(0x41606c)?;
    let radius = image.load_double(0x416099)?;
    let angles = [0x415fec, 0x415ffb, 0x41600f, 0x416022];
    for ((marker, tick), operand) in markers.zip(launches).zip(angles) {
        let (sin, cos) = (image.load_float(operand)? * radians).sin_cos();
        let (x, z) = (cos * radius, sin * radius);
        pattern
            .effects
            .push(effect(marker, image.small(0x416144)?, [x, 0., z]));
        let mut shot = PatternContact::new(tick, image.projectile_row(0x4162e4)?, Some(0));
        shot.offset = [x, image.load_float(0x4161f4)?, z];
        shot.aim = PatternAim::AtHeight(image.load_float(0x4162fa)?);
        pattern
            .effects
            .push(effect(tick, image.small(0x41627a)?, shot.offset));
        pattern.contacts.push(shot);
    }

    // The center lance appears below its projectile and has a later impact cue.
    let center = image.small(0x416335)?;
    pattern.effects.push(effect(
        center,
        image.small(0x41637b)?,
        [0., image.load_float(0x416341)?, 0.],
    ));
    let hit = image.byte(0x41641a)? / 28;
    let mut shot = PatternContact::new(center, image.projectile_row(0x4163f2)?, Some(hit));
    shot.offset = [0., image.load_float(0x4163a5)?, 0.];
    shot.aim = PatternAim::AtHeight(image.load_float(0x416408)?);
    pattern.contacts.push(shot);
    pattern.effects.push(effect(
        image.small(0x416446)?,
        image.small(0x41648b)?,
        [0., image.load_double(0x416459)?, 0.],
    ));
    pattern.effects.sort_by_key(|effect| effect.tick);
    Ok(pattern)
}

fn prism_sword(image: &PeImage) -> Result<PatternSpell> {
    let mut pattern = PatternSpell::new(GROUND);
    pattern.startup_member = image.small(0x4131b0)?;
    pattern.heading_offset = image.load_double(0x413175)?;

    // The local vectors use Z/Y/X order with Y fixed at zero.
    // The last sword has its own timer, projectile and effect pair.
    let points = [
        [0x4131fc, 0x413215],
        [0x413228, 0x41324e],
        [0x41325b, 0x41326f],
        [0x41327c, 0x413290],
        [0x41329d, 0x4132b1],
        [0x4132be, 0x4132d2],
        [0x4132df, 0x4132f3],
    ];
    let period = (image.word(0x41331a)? & 0x7fff_ffff) as usize + 1;
    let strikes = (image.small(0x413301)?..image.small(0x41330b)?).step_by(period);
    let last = image.small(0x4134d2)?;
    for (i, (tick, [z, x])) in strikes.chain([last]).zip(points).enumerate() {
        let (row, hit, members) = if tick == last {
            (
                0x413663,
                image.byte(0x413679)? / 28,
                vec![image.small(0x4135b2)?, image.small(0x4135f9)?],
            )
        } else {
            (
                0x4134a8,
                0,
                vec![image.small(0x4133f0)?, image.small(0x413432)? + i as u16],
            )
        };
        let mut shot = PatternContact::new(tick, image.projectile_row(row)?, Some(hit));
        shot.offset = [image.load_float(x)?, 0., image.load_float(z)?];
        shot.effect_members = members;
        pattern.contacts.push(shot);
    }
    Ok(pattern)
}
