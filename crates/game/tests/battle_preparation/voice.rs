use super::*;
use battle::{
    model::ModelSource,
    voice::{Resolver, Sound},
};
use resonance_content::{battle_profile, battle_voice, diagnostics::Diagnostics};

fn resolve(sound: Sound) -> Result<Option<Sound>> {
    Ok(Some(sound))
}

use crate::menu_fixture as source;
pub(super) use source::character;

pub(super) fn sound(id: u16) -> resonance_content::sound::Key {
    resonance_content::sound::Key::new(format!("audio/sounds/voice-test-{id}")).unwrap()
}
pub(super) fn selected(files: &Files, id: u16) -> Result<Sound> {
    Ok(Sound::Named(u32::try_from(
        files
            .catalogue::<resonance_content::sound::Definition>()?
            .resolve(&sound(id))?,
    )?))
}
pub(super) fn snapshot(paranoid: bool) -> Result<(Files, battle_profile::Table)> {
    snapshot_with(paranoid, |_| Ok(()))
}

pub(super) fn snapshot_with(
    paranoid: bool,
    edit: impl FnOnce(&std::path::Path) -> Result<()>,
) -> Result<(Files, battle_profile::Table)> {
    use resonance_content::{battle_rules, resources::Key};
    let (_root, library) = source::library_with(|root| {
        for id in [
            1, 2, 46, 50, 51, 54, 55, 56, 58, 59, 509, 510, 531, 532, 571, 572, 618,
        ] {
            let definition = if matches!(id, 1 | 2 | 50 | 51) {
                resonance_content::sound::Definition::Voice {
                    source: resonance_content::field_audio::speech::Source::Silence {
                        silence: resonance_content::field_audio::speech::Clock {
                            frames: 1,
                            sample_rate: 22050,
                            channels: 1,
                        },
                    },
                    sample_rate: None,
                }
            } else {
                resonance_content::sound::Definition::Effect {
                    file: format!("{}/recipe.jsonc", sound(id)),
                }
            };
            source::write(root, &sound(id).entry_path(), &definition)?;
        }
        let common = battle_rules::Party {
            technique_strategies: resonance_content::strategy::TechniqueStrategy::ALL
                .into_iter()
                .map(|choice| (choice, Default::default()))
                .collect(),
            target_strategies: resonance_battle::TargetPolicy::PARTY
                .into_iter()
                .map(|choice| (choice, choice))
                .collect(),
            companion_positioning: battle_profile::CompanionPositioning {
                idle_arrival_distance: 10.,
                formation_radius: 807.5,
                formation_occupancy_unit: 100.,
                approach_timeout_ticks: 300,
            },
            companion_normal_selection: battle_profile::CompanionNormalSelection {
                airborne_target_height: 100.,
            },
            entry: Default::default(),
            death_voice_pairs: vec![],
            affinity_voice: None,
            elemental_contact_sounds: [55, 56, 54, 58, 59, 54, 54, 54].map(sound).into(),
            weapon_contact_sounds: Default::default(),
            lethal_rescue_names: ["Angel Tear", "Revive", "Resurrect", "Ring", "Doll"]
                .map(str::to_owned)
                .into(),
        };
        source::write(root, battle_rules::PARTY, &common)?;
        for id in 1..=9 {
            let mut profile = profile::profile();
            let mut casting_voices = battle_profile::VoicePolicy::default();
            if id == 1 {
                profile.voices = Some(battle_voice::Voices {
                    critical: Some(sound(1)),
                    ..Default::default()
                });
                casting_voices.default = battle_profile::VoiceSequence {
                    chant: Some(sound(1)),
                    chant_ticks: 75,
                    self_chant: Some(sound(1)),
                    fallback: Some(sound(509)),
                    fallback_ticks: 60,
                    release: None,
                };
                casting_voices.techniques.insert(
                    source::arte(2),
                    battle_profile::VoiceSequence {
                        release: Some(sound(2)),
                        ..casting_voices.default.clone()
                    },
                );
            }
            let key =
                Key::<battle_rules::Character>::new(format!("battle/profiles/voice-test-{id}"))?;
            source::write(
                root,
                &key.entry_path(),
                &battle_rules::Character {
                    profile,
                    combat: Default::default(),
                    body_collider: battle_profile::StandingCollider {
                        radius: 30.,
                        height: 150.,
                    },
                    default_strategy: serde_json::from_value(
                        serde_json::json!({"target":"nearest", "techniques":"at-once", "position":"frontlines"}),
                    )?,
                    companion_tactics: Default::default(),
                    normal_attacks: resonance_content::battle_normal::document::Role::ALL
                        .into_iter()
                        .map(|role| {
                            (
                                role,
                                battle_rules::Normal {
                                    action: Key::new("battle/artes/test").unwrap(),
                                    continuation: Default::default(),
                                    buffer_aerial_input: false,
                                    reach: [0; 2],
                                    chain_retry_at: None,
                                },
                            )
                        })
                        .collect(),
                    special_guard: None,
                    chant_sequence: vec![],
                    finishers: vec![],
                    casting_voices,
                    contact_sound: sound(if matches!(id, 1 | 2 | 6 | 7 | 9) {
                        46
                    } else {
                        54
                    }),
                    overlimit_voice: None,
                    item_use_offset: [0.; 3],
                },
            )?;
            let path = character(id).entry_path();
            let mut owner: serde_json::Value =
                serde_json::from_slice(&std::fs::read(root.join(&path))?)?;
            owner["battle"] = serde_json::to_value(key)?;
            source::write(root, &path, &owner)?;
        }
        edit(root)
    })?;
    let files = Files::from_snapshot(
        library.metadata_snapshot()?,
        || false,
        Diagnostics::new(paranoid),
    )?;
    let table = resonance_content::battle_rules::party(&files)?;
    Ok((files, table))
}

