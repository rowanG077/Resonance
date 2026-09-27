use super::*;

mod angel_support;
mod paths;
mod patterns;
mod recovery;
mod summons;
pub(super) mod unison_points;

/// Stored spell initializers pass an RGBA literal and two float loads to
/// 0x4282b0, in elevation then distance order.
fn spell_style(image: &pe::Image, id: u16, rules: &mut Definition) -> Result<()> {
    let word = |at| pe::word(image.slice(at, 4)?, 0);
    let init = word(word(0x8e9b08 + u32::from(id) * 4)?)?;
    let code = image.slice(init, 100)?;
    let call = code
        .windows(5)
        .enumerate()
        .position(|(offset, op)| {
            op[0] == 0xe8
                && pe::word(op, 1).ok() == Some(0x4282b0u32.wrapping_sub(init + offset as u32 + 5))
        })
        .context("missing spell scene initializer call")?;
    let args = &code[..call];
    // Photon and Holy Lance each share an initializer with a dark variant.
    // Dark Sphere and Bloody Lance select its second color literal.
    let color = args
        .windows(8)
        .filter(|op| op[..3] == [0xc7, 0x44, 0x24] && op[7] == 0xff)
        .nth(usize::from(matches!(id, 278 | 283)))
        .context("missing spell stage tint")?;
    let mut loads = args.windows(6).filter(|op| op[..2] == [0xd9, 0x05]);
    let mut value = || -> Result<f32> {
        let load = loads.next().context("missing spell camera bound")?;
        Ok(f32::from_bits(word(pe::word(load, 2)?)?))
    };
    // 0x4282b0 receives the active duration in EAX. The variants sharing a
    // tint branch load a scene selector first, then the duration.
    let timer = args
        .windows(5)
        .rfind(|op| op[0] == 0xb8 && op[3..] == [0, 0])
        .context("missing Steam spell lifetime")?;
    rules.duration = pe::half(timer, 1)?;
    rules.stage_color = Some(color[4..7].try_into()?);
    rules.camera = Some(battle_scene::CameraBounds {
        minimum_elevation: value()?,
        minimum_distance: value()?,
    });
    angel_support::bind(image, init, rules)?;
    recovery::bind(image, init, rules)
}

/// Caster armor and party reservations use separate calls and timers.
fn protection(image: &pe::Image, id: u16, rules: &mut Definition) -> Result<()> {
    use battle_scene::CasterProtection::{Armor, Transition};
    let word = |at| pe::word(image.slice(at, 4)?, 0);
    rules.caster_protection = match id {
        267 => Some(Armor(word(0x417e81)?.try_into()?)),
        268 => Some(Armor(word(0x418153)?.try_into()?)),
        270 => Some(Transition(word(0x418891)?.try_into()?)),
        _ => None,
    };
    let (caster, party, release) = match id {
        263 => (0x4176f9, 0x417801, 0x417831),
        279 => (0x419b99, 0x419d8e, 0x419de6),
        280 | 297 | 298 => (0x41a429, 0x41a531, 0x41a564),
        281 => (0x40f987, 0x40fa3a, 0x40fc53),
        296 => (0x41ea6c, 0x41eb71, 0x41ed4a),
        _ => return Ok(()),
    };
    ensure!(
        image.slice(caster - 14, 4)? == [0x24, 0xfc, 0x0c, 0x0c]
            && matches!(image.slice(caster, 1)?[0], 0xb9 | 0xba)
            && word(caster + 8)? == 0x29c
            && image.slice(party, 1)? == [0x68]
            && image.slice(party + 7, 1)? == [0xe8]
            && word(party + 8)? == 0x463310 - (party + 12)
            && matches!(image.slice(release, 1)?[0], 0xb8..=0xba),
        "spell scene {id} reservation changed"
    );
    rules.caster_protection = Some(Transition(word(caster + 1)?.try_into()?));
    rules.spell_reservation = Some(battle_scene::SpellReservation {
        party_protection: word(party + 1)?.try_into()?,
        release_at: word(release + 1)?.try_into()?,
    });
    Ok(())
}

