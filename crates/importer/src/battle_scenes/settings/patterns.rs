//! Fixed strike schedules carried by the Steam spell callbacks.
use super::*;
use battle_scene::{PatternContact, PatternCutin, PatternOrigin, PatternSpell, SpellRecipe};
mod angel;
mod elemental;
mod lances;
mod pulses;
mod tetraspell;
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
    if matches!(id, 263 | 279) {
        return raine_finisher(image, id, voice).map(Some);
    }
    if id == 269 {
        return angel::judgment(image, points, None).map(Some);
    }
    let init = image.word(crate::techniques::spell_handler(image, id)?)?;
    for read in [pulses::read, elemental::read, lances::read, angel::read] {
        if let Some(pattern) = read(image, init)? {
            return Ok(Some(SpellRecipe::FixedPattern(pattern)));
        }
    }
    let (points, first, limit, mask, heading, member, origin) = match id {
        // Ray centers its pattern one unit from the target toward the caster.
        252 => (
            points::ray(0),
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
            points::meteors(false),
            0x413911,
            0x413919,
            0x41392e,
            0x883008,
            3,
            PatternOrigin::SceneFixed { position: [0.; 3] },
        ),
        _ => return Ok(None),
    };
    let first = u16::from(image.byte(first)?);
    let limit: u16 = image.word(limit)?.try_into()?;
    let period: u16 = ((image.word(mask)? & 0x7fff_ffff) + 1).try_into()?;
    ensure!(
        period > 0
            && limit > first
            && usize::from((limit - first).div_ceil(period)) == points.len(),
        "Steam spell {id} schedule exceeds its point array"
    );
    let pattern = PatternSpell {
        heading_offset: f64::from_le_bytes(image.slice(heading, 8)?.try_into()?) as f32,
        contacts: points
            .iter()
            .enumerate()
            .map(|(index, &point)| {
                Ok(PatternContact {
                    aim: battle_scene::PatternAim::Captured,
                    effect_members: vec![member],
                    offset: points::ground(image, point)?,
                    ..PatternContact::new(first + period * index as u16, 1, Some(0))
                })
            })
            .collect::<Result<_>>()?,
        ..PatternSpell::new(origin)
    };
    Ok(Some(SpellRecipe::FixedPattern(pattern)))
}

fn sacred_light(image: &pe::Image) -> Result<()> {
    let descriptor = image.word(0x8e9b08 + 263 * 4)?;
    ensure!(
        image.word(descriptor)? == 0x4175e0,
        "Steam Sacred Light initializer changed"
    );
    image.verify(
        "Steam Sacred Light callback",
        &[
            (0x417625, &[0xb8]),
            (0x41766a, &[0x6a, 1]),
            (0x4177a0, &[0xc7, 0x43, 0x14, 0x20, 0x78, 0x41, 0]),
            (0x417829, &[0x8b, 0x41, 0x18, 0x8b, 0x50, 0x0c]),
            (0x417854, &[0x66, 0x83, 0x79, 0x36, 122]),
            (0x417868, &[0x6a, 3, 0xbf]),
            (0x4178c5, &[0xba]),
            (0x4178ca, &[0x66, 0x39, 0x51, 0x36]),
            (0x4178d3, &[0xd9, 0x86, 0xac, 0x38, 1, 0]),
            (0x41791a, &[0x05, 0x90, 1, 0, 0]),
        ],
    )?;
    Ok(())
}

fn raine_finisher(image: &pe::Image, id: u16, voice: &Voice<'_>) -> Result<SpellRecipe> {
    let (contact, tick, voices) = if id == 263 {
        sacred_light(image)?;
        let tick = u16::from(image.byte(0x417858)?);
        (0x4178c6, tick, vec![(tick, voice(image.word(0x41786b)?)?)])
    } else {
        // Fairy Circle speaks once before the second line and portrait coincide.
        let first = u16::from(image.byte(0x419ec9)?);
        let tick = image.word(0x419f20)?.try_into()?;
        ensure!(
            image.slice(0x419ed5, 3)? == [0x6a, 3, 0xbf]
                && image.slice(0x419f02, 3)? == [0x6a, 3, 0xbf]
                && image.word(0x419eef)? == u32::from(tick),
            "Fairy Circle voice callback changed"
        );
        (
            0x41a24d,
            tick,
            vec![
                (first, voice(image.word(0x419ed8)?)?),
                (tick, voice(image.word(0x419f05)?)?),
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
        contacts: vec![PatternContact::new(
            image.word(contact)?.try_into()?,
            1,
            Some(0),
        )],
        ..PatternSpell::new(PatternOrigin::SceneFixed { position: [0.; 3] })
    };
    Ok(SpellRecipe::FixedPattern(pattern))
}
