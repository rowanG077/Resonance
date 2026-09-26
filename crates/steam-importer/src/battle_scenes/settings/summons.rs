//! Expand the summon callbacks into editable scene-local effects and contacts.
//! Tick zero initializes the scene. The first active callback has age zero.
use super::*;
use resonance_content::{
    battle_scene::{
        SpellRecipe, SummonBlessing, SummonEmission, SummonHeading, SummonOrigin, SummonPoint,
        SummonSpell, SummonStrike,
    },
    battle_voice::Sound,
    sound::Key,
};

pub(super) fn bind(
    source: &Source,
    image: &pe::Image,
    id: u16,
    rules: &mut Definition,
    voice: &Voice<'_>,
    audio: &dyn Fn(Sound) -> Result<Key>,
) -> Result<()> {
    if !(284..=293).contains(&id) {
        return Ok(());
    }
    let word = |at| pe::word(image.slice(at, 4)?, 0);
    let short = |at| -> Result<u16> { Ok(word(at)?.try_into()?) };
    let byte = |at| -> Result<u16> { Ok(image.byte(at)?.into()) };
    let tick = |at| -> Result<u16> { Ok(byte(at)? + 1) };
    // LEA operands are displacements into the scene's 400-byte projectile records.
    let row = |at| -> Result<u16> { Ok(short(at)? / 400) };
    let cue = |at| {
        audio(Sound::Cue(crate::audio_effects::id(
            crate::audio_effects::selector(image, at)?,
        )?))
    };
    let entry = word(0x8e9b08 + 4 * u32::from(id))?;
    let init = word(entry)?;
    let index = word(word(entry - 24 + source.language.slot() * 4)?)?;
    let title = source.text()?.menu(index, encoding_rs::WINDOWS_1252)?;

    let direction = |at| -> Result<_> {
        Ok(SummonOrigin::TargetDirection {
            height: 0.,
            distance: image.double_as_float(word(at)?)?,
        })
    };
    // The shared initializer (0x42805d) nudges ground targets by the unit
    // direction to the caster if 0x4680f0 can normalize the separation.
    let direction_threshold = image.float(word(0x468175)?)?;
    let ground = |height| SummonOrigin::TargetGround {
        height,
        nudge: 1.,
        direction_threshold,
    };
    let arrival = SummonPoint::Arrival([0.; 3]);
    let world = SummonPoint::World;
    let captured = SummonHeading::Captured(0.);
    let caster = SummonHeading::Caster;
    let mut effects = Vec::new();
    let mut contacts = Vec::new();
    let mut voices = Vec::new();
    let mut sounds = Vec::new();
    let mut announce = |when, line| -> Result<()> {
        voices.push((tick(when)?, voice(word(line)?)?));
        Ok(())
    };
    let mut effect = |tick, at, point, heading| -> Result<()> {
        effects.push(SummonEmission {
            tick,
            member: byte(at)?,
            point,
            heading,
        });
        Ok(())
    };
    // After projectile creation some callbacks advance the hit pointer
    // by a multiple of the scene's 28-byte hit record.
    let mut contact = |tick, at, advance: Option<u32>, point, heading| -> Result<()> {
        contacts.push(SummonStrike {
            tick,
            projectile: row(at)?,
            hit_variant: advance
                .map(|address| image.byte(address).map(|offset| offset / 28))
                .transpose()?,
            point,
            heading,
        });
        Ok(())
    };
    // The last three addresses are the camera's distance load, focus duration
    // and first age comparison in the party blessing loop.
    let (origin, blessing, distance, focus, first) = match init {
        // Efreet
        0x41ad20 => {
            effect(0, 0x41ae25, world, captured)?;
            effect(0, 0x41ae76, arrival, captured)?;
            announce(0x41afa9, 0x41afcb)?;
            contact(tick(0x41b0fb)?, 0x41b14e, None, arrival, caster)?;
            (
                direction(0x41adb1)?,
                SummonBlessing::Attack(image.byte(0x41b07e)?),
                0x41af02,
                0x41af4e,
                0x41afe2,
            )
        }
        // Undine
        0x41b210 => {
            effect(0, 0x41b296, world, captured)?;
            announce(0x41b3cc, 0x41b43d)?;
            let z = image.float(0x882d98)?;
            let waves = [
                [0., 0., image.float(0x882efc)?],
                [image.float(0x88396c)?, 0., z],
                [image.float(0x7a36d4)?, 0., z],
                [0.; 3],
            ];
            for (i, offset) in (0u16..).zip(waves) {
                let point = SummonPoint::Arrival(offset);
                effect(
                    tick(0x41b5e7)? + i * short(0x41b602)?,
                    0x41b6e5,
                    point,
                    caster,
                )?;
                contact(
                    tick(0x41b70d)? + i * short(0x41b728)?,
                    0x41b81f,
                    None,
                    point,
                    caster,
                )?;
            }
            (
                ground(0.),
                SummonBlessing::Heal {
                    percent: image.byte(0x41b54c)?,
                    effect: byte(0x41b52e)?,
                },
                0x41b31b,
                0x41b366,
                0x41b450,
            )
        }
        // Sylph
        0x41b920 => {
            effect(0, 0x41ba25, world, captured)?;
            effect(0, 0x41ba76, arrival, captured)?;
            announce(0x41bba2, 0x41bbc7)?;
            announce(0x41bbd4, 0x41bbe9)?;
            announce(0x41bbf6, 0x41bc0b)?;
            contact(tick(0x41bd3e)?, 0x41bd8a, None, arrival, captured)?;
            let period = usize::from(image.byte(0x41bddf)?) + 1;
            for age in (short(0x41bdb9)?..short(0x41bdc7)?).step_by(period) {
                contact(age + 1, 0x41be32, Some(0x41be48), arrival, captured)?;
            }
            contact(tick(0x41be60)?, 0x41beb0, Some(0x41bec6), arrival, captured)?;
            (
                direction(0x41b9b1)?,
                SummonBlessing::Speed,
                0x41bb02,
                0x41bb4e,
                0x41bc1e,
            )
        }
        // Gnome
        0x41bf70 => {
            effect(0, 0x41bff7, world, captured)?;
            effect(0, 0x41c049, arrival, captured)?;
            announce(0x41c172, 0x41c197)?;
            contact(tick(0x41c2d0)?, 0x41c319, None, arrival, caster)?;
            contact(tick(0x41c34d)?, 0x41c393, Some(0x41c3ad), arrival, caster)?;
            (
                ground(0.),
                SummonBlessing::Defense(image.byte(0x41c245)?),
                0x41c0d5,
                0x41c115,
                0x41c1aa,
            )
        }
        // Celsius
        0x41c460 => {
            effect(0, 0x41c4df, arrival, captured)?;
            announce(0x41c5fc, 0x41c619)?;
            let ice = cue(0x41c778)?;
            let period = usize::from(image.byte(0x41c763)?) + 1;
            for age in (short(0x41c74c)?..short(0x41c756)?).step_by(period) {
                sounds.push((age + 1, ice.clone()));
            }
            // Celsius rotates a second group half a lane after the first.
            let step = image.double_as_float(0x882e90)?;
            let offset = image.double_as_float(0x883008)?;
            for (start, visual, hits) in [
                (
                    offset,
                    (0x41c786, 0x41c7dd),
                    [
                        (0x41c88c, 0x41c8f8, None),
                        (0x41c935, 0x41c9a1, Some(0x41c9b7)),
                    ],
                ),
                (
                    offset * 2.,
                    (0x41c804, 0x41c85f),
                    [
                        (0x41c9e1, 0x41ca55, None),
                        (0x41ca92, 0x41cb06, Some(0x41cb1c)),
                    ],
                ),
            ] {
                let lanes = (0..image.byte(0x41c800)?)
                    .map(|i| SummonHeading::Captured(start + f32::from(i) * step));
                for heading in lanes.clone() {
                    effect(tick(visual.0)?, visual.1, arrival, heading)?;
                }
                for (when, projectile, advance) in hits {
                    for heading in lanes.clone() {
                        contact(tick(when)?, projectile, advance, arrival, heading)?;
                    }
                }
            }
            (
                SummonOrigin::World,
                SummonBlessing::Accuracy(image.byte(0x41c6c8)?),
                0x41c56b,
                0x41c5b7,
                0x41c62c,
            )
        }
        // Volt
        0x41cbe0 => {
            effect(0, 0x41cc6a, arrival, captured)?;
            effect(0, 0x41ccbc, world, captured)?;
            contact(tick(0x41cf33)?, 0x41cf83, None, arrival, caster)?;
            (
                ground(image.float(word(0x41cc31)?)?),
                SummonBlessing::PhysicalProtection,
                0x41cd49,
                0x41cd89,
                0x41ce00,
            )
        }
        // Luna and Maxwell rotate the same way, but only Maxwell keeps
        // the rotated heading for the contact as well as the artwork.
        0x41d050 | 0x41dc20 => {
            let angle = image.double_as_float(0x8829a8)?;
            let heading = SummonHeading::Captured(angle);
            let (sin, cos) = angle.to_radians().sin_cos();
            let mut pattern = |initial, start, period, visual, projectile, facing| -> Result<()> {
                effect(0, initial, world, heading)?;
                for (i, [x, y, z]) in (0u16..).zip(strike_points(image, id)?) {
                    let at = start + i * period;
                    let point = SummonPoint::Arrival([cos * x + sin * z, y, -sin * x + cos * z]);
                    effect(at, visual, point, heading)?;
                    contact(at, projectile, None, point, facing)?;
                }
                Ok(())
            };
            if init == 0x41d050 {
                announce(0x41d391, 0x41d3a6)?;
                pattern(
                    0x41d0dd,
                    tick(0x41d4e9)?,
                    short(0x41d510)?,
                    0x41d5f8,
                    0x41d659,
                    caster,
                )?;
                (
                    SummonOrigin::World,
                    SummonBlessing::Magic(image.byte(0x41d45c)?),
                    0x41d169,
                    0x41d1b6,
                    0x41d3b9,
                )
            } else {
                announce(0x41ddd8, 0x41defd)?;
                pattern(
                    0x41dcad,
                    tick(0x41e049)?,
                    byte(0x41e072)? + 1,
                    0x41e168,
                    0x41e1c3,
                    heading,
                )?;
                (
                    SummonOrigin::World,
                    SummonBlessing::Magic(image.byte(0x41dfbc)?),
                    0x41dd39,
                    0x41dd86,
                    0x41df10,
                )
            }
        }
        // Shadow
        0x41d720 => {
            effect(0, 0x41d822, arrival, captured)?;
            effect(0, 0x41d875, world, captured)?;
            announce(0x41d9a9, 0x41d9cb)?;
            contact(tick(0x41db08)?, 0x41db56, None, arrival, caster)?;
            (
                direction(0x41d7b1)?,
                SummonBlessing::MagicalProtection,
                0x41d902,
                0x41d94e,
                0x41d9e2,
            )
        }
        // Origin
        0x41e280 => {
            effect(0, 0x41e382, arrival, captured)?;
            effect(0, 0x41e3d5, world, captured)?;
            announce(0x41e509, 0x41e52b)?;
            contact(tick(0x41e675)?, 0x41e6c3, None, arrival, caster)?;
            (
                direction(0x41e311)?,
                SummonBlessing::AttackDefense {
                    attack: image.byte(0x41e5e2)?,
                    defense: image.byte(0x41e5f8)?,
                },
                0x41e462,
                0x41e4ae,
                0x41e542,
            )
        }
        _ => anyhow::bail!("unknown summon initializer {init:#x}"),
    };
    // Birth and trail references use the active scene bank for summons.
    for row in &mut rules.projectiles {
        row.projectile.bindings.birth_effect.bank = 6;
        row.projectile.bindings.trail_effect.bank = 6;
    }
    rules.spell_recipe = Some(SpellRecipe::Summon(SummonSpell {
        title,
        origin,
        effects,
        contacts,
        voices,
        sounds,
        blessing,
        entry_effect: byte(0x479890)?,
        entry_sound: cue(0x426de4)?,
        focus_distance: image.float(word(distance)?)?,
        focus_ticks: short(focus)?,
        focus_world: origin == SummonOrigin::World || init == 0x41b210,
        blessing_ticks: [tick(first)?, tick(first + 10)?],
        blessing_radius: image.float(0x8831d4)?,
        blessing_flash: image
            .slice(if init == 0x41b210 { 0x41b59d } else { 0x41b0bb }, 3)?
            .try_into()?,
    }));
    Ok(())
}