pub(super) fn bind(
    source: &Source,
    image: &pe::Image,
    id: u16,
    rules: &mut Definition,
    audio: &Audio<'_>,
) -> Result<()> {
    let voice = |id| audio(crate::battle_voices::sound(id)?.context("silent scene voice")?);
    if (symphonia_constants::FIRST_SPELL_ACTION..300).contains(&id) {
        spell_style(image, id, rules)?;
        protection(image, id, rules)?;
    }
    if id == 271 {
        let entry = pe::word(image.slice(0x8e9b08 + 271 * 4, 4)?, 0)?;
        ensure!(
            pe::word(image.slice(entry, 4)?, 0)? == 0x418f60
                && pe::word(image.slice(0x41901e, 4)?, 0)? == 0x419030,
            "Grand Cross handlers changed"
        );
        for (address, bytes) in [
            (0x418f8b, &[0xb8, 0xe6, 0, 0, 0][..]),
            (0x41903f, &[0x66, 0x83, 0x7f, 0x36, 0x0a]),
            (0x419099, &[0x8d, 0x81, 0x90, 0x01, 0, 0]),
            (0x4190c0, &[0x66, 0x83, 0x7f, 0x36, 0x5a]),
            (0x41910a, &[0x8d, 0x81, 0x20, 0x03, 0, 0]),
            (0x41911f, &[0x83, 0xc1, 0x1c]),
            (0x419134, &[0xba, 0x82, 0, 0, 0]),
            (0x419183, &[0x8d, 0x81, 0xb0, 0x04, 0, 0]),
            (0x419198, &[0x83, 0xc1, 0x38]),
        ] {
            ensure!(
                image.slice(address, bytes.len())? == bytes,
                "Grand Cross callback changed at {address:#x}"
            );
        }
    }
    if id == 281 {
        for (address, expected) in [
            (0x425c8e, &[0xb8, 0x19, 0x01, 0, 0][..]),
            (0x40f805, &[0xb8, 0x72, 0x01, 0, 0][..]),
            (0x40fe3e, &[0x66, 0x83, 0xf8, 0x46][..]),
            (0x40fe48, &[0xb9, 0xc6, 0, 0, 0][..]),
        ] {
            ensure!(
                image.slice(address, expected.len())? == expected,
                "Divine Judgment consumer changed at {address:#x}"
            );
        }
    }
    if id == 279 {
        for (address, expected) in [
            (0x425b6d, &[0xba, 0x17, 0x01, 0, 0][..]),
            (0x419ac5, &[0xb8, 0x68, 0x01, 0, 0][..]),
            (0x41a248, &[0x8b, 0x44, 0x24, 0x18][..]),
            (0x41a24c, &[0xb9, 0xbe, 0, 0, 0][..]),
        ] {
            ensure!(
                image.slice(address, expected.len())? == expected,
                "Fairy Circle consumer changed at {address:#x}"
            );
        }
    }
    summons::bind(source, image, id, rules, &voice, audio)?;
    if id == 296 {
        rules.spell_recipe = Some(patterns::holy_judgment(
            source,
            image,
            &strike_points(image, id)?,
            &voice,
        )?);
    } else if rules.spell_recipe.is_none()
        && (symphonia_constants::FIRST_SPELL_ACTION..300).contains(&id)
    {
        rules.spell_recipe = patterns::read(image, id, &strike_points(image, id)?, &voice)?;
    }
    if id == 222
        && let Some(battle_scene::SpellRecipe::FixedPattern(pattern)) = &mut rules.spell_recipe
    {
        pattern.contact_sound = Some((
            audio(symphonia_constants::BattleCue::FreezeLancer.into())?,
            image.byte(0x41212c)?,
        ));
    }
    rules.effect_paths = paths::read(image, id, rules.duration)?;
    Ok(())
}

