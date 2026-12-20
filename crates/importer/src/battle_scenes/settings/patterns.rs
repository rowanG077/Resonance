//! Fixed strike schedules carried by the Steam spell callbacks.
use super::*;
use angel::{divine_judgment, grand_cross};
use battle_scene::{
    PatternAim, PatternContact, PatternCutin, PatternEffect, PatternOrigin, PatternPlacement,
    PatternPolicy, PatternSpell, SpellRecipe,
};
use resonance_content::Required;

const GROUND: PatternOrigin = PatternOrigin::SceneGround { toward_caster: 1. };
const CENTER: PatternOrigin = PatternOrigin::SceneFixed { position: [0.; 3] };

/// The callbacks add byte displacements to the projectile and hit tables.
/// Zero means the base pointer is left alone, selecting row zero.
impl PeImage {
    fn projectile_row(&self, at: u32) -> Result<u8> {
        Ok((self.word(at)? / 400).try_into()?)
    }

    /// A comparison and its two optional address operands form one launch.
    fn pulses(&self, base: u32, sequence: &[[u32; 3]]) -> Result<Vec<PatternContact>> {
        let at = |offset| if offset == 0 { 0 } else { base + offset };
        read_rows(sequence, |&[timer, projectile, hit]| {
            self.strike(self.small(base + timer)?, at(projectile), at(hit))
        })
    }

    fn strike(&self, tick: u16, projectile: u32, hit: u32) -> Result<PatternContact> {
        let row = if projectile == 0 {
            0
        } else {
            self.projectile_row(projectile)?
        };
        let variant = if hit == 0 { 0 } else { self.byte(hit)? / 28 };
        Ok(PatternContact::new(tick, row, Some(variant)))
    }
}

fn effect(tick: u16, member: u16, placement: PatternPlacement) -> PatternEffect {
    PatternEffect {
        tick: Some(tick),
        member,
        placement,
        heading_offset: None,
        deferred: true,
    }
}

fn portrait(
    tick: u16,
    duration: u16,
    hold_ticks: u16,
    voices: Vec<(u16, resonance_content::sound::Key)>,
) -> PatternCutin {
    PatternCutin {
        tick,
        duration,
        hold_ticks,
        voices,
        reveal: None,
        deferred_notice: None,
        enemy_portrait: None,
        enemy_speaker: None,
    }
}

mod angel;
mod elemental;
mod lances;
mod pulses;
mod tetraspell;
pub(super) use angel::holy_judgment;

pub(super) fn read(
    image: &PeImage,
    Spell { id, init, .. }: Spell,
    points: &[[f32; 3]],
    voice: &Voice<'_>,
) -> Result<Option<SpellRecipe>> {
    match id {
        280 | 297 | 298 => return tetraspell::read(image, voice).map(Some),
        271 => return grand_cross(image).map(Some),
        281 => return divine_judgment(image, points, voice).map(Some),
        263 | 279 => return raine_finisher(image, id, voice).map(Some),
        269 => return angel::judgment(image, points, None).map(Some),
        _ => {}
    }
    if let Some(pattern) = elemental::read(image, init)? {
        return Ok(Some(SpellRecipe::FixedPattern(pattern)));
    }
    let (points, first, heading, member, origin) = match id {
        // Ray centers its pattern one unit from the target toward the caster.
        252 => (points::ray(0), 0x415d7e, 0x8829a8, 2, GROUND),
        // Meteor Storm centers its pattern on the world origin.
        // Steam creates fourteen meteors at sixteen-tick intervals.
        233 => (points::meteors(false), 0x413911, 0x883008, 3, CENTER),
        _ => return Ok(None),
    };
    // These callbacks share the same limit and period comparison layout.
    let [limit, mask] = [first + 8, first + 0x1d];
    let first = image.small(first)?;
    let limit: u16 = image.narrow(limit)?;
    let period: u16 = ((image.word(mask)? & 0x7fff_ffff) + 1).try_into()?;
    (period > 0 && limit > first && usize::from((limit - first).div_ceil(period)) == points.len())
        .require_with(|| format!("Steam spell {id} schedule exceeds its point array"))?;
    let pattern = PatternSpell {
        heading_offset: image.double_as_float(heading)?,
        contacts: read_rows(points.iter().enumerate(), |(index, &point)| {
            Ok(PatternContact {
                aim: battle_scene::PatternAim::Captured,
                effect_members: vec![member],
                offset: points::ground(image, point)?,
                ..PatternContact::new(first + period * index as u16, 1, Some(0))
            })
        })?,
        ..PatternSpell::new(origin)
    };
    Ok(Some(SpellRecipe::FixedPattern(pattern)))
}

fn sacred_light(image: &PeImage) -> Result<()> {
    native! { pe image;
        descriptor: u32 @ 0x8e9b08 + 263 * 4 =>
            image.word(descriptor)? == 0x4175e0, "Steam Sacred Light initializer changed";
    }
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

fn raine_finisher(image: &PeImage, id: u16, voice: &Voice<'_>) -> Result<SpellRecipe> {
    let (contact, tick, voices) = if id == 263 {
        sacred_light(image)?;
        let tick = image.small(0x417858)?;
        (0x4178c6, tick, vec![(tick, voice(image.word(0x41786b)?)?)])
    } else {
        // Fairy Circle speaks once before the second line and portrait coincide.
        let first = image.small(0x419ec9)?;
        let tick = image.narrow(0x419f20)?;
        (image.matches(0x419ed5, &[0x6a, 3, 0xbf])?
            && image.matches(0x419f02, &[0x6a, 3, 0xbf])?
            && image.word(0x419eef)? == u32::from(tick))
        .require("Fairy Circle voice callback changed")?;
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
        cutin: Some(portrait(tick, 64, 61, voices)),
        contacts: vec![PatternContact::new(image.narrow(contact)?, 1, Some(0))],
        ..PatternSpell::new(CENTER)
    };
    Ok(SpellRecipe::FixedPattern(pattern))
}
