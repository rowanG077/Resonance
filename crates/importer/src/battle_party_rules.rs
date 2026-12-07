//! Party profiles and policies directly into the shared named rules document.
use crate::{
    audio_effects, battle_audio::Audio, battle_martial, battle_normal::Normals, battle_profiles,
    battle_voices, characters, prelude::*, recoil, techniques,
};
use resonance_content::{
    battle_action::{ActionPose, TargetPolicy},
    battle_profile as profile,
    battle_profile::VoicePolicy,
    battle_rules::{self, Party},
    battle_voice::Sound,
    strategy::TechniqueStrategy,
};
use symphonia_constants::{
    BattleSequenceId, BattleStream, ExSkillId, ItemId, MartialActionId, PartyCharacterId,
};

pub(crate) fn localized(english: &Path, stage: &Path) -> Result<()> {
    let mut rules: Party = english.load(battle_rules::PARTY)?;
    rules.lethal_rescue_names = rescue_names(stage)?.into();
    stage.save(battle_rules::PARTY, &rules)
}

/// Party strategies, enemy defaults and individual action overrides share
/// the same target functions. Self-targeting bypasses the table entirely.
pub(crate) fn target_policy(image: &PeImage, index: u8) -> Result<TargetPolicy> {
    if index == image.byte(0x4338eb)? {
        return Ok(TargetPolicy::SelfTarget);
    }
    let table = word(image.slice(0x4338fa, 7)?, 3)?;
    Ok(
        match word(image.slice(table, 12 * 4)?, usize::from(index) * 4)? {
            0x447ac0 => TargetPolicy::Nearest,
            0x447be0 => TargetPolicy::Farthest,
            0x447cf0 => TargetPolicy::Leader,
            0x447d10 => TargetPolicy::Spread,
            0x448260 => TargetPolicy::Flying,
            0x448420 => TargetPolicy::Casting,
            0x447e90 => TargetPolicy::LowestHp,
            0x447f80 => TargetPolicy::Protect,
            0x448110 => TargetPolicy::Random,
            0x448170 => TargetPolicy::NearestIncapacitated,
            handler => bail!("unknown battle target handler {handler:#x}"),
        },
    )
}

/// Steam constructs these nine-byte columns on the stack.
fn party_column(image: &PeImage, first: u32, second: u32, last: u32) -> Result<[u8; 9]> {
    let mut result = [0; 9];
    result[..4].copy_from_slice(image.slice(first, 4)?);
    result[4..8].copy_from_slice(image.slice(second, 4)?);
    result[8] = image.byte(last)?;
    Ok(result)
}

/// Each party member has a one-byte guard effect and a 16-bit voice.
/// The first eight voices come in pairs and the last is stored separately.
fn guard_voice(image: &PeImage, index: usize) -> Result<Option<Sound>> {
    let selector = if index == 8 {
        image.half(0x407de5)?
    } else {
        let row = image.slice(0x407e1c + (index / 2) as u32 * 8, 8)?;
        half(row, 4 + index % 2 * 2)?
    };
    battle_voices::sound(u32::from(selector))
}

fn companion_tactics(
    image: &PeImage,
    owner: PartyCharacterId,
) -> Result<profile::CompanionTactics> {
    use resonance_content::battle_normal::document::Role;
    let mut tactics = profile::CompanionTactics::default();
    match owner {
        PartyCharacterId::Lloyd => tactics.neutral_finisher_fallback = Some(Role::Low),
        PartyCharacterId::Colette => {
            tactics.neutral_followup = Some(Role::Finisher);
            tactics.throws = Some(profile::CompanionThrows {
                ground: Role::Thrust,
                flying: Role::Low,
                melee_gap: image.float(0x72f400)?,
                melee_min_hp_percent: 75,
            });
        }
        PartyCharacterId::Kratos | PartyCharacterId::Zelos => {
            tactics.normal_opening_min_hp_percent = Some(30);
            tactics.allow_melee_openers = true;
        }
        PartyCharacterId::Sheena => tactics.overlimit_summons_only = true,
        _ => {}
    }
    Ok(tactics)
}

