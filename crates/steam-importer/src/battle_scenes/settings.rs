use super::*;

mod angel_support;
mod paths;
mod patterns;
mod recovery;
mod summons;
pub(super) mod unison_points;

fn title(source: &Source, handler: u32) -> Result<String> {
    let title = source.menu()?.handler_caption(handler, 0)?;
    // Holy Judgment's French title stores the final é as the broken pair A1 A6.
    if source.language == crate::Language::French && title == "Jugement sacr¡¦" {
        return Ok("Jugement sacré".into());
    }
    Ok(title)
}

/// The English scene already owns the complete recovery and contact schedules.
pub(super) fn localize_caption(source: &Source, id: u16, rules: &mut Definition) -> Result<()> {
    use battle_scene::SpellRecipe;
    let caption = match (id, &mut rules.spell_recipe) {
        (284..=293, Some(SpellRecipe::Summon(summon))) => &mut summon.title,
        (296, Some(SpellRecipe::FixedPattern(pattern))) => {
            let (_, text, _) = pattern
                .cutin
                .as_mut()
                .and_then(|cutin| cutin.reveal.as_mut())
                .context("missing Holy Judgment reveal")?;
            text
        }
        _ => anyhow::bail!("missing scene caption for spell {id}"),
    };
    let handler = crate::techniques::spell_handler(&source.executable, id)?;
    *caption = title(source, handler)?;
    Ok(())
}

