//! Shared party combat rules directly from the resident archive and battle REL.
use crate::{
    battle_audio::voice, battle_enemy_profile, battle_party_martial, battle_party_native::*,
    battle_party_normal, output, rel::Rel,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    battle_action::ActionPose,
    battle_profile::{self as profile, VoicePolicy, VoiceSequence},
    battle_rules::{self, Party},
    battle_voice::Sound,
};
use std::{collections::BTreeMap, fs};
use symphonia_constants::{BattleSequenceId, BattleStream, PartyCharacterId};

fn voice_policy(
    module: &Rel,
    usual: &[u8],
    character: PartyCharacterId,
    base: u32,
) -> Result<VoicePolicy> {
    let default = if base == 0 {
        VoiceSequence::default()
    } else {
        let index = u16::try_from(base.checked_add(7).context("chant voice overflow")?)?;
        ensure!(index < 0x8000, "invalid chant voice");
        VoiceSequence {
            chant: Some(Sound::Stream(index)),
            chant_ticks: duration(usual, Sound::Stream(index))?,
            self_chant: Some(Sound::Stream(index)),
            release: None,
            fallback: Some(Sound::Cue(index + crate::battle_audio::VOICE_CUE_BASE)),
            fallback_ticks: duration(
                usual,
                Sound::Cue(index + crate::battle_audio::VOICE_CUE_BASE),
            )?,
        }
    };
    let mut policy = VoicePolicy {
        default,
        techniques: BTreeMap::new(),
    };
    let address = (5, 0x59d8 + character.index() * 4);
    if let Some(&(section, offset)) = module.pointers.get(&address) {
        let mut terminated = false;
        for row in module.tail(section, offset)?.as_chunks::<6>().0 {
            let technique = half(row, 0)?;
            if technique == 0 {
                terminated = true;
                break;
            }
            let chant = voice(half(row, 2)?).or(default.chant);
            policy.techniques.insert(
                technique,
                VoiceSequence {
                    chant,
                    chant_ticks: chant.map(|v| duration(usual, v)).transpose()?.unwrap_or(0),
                    self_chant: if character == PartyCharacterId::Colette {
                        chant
                    } else {
                        default.self_chant
                    },
                    release: voice(half(row, 4)?),
                    fallback: default.fallback,
                    fallback_ticks: default.fallback_ticks,
                },
            );
        }
        ensure!(terminated, "unterminated party voice table");
    } else {
        ensure!(
            word(module.tail(address.0, address.1)?, 0)? == 0,
            "missing party voice table pointer"
        );
    }
    if character == PartyCharacterId::Colette && base != 0 {
        for (sequence, stream) in [
            (
                BattleSequenceId::HolySong,
                BattleStream::ColetteHolySongFallback,
            ),
            (
                BattleSequenceId::Judgment,
                BattleStream::ColetteJudgmentFallback,
            ),
        ] {
            let row = policy.techniques.entry(sequence.raw()).or_insert(default);
            row.fallback = Some(stream.into());
            row.fallback_ticks = duration(usual, stream.into())?;
        }
    }
    Ok(policy)
}

fn chant(module: &Rel) -> Result<Vec<(u16, ActionPose)>> {
    let rows = module.slice(5, 0x11e0, 48)?;
    ensure!(
        signed(rows, 36)? == -2 && rows[38..].iter().all(|&v| v == 0),
        "unsupported chant termination"
    );
    rows[..36]
        .as_chunks::<12>()
        .0
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let at = u16::try_from(signed(row, 0)?)?
                .checked_add(index as u16)
                .context("chant time overflow")?;
            let rate = float(row, 8)?;
            let repeat = row[6] & 0x40 != 0;
            ensure!(
                row[4..6] == [0, 0]
                    && row[6] & !0x40 == 8
                    && row[7] == 255
                    && rate > 0.
                    && repeat == (index == 2),
                "unsupported chant pose"
            );
            Ok((
                at,
                ActionPose {
                    clip: u16::from(row[2]),
                    start: 0.,
                    end: None,
                    rate,
                    blend: row[3],
                    repeat,
                },
            ))
        })
        .collect()
}