/// The hidden commands are selected by the executable, outside the learning table.
fn finishers(image: &PeImage, owner: PartyCharacterId) -> Result<Vec<battle_rules::Finisher>> {
    use crate::techniques::source_key as arte;
    use battle_rules::{
        CastReplacementTrigger::*, Finisher, FinisherCondition::*, FinisherTrigger::*,
        MartialTrigger::*,
    };

    let uses = |at| -> Result<u16> {
        let compare = image.slice(at, 5)?;
        requirements!("finisher training check changed at {at:#x}" =>
            compare[..3] == [0x66, 0x83, 0xf8], compare[4] == 0x7c
        );
        Ok(u16::from(compare[3]))
    };
    let rule = |output, trigger| -> Result<Finisher> {
        Ok(Finisher {
            output: arte(output)?,
            trigger,
            event_flag: match owner {
                PartyCharacterId::Lloyd => Some(image.byte(0x47605e)?.into()),
                PartyCharacterId::Presea => Some(image.byte(0x476980)?.into()),
                PartyCharacterId::Regal => Some(image.word(0x43484e)?.try_into()?),
                _ => None,
            },
            minimum_story: None,
            item: None,
            learn_on_victory: None,
        })
    };
    let cast = |output, input: resonance_content::arte::document::Key, uses| {
        rule(
            output,
            Cast {
                required_uses: [(input.clone(), uses)].into(),
                input,
                payment: SpendOverlimit,
            },
        )
    };
    let learned_cast =
        |output, input, check| cast(image.word(output)?, arte(image.word(input)?)?, uses(check)?);
    let attack = |output, input, uses, condition| {
        rule(
            output,
            Martial(Overlimit {
                input,
                uses,
                condition,
            }),
        )
    };
    Ok(match owner {
        PartyCharacterId::Colette => {
            let input = arte(image.word(0x4259ff)?)?;
            // After both training checks, Steam tests the low bits of the roll for zero.
            native!(one_in = image.small(0x425a3b)? + 1 =>
                one_in.is_power_of_two(), "unknown Holy Judgment chance mask");
            vec![rule(
                image.word(0x425a67)?,
                Cast {
                    required_uses: [
                        (input.clone(), uses(0x425a0a)?),
                        (arte(image.word(0x425a11)?)?, uses(0x425a1c)?),
                    ]
                    .into(),
                    input,
                    payment: Chance { one_in },
                },
            )?]
        }
        PartyCharacterId::Genis => vec![learned_cast(0x425acc, 0x425a99, 0x425aa4)?],
        PartyCharacterId::Raine => {
            // Sacred Light checks action selectors rather than arte IDs.
            let actions = techniques::primary_artes(image)?;
            let mut rules = vec![learned_cast(0x425b73, 0x425b20, 0x425b2b)?];
            for selector in [image.word(0x425b90)?, image.word(0x425b9a)?] {
                rules.push(cast(
                    image.word(0x425bfc)?,
                    actions.target(selector)?.clone(),
                    uses(0x425bb1)?,
                )?);
            }
            rules
        }
        PartyCharacterId::Zelos => {
            let judgment = image.word(0x425c35)?;
            let mut binds = attack(
                image.word(0x476adb)?,
                arte(image.word(0x476a9f)?)?,
                uses(0x476ab2)?,
                LowHp {
                    maximum_hp_percent: image.byte(0x476ace)?,
                },
            )?;
            // Holy Binds queues the award, which takes effect on victory.
            binds.learn_on_victory = Some(arte(image.byte(0x47f49e)?.into())?);
            binds.minimum_story = Some(image.word(0x476a8a)? as i32);
            let mut divine = cast(image.word(0x425c94)?, arte(judgment)?, uses(0x425c49)?)?;
            divine.minimum_story = Some(image.word(0x425c2e)? as i32);
            vec![binds, divine]
        }
        PartyCharacterId::Presea => {
            let beast = arte(image.word(0x4769a1)?)?;
            // The finisher ID is a signed offset from the required training count.
            let training = image.word(0x4769ff)?;
            let output = training.wrapping_add_signed(i32::from(image.byte(0x476a0a)? as i8));
            let training = training.try_into()?;
            let last = LastSurvivorStrongCharge {
                maximum_hp_percent: image.byte(0x4769ef)?,
            };
            vec![
                attack(output, beast.clone(), training, last)?,
                attack(image.word(0x476a2a)?, beast, uses(0x476a23)?, Charged)?,
            ]
        }
        PartyCharacterId::Regal => vec![attack(
            image.word(0x4348a6)?,
            arte(image.word(0x434868)?)?,
            uses(0x43487a)?,
            GroundAntiAirAerialCombo,
        )?],
        PartyCharacterId::Lloyd => vec![rule(
            image.word(0x476083)?,
            Martial(Buttons {
                hp_below_percent: image.byte(0x47607b)?,
                weapon: Some(crate::items::source_key(image.word(0x47604e)?)?),
                unless_equipped: None,
            }),
        )?],
        PartyCharacterId::Kratos => {
            // The inventory test indexes the party's item counts directly.
            let ring = image
                .word(0x47609c)?
                .checked_sub(0xf5d)
                .context("invalid finisher item offset")?;
            let mut finisher = rule(
                image.word(0x4760cc)?,
                Martial(Buttons {
                    hp_below_percent: image.byte(0x4760b6)?,
                    weapon: None,
                    unless_equipped: Some((
                        characters::source_key(image.byte(0x4760be)?.into())?,
                        crate::items::source_key(image.word(0x4760d8)?)?,
                    )),
                }),
            )?;
            finisher.item = Some(crate::items::source_key(ring)?);
            vec![finisher]
        }
        _ => Vec::new(),
    })
}