fn strike_points(image: &pe::Image, id: u16) -> Result<Vec<[f32; 3]>> {
    // Callback 0x40fa50..0x40fcb3 initializes sixteen native Z/Y/X vectors;
    // 0x40fe3a..0x40ffbc rotates and advances them at eight-tick intervals.
    const DIVINE_JUDGMENT: [[u32; 3]; 16] = [
        [0, 0, 0x8830a0],
        [0, 0, 0x883178],
        [0x8830a0, 0, 0],
        [0x883178, 0, 0],
        [0x8ad124, 0, 0x8ad124],
        [0x8ad124, 0, 0x883130],
        [0x883130, 0, 0x8ad124],
        [0x883130, 0, 0x883130],
        [0, 0, 0x72f400],
        [0, 0, 0x883d48],
        [0x72f400, 0, 0],
        [0x883d48, 0, 0],
        [0x8ad124, 0, 0x8ad124],
        [0x8ad124, 0, 0x883130],
        [0x883130, 0, 0x8ad124],
        [0x883130, 0, 0x883130],
    ];
    // Judgment's 0x418390 and Holy Judgment's 0x41eb90 initialize the same
    // seventeen vectors on the stack. The consumers at 0x4185b7/0x41ef8a
    // advance once every six updates. Zero denotes an x87 fldz literal.
    const POINTS: [[u32; 3]; 17] = [
        [0, 0, 0x88396c],
        [0x8833f0, 0, 0x8833f0],
        [0x88396c, 0, 0x883f0c],
        [0x8833f0, 0, 0x883f24],
        [0, 0, 0x7a36d4],
        [0x883f24, 0, 0x883f24],
        [0x7a36d4, 0, 0],
        [0x883f24, 0, 0x8833f0],
        [0, 0, 0],
        [0, 0, 0x883f20],
        [0x883f1c, 0, 0x883f1c],
        [0x883f20, 0, 0x883f0c],
        [0x883f1c, 0, 0x88377c],
        [0, 0, 0x883f18],
        [0x88377c, 0, 0x88377c],
        [0x883f18, 0, 0],
        [0x88377c, 0, 0x883f1c],
    ];
    // Maxwell's callback at 0x41ddb0 initializes fourteen vectors at
    // 0x41ddca..0x41deef, then indexes them from 0x41e0a6. This is not the
    // Meteor Storm array: several axes differ even though both use 14 points.
    const MAXWELL: [[u32; 3]; 14] = [
        [0, 0, 0],
        [0x8838a4, 0, 0x7a36d4],
        [0x8834a0, 0, 0x88396c],
        [0, 0, 0x7a36d4],
        [0x7a36d4, 0, 0x8834a0],
        [0x8834a0, 0, 0x7a36d4],
        [0, 0, 0x88396c],
        [0x7a36d4, 0, 0x8838a4],
        [0x88396c, 0, 0x8834a0],
        [0x88396c, 0, 0x8838a4],
        [0x7a36d4, 0, 0],
        [0x88396c, 0, 0],
        [0x8838a4, 0, 0x88396c],
        [0, 0, 0],
    ];
    let points = match id {
        281 => DIVINE_JUDGMENT.as_slice(),
        269 | 290 | 296 => POINTS.as_slice(),
        292 => MAXWELL.as_slice(),
        _ => return Ok(Vec::new()),
    };
    let scalar = |address| -> Result<f32> {
        if address == 0 {
            Ok(0.)
        } else {
            Ok(f32::from_bits(pe::word(image.slice(address, 4)?, 0)?))
        }
    };
    points
        .iter()
        // Native vectors use forward/height/lateral order. The shared scene
        // strategy rotates X/height/Z, just like resident projectile offsets.
        .map(|&[z, y, x]| Ok([scalar(x)?, scalar(y)?, scalar(z)?]))
        .collect()
}

#[test]
#[ignore = "requires RESONANCE_TEST_STEAM with the installed spell tables"]
fn steam_spell_durations_distinguish_slot_occupancy_and_stat_persistence() -> Result<()> {
    use battle_scene::RecoveryBenefit;
    use resonance_content::{
        battle_conditions::Condition::{AttackUp, DefenseUp},
        battle_projectile::SupportBenefit,
    };
    use symphonia_constants::{
        BattleSequenceId::{AcidRain, Acuteness, FieldBarrier, Keenness, Permaguard},
        ResidentSpellId::{AquaEdge, FireBall},
        SupportSpellId::{Barrier, Charge, FirstAid, PurgatorySeal, Sharpness},
    };
    let source = crate::tests::english_source()?;
    let image = source.executable.as_ref();
    let spells = crate::battle_projectiles::read(image, &source.require("btlusual.pac")?)?;
    assert_eq!(spells.resident_spells[&FireBall.raw()].duration, 91);
    assert_eq!(spells.resident_spells[&AquaEdge.raw()].duration, 151);
    for (id, ticks) in [(FirstAid, 91), (Charge, 161), (PurgatorySeal, 1)] {
        assert_eq!(spells.support_spells[&id.raw()].duration, ticks, "{id}");
    }
    for id in [Sharpness, Barrier] {
        assert!(matches!(
            spells.support_spells[&id.raw()].benefit,
            SupportBenefit::Stat {
                percent: 10,
                duration: Some(1800),
                ..
            }
        ));
    }
    let benefit = |id| -> Result<_> {
        let mut scene: Definition = serde_json::from_value(serde_json::json!({"duration": 0}))?;
        spell_style(image, id, &mut scene)?;
        Ok(scene.recovery.context("missing spell benefit")?.benefit)
    };
    for (id, stat, amount, lifetime) in [
        (Keenness, AttackUp, 15, None),
        (Permaguard, DefenseUp, 15, None),
        (Acuteness, AttackUp, 10, Some(1800)),
        (FieldBarrier, DefenseUp, 10, Some(1800)),
    ] {
        let RecoveryBenefit::Stat {
            condition,
            percent,
            duration,
        } = benefit(id.raw())?
        else {
            anyhow::bail!("missing stat boost for {id}");
        };
        assert_eq!(
            (condition, percent, duration),
            (stat, amount, lifetime),
            "{id}"
        );
    }
    assert!(matches!(
        benefit(AcidRain.raw())?,
        RecoveryBenefit::DefenseDown { duration: None, .. }
    ));
    Ok(())
}