fn target_strategies(module: &Rel) -> Result<[resonance_content::battle_action::TargetPolicy; 8]> {
    use resonance_content::battle_action::TargetPolicy as Target;
    (0..8)
        .map(|index| {
            let &(section, function) = module
                .pointers
                .get(&(5, 0xd30 + index * 4))
                .context("missing strategy target dispatch relocation")?;
            ensure!(
                section == 1,
                "strategy target dispatch must refer to battle code"
            );
            Ok(match function {
                0x368f8 => Target::Nearest,
                0x367a4 => Target::Farthest,
                0x36798 => Target::Leader,
                0x364cc => Target::Spread,
                0x35df0 => Target::Flying,
                0x35bc4 => Target::Casting,
                0x3639c => Target::LowestHp,
                0x361d4 => Target::Protect,
                _ => anyhow::bail!("unsupported strategy target handler {function:#x}"),
            })
        })
        .collect::<Result<Vec<_>>>()?
        .try_into()
        .map_err(|_| anyhow::anyhow!("invalid target dispatch width"))
}

fn companion_policy(module: &Rel) -> Result<[profile::CompanionLimits; 9]> {
    let tp = module.slice(4, 0x2860, 9)?;
    let healing = module.slice(4, 0x286c, 9)?;
    let buffs = module.slice(4, 0x2878, 9)?;
    let idle_tp = module.slice(4, 0x2884, 9)?;
    Ok(std::array::from_fn(|i| profile::CompanionLimits {
        tp_reserve_percent: tp[i],
        healing_threshold_percent: healing[i],
        buff_max_level_advantage: buffs[i] as i8,
        idle_tp_reserve_percent: idle_tp[i],
    }))
}