fn chant(image: &PeImage) -> Result<Vec<(u16, ActionPose)>> {
    let rows = image.slice(0x8e9dc8, 48)?;
    requirements!("invalid chant termination" =>
        half(rows, 36)? == 0xfffe, rows[38..].iter().all(|&v| v == 0)
    );
    read_rows(
        rows[..36].as_chunks::<12>().0.iter().enumerate(),
        |(index, row)| {
            let mut pose = crate::battle_party_native::action_pose(row)?;
            requirements!("unsupported chant pose" =>
                row[4..6] == [0, 0], row[6] & !0x40 == 8, row[7] == 255,
                pose.rate > 0., pose.repeat == (index == 2)
            );
            let tick = half(row, 0)?
                .checked_add(index as u16)
                .context("chant time overflow")?;
            pose.start = 0.;
            Ok((tick, pose))
        },
    )
}

fn rescue_names(library: &Path) -> Result<[String; 5]> {
    let caption = |text: &serde_json::Value| -> Result<String> {
        Ok(text["name"]
            .as_str()
            .context("missing rescue caption")?
            .into())
    };
    let skill = |id: ExSkillId| -> Result<String> {
        let key = crate::ex_skills::source_key(id.into())?;
        let skill: resonance_content::ex_skills::Skill = library.entry(&key)?;
        caption(&skill.text)
    };
    let item = |id: ItemId| -> Result<String> {
        let key = crate::items::source_key(id.into())?;
        let item: resonance_content::items::Entry = library.entry(&key)?;
        caption(&item.text)
    };
    Ok([
        skill(ExSkillId::AngelsTear)?,
        skill(ExSkillId::Revive)?,
        skill(ExSkillId::Resurrect)?,
        item(ItemId::ReviveRing)?,
        item(ItemId::ReverseDoll)?,
    ])
}

fn combat(owner: PartyCharacterId) -> profile::Combat {
    use PartyCharacterId::{Colette, Genis, Kratos, Lloyd, Presea, Raine, Regal, Sheena, Zelos};
    use profile::WeaponAttachment;
    let knight = matches!(owner, Zelos | Kratos);
    profile::Combat {
        normal_combo_limit: match owner {
            Colette | Genis | Raine | Presea | Regal => 2,
            Lloyd | Sheena | Zelos | Kratos => 3,
        },
        arte_chain_limit: knight.then_some(3),
        dagger_reach: knight,
        automatic_spell_charge: owner != Genis,
        weapon_attachment: match owner {
            Sheena => WeaponAttachment::PairedCards,
            Genis => WeaponAttachment::LinkedString { motion_offset: 60 },
            _ => WeaponAttachment::ByPart,
        },
    }
}

#[test]
fn steam_combat_rules_preserve_party_limits_and_weapon_rigs() {
    use PartyCharacterId::{Genis, Kratos, Sheena, Zelos};
    use profile::WeaponAttachment;
    assert_eq!(
        PartyCharacterId::ALL.map(|id| combat(id).normal_combo_limit),
        [3, 2, 2, 2, 3, 3, 2, 2, 3]
    );
    for owner in PartyCharacterId::ALL {
        let settings = combat(owner);
        observe!(
            settings.automatic_spell_charge => owner != Genis,
            settings.dagger_reach => matches!(owner, Zelos | Kratos),
            settings.arte_chain_limit => settings.dagger_reach.then_some(3),
        );
    }
    observe!(
        combat(Genis).weapon_attachment => WeaponAttachment::LinkedString { motion_offset: 60 },
        combat(Sheena).weapon_attachment => WeaponAttachment::PairedCards,
    );
}