#[test]
fn prepared_lines_use_supplied_profiles_and_spell_overrides_without_reloading() -> Result<()> {
    let (files, profiles) = snapshot(true)?;
    let resolver = Resolver::new(
        &files,
        &profiles,
        [(36, &profiles.member(&character(1))?.profile)],
    )?;
    for source in [ModelSource::Party(character(1)), ModelSource::Enemy(36)] {
        assert_eq!(
            resolver.absolute(source.clone(), Some(Sound::Cue(510)), resolve)?,
            resolve(Sound::Cue(510))?
        );
        assert_eq!(
            resolver.select(source.clone(), |v| v.critical.clone(), resolve)?,
            Some(selected(&files, 1)?)
        );
        assert_eq!(resolver.select(source, |v| v.guard.clone(), resolve)?, None);
    }
    let speaker = ModelSource::Party(character(1));
    let technique = source::arte(2);
    let mut rule = resonance_content::arte::Definition::default();
    rule.capabilities.target = resonance_battle::TechniqueTarget::Ally;
    rule.casting.fallback_when_idle = true;
    let lines = resolver.casting_lines(&speaker, &technique, &rule, None, resolve)?;
    assert_eq!(lines.chant, Some((selected(&files, 1)?, 75)));
    assert_eq!(lines.self_chant, None);
    assert_eq!(lines.fallback, Some((selected(&files, 509)?, 60)));
    assert_eq!(lines.release, Some(selected(&files, 2)?));
    let fallback = resolver.casting_lines(&speaker, &technique, &rule, lines.release, |sound| {
        assert_ne!(Some(sound), lines.release);
        Ok((sound == selected(&files, 509)?).then_some(sound))
    })?;
    assert_eq!(fallback.chant, lines.fallback);
    assert_eq!(fallback.fallback, None);
    assert_eq!(fallback.release, None);
    assert_eq!(resolver.absolute(speaker.clone(), None, resolve)?, None);
    assert_eq!(
        resolver.absolute(
            ModelSource::Party(character(2)),
            Some(Sound::Cue(510)),
            resolve
        )?,
        None
    );
    let default = resolver.casting_lines(&speaker, &source::arte(12), &rule, None, resolve)?;
    assert_eq!(default.release, None);
    for source in [ModelSource::Party(character(2)), ModelSource::Enemy(36)] {
        let silent = resolver.casting_lines(&source, &technique, &rule, None, |_| {
            panic!("actor has no casting voice sequence")
        })?;
        assert_eq!(silent.release, None);
    }
    assert!(
        resolver
            .absolute(ModelSource::Weapon(1), Some(Sound::Cue(510)), |_| {
                panic!("invalid actors must fail before sound loading")
            })
            .is_err()
    );
    Ok(())
}

