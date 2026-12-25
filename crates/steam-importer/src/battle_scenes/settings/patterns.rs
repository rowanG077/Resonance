//! Fixed strike schedules carried by the Steam spell callbacks.
use super::*;
use battle_scene::{PatternContact, PatternCutin, PatternOrigin, PatternSpell, SpellRecipe};
mod angel;
mod elemental;
mod lances;
mod pulses;
mod tetraspell;
mod time_stop;
pub(super) use angel::holy_judgment;
use angel::{divine_judgment, grand_cross};

pub(super) fn read(
    image: &pe::Image,
    id: u16,
    points: &[[f32; 3]],
    voice: &Voice<'_>,
) -> Result<Option<SpellRecipe>> {
    if matches!(id, 280 | 297 | 298) {
        return tetraspell::read(image, voice).map(Some);
    }
    if id == 271 {
        return grand_cross(image).map(Some);
    }
    if id == 281 {
        return divine_judgment(image, points, voice).map(Some);
    }
    if id == 266 {
        return time_stop::read(image).map(Some);
    }
    if matches!(id, 263 | 279) {
        return raine_finisher(image, id, voice).map(Some);
    }
    if id == 269 {
        return angel::judgment(image, points, None).map(Some);
    }
    let word = |at| pe::word(image.slice(at, 4)?, 0);
    let init = word(word(0x8e9b08 + u32::from(id) * 4)?)?;
    for read in [pulses::read, elemental::read, lances::read, angel::read] {
        if let Some(pattern) = read(image, init)? {
            return Ok(Some(SpellRecipe::FixedPattern(pattern)));
        }
    }
    // Each point lists its coordinates in Z/Y/X order. A zero entry means
    // a literal zero. Other entries refer to floating-point values.
    const RAY: [[u32; 3]; 9] = [
        [0, 0, 0x88396c],
        [0x882efc, 0, 0x882efc],
        [0x88396c, 0, 0],
        [0x882efc, 0, 0x882ac8],
        [0, 0, 0x7a36d4],
        [0x882ac8, 0, 0x882ac8],
        [0x7a36d4, 0, 0],
        [0x882ac8, 0, 0x882efc],
        [0, 0, 0],
    ];
    const METEOR: [[u32; 3]; 14] = [
        [0, 0, 0x883f0c],
        [0x7a36d4, 0, 0x8834a0],
        [0x88396c, 0, 0x8838a4],
        [0x7a36d4, 0, 0x883f0c],
        [0x8834a0, 0, 0x88396c],
        [0x7a36d4, 0, 0x8838a4],
        [0x88396c, 0, 0x883f0c],
        [0x8838a4, 0, 0x88396c],
        [0x8834a0, 0, 0x7a36d4],
        [0x8838a4, 0, 0x7a36d4],
        [0, 0, 0x88396c],
        [0, 0, 0x7a36d4],
        [0x88396c, 0, 0x8834a0],
        [0, 0, 0x883f0c],
    ];
    let (points, first, limit, mask, heading, member, origin) = match id {
        // Ray centers its pattern one unit from the target toward the caster.
        252 => (
            RAY.as_slice(),
            0x415d7e,
            0x415d86,
            0x415d9b,
            0x8829a8,
            2,
            PatternOrigin::SceneGround { toward_caster: 1. },
        ),
        // Meteor Storm centers its pattern on the world origin.
        // Steam creates fourteen meteors at sixteen-tick intervals.
        233 => (
            METEOR.as_slice(),
            0x413911,
            0x413919,
            0x41392e,
            0x883008,
            3,
            PatternOrigin::SceneFixed { position: [0.; 3] },
        ),
        _ => return Ok(None),
    };
    let first = u16::from(image.slice(first, 1)?[0]);
    let limit: u16 = word(limit)?.try_into()?;
    let period: u16 = ((word(mask)? & 0x7fff_ffff) + 1).try_into()?;
    ensure!(
        period > 0
            && limit > first
            && usize::from((limit - first).div_ceil(period)) == points.len(),
        "Steam spell {id} schedule exceeds its point array"
    );
    let scalar = |address| -> Result<f32> {
        if address == 0 {
            Ok(0.)
        } else {
            Ok(f32::from_bits(pe::word(image.slice(address, 4)?, 0)?))
        }
    };
    let pattern = PatternSpell {
        heading_offset: f64::from_le_bytes(image.slice(heading, 8)?.try_into()?) as f32,
        contacts: points
            .iter()
            .enumerate()
            .map(|(index, &[z, y, x])| {
                Ok(PatternContact {
                    aim: battle_scene::PatternAim::Captured,
                    effect_members: vec![member],
                    offset: [scalar(x)?, scalar(y)?, scalar(z)?],
                    ..PatternContact::new(first + period * index as u16, 1, Some(0))
                })
            })
            .collect::<Result<_>>()?,
        ..PatternSpell::new(origin)
    };
    Ok(Some(SpellRecipe::FixedPattern(pattern)))
}

