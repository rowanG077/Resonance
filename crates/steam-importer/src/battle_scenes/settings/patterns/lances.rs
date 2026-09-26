//! Ground patterns selected by the stored spell initializer table.
use super::*;
use battle_scene::{PatternAim, PatternEffect, PatternPlacement};

fn word(image: &pe::Image, at: u32) -> Result<u32> {
    pe::word(image.slice(at, 4)?, 0)
}

fn projectile(image: &pe::Image, at: u32) -> Result<u8> {
    // The callback adds a byte displacement to the scene's projectile table.
    Ok((word(image, at)? / 400).try_into()?)
}

pub(super) fn read(image: &pe::Image, init: u32) -> Result<Option<PatternSpell>> {
    match init {
        0x415f10 => lance(image).map(Some),
        0x413130 => prism_sword(image).map(Some),
        _ => Ok(None),
    }
}

// Holy and Bloody Lance share callback 0x415fd0. The initializer chooses the
// stage color separately. Ground markers and elevated shots use the same ring.
fn lance(image: &pe::Image) -> Result<PatternSpell> {
    let byte = |at| image.byte(at).map(u16::from);
    let scalar = |at| image.float(word(image, at)?);
    let double = |at| image.double_as_float(word(image, at)?);
    let mut pattern = PatternSpell::new(PatternOrigin::SceneGround { toward_caster: 1. });
    pattern.startup_member = byte(0x415fa2)?;
    let effect = |tick, member, offset| PatternEffect {
        tick,
        member,
        placement: PatternPlacement::Scene(offset),
        heading_offset: None,
        deferred: true,
    };

    let marker_period = word(image, 0x416052)? as usize;
    let period = word(image, 0x416183)? as usize;
    ensure!(marker_period > 0 && period > 0, "zero Lance interval");
    let markers = (0..byte(0x416048)?).step_by(marker_period);
    let launches = (byte(0x41616c)?..byte(0x416176)?).step_by(period);
    let radians = double(0x41606c)?;
    let radius = double(0x416099)?;
    let angles = [0x415fec, 0x415ffb, 0x41600f, 0x416022];
    for ((marker, tick), operand) in markers.zip(launches).zip(angles) {
        let (sin, cos) = (scalar(operand)? * radians).sin_cos();
        let (x, z) = (cos * radius, sin * radius);
        pattern
            .effects
            .push(effect(marker, byte(0x416144)?, [x, 0., z]));
        let mut shot = PatternContact::new(tick, projectile(image, 0x4162e4)?, Some(0));
        shot.offset = [x, scalar(0x4161f4)?, z];
        shot.aim = PatternAim::AtHeight(scalar(0x4162fa)?);
        pattern
            .effects
            .push(effect(tick, byte(0x41627a)?, shot.offset));
        pattern.contacts.push(shot);
    }

    // The center lance appears below its projectile and has a later impact cue.
    let center = byte(0x416335)?;
    pattern
        .effects
        .push(effect(center, byte(0x41637b)?, [0., scalar(0x416341)?, 0.]));
    let hit = image.byte(0x41641a)? / 28;
    let mut shot = PatternContact::new(center, projectile(image, 0x4163f2)?, Some(hit));
    shot.offset = [0., scalar(0x4163a5)?, 0.];
    shot.aim = PatternAim::AtHeight(scalar(0x416408)?);
    pattern.contacts.push(shot);
    pattern.effects.push(effect(
        byte(0x416446)?,
        byte(0x41648b)?,
        [0., double(0x416459)?, 0.],
    ));
    pattern.effects.sort_by_key(|effect| effect.tick);
    Ok(pattern)
}

fn prism_sword(image: &pe::Image) -> Result<PatternSpell> {
    let byte = |at| image.byte(at).map(u16::from);
    let scalar = |at| image.float(word(image, at)?);
    let mut pattern = PatternSpell::new(PatternOrigin::SceneGround { toward_caster: 1. });
    pattern.startup_member = byte(0x4131b0)?;
    pattern.heading_offset = image.double_as_float(word(image, 0x413175)?)?;

    // Callback 0x4131e0 initializes local Z/Y/X vectors with fldz for Y.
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
    let period = (word(image, 0x41331a)? & 0x7fff_ffff) as usize + 1;
    let strikes = (byte(0x413301)?..byte(0x41330b)?).step_by(period);
    let last = byte(0x4134d2)?;
    for (i, (tick, [z, x])) in strikes.chain([last]).zip(points).enumerate() {
        let (row, hit, members) = if tick == last {
            (
                0x413663,
                image.byte(0x413679)? / 28,
                vec![byte(0x4135b2)?, byte(0x4135f9)?],
            )
        } else {
            (
                0x4134a8,
                0,
                vec![byte(0x4133f0)?, byte(0x413432)? + i as u16],
            )
        };
        let mut shot = PatternContact::new(tick, projectile(image, row)?, Some(hit));
        shot.offset = [scalar(x)?, 0., scalar(z)?];
        shot.effect_members = members;
        pattern.contacts.push(shot);
    }
    Ok(pattern)
}
