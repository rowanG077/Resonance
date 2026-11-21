use super::*;
use points::strike_points;

mod angel_support;
mod paths;
mod patterns;
mod points;
mod recovery;
mod summons;
pub(crate) use points::unison as unison_points;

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
        _ => bail!("missing scene caption for spell {id}"),
    };
    let handler = crate::techniques::spell_handler(&source.executable, id)?;
    *caption = title(source, handler)?;
    Ok(())
}

/// Directory entry and its initialization callback, resolved once per spell.
#[derive(Clone, Copy)]
struct Spell {
    id: u16,
    entry: u32,
    init: u32,
}

impl PeImage {
    // Timers and member selectors use both byte and wide immediates.
    fn small(&self, at: u32) -> Result<u16> {
        self.byte(at).map(u16::from)
    }
    fn narrow(&self, at: u32) -> Result<u16> {
        Ok(self.word(at)?.try_into()?)
    }
}

/// Stored spells specify the stage tint as RGBA and the minimum camera
/// bounds as two floats, elevation first and distance second.
fn spell_style(image: &PeImage, id: u16, rules: &mut Definition) -> Result<Spell> {
    let entry = crate::techniques::spell_handler(image, id)?;
    let init = image.word(entry)?;
    let code = image.slice(init, 100)?;
    let call = code
        .windows(5)
        .enumerate()
        .position(|(offset, op)| {
            op[0] == 0xe8
                && word(op, 1).ok() == Some(0x4282b0u32.wrapping_sub(init + offset as u32 + 5))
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
        image.float(word(load, 2)?)
    };
    // Read the active duration from the last value because spells with
    // two tints also specify a scene selector before the duration.
    let timer = args
        .windows(5)
        .rfind(|op| op[0] == 0xb8 && op[3..] == [0, 0])
        .context("missing Steam spell lifetime")?;
    rules.duration = half(timer, 1)?;
    rules.stage_color = Some(color[4..7].try_into()?);
    rules.camera = Some(battle_scene::CameraBounds {
        minimum_elevation: value()?,
        minimum_distance: value()?,
    });
    angel_support::bind(image, init, rules)?;
    recovery::bind(image, init, rules)?;
    Ok(Spell { id, entry, init })
}

/// Caster armor and party reservations use separate calls and timers.
fn protection(image: &PeImage, id: u16, rules: &mut Definition) -> Result<()> {
    use battle_scene::CasterProtection::{Armor, Transition};
    rules.caster_protection = match id {
        267 => Some(Armor(image.word(0x417e81)?.try_into()?)),
        268 => Some(Armor(image.word(0x418153)?.try_into()?)),
        270 => Some(Transition(image.word(0x418891)?.try_into()?)),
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
            && matches!(image.byte(caster)?, 0xb9 | 0xba)
            && image.word(caster + 8)? == 0x29c
            && image.slice(party, 1)? == [0x68]
            && image.slice(party + 7, 1)? == [0xe8]
            && image.word(party + 8)? == 0x463310 - (party + 12)
            && matches!(image.byte(release)?, 0xb8..=0xba),
        "spell scene {id} reservation changed"
    );
    rules.caster_protection = Some(Transition(image.word(caster + 1)?.try_into()?));
    rules.spell_reservation = Some(battle_scene::SpellReservation {
        party_protection: image.word(party + 1)?.try_into()?,
        release_at: image.word(release + 1)?.try_into()?,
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
    if !(symphonia_constants::FIRST_SPELL_ACTION..300).contains(&id) {
        rules.effect_paths = paths::read(image, id, rules.duration)?;
        return Ok(());
    }
    let voice = |id| audio(crate::battle_voices::sound(id)?.context("silent scene voice")?);
    let spell = spell_style(image, id, rules)?;
    protection(image, id, rules)?;
    if id == 271 {
        ensure!(
            spell.init == 0x418f60 && image.word(0x41901e)? == 0x419030,
            "Grand Cross handlers changed"
        );
        image.verify(
            "Grand Cross callback",
            &[
                (0x418f8b, &[0xb8, 0xe6, 0, 0, 0]),
                (0x41903f, &[0x66, 0x83, 0x7f, 0x36, 0x0a]),
                (0x419099, &[0x8d, 0x81, 0x90, 0x01, 0, 0]),
                (0x4190c0, &[0x66, 0x83, 0x7f, 0x36, 0x5a]),
                (0x41910a, &[0x8d, 0x81, 0x20, 0x03, 0, 0]),
                (0x41911f, &[0x83, 0xc1, 0x1c]),
                (0x419134, &[0xba, 0x82, 0, 0, 0]),
                (0x419183, &[0x8d, 0x81, 0xb0, 0x04, 0, 0]),
                (0x419198, &[0x83, 0xc1, 0x38]),
            ],
        )?;
    }
    if id == 281 {
        image.verify(
            "Divine Judgment consumer",
            &[
                (0x425c8e, &[0xb8, 0x19, 0x01, 0, 0]),
                (0x40f805, &[0xb8, 0x72, 0x01, 0, 0]),
                (0x40fe3e, &[0x66, 0x83, 0xf8, 0x46]),
                (0x40fe48, &[0xb9, 0xc6, 0, 0, 0]),
            ],
        )?;
    }
    if id == 279 {
        image.verify(
            "Fairy Circle consumer",
            &[
                (0x425b6d, &[0xba, 0x17, 0x01, 0, 0]),
                (0x419ac5, &[0xb8, 0x68, 0x01, 0, 0]),
                (0x41a248, &[0x8b, 0x44, 0x24, 0x18]),
                (0x41a24c, &[0xb9, 0xbe, 0, 0, 0]),
            ],
        )?;
    }
    match id {
        284..=293 => summons::bind(source, spell, rules, &voice, audio)?,
        296 => {
            rules.spell_recipe = Some(patterns::holy_judgment(
                source,
                spell,
                &strike_points(image, id)?,
                &voice,
            )?)
        }
        _ if rules.spell_recipe.is_none() => {
            rules.spell_recipe = patterns::read(image, spell, &strike_points(image, id)?, &voice)?;
        }
        _ => {}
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
