//! Added angel callbacks compile to ordinary scheduled contacts and a portrait.
use super::*;
use battle_scene::PatternAim;

pub(super) fn grand_cross(image: &pe::Image) -> Result<SpellRecipe> {
    // The initializer captures the selected target root; the callback retains
    // it for three different contact rows and launches no duplicate effect.
    let tick = |at| -> Result<u16> { Ok(u16::from(image.slice(at, 1)?[0])) };
    let recipe = PatternSpell {
        startup_deferred: false,
        contacts: [
            tick(0x419043)?,
            tick(0x4190c4)?,
            pe::word(image.slice(0x419135, 4)?, 0)?.try_into()?,
        ]
        .into_iter()
        .enumerate()
        .map(|(index, tick)| PatternContact::new(tick, 1 + index as u8, Some(index as u8)))
        .collect(),
        ..PatternSpell::new(PatternOrigin::SceneTargetRoot)
    };
    Ok(SpellRecipe::FixedPattern(recipe))
}

pub(in crate::battle_scenes::settings) fn holy_judgment(
    source: &Source,
    image: &pe::Image,
    points: &[[f32; 3]],
    voice: &Voice<'_>,
) -> Result<SpellRecipe> {
    let word = |at| pe::word(image.slice(at, 4)?, 0);
    ensure!(
        word(word(0x8e9b08 + 296 * 4)?)? == 0x41e9b0
            && word(0x41ea08)? == 0x41eb90
            && image.slice(0x41ed6e, 4)? == [0x66, 0x83, 0x7e, 0x36]
            && image.slice(0x41ed75, 3)? == [0x6a, 3, 0xbf]
            && image.slice(0x41edae, 3)? == [0x8d, 0x41, 70]
            && image.slice(0x41eddc, 4)? == [0x66, 0x39, 0x56, 0x36]
            && image.slice(0x41ee04, 6)? == [0xc7, 0x83, 0x94, 0x3a, 1, 0]
            && image.slice(0x41ee7c, 4)? == [0x66, 0x39, 0x4e, 0x36]
            && image.slice(0x41ee86, 5)? == [0xe8, 0xa5, 0xfa, 0xff, 0xff]
            && image.slice(0x41eedf, 2)? == [0x6a, 90]
            && word(0x41e95a)? == 0x8ea6bc,
        "Holy Judgment scene callback changed"
    );
    // The arte's ordinary name stays concealed until the scene reveals it.
    let bank = source.text()?;
    let index = word(word(0x8ea6bc + source.language.slot() * 4)?)?;
    let mut title = bank.menu(index, encoding_rs::WINDOWS_1252)?;
    // Only this French line stores the final é as the broken pair A1 A6.
    if source.language == crate::Language::French && title == "Jugement sacr¡¦" {
        title = "Jugement sacré".into();
    }
    let tick = u16::from(image.slice(0x41ed72, 1)?[0]);
    let cutin = PatternCutin {
        tick,
        duration: 104,
        hold_ticks: 71,
        voices: vec![
            (tick, voice(word(0x41ed78)?)?),
            (word(0x41edd8)?.try_into()?, voice(word(0x41ee0a)?)?),
        ],
        reveal: Some((
            word(0x41ee78)?.try_into()?,
            title,
            image.byte(0x41eee0)?.into(),
        )),
        deferred_notice: None,
        enemy_portrait: None,
        enemy_speaker: None,
    };
    judgment(image, points, Some(cutin))
}