pub(crate) fn cook(
    source: &Source,
    library: &Path,
    mut normals: Normals,
    martial: &battle_martial::Catalogue,
    audio: &Audio<'_>,
) -> Result<()> {
    let image = source.executable.as_ref();
    let durations = source
        .battle()?
        .data(12, "missing casting voice durations")?;
    let records = battle_profiles::party(image)?;
    let columns = recoil::strategy_defaults(image)?;
    let mut death_voice_pairs = Vec::new();
    for index in 0..7u32 {
        native!(code = image.slice(0x4310c3 + index * 8, 8)? =>
            code[..4] == [0xc7, 0x44, 0x24, 0x20 + index as u8 * 4], "death voice pairs changed");
        for &[first, second] in code[4..].as_chunks::<2>().0 {
            death_voice_pairs.push([
                characters::source_key(first.into())?,
                characters::source_key(second.into())?,
            ]);
        }
    }
    let cue = |address| audio_effects::id(audio_effects::selector(image, address)?);
    let slash = cue(0x4658fa)?;
    let blunt = cue(0x465907)?;
    // Projectiles (volume flag 0x1000) keep the neutral party hit sound
    // even when the weapon has a custom contact sound.
    let mut weapon_contact_sounds = BTreeMap::new();
    for address in [0x4659db, 0x4659e8, 0x4659f7] {
        let code = image.slice(address, 15)?;
        let weapon = word(code, 1)?;
        // Two weapons select their contact cue by adding a signed offset to the item ID.
        let cue = match (code[0], &code[10..]) {
            (0xb9, [0x8d, 0x79, offset, ..]) => {
                (weapon as i32 + i32::from(*offset as i8)).try_into()?
            }
            (0xba, [0xbf, ..]) => word(code, 11)?.try_into()?,
            _ => bail!("weapon contact cue changed at {address:#x}"),
        };
        weapon_contact_sounds.insert(
            crate::items::source_key(weapon)?,
            audio(Sound::Cue(audio_effects::id(cue)?))?,
        );
    }
    ensure!(
        image.matches(0x4659ad, &[0x0f, 0xb7, 0x3c, 0x55, 0x50, 0x91, 0x91, 0])?,
        "elemental contact table changed"
    );
    let impact = image.slice(0x919150, 20)?;
    let elements: [resonance_content::sound::Key; 8] = read_rows(1..=8, |index| {
        audio(Sound::Cue(audio_effects::id(half(impact, index * 2)?)?))
    })?
    .try_into()
    .unwrap();
    ensure!(
        image.matches(0x488ea9, &[0x8d, 0x04, 0x85, 0x5c, 0x93, 0x91, 0])?,
        "item offset table changed"
    );
    // The party item table stores nine consecutive Z/Y/X vectors.
    let item_use_offsets = image.floats::<27>(0x919368)?;
    let targets = read_rows(1..=8, |index| target_policy(image, index))?;
    let tp = party_column(image, 0x42e074, 0x42e07b, 0x42e082)?;
    let healing = party_column(image, 0x42eba3, 0x42ebaa, 0x42eb98)?;
    let buffs = party_column(image, 0x42ebb4, 0x42ebbb, 0x42ebc2)?;
    let idle = party_column(image, 0x42f3ac, 0x42f3b3, 0x42f3a4)?;
    let limits: [_; 9] = std::array::from_fn(|i| profile::CompanionLimits {
        tp_reserve_percent: tp[i],
        healing_threshold_percent: healing[i],
        buff_max_level_advantage: buffs[i] as i8,
        idle_tp_reserve_percent: idle[i],
    });
    for limit in limits {
        limit.validate()?;
    }
    let guard_effects = party_column(image, 0x407e0c, 0x407e14, 0x407e02)?;
    let guard_sound = audio(Sound::Cue(cue(0x4080d5)?))?;
    let casting = battle_voices::casting_policies(image, durations, &martial.elemental, audio)?;
    let overlimit = battle_voices::overlimit(image)?;
    let contacts = [
        slash, slash, blunt, blunt, blunt, slash, slash, blunt, slash,
    ];
    requirements!("incomplete party profiles" =>
        records.len() == PartyCharacterId::ALL.len(), casting.len() == records.len()
    );
    for (original, (profile, casting_voices)) in PartyCharacterId::ALL
        .into_iter()
        .zip(records.into_iter().zip(casting))
    {
        let index = original.index();
        // The learning list binds each owner's own arte to the same guard action.
        let guard = martial
            .bindings
            .iter()
            .find_map(|(&arte, owners)| {
                let binding = owners.get(&original)?;
                (binding.member == MartialActionId::Guardian.raw()).then_some(arte)
            })
            .with_context(|| format!("missing guard for {original:?}"))?;
        library.publish(
            &authoring::source_key(original)?,
            &battle_rules::Character {
                finishers: finishers(image, original)?,
                profile: profile.try_map(audio)?,
                combat: combat(original),
                body_collider: body_collider(original),
                default_strategy: battle_rules::Strategy::from_ids(std::array::from_fn(|kind| {
                    columns[kind * 10 + index]
                }))?,
                companion_tactics: companion_tactics(image, original)?,
                normal_attacks: normals
                    .remove(&original)
                    .with_context(|| format!("missing normal attacks for {original:?}"))?,
                special_guard: Some(battle_rules::SpecialGuard {
                    arte: techniques::logical_key(guard.into())?,
                    effect: guard_effects[index].into(),
                    sound: guard_sound.clone(),
                    voice: guard_voice(image, index)?.map(audio).transpose()?,
                }),
                chant_sequence: if original == PartyCharacterId::Genis {
                    chant(image)?
                } else {
                    Vec::new()
                },
                casting_voices,
                contact_sound: audio(Sound::Cue(contacts[index]))?,
                overlimit_voice: overlimit[index].map(audio).transpose()?,
                item_use_offset: std::array::from_fn(|axis| item_use_offsets[index * 3 + 2 - axis]),
            },
        )?;
    }
    let party = Party {
        target_strategies: TargetPolicy::PARTY.into_iter().zip(targets).collect(),
        technique_strategies: TechniqueStrategy::ALL
            .into_iter()
            .map(|kind| (kind, limits[kind as usize]))
            .collect(),
        companion_positioning: profile::CompanionPositioning {
            idle_arrival_distance: image.float(0x72f838)?,
            formation_radius: image.double_as_float(0x883028)?,
            formation_occupancy_unit: image.double_as_float(0x882968)?,
            // The approach timer advances two ticks per update.
            approach_timeout_ticks: image.half(0x485bdc)?,
        },
        companion_normal_selection: profile::CompanionNormalSelection {
            airborne_target_height: image.double_as_float(0x882968)?,
        },
        entry: profile::Entry {
            // Playback doubles the entry clips' 60 Hz rate.
            replacement_motion_rate: image.float(0x72f3b8)?,
            fade_color: *image.bytes(0x47e512)?,
        },
        death_voice_pairs,
        affinity_voice: Some(battle_rules::AffinityVoice {
            center: characters::source_key(PartyCharacterId::Lloyd.into())?,
            among: PartyCharacterId::ALL
                .into_iter()
                .filter(|&id| id != PartyCharacterId::Lloyd)
                .map(|id| characters::source_key(id.into()))
                .collect::<Result<_>>()?,
        }),
        elemental_contact_sounds: elements.into(),
        weapon_contact_sounds,
        lethal_rescue_names: rescue_names(library)?.into(),
    };
    party.validate()?;
    library.save(battle_rules::PARTY, &party)
}

/// Colette has shorter lines for Holy Song and Judgment in both releases.
pub fn colette_fallbacks(
    policy: &mut VoicePolicy,
    ticks: impl Fn(BattleStream) -> Result<u16>,
) -> Result<()> {
    use BattleSequenceId::{HolySong, Judgment};
    use BattleStream::{ColetteHolySongFallback, ColetteJudgmentFallback};
    for (sequence, stream) in [
        (HolySong, ColetteHolySongFallback),
        (Judgment, ColetteJudgmentFallback),
    ] {
        let row = policy
            .techniques
            .entry(sequence.raw())
            .or_insert(policy.default);
        row.fallback = Some(stream.into());
        row.fallback_ticks = ticks(stream)?;
    }
    Ok(())
}

/// Resonance's fixed envelope for model-less movement, framing and shadows.
/// Steam uses posed MO and DM markers for collision, with no standing capsule.
pub fn body_collider(original: PartyCharacterId) -> profile::StandingCollider {
    if matches!(original, PartyCharacterId::Genis | PartyCharacterId::Presea) {
        profile::StandingCollider {
            radius: 24.,
            height: 110.,
        }
    } else {
        profile::StandingCollider {
            radius: 30.,
            height: 150.,
        }
    }
}