fn sacred_light(image: &pe::Image) -> Result<()> {
    let descriptor = pe::word(image.slice(0x8e9b08 + 263 * 4, 4)?, 0)?;
    ensure!(
        pe::word(image.slice(descriptor, 4)?, 0)? == 0x4175e0,
        "Steam Sacred Light initializer changed"
    );
    for (address, expected) in [
        (0x417625, &[0xb8][..]),
        (0x41766a, &[0x6a, 1][..]),
        (0x4177a0, &[0xc7, 0x43, 0x14, 0x20, 0x78, 0x41, 0][..]),
        (0x417829, &[0x8b, 0x41, 0x18, 0x8b, 0x50, 0x0c][..]),
        (0x417854, &[0x66, 0x83, 0x79, 0x36, 122][..]),
        (0x417868, &[0x6a, 3, 0xbf][..]),
        (0x4178c5, &[0xba][..]),
        (0x4178ca, &[0x66, 0x39, 0x51, 0x36][..]),
        (0x4178d3, &[0xd9, 0x86, 0xac, 0x38, 1, 0][..]),
        (0x41791a, &[0x05, 0x90, 1, 0, 0][..]),
    ] {
        ensure!(
            image.slice(address, expected.len())? == expected,
            "Steam Sacred Light callback changed at {address:#x}"
        );
    }
    Ok(())
}

fn raine_finisher(image: &pe::Image, id: u16, voice: &Voice<'_>) -> Result<SpellRecipe> {
    let word = |at| pe::word(image.slice(at, 4)?, 0);
    let (contact, tick, voices) = if id == 263 {
        sacred_light(image)?;
        let tick = u16::from(image.slice(0x417858, 1)?[0]);
        (0x4178c6, tick, vec![(tick, voice(word(0x41786b)?)?)])
    } else {
        // Fairy Circle speaks once before the second line and portrait coincide.
        let first = u16::from(image.slice(0x419ec9, 1)?[0]);
        let tick = word(0x419f20)?.try_into()?;
        ensure!(
            image.slice(0x419ed5, 3)? == [0x6a, 3, 0xbf]
                && image.slice(0x419f02, 3)? == [0x6a, 3, 0xbf]
                && word(0x419eef)? == u32::from(tick),
            "Fairy Circle voice callback changed"
        );
        (
            0x41a24d,
            tick,
            vec![
                (first, voice(word(0x419ed8)?)?),
                (tick, voice(word(0x419f05)?)?),
            ],
        )
    };
    let pattern = PatternSpell {
        cutin: Some(PatternCutin {
            tick,
            duration: 64,
            hold_ticks: 61,
            voices,
            reveal: None,
            deferred_notice: None,
            enemy_portrait: None,
            enemy_speaker: None,
        }),
        contacts: vec![PatternContact::new(word(contact)?.try_into()?, 1, Some(0))],
        ..PatternSpell::new(PatternOrigin::SceneFixed { position: [0.; 3] })
    };
    Ok(SpellRecipe::FixedPattern(pattern))
}
