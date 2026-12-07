//! Expand the summon callbacks into editable scene-local effects and contacts.
//! Tick zero initializes the scene. The first active callback has age zero.
use super::*;
use resonance_content::{
    battle_conditions::MAGIC_ATTACK_UP_PERCENT,
    battle_scene::{
        SpellRecipe, SummonBlessing, SummonEmission, SummonHeading, SummonOrigin, SummonPoint,
        SummonSpell, SummonStrike,
    },
    battle_voice::Sound,
    sound::Key,
};

pub(super) fn bind(
    source: &Source,
    Spell { id, entry, init }: Spell,
    rules: &mut Definition,
    voice: &Voice<'_>,
    audio: &dyn Fn(Sound) -> Result<Key>,
) -> Result<()> {
    use SummonBlessing::*;
    let image = source.executable.as_ref();
    let cue = |at| {
        audio(Sound::Cue(crate::audio_effects::id(
            crate::audio_effects::selector(image, at)?,
        )?))
    };

    let direction = |at| -> Result<_> {
        Ok(SummonOrigin::TargetDirection {
            height: 0.,
            distance: image.load_double(at)?,
        })
    };
    // Move the ground target one unit toward the caster when the two
    // points are far enough apart to determine a direction.
    let direction_threshold = image.load_float(0x468175)?;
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
        voices.push((image.pulse(when)?, voice(image.word(line)?)?));
        Ok(())
    };
    let interval = |start, stop, mask| -> Result<_> {
        let step = usize::from(image.pulse(mask)?);
        Ok((image.narrow(start)?..image.narrow(stop)?).step_by(step))
    };
    let mut effect = |tick, at, point, heading| -> Result<()> {
        effects.push(SummonEmission {
            tick,
            member: image.small(at)?,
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
            // Each projectile occupies 400 bytes in the scene's projectile table.
            projectile: image.narrow(at)? / 400,
            hit_variant: advance
                .map(|address| image.byte(address).map(|offset| offset / 28))
                .transpose()?,
            point,
            heading,
        });
        Ok(())
    };
    // Each callback returns the camera distance load, focus duration
    // and first age comparison in its party blessing loop.
    let (origin, blessing, [distance, focus, first]) = match init {
        // Efreet
        0x41ad20 => {
            effect(0, 0x41ae25, world, captured)?;
            effect(0, 0x41ae76, arrival, captured)?;
            announce(0x41afa9, 0x41afcb)?;
            contact(image.pulse(0x41b0fb)?, 0x41b14e, None, arrival, caster)?;
            (
                direction(0x41adb1)?,
                Attack(image.byte(0x41b07e)?),
                [0x41af02, 0x41af4e, 0x41afe2],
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
                let wave = |start, period| -> Result<u16> {
                    Ok(image.pulse(start)? + i * image.narrow(period)?)
                };
                effect(wave(0x41b5e7, 0x41b602)?, 0x41b6e5, point, caster)?;
                contact(wave(0x41b70d, 0x41b728)?, 0x41b81f, None, point, caster)?;
            }
            (
                ground(0.),
                Heal {
                    percent: image.byte(0x41b54c)?,
                    effect: image.small(0x41b52e)?,
                },
                [0x41b31b, 0x41b366, 0x41b450],
            )
        }
        // Sylph
        0x41b920 => {
            effect(0, 0x41ba25, world, captured)?;
            effect(0, 0x41ba76, arrival, captured)?;
            announce(0x41bba2, 0x41bbc7)?;
            announce(0x41bbd4, 0x41bbe9)?;
            announce(0x41bbf6, 0x41bc0b)?;
            contact(image.pulse(0x41bd3e)?, 0x41bd8a, None, arrival, captured)?;
            for age in interval(0x41bdb9, 0x41bdc7, 0x41bddf)? {
                contact(age + 1, 0x41be32, Some(0x41be48), arrival, captured)?;
            }
            contact(
                image.pulse(0x41be60)?,
                0x41beb0,
                Some(0x41bec6),
                arrival,
                captured,
            )?;
            (direction(0x41b9b1)?, Speed, [0x41bb02, 0x41bb4e, 0x41bc1e])
        }
        // Gnome
        0x41bf70 => {
            effect(0, 0x41bff7, world, captured)?;
            effect(0, 0x41c049, arrival, captured)?;
            announce(0x41c172, 0x41c197)?;
            contact(image.pulse(0x41c2d0)?, 0x41c319, None, arrival, caster)?;
            contact(
                image.pulse(0x41c34d)?,
                0x41c393,
                Some(0x41c3ad),
                arrival,
                caster,
            )?;
            (
                ground(0.),
                Defense(image.byte(0x41c245)?),
                [0x41c0d5, 0x41c115, 0x41c1aa],
            )
        }
        // Celsius
        0x41c460 => {
            effect(0, 0x41c4df, arrival, captured)?;
            announce(0x41c5fc, 0x41c619)?;
            let ice = cue(0x41c778)?;
            for age in interval(0x41c74c, 0x41c756, 0x41c763)? {
                sounds.push((age + 1, ice.clone()));
            }
            // Celsius rotates a second group half a lane after the first.
            let step = image.double_as_float(0x882e90)?;
            let offset = image.double_as_float(0x883008)?;
            // Each lane group supplies a visual, an opening hit, and a
            // second hit with a variant selector immediately after the spawn.
            for (start, [visual, effect_at, opening, first, followup, second]) in [
                (
                    offset,
                    [0x41c786, 0x41c7dd, 0x41c88c, 0x41c8f8, 0x41c935, 0x41c9a1],
                ),
                (
                    offset * 2.,
                    [0x41c804, 0x41c85f, 0x41c9e1, 0x41ca55, 0x41ca92, 0x41cb06],
                ),
            ] {
                let lanes = (0..image.byte(0x41c800)?)
                    .map(|i| SummonHeading::Captured(start + f32::from(i) * step));
                for heading in lanes.clone() {
                    effect(image.pulse(visual)?, effect_at, arrival, heading)?;
                }
                for (when, projectile, advance) in [
                    (opening, first, None),
                    (followup, second, Some(second + 0x16)),
                ] {
                    for heading in lanes.clone() {
                        contact(image.pulse(when)?, projectile, advance, arrival, heading)?;
                    }
                }
            }
            (
                SummonOrigin::World,
                Accuracy(image.byte(0x41c6c8)?),
                [0x41c56b, 0x41c5b7, 0x41c62c],
            )
        }
        // Volt
        0x41cbe0 => {
            effect(0, 0x41cc6a, arrival, captured)?;
            effect(0, 0x41ccbc, world, captured)?;
            contact(image.pulse(0x41cf33)?, 0x41cf83, None, arrival, caster)?;
            (
                ground(image.load_float(0x41cc31)?),
                PhysicalProtection,
                [0x41cd49, 0x41cd89, 0x41ce00],
            )
        }
        // Luna and Maxwell rotate the same way, but only Maxwell keeps
        // the rotated heading for the contact as well as the artwork.
        0x41d050 | 0x41dc20 => {
            let angle = image.double_as_float(0x8829a8)?;
            let heading = SummonHeading::Captured(angle);
            let (sin, cos) = angle.to_radians().sin_cos();
            let luna = init == 0x41d050;
            let (start, period, visual, projectile, first) = if luna {
                announce(0x41d391, 0x41d3a6)?;
                (
                    image.pulse(0x41d4e9)?,
                    image.narrow(0x41d510)?,
                    0x41d5f8,
                    0x41d659,
                    0x41d3b9,
                )
            } else {
                announce(0x41ddd8, 0x41defd)?;
                (
                    image.pulse(0x41e049)?,
                    image.pulse(0x41e072)?,
                    0x41e168,
                    0x41e1c3,
                    0x41df10,
                )
            };
            let facing = if luna { caster } else { heading };
            let camera = [init + 0x119, init + 0x166, first];
            effect(0, init + 0x8d, world, heading)?;
            for (i, [x, y, z]) in (0u16..).zip(strike_points(image, id)?) {
                let at = start + i * period;
                let point = SummonPoint::Arrival([cos * x + sin * z, y, -sin * x + cos * z]);
                effect(at, visual, point, heading)?;
                contact(at, projectile, None, point, facing)?;
            }
            (SummonOrigin::World, Magic(MAGIC_ATTACK_UP_PERCENT), camera)
        }
        // Shadow and Origin share arrival, announcement and contact timing.
        0x41d720 | 0x41e280 => {
            let shadow = init == 0x41d720;
            let [when, line, attack, projectile, first] = if shadow {
                [0x41d9a9, 0x41d9cb, 0x41db08, 0x41db56, 0x41d9e2]
            } else {
                [0x41e509, 0x41e52b, 0x41e675, 0x41e6c3, 0x41e542]
            };
            effect(0, init + 0x102, arrival, captured)?;
            effect(0, init + 0x155, world, captured)?;
            announce(when, line)?;
            contact(image.pulse(attack)?, projectile, None, arrival, caster)?;
            let origin = direction(init + 0x91)?;
            let blessing = if shadow {
                MagicalProtection
            } else {
                AttackDefense {
                    attack: image.byte(0x41e5e2)?,
                    defense: image.byte(0x41e5f8)?,
                }
            };
            (origin, blessing, [init + 0x1e2, init + 0x22e, first])
        }
        _ => bail!("unknown summon initializer {init:#x}"),
    };
    // Birth and trail references use the active scene bank for summons.
    for row in &mut rules.projectiles {
        row.projectile.bindings.birth_effect.bank = 6;
        row.projectile.bindings.trail_effect.bank = 6;
    }
    rules.spell_recipe = Some(SpellRecipe::Summon(SummonSpell {
        title: title(source, entry)?,
        origin,
        effects,
        contacts,
        voices,
        sounds,
        blessing,
        entry_effect: image.small(0x479890)?,
        entry_sound: cue(0x426de4)?,
        focus_distance: image.load_float(distance)?,
        focus_ticks: image.narrow(focus)?,
        focus_world: origin == SummonOrigin::World || init == 0x41b210,
        blessing_ticks: [image.pulse(first)?, image.pulse(first + 10)?],
        blessing_radius: image.float(0x8831d4)?,
        blessing_flash: *image.bytes::<3>(if init == 0x41b210 { 0x41b59d } else { 0x41b0bb })?,
    }));
    Ok(())
}