pub(super) fn divine_judgment(
    image: &pe::Image,
    points: &[[f32; 3]],
    voice: &Voice<'_>,
) -> Result<SpellRecipe> {
    for (at, expected) in [
        (0x40f93c, &[0x74, 0x1a, 0xb9, 235, 0, 0, 0][..]),
        (0x40f94a, &[0x74, 0x0c][..]),
        (0x40f950, &[0x8b, 0x8a, 0x98, 1, 0, 0][..]),
        (0x40f95c, &[0x8b, 0x89, 0x94, 1, 0, 0][..]),
        (0x40fcce, &[0x66, 0x83, 0x7b, 0x36][..]),
        (0x40fce3, &[0x68][..]),
        (
            0x40fce8,
            &[
                0x51, 0xe8, 0x52, 0xfa, 0xff, 0xff, 0x50, 0xe8, 0x1c, 0xd7, 3, 0,
            ][..],
        ),
        (0x40fda7, &[0x66, 0x83, 0x7b, 0x36, 2][..]),
        (0x40fcfd, &[0x66, 0x83, 0x7b, 0x36][..]),
        (0x40fd1b, &[0x6a, 3, 0xbf][..]),
        (0x40fd30, &[0x66, 0x83, 0x7b, 0x36, 0x3e][..]),
        (0x40fd40, &[0xb8, 235, 0, 0, 0][..]),
        (0x40fd4e, &[0x6a, 3, 0xbf][..]),
        (0x40ffc2, &[0xba, 0xce, 0, 0, 0][..]),
        (0x41004a, &[0xb8, 0x0e, 1, 0, 0][..]),
        (0x40fe5f, &[0x81, 0xe1, 7, 0, 0, 0x80][..]),
    ] {
        ensure!(
            image.slice(at, expected.len())? == expected,
            "Divine Judgment callback changed at {at:#x}"
        );
    }
    ensure!(
        points.len() == 16 && pe::word(image.slice(0x40fd0e, 4)?, 0)? == 235,
        "Divine Judgment beam point count or second speaker changed"
    );
    let mut contacts = vec![PatternContact::new(2, 1, Some(0))];
    contacts.extend(
        points
            .iter()
            .enumerate()
            .map(|(index, &point)| PatternContact {
                offset: point,
                effect_members: vec![2],
                aim: PatternAim::Captured,
                ..PatternContact::new(70 + index as u16 * 8, 2, Some(1))
            }),
    );
    contacts.extend([
        PatternContact::new(206, 3, Some(2)),
        PatternContact::new(270, 4, Some(3)),
    ]);
    let tick = u16::from(image.slice(0x40fd34, 1)?[0]);
    let recipe = PatternSpell {
        contacts,
        cutin: Some(PatternCutin {
            tick,
            duration: 52,
            hold_ticks: 49,
            voices: vec![
                (tick, voice(pe::word(image.slice(0x40fd51, 4)?, 0)?)?),
                (
                    u16::from(image.slice(0x40fd01, 1)?[0]),
                    voice(pe::word(image.slice(0x40fd1e, 4)?, 0)?)?,
                ),
            ],
            reveal: None,
            // The ordinary row is blank. name_caption resolves this callback's
            // localized title for the catalogue, shared by both sides.
            deferred_notice: Some((
                u16::from(image.slice(0x40fcd2, 1)?[0]),
                pe::word(image.slice(0x40fce4, 4)?, 0)?.try_into()?,
            )),
            enemy_portrait: Some(battle_scene::EnemyPortrait::Alternate {
                except: crate::monsters::enemy_key(pe::half(image.slice(0x40f93f, 2)?, 0)?)?,
            }),
            // The party-only voice test explicitly admits the enemy Zelos.
            enemy_speaker: Some(crate::monsters::enemy_key(pe::half(
                image.slice(0x40fd41, 2)?,
                0,
            )?)?),
        }),
        ..PatternSpell::new(PatternOrigin::SceneGround { toward_caster: 0. })
    };
    Ok(SpellRecipe::FixedPattern(recipe))
}