/// Stored spells specify the stage tint as RGBA and the minimum camera
/// bounds as two floats, elevation first and distance second.
fn spell_style(image: &pe::Image, id: u16, rules: &mut Definition) -> Result<()> {
    let word = |at| pe::word(image.slice(at, 4)?, 0);
    let init = word(crate::techniques::spell_handler(image, id)?)?;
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
    // Read the active duration from the last value because spells with
    // two tints also specify a scene selector before the duration.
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
    id: u16,
    rules: &mut Definition,
    audio: &Audio<'_>,
) -> Result<()> {
    let image = source.executable.as_ref();
    let voice = |id| audio(crate::battle_voices::sound(id)?.context("silent scene voice")?);
    if (symphonia_constants::FIRST_SPELL_ACTION..300).contains(&id) {
        spell_style(image, id, rules)?;
        protection(image, id, rules)?;
    }
    if id == 271 {
        let entry = crate::techniques::spell_handler(image, id)?;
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
    // Divine Judgment uses sixteen vectors in Z/Y/X order.
    // The pattern rotates and advances every eight ticks.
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
    // Judgment and Holy Judgment share seventeen strike points.
    // Both advance one point every six updates. A zero entry
    // sets that coordinate to zero without a lookup.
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
    // Maxwell and Meteor Storm each use fourteen strike points.
    // The coordinates differ along several axes, so each spell
    // needs its own pattern.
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
fn installed_spell_translations_only_change_captions() -> Result<()> {
    let english = crate::tests::english_source()?;
    let french = english.localized(crate::Language::French);
    for (id, path, caption) in [
        (285, "/spell_recipe/title", "-Ondine-"),
        (296, "/spell_recipe/cutin/reveal/1", "Jugement sacré"),
    ] {
        let mut scene: Definition = serde_json::from_value(serde_json::json!({"duration": 0}))?;
        bind(english, id, &mut scene, &|_| {
            resonance_content::sound::Key::new("audio/sounds/test")
        })?;
        if id == 296 {
            assert_eq!(scene.recovery.len(), 1);
        }
        let base = serde_json::to_value(&scene)?;
        localize_caption(&french, id, &mut scene)?;
        assert_eq!(
            resonance_content::localization::difference(&base, &serde_json::to_value(&scene)?),
            BTreeMap::from([(path.into(), caption.into())])
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_STEAM with the installed spell tables"]
fn steam_spell_durations_distinguish_slot_occupancy_and_stat_persistence() -> Result<()> {
    use battle_scene::RecoveryBenefit;
    use resonance_content::{
        action::Release,
        battle_conditions::Condition::{AttackUp, DefenseUp},
        battle_projectile::SupportBenefit,
    };
    use symphonia_constants::{
        BattleSequenceId::{AcidRain, Acuteness, FieldBarrier, Keenness, Permaguard, TimeStop},
        ResidentSpellId::{self, AquaEdge, FireBall, Icicle, Lightning, StoneBlast, WindBlade},
        SupportSpellId::{self, Barrier, Charge, FirstAid, PurgatorySeal, Sharpness},
    };
    let source = crate::tests::english_source()?;
    let image = source.executable.as_ref();
    let spells = crate::battle_projectiles::spells(source)?;
    let resident = |id: ResidentSpellId| match &spells[&id.raw()] {
        Release::Resident { spell } => spell,
        _ => panic!("expected resident spell for {id}"),
    };
    assert_eq!(resident(FireBall).duration, 91);
    assert_eq!(resident(AquaEdge).duration, 151);
    for (id, projectile, launches) in [
        (AquaEdge, 8, &[2, 2, 2][..]),
        (FireBall, 3, &[4, 12, 20]),
        (WindBlade, 1, &[12, 22, 32]),
        (StoneBlast, 1, &[32, 38, 44]),
        (Lightning, 4, &[22]),
        (Icicle, 1, &[4, 28]),
    ] {
        let spell = resident(id);
        spell.validate()?;
        assert!(spell.contacts.iter().all(|c| c.projectile == projectile));
        let ticks: Vec<_> = spell.contacts.iter().map(|c| c.tick + 1).collect();
        assert_eq!(ticks, launches, "{id}");
    }
    let icicle = resident(Icicle);
    assert_eq!(icicle.contacts[1].hit_variant, Some(1));
    assert!(icicle.hits[0].prevents_defeat && !icicle.hits[1].prevents_defeat);
    let support = |id: SupportSpellId| match &spells[&id.raw()] {
        Release::Support { spell } => spell,
        _ => panic!("expected support spell for {id}"),
    };
    for (id, ticks) in [(FirstAid, 91), (Charge, 161), (PurgatorySeal, 1)] {
        assert_eq!(support(id).duration, ticks, "{id}");
    }
    for id in [Sharpness, Barrier] {
        assert!(matches!(
            support(id).benefit,
            SupportBenefit::Recovery(RecoveryBenefit::Stat {
                percent: 10,
                duration: Some(1800),
                ..
            })
        ));
    }
    let benefit = |id| -> Result<_> {
        let mut scene: Definition = serde_json::from_value(serde_json::json!({"duration": 0}))?;
        spell_style(image, id, &mut scene)?;
        let [recovery] = scene.recovery.as_slice() else {
            anyhow::bail!("expected a single schedule for {id}");
        };
        let [benefit] = recovery.benefits.as_slice() else {
            anyhow::bail!("expected a single effect for {id}");
        };
        Ok(*benefit)
    };
    for (id, condition, percent, duration) in [
        (Keenness, AttackUp, 15, None),
        (Permaguard, DefenseUp, 15, None),
        (Acuteness, AttackUp, 10, Some(1800)),
        (FieldBarrier, DefenseUp, 10, Some(1800)),
    ] {
        assert_eq!(
            benefit(id.raw())?,
            RecoveryBenefit::Stat {
                condition,
                percent,
                duration
            },
            "{id}"
        );
    }
    assert!(matches!(
        benefit(AcidRain.raw())?,
        RecoveryBenefit::DefenseDown { duration: None, .. }
    ));
    let mut scene: Definition = serde_json::from_value(serde_json::json!({"duration": 0}))?;
    spell_style(image, 279, &mut scene)?; // Fairy Circle
    assert!(scene.recovery[0].benefits.contains(&RecoveryBenefit::Stat {
        condition: resonance_content::battle_conditions::Condition::MagicAttackUp,
        percent: 20,
        duration: Some(1800),
    }));
    scene.recovery.clear();
    spell_style(image, TimeStop.raw(), &mut scene)?;
    let [stop] = scene.recovery.as_slice() else {
        anyhow::bail!("expected a single Time Stop pulse")
    };
    assert_eq!(stop.ticks, [283]);
    assert_eq!(stop.duration, 1);
    assert_eq!(stop.targets, battle_scene::RecoveryTargets::LivingOpponents);
    assert_eq!(stop.benefits, [RecoveryBenefit::Stop { duration: 300 }]);
    assert_eq!(stop.startup_member, Some(1));
    Ok(())
}