fn read(
    exe: &[u8],
    module: &Rel,
    usual: &[u8],
    audio: &mut impl FnMut(Sound) -> Result<resonance_content::sound::Key>,
    techniques: &mut impl FnMut(u32, u16) -> Result<Vec<resonance_content::arte::document::Key>>,
) -> Result<profile::Table> {
    let actions = crate::techniques::native_actions(exe)?;
    let bytes = module.slice(5, 0x3d30, 9 * 496)?;
    for row in bytes.as_chunks::<496>().0 {
        ensure!(
            float(row, 0xa0)? > 0. && row[0xa8] == 0,
            "unsupported party casting playback"
        );
    }
    let default_strategy = module.slice(4, 0x10dc, 30)?;
    let vector_rows = module.slice(5, 0xc3c, 9 * 12)?;
    let contact = module.slice(4, 0x1d30, 18)?;
    let overlimit = module.slice(4, 0x1264, 18)?;
    let approach_limit = module.slice(1, 0x3100c, 4)?;
    ensure!(
        float(module.tail(4, 0x2890)?, 0)? == float(module.tail(4, 0x1b7c)?, 0)?,
        "unsupported distinct companion target-height thresholds"
    );
    ensure!(
        half(approach_limit, 0)? == 0x2c00,
        "unsupported approach limit comparison"
    );
    let limits = companion_policy(module)?;
    // The unused native zero-policy row remains checked at the source boundary.
    for limit in limits {
        limit.validate()?;
    }
    let native_normals = battle_party_normal::read(module)?;
    let mut members = BTreeMap::new();
    for (index, original) in PartyCharacterId::ALL.into_iter().enumerate() {
        let number = u32::from(original.raw());
        let row = &bytes[index * 496..(index + 1) * 496];
        let profile = battle_enemy_profile::party_profile(row, usual)
            .with_context(|| format!("party profile {}", original.resource_name().unwrap()))?;
        let normal_attacks = native_normals[&original]
            .iter()
            .map(|(role, attack)| {
                Ok((
                    *role,
                    battle_rules::Normal {
                        action: resonance_content::action::Key::new(format!(
                            "battle/artes/normals/{}/{}",
                            original.resource_name().unwrap(),
                            role.name()
                        ))?,
                        continuation: attack.continuation.try_into()?,
                        reach: attack.reach,
                        chain_retry_at: attack.chain_retry_at,
                    },
                ))
            })
            .collect::<Result<_>>()?;
        members.insert(
            crate::characters::source_key(number)?,
            battle_rules::Character {
                profile: profile.try_map(&mut *audio)?,
                body_collider: if matches!(
                    original,
                    PartyCharacterId::Genis | PartyCharacterId::Presea
                ) {
                    profile::StandingCollider {
                        radius: 24.,
                        height: 110.,
                    }
                } else {
                    profile::StandingCollider {
                        radius: 30.,
                        height: 150.,
                    }
                },
                default_strategy: battle_rules::Strategy::from_ids(std::array::from_fn(|kind| {
                    default_strategy[kind * 10 + index]
                }))?,
                normal_attacks,
                chant_sequence: if original == PartyCharacterId::Genis {
                    chant(module)?
                } else {
                    Vec::new()
                },
                casting_voices: voice_policy(module, usual, original, word(row, 0x104)?)?
                    .map_native(number, audio, &mut |magic| {
                        let primary = actions.primary.get(&magic).with_context(|| {
                            format!("unknown native casting selector {number}/{magic}")
                        })?;
                        techniques(number, primary.raw())
                    })?,
                contact_sound: audio(Sound::Cue(half(contact, index * 2)?))?,
                overlimit_voice: voice(half(overlimit, index * 2)?)
                    .map(&mut *audio)
                    .transpose()?,
                item_use_offset: vector(vector_rows, index * 12)?,
            },
        );
    }
    let elements: [resonance_content::sound::Key; 8] = module
        .slice(5, 0x1405, 8)?
        .iter()
        .map(|id| audio(Sound::Cue(u16::from(*id))))
        .collect::<Result<Vec<_>>>()?
        .try_into()
        .map_err(|_| anyhow::anyhow!("invalid native element contact width"))?;
    let rescue_names: [String; 5] = [0x1dd0, 0x1de0, 0x1de8, 0x1df4, 0x1e08]
        .map(|offset| module.text(4, offset))
        .into_iter()
        .collect::<Result<Vec<_>>>()?
        .try_into()
        .map_err(|_| anyhow::anyhow!("invalid native rescue name width"))?;
    let table = profile::Table {
        members,
        common: Party {
            companion_normal_selection: profile::CompanionNormalSelection {
                airborne_target_height: float(module.tail(4, 0x2890)?, 0)?,
                colette_melee_gap: float(module.tail(4, 0x1b80)?, 0)?,
            },
            companion_positioning: profile::CompanionPositioning {
                idle_arrival_distance: float(module.tail(4, 0x1a9c)?, 0)?,
                formation_radius: float(module.tail(4, 0x1648)?, 0)?,
                formation_occupancy_unit: float(module.tail(4, 0x15f4)?, 0)?,
                approach_timeout_ticks: half(approach_limit, 2)?,
            },
            target_strategies: resonance_content::battle_action::TargetPolicy::PARTY
                .into_iter()
                .zip(target_strategies(module)?)
                .collect(),
            technique_strategies: resonance_content::strategy::TechniqueStrategy::ALL
                .into_iter()
                .map(|kind| (kind, limits[kind as usize]))
                .collect(),
            entry: profile::Entry {
                replacement_motion_rate: float(module.tail(4, 0x2a04)?, 0)?,
                fade_color: module.slice(4, 0x148, 3)?.try_into()?,
            },
            death_voice_pairs: module
                .slice(4, 0x177c, 28)?
                .as_chunks::<2>()
                .0
                .iter()
                .map(|v| {
                    Ok([
                        crate::characters::source_key(v[0].into())?,
                        crate::characters::source_key(v[1].into())?,
                    ])
                })
                .collect::<Result<_>>()?,
            affinity_voice: Some(battle_rules::AffinityVoice {
                center: crate::characters::source_key(PartyCharacterId::Lloyd.into())?,
                among: PartyCharacterId::ALL
                    .into_iter()
                    .filter(|&id| id != PartyCharacterId::Lloyd)
                    .map(|id| crate::characters::source_key(id.into()))
                    .collect::<Result<_>>()?,
            }),
            elemental_contact_sounds: elements.into(),
            lethal_rescue_names: rescue_names.into(),
        },
        native_normals: native_normals.into(),
        martial_attacks: battle_party_martial::read(usual, module, exe, &actions)?.into(),
        native_openers: Default::default(),
    };
    table.validate()?;
    Ok(table)
}