#[test]
fn selected_voice_failures_follow_diagnostics_and_leave_other_lines_available() -> Result<()> {
    for paranoid in [false, true] {
        for fault in ["spell", "sound"] {
            let (files, mut profiles) = snapshot(paranoid)?;
            profiles.members.get_mut(&character(2)).unwrap().profile =
                profiles.member(&character(1))?.profile.clone();
            profiles
                .members
                .get_mut(&character(2))
                .unwrap()
                .profile
                .voices
                .as_mut()
                .unwrap()
                .critical = Some(sound(2));
            if fault == "spell" {
                profiles.members.remove(&character(2));
            }
            let resolver = Resolver::new(&files, &profiles, [])?;
            let mut sound = |request| {
                if fault == "sound" && request == selected(&files, 2)? {
                    anyhow::bail!("missing selected sound");
                }
                resolve(request)
            };
            let failed = if fault == "spell" {
                resolver
                    .casting_lines(
                        &ModelSource::Party(character(2)),
                        &source::arte(2),
                        &Default::default(),
                        None,
                        &mut sound,
                    )
                    .map(|lines| lines.release)
            } else {
                resolver.select(
                    ModelSource::Party(character(2)),
                    |v| v.critical.clone(),
                    &mut sound,
                )
            };
            // A selected owner or playback failure remains fatal in either diagnostics mode.
            assert!(failed.is_err());
            assert!(files.diagnostics().entries().is_empty());
            assert_eq!(
                resolver.absolute(
                    ModelSource::Party(character(1)),
                    Some(Sound::Cue(510)),
                    resolve
                )?,
                resolve(Sound::Cue(510))?
            );
        }
    }
    Ok(())
}

#[test]
fn contact_inventory_prepares_without_audio_packages() -> Result<()> {
    let (files, mut profiles) = snapshot(true)?;
    profiles
        .members
        .get_mut(&character(1))
        .unwrap()
        .profile
        .voices
        .as_mut()
        .unwrap()
        .defeat = Some(sound(618));
    let enemy = profile::profile();
    for (state, line, voiced) in [
        (0_u32, false, false),
        (0, true, true),
        (301, true, false),
        (1000, true, false),
        (1001, true, true),
    ] {
        let colette = &mut profiles.members.get_mut(&character(2)).unwrap().profile;
        colette.voices = line.then(|| battle_voice::Voices {
            stunned: Some(sound(2)),
            ..Default::default()
        });
        let resolver =
            Resolver::new(&files, &profiles, [(36, &enemy)])?.with_colette_state(state.into());
        let mut requested = Vec::new();
        let audio = battle::contact_audio::prepare(
            &resolver,
            &[
                ModelSource::Party(character(1)),
                ModelSource::Party(character(2)),
                ModelSource::Enemy(36),
            ],
            |sound| {
                requested.push(sound);
                resolve(sound)
            },
        )?;
        assert_eq!(audio.actors[0].neutral, Some(selected(&files, 46)?));
        assert_eq!(audio.actors[0].voices.defeat, Some(selected(&files, 618)?));
        assert_eq!(audio.actors[1].voices.hurt, [None; 2]);
        let stunned = selected(&files, 2)?;
        assert_eq!(audio.actors[1].voices.stunned, voiced.then_some(stunned));
        assert_eq!(requested.contains(&stunned), voiced);
        assert_eq!(audio.actors[2].voices.hurt, [None; 2]);
        for cue in [46, 54, 55, 56, 58, 59, 618] {
            assert!(requested.contains(&selected(&files, cue)?));
        }
        for cue in [46, 54, 65, 66] {
            assert!(requested.contains(&Sound::Cue(cue)));
        }
        assert!(!files.contains_key(resonance_content::battle_audio::document::PATH));
    }
    Ok(())
}
