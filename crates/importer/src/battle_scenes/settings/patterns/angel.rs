//! Added angel callbacks compile to ordinary scheduled contacts and a portrait.
use super::*;

pub(super) fn grand_cross(image: &PeImage) -> Result<SpellRecipe> {
    // The initializer captures the selected target root; the callback retains
    // it for three different contact rows and launches no duplicate effect.
    let recipe = PatternSpell {
        startup_deferred: false,
        contacts: [
            image.small(0x419043)?,
            image.small(0x4190c4)?,
            image.narrow(0x419135)?,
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
    Spell {
        entry: handler,
        init,
        ..
    }: Spell,
    points: &[[f32; 3]],
    voice: &Voice<'_>,
) -> Result<SpellRecipe> {
    let image = source.executable.as_ref();
    ensure!(
        init == 0x41e9b0
            && image.word(0x41ea08)? == 0x41eb90
            && image.slice(0x41ed6e, 4)? == [0x66, 0x83, 0x7e, 0x36]
            && image.slice(0x41ed75, 3)? == [0x6a, 3, 0xbf]
            && image.slice(0x41edae, 3)? == [0x8d, 0x41, 70]
            && image.slice(0x41eddc, 4)? == [0x66, 0x39, 0x56, 0x36]
            && image.slice(0x41ee04, 6)? == [0xc7, 0x83, 0x94, 0x3a, 1, 0]
            && image.slice(0x41ee7c, 4)? == [0x66, 0x39, 0x4e, 0x36]
            && image.slice(0x41ee86, 5)? == [0xe8, 0xa5, 0xfa, 0xff, 0xff]
            && image.slice(0x41eedf, 2)? == [0x6a, 90]
            && image.word(0x41e95a)? == 0x8ea6bc
            && handler == 0x8ea6bc + 24,
        "Holy Judgment scene callback changed"
    );
    let tick = image.small(0x41ed72)?;
    let cutin = PatternCutin {
        tick,
        duration: 104,
        hold_ticks: 71,
        voices: vec![
            (tick, voice(image.word(0x41ed78)?)?),
            (image.narrow(0x41edd8)?, voice(image.word(0x41ee0a)?)?),
        ],
        reveal: Some((
            image.narrow(0x41ee78)?,
            title(source, handler)?,
            image.byte(0x41eee0)?.into(),
        )),
        deferred_notice: None,
        enemy_portrait: None,
        enemy_speaker: None,
    };
    judgment(image, points, Some(cutin))
}

pub(super) fn divine_judgment(
    image: &PeImage,
    points: &[[f32; 3]],
    voice: &Voice<'_>,
) -> Result<SpellRecipe> {
    image.verify(
        "Divine Judgment callback",
        &[
            (0x40f93c, &[0x74, 0x1a, 0xb9, 235, 0, 0, 0]),
            (0x40f94a, &[0x74, 0x0c]),
            (0x40f950, &[0x8b, 0x8a, 0x98, 1, 0, 0]),
            (0x40f95c, &[0x8b, 0x89, 0x94, 1, 0, 0]),
            (0x40fcce, &[0x66, 0x83, 0x7b, 0x36]),
            (0x40fce3, &[0x68]),
            (
                0x40fce8,
                &[
                    0x51, 0xe8, 0x52, 0xfa, 0xff, 0xff, 0x50, 0xe8, 0x1c, 0xd7, 3, 0,
                ],
            ),
            (0x40fda7, &[0x66, 0x83, 0x7b, 0x36, 2]),
            (0x40fcfd, &[0x66, 0x83, 0x7b, 0x36]),
            (0x40fd1b, &[0x6a, 3, 0xbf]),
            (0x40fd30, &[0x66, 0x83, 0x7b, 0x36, 0x3e]),
            (0x40fd40, &[0xb8, 235, 0, 0, 0]),
            (0x40fd4e, &[0x6a, 3, 0xbf]),
            (0x40ffc2, &[0xba, 0xce, 0, 0, 0]),
            (0x41004a, &[0xb8, 0x0e, 1, 0, 0]),
            (0x40fe5f, &[0x81, 0xe1, 7, 0, 0, 0x80]),
        ],
    )?;
    ensure!(
        points.len() == 16 && image.word(0x40fd0e)? == 235,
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
    let tick = image.small(0x40fd34)?;
    let recipe = PatternSpell {
        contacts,
        cutin: Some(PatternCutin {
            tick,
            duration: 52,
            hold_ticks: 49,
            voices: vec![
                (tick, voice(image.word(0x40fd51)?)?),
                (image.small(0x40fd01)?, voice(image.word(0x40fd1e)?)?),
            ],
            reveal: None,
            // The ordinary row is blank. name_caption resolves this callback's
            // localized title for the catalogue, shared by both sides.
            deferred_notice: Some((image.small(0x40fcd2)?, image.narrow(0x40fce4)?)),
            enemy_portrait: Some(battle_scene::EnemyPortrait::Alternate {
                except: crate::monsters::enemy_key(image.half(0x40f93f)?)?,
            }),
            // The party-only voice test explicitly admits the enemy Zelos.
            enemy_speaker: Some(crate::monsters::enemy_key(half(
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
    image: &PeImage,
    points: &[[f32; 3]],
    cutin: Option<PatternCutin>,
) -> Result<SpellRecipe> {
    let holy = cutin.is_some();
    let (first, end, step, beam) = if holy {
        (
            image.narrow(0x41ef47)?,
            image.narrow(0x41ef55)?,
            image.narrow(0x41ef6a)?,
            image.small(0x41f032)?,
        )
    } else {
        (
            image.small(0x41857c)?,
            image.narrow(0x418584)?,
            image.narrow(0x418597)?,
            image.small(0x41865d)?,
        )
    };
    let mut pattern = PatternSpell::new(CENTER);
    pattern.heading_offset = image.double_as_float(0x8829a8)?;
    pattern.cutin = cutin;
    pattern.hide_primary_weapons = holy;
    if holy {
        pattern.startup_member = 0;
        for (tick, member) in [
            (image.narrow(0x41edd8)?, image.small(0x41ee52)?),
            (image.narrow(0x41ee78)?, image.small(0x41ef1d)?),
        ] {
            pattern
                .effects
                .push(effect(tick, member, PatternPlacement::CasterGround));
        }
    } else {
        pattern.startup_member = image.small(0x41835b)?;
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

pub(super) fn read(image: &PeImage, init: u32) -> Result<Option<PatternSpell>> {
    let pattern = match init {
        // Angel Feathers builds three velocity vectors on the callback stack.
        0x417da0 => {
            let mut pattern = PatternSpell::new(PatternOrigin::SceneCasterCenter);
            pattern.startup_member = image.small(0x417e32)?;
            let down = image.load_float(0x417ec1)?;
            let forward = image.load_float(0x417ed0)?;
            let right = image.load_float(0x417eeb)?;
            let velocities = [
                [image.load_float(0x417eb2)?, down, forward],
                [image.load_float(0x417ee0)?, right, forward],
                [right, down, forward],
            ];
            let ticks = image.small(0x417f02)?..image.small(0x417f0c)?;
            let period = usize::from(image.byte(0x417f1b)?) + 1;
            for (tick, velocity) in ticks.step_by(period).zip(velocities) {
                pattern.contacts.push(PatternContact {
                    aim: PatternAim::CasterAbove {
                        center_height_scale: 2.,
                        height_offset: image.load_double(0x417f4f)?,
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
            pattern.startup_member = image.small(0x41a9a7)?;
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
                ..PatternContact::new(image.small(0x41aa10)?, 1, None)
            });
            pattern
        }
        _ => return Ok(None),
    };
    Ok(Some(pattern))
}