pub fn cook(destination: &crate::Destination) -> Result<()> {
    let root = destination.extraction()?;
    let module = Rel::read(fs::read(root.join("disc1/files/US_r_Top2Btl.rel"))?)?;
    let usual = fs::read(root.join("disc1/files/BTL/BTLusual.dat"))?;
    use resonance_content::{action, resources::NativeBindings};
    let mut audio = crate::battle_audio::sound_keys(destination.path())?;
    let arte_bindings: NativeBindings<resonance_content::arte::document::Entry> =
        crate::authoring::read_json(
            destination.path(),
            resonance_content::arte::document::BINDINGS,
        )?;
    let mut artes = BTreeMap::new();
    for (_, key) in arte_bindings.iter() {
        if !artes.contains_key(key) {
            artes.insert(
                key.clone(),
                crate::authoring::read_json::<resonance_content::arte::document::Entry>(
                    destination.path(),
                    &key.entry_path(),
                )?,
            );
        }
    }
    let exe = fs::read(root.join("disc1/sys/main.dol"))?;
    let table = read(&exe, &module, &usual, &mut audio, &mut |owner, magic| {
        let canonical = arte_bindings
            .target(magic.into())
            .with_context(|| format!("native casting policy {owner}/{magic}"))?;
        Ok(artes
            .iter()
            .filter(|(key, entry)| {
                canonical == *key
                    || entry
                        .menu
                        .elemental_base
                        .as_ref()
                        .is_some_and(|key| canonical == key)
            })
            .map(|(key, _)| key.clone())
            .collect())
    })?;
    let mut files = Vec::new();
    for original in PartyCharacterId::ALL {
        let name = original.resource_name().unwrap();
        let profile = &table.members[&crate::characters::source_key(u32::from(original.raw()))?];
        files.push(output::resource_file(
            &battle_rules::ProfileKey::new(format!("battle/profiles/{name}"))?,
            profile,
        )?);
        for (role, normal) in &profile.normal_attacks {
            files.push(output::resource_file(
                &normal.action,
                &action::Definition {
                    motions: BTreeMap::new(),
                    execution: action::Execution::NativeNormal {
                        original_character: original,
                        role: *role,
                    },
                },
            )?);
        }
    }
    output::Publication {
        scopes: vec![
            output::Scope::Tree("battle/artes/normals"),
            output::Scope::entries::<battle_rules::Character>(),
        ],
        files,
    }
    .write(
        destination,
        [
            output::json_file(battle_rules::NORMAL_ATTACKS, &table.native_normals)?,
            output::json_file(battle_rules::MARTIAL_ATTACKS, &table.martial_attacks)?,
            output::json_file(battle_rules::PARTY, &table.common)?,
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires extracted GQSEAF battle REL and resident archive"]
    fn party_combat_rules_survive_import_and_mod_edits() -> Result<()> {
        let root = std::env::var_os("RESONANCE_TEST_EXTRACTED")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../local/extracted-discs")
            });
        let module = Rel::read(fs::read(root.join("disc1/files/US_r_Top2Btl.rel"))?)?;
        let usual = fs::read(root.join("disc1/files/BTL/BTLusual.dat"))?;
        let table = read(
            &fs::read(root.join("disc1/sys/main.dol"))?,
            &module,
            &usual,
            &mut |sound| {
                resonance_content::sound::Key::new(match sound {
                    Sound::Cue(id) => format!("audio/sounds/test/cue-{id}"),
                    Sound::Stream(id) => format!("audio/sounds/test/voice-{id}"),
                    Sound::Named(_) => anyhow::bail!("runtime sound in native test input"),
                })
            },
            &mut |owner, magic| {
                Ok(vec![resonance_content::arte::document::Key::new(format!(
                    "battle/artes/test-{owner}-{magic}"
                ))?])
            },
        )?;
        let companion_policy = companion_policy(&module)?;
        table.martial_attacks.validate_bindings()?;
        assert_eq!(table.martial_attacks.members.len(), 147);
        for catalogue in [158, 166, 174, 196, 198, 199, 200] {
            let owner = if catalogue < 176 { 7 } else { 8 };
            let binding = table.martial_attacks.bindings[&catalogue][&owner];
            let member = &table.martial_attacks.members[&binding.member];
            assert!(member.variants.is_empty());
            assert!(member.unsupported_reason.is_some());
            assert!(table.martial_attacks.attack(catalogue, owner).is_err());
        }
        assert!(table.martial_attacks.attack(1, 1).is_ok());
        assert_eq!(
            table.companion_positioning,
            profile::CompanionPositioning {
                idle_arrival_distance: 10.,
                formation_radius: 807.5,
                formation_occupancy_unit: 100.,
                approach_timeout_ticks: 300,
            }
        );
        assert_eq!(
            table.target_strategies,
            resonance_content::battle_action::TargetPolicy::PARTY
                .into_iter()
                .map(|policy| (policy, policy))
                .collect::<BTreeMap<_, _>>()
        );
        assert_eq!(
            companion_policy.map(|limits| (
                limits.tp_reserve_percent,
                limits.healing_threshold_percent,
                limits.buff_max_level_advantage,
                limits.idle_tp_reserve_percent,
            )),
            [
                (0, 0, 0, 0),
                (0, 40, 0, 0),
                (25, 70, 2, 25),
                (50, 60, 0, 50),
                (75, 50, 0, 75),
                (100, 0, 10, 100),
                (30, 65, 2, 30),
                (25, 80, 4, 25),
                (50, 70, 8, 50),
            ]
        );
        assert_eq!(
            table.native_normals[&PartyCharacterId::Colette]
                [&resonance_content::battle_normal::document::Role::Thrust]
                .chain_retry_at,
            Some(71)
        );
        assert_eq!(
            table.native_normals[&PartyCharacterId::Sheena]
                [&resonance_content::battle_normal::document::Role::Finisher]
                .chain_retry_at,
            Some(43)
        );
        let character = &table.native_normals[&PartyCharacterId::Colette];
        let mut edited = serde_json::to_value(character)?;
        edited["thrust"]["chain_retry_at"] = 72.into();
        let edited: resonance_content::battle_normal::document::NativeAttacks =
            serde_json::from_value(edited)?;
        assert_eq!(
            edited[&resonance_content::battle_normal::document::Role::Thrust].chain_retry_at,
            Some(72)
        );
        // Compare final named profiles against the actual native profile decoder.
        let bytes = module.slice(5, 0x3d30, 9 * 496)?;
        for (index, native) in PartyCharacterId::ALL.into_iter().enumerate() {
            let row = &table.members[&crate::characters::source_key(u32::from(native.raw()))?];
            let native = battle_enemy_profile::party_profile(
                &bytes[index * 496..(index + 1) * 496],
                &usual,
            )?;
            assert_eq!(
                serde_json::to_value(&row.profile.body)?,
                serde_json::to_value(&native.body)?
            );
        }
        let members = table.members.clone();
        let mut json = serde_json::to_value(&table.common)?;
        let prepare = |json| -> Result<profile::Table> {
            let common: Party = serde_json::from_value(json)?;
            common.validate()?;
            Ok(profile::Table {
                members: members.clone(),
                common,
                martial_attacks: table.martial_attacks.clone(),
                native_normals: Default::default(),
                native_openers: Default::default(),
            })
        };
        let restored = prepare(json.clone())?;
        for (catalogue, character, ages) in [(1, 1, &[4][..]), (41, 2, &[3, 3][..])] {
            let attack = restored.martial_attack(catalogue, character)?;
            let trails: Vec<_> = attack
                .events
                .iter()
                .filter_map(|(at, event)| {
                    matches!(event, resonance_content::battle_normal::Event::Trail { .. })
                        .then_some(*at)
                })
                .collect();
            assert_eq!(trails, ages, "opening ribbons for technique {catalogue}");
        }
        let lloyd = restored.members[&crate::characters::source_key(1)?]
            .profile
            .voices
            .as_ref()
            .context("missing Lloyd's battle voices")?;
        assert_eq!(
            lloyd.alternate_defeat.as_ref().unwrap().as_str(),
            "audio/sounds/test/cue-618"
        );
        assert_eq!(
            lloyd.enemy_defeated.as_ref().unwrap().as_str(),
            "audio/sounds/test/cue-552"
        );
        assert_eq!(
            restored.companion_normal_selection,
            profile::CompanionNormalSelection {
                airborne_target_height: 100.,
                colette_melee_gap: 150.,
            }
        );
        for (policy, expected) in &table.target_strategies {
            assert_eq!(restored.target_strategies[policy], *expected);
        }
        assert_eq!(restored.companion_positioning, table.companion_positioning);
        for policy in resonance_content::strategy::TechniqueStrategy::ALL {
            assert_eq!(
                restored.technique_strategies[&policy],
                companion_policy[policy as usize]
            );
        }
        json["technique_strategies"]["support"]["buff_max_level_advantage"] = (-3).into();
        json["technique_strategies"]["support"]["idle_tp_reserve_percent"] = 17.into();
        json["target_strategies"]["nearest"] = "farthest".into();
        json["target_strategies"]["spread"] = "farthest".into();
        json["companion_positioning"]["formation_radius"] = 600.into();
        json["companion_positioning"]["idle_arrival_distance"] = 7.into();
        json["companion_positioning"]["approach_timeout_ticks"] = 123.into();
        json["companion_positioning"]["formation_occupancy_unit"] = 50.into();
        json["companion_normal_selection"]["colette_melee_gap"] = 99.into();
        json["companion_normal_selection"]["airborne_target_height"] = 125.into();
        let modified = prepare(json.clone())?;
        assert_eq!(
            modified.companion_normal_selection,
            profile::CompanionNormalSelection {
                airborne_target_height: 125.,
                colette_melee_gap: 99.,
            }
        );
        assert_eq!(
            modified.companion_positioning,
            profile::CompanionPositioning {
                idle_arrival_distance: 7.,
                formation_radius: 600.,
                formation_occupancy_unit: 50.,
                approach_timeout_ticks: 123,
            }
        );
        let mut invalid = json.clone();
        invalid["companion_positioning"]["idle_arrival_distance"] = 0.into();
        assert!(prepare(invalid).is_err());
        assert_eq!(
            modified.target_strategy(&crate::characters::source_key(1)?, 1)?,
            resonance_content::battle_action::TargetPolicy::Farthest
        );
        assert_eq!(
            modified.target_strategy(&crate::characters::source_key(1)?, 0)?,
            resonance_content::battle_action::TargetPolicy::Farthest
        );
        json["target_strategies"]["nearest"] = "self_target".into();
        assert!(prepare(json).is_err());
        let mut expected = restored.technique_strategies.clone();
        let support = expected
            .get_mut(&resonance_content::strategy::TechniqueStrategy::Support)
            .unwrap();
        support.buff_max_level_advantage = -3;
        support.idle_tp_reserve_percent = 17;
        assert_eq!(modified.technique_strategies, expected);
        Ok(())
    }
}