/// Judgment and Holy Judgment share a rotating beam array, but open at
/// different times and use different local artwork.
pub(super) fn judgment(
    image: &pe::Image,
    points: &[[f32; 3]],
    cutin: Option<PatternCutin>,
) -> Result<SpellRecipe> {
    use battle_scene::{PatternEffect, PatternPlacement};
    let short = |at| -> Result<u16> { Ok(pe::word(image.slice(at, 4)?, 0)?.try_into()?) };
    let byte = |at| image.byte(at).map(u16::from);
    let holy = cutin.is_some();
    let (first, end, step, beam) = if holy {
        (
            short(0x41ef47)?,
            short(0x41ef55)?,
            short(0x41ef6a)?,
            byte(0x41f032)?,
        )
    } else {
        (
            byte(0x41857c)?,
            short(0x418584)?,
            short(0x418597)?,
            byte(0x41865d)?,
        )
    };
    let mut pattern = PatternSpell::new(PatternOrigin::SceneFixed { position: [0.; 3] });
    pattern.heading_offset = image.double_as_float(0x8829a8)?;
    pattern.cutin = cutin;
    pattern.hide_primary_weapons = holy;
    if holy {
        pattern.startup_member = 0;
        for (tick, member) in [
            (short(0x41edd8)?, byte(0x41ee52)?),
            (short(0x41ee78)?, byte(0x41ef1d)?),
        ] {
            pattern.effects.push(PatternEffect {
                tick: Some(tick),
                member,
                placement: PatternPlacement::CasterGround,
                heading_offset: None,
                deferred: true,
            });
        }
    } else {
        pattern.startup_member = byte(0x41835b)?;
        pattern.startup_deferred = false;
    }
    let ticks = (first..end).step_by(step.into());
    ensure!(
        ticks.len() == points.len(),
        "Judgment beam array does not match callback"
    );
    for (tick, &offset) in ticks.zip(points) {
        pattern.contacts.push(PatternContact {
            offset,
            effect_members: vec![beam],
            ..PatternContact::new(tick, 1, Some(0))
        });
    }
    Ok(SpellRecipe::FixedPattern(pattern))
}

pub(super) fn read(image: &pe::Image, init: u32) -> Result<Option<PatternSpell>> {
    let word = |at| pe::word(image.slice(at, 4)?, 0);
    let byte = |at| image.byte(at).map(u16::from);
    let scalar = |at| image.float(word(at)?);
    let pattern = match init {
        // Angel Feathers builds three velocity vectors on the callback stack.
        0x417da0 => {
            let mut pattern = PatternSpell::new(PatternOrigin::SceneCasterCenter);
            pattern.startup_member = byte(0x417e32)?;
            let down = scalar(0x417ec1)?;
            let forward = scalar(0x417ed0)?;
            let right = scalar(0x417eeb)?;
            let velocities = [
                [scalar(0x417eb2)?, down, forward],
                [scalar(0x417ee0)?, right, forward],
                [right, down, forward],
            ];
            let ticks = byte(0x417f02)?..byte(0x417f0c)?;
            let period = usize::from(image.byte(0x417f1b)?) + 1;
            for (tick, velocity) in ticks.step_by(period).zip(velocities) {
                pattern.contacts.push(PatternContact {
                    aim: PatternAim::CasterAbove {
                        center_height_scale: 2.,
                        height_offset: image.double_as_float(word(0x417f4f)?)?,
                    },
                    velocity: Some(velocity),
                    ..PatternContact::new(tick, 1, None)
                });
            }
            pattern
        }
        // Corrine and Heart share a single returning projectile and model.
        0x41a910 => {
            let mut pattern = PatternSpell::new(PatternOrigin::SceneAboveTarget);
            pattern.startup_member = byte(0x41a9a7)?;
            pattern.resident_banks = true;
            pattern.contacts.push(PatternContact {
                departure_animation: Some(resonance_content::battle_effect::ModelAnimation {
                    model: 0,
                    clip: 0,
                    frame: 0.,
                    rate: 0.5,
                    repeat: true,
                    blend_ticks: 4,
                }),
                ..PatternContact::new(byte(0x41aa10)?, 1, None)
            });
            pattern
        }
        _ => return Ok(None),
    };
    Ok(Some(pattern))
}
