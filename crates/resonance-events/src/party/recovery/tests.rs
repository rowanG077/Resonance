use super::*;
use crate::SavedProgress;
use crate::party::tests::key;
use resonance_content::{
    arte::document::Entry as ArteEntry, characters::Entry as CharacterEntry, cooking::Recipe,
    items::Entry as ItemEntry,
};
use serde_json::{Value, json};

fn saved(data: &SessionData) -> Value {
    serde_json::to_value(SavedProgress::new(
        Party::new(data, Default::default()).unwrap(),
    ))
    .unwrap()
}

fn load(value: Value, data: &SessionData) -> anyhow::Result<Party> {
    // Exercise JSON byte decoding as well as admission, including values too
    // large for the serialized field's Rust storage type.
    let saved: SavedProgress = serde_json::from_slice(&serde_json::to_vec(&value)?)?;
    Ok(saved.into_state(data)?.party.unwrap())
}

#[test]
fn horizontal_assignments_conflict_only_on_the_same_character() -> anyhow::Result<()> {
    use resonance_content::input::{ArteBinding, AxisDirection::*, InputChord, PhysicalInput};
    let mut data = super::super::tests::data();
    data.characters.get_mut(&key(0)).unwrap().allowed_techniques = vec![key(10), key(11)];
    for (left, right) in [
        (
            PhysicalInput::Axis(LeftLeft),
            PhysicalInput::Axis(LeftRight),
        ),
        (
            PhysicalInput::Key("ArrowLeft".into()),
            PhysicalInput::Key("ArrowRight".into()),
        ),
        (
            PhysicalInput::Button("DPadLeft".into()),
            PhysicalInput::Button("DPadRight".into()),
        ),
    ] {
        for other_member in [0, 1] {
            let mut party = Party::new(&data, Default::default())?;
            party.members[0].techniques.extend([key(10), key(11)]);
            party.members[other_member].techniques.insert(key(10));
            let chord = |input| InputChord(vec![PhysicalInput::Button("East".into()), input]);
            party.members[0].arte_bindings.push(ArteBinding {
                caster: None,
                technique: key(11),
                chord: chord(left.clone()),
            });
            party.members[other_member].arte_bindings.push(ArteBinding {
                caster: None,
                technique: key(10),
                chord: chord(right.clone()),
            });
            assert_eq!(party.validate(&data).is_err(), other_member == 0);
            let value = serde_json::to_value(SavedProgress::new(party))?;
            assert_eq!(load(value, &data).is_err(), other_member == 0);
        }
    }
    Ok(())
}

#[test]
fn invalid_saved_arte_assignments_are_rejected() -> anyhow::Result<()> {
    use resonance_content::input::{ArteBinding, AxisDirection::*, InputChord, PhysicalInput};
    let mut data = super::super::tests::data();
    data.characters.get_mut(&key(0)).unwrap().allowed_techniques = vec![key(10), key(11)];
    for (technique, axis) in [(999, LeftRight), (10, LeftRight), (11, LeftLeft)] {
        let mut party = Party::new(&data, Default::default())?;
        party.members[0].techniques.extend([key(10), key(11)]);
        let chord = |axis| {
            InputChord(vec![
                PhysicalInput::Button("East".into()),
                PhysicalInput::Axis(axis),
            ])
        };
        party.members[0].arte_bindings = vec![
            ArteBinding {
                caster: None,
                technique: key(10),
                chord: chord(LeftLeft),
            },
            ArteBinding {
                caster: None,
                technique: key(technique),
                chord: chord(axis),
            },
        ];
        let value = serde_json::to_value(SavedProgress::new(party))?;
        assert!(load(value, &data).is_err());
    }
    Ok(())
}

#[test]
fn combined_stick_assignments_are_rejected_on_load() -> anyhow::Result<()> {
    use resonance_content::input::{ArteBinding, AxisDirection::*, InputChord, PhysicalInput};
    let mut data = super::super::tests::data();
    data.characters.get_mut(&key(0)).unwrap().allowed_techniques = vec![key(10), key(11)];
    let mut party = Party::new(&data, Default::default())?;
    party.members[0].techniques.extend([key(10), key(11)]);
    party.members[0].arte_bindings = vec![ArteBinding {
        caster: None,
        technique: key(10),
        chord: InputChord(vec![
            PhysicalInput::Button("East".into()),
            PhysicalInput::Axis(LeftLeft),
            PhysicalInput::Axis(LeftUp),
        ]),
    }];
    assert!(party.validate(&data).is_err());
    let value = serde_json::to_value(SavedProgress::new(party))?;
    assert!(load(value, &data).is_err());
    Ok(())
}

#[test]
fn integer_amounts_beyond_64_bits_recover_without_float_rounding() -> anyhow::Result<()> {
    let data = super::super::tests::data();
    let original = serde_json::to_string(&saved(&data))?;
    for (amount, expected) in [
        (99_999_999_999_999_999_999_i128, 99_999_999),
        (-99_999_999_999_999_999_999_i128, 0),
        (i128::MAX, 99_999_999),
        (i128::MIN, 0),
    ] {
        // Encode the integer directly: serde_json::Value would first narrow it
        // to a float, losing the original integer token before save decoding.
        let edited = original.replace("\"gald\":0", &format!("\"gald\":{amount}"));
        let progress: SavedProgress = serde_json::from_str(&edited)?;
        let party = progress.into_state(&data)?.party.unwrap();
        assert_eq!(party.gald, expected);
    }
    Ok(())
}

#[test]
fn experience_recovers_to_its_gameplay_cap_and_stays_stable_on_gain() -> anyhow::Result<()> {
    let data = super::super::tests::data();
    for (edited, expected) in [
        (-1_i128, 0),
        (0, 0),
        (123_456, 123_456),
        (9_999_999, 9_999_999),
        (10_000_000, 9_999_999),
        (9_999_999_999, 9_999_999),
        (i128::from(u64::MAX), 9_999_999),
    ] {
        let mut value = saved(&data);
        // Include a reserve character as well as the field leader.
        for index in [0, 8] {
            value["party"]["members"][index]["experience"] = json!(edited);
        }
        let mut party = load(value, &data)?;
        for index in [0, 8] {
            assert_eq!(party.members[index].experience, expected);
        }
        party
            .gain_experience(&data, 0, 0, [0; 7], |_| Ok(true), || 0)
            .map_err(anyhow::Error::msg)?;
        assert_eq!(party.members[0].experience, expected);
    }
    Ok(())
}

#[test]
fn edited_amounts_recover_through_normal_save_admission() -> anyhow::Result<()> {
    let data = super::super::tests::data();
    let mut value = saved(&data);
    let party = &mut value["party"];
    party["gald"] = json!(u64::MAX);
    party["grade_hundredths"] = json!(1_000_000_000);
    party["game_clears"] = json!(1000);
    party["unison_gauge"] = json!(999);
    party["items"] = json!({(key::<ItemEntry>(1).as_str()):99999,(key::<ItemEntry>(2).as_str()):0,(key::<ItemEntry>(3).as_str()):999});
    party["recent_items"] = json!(vec![key::<ItemEntry>(1); 40]);
    party["encounter_modifier"] = json!({"rate": 1, "remaining": 99999});
    let member = &mut party["members"][0];
    member["hp"] = json!(99999);
    member["tp"] = json!(99999);
    member["level"] = json!(999);
    member["overlimit"] = json!(999);
    member["technique_balance"] = json!(-1000);
    member["cooking"] = json!(
        (0..resonance_content::menu_data::RECIPE_COUNT)
            .map(|id| (key::<Recipe>(id as u16), 999))
            .collect::<std::collections::BTreeMap<_, _>>()
    );
    member["technique_uses"] = json!({(key::<ArteEntry>(10).as_str()):999999});
    party["members"][1]["base_stats"] = json!(([999999; 7]));
    party["battles"]["total"] = json!(999999);
    party["battles"]["hunting_streak"] = json!(999);
    party["battles"]["deaths"] = json!(
        (0..9)
            .map(|id| (key::<CharacterEntry>(id), 999))
            .collect::<std::collections::BTreeMap<_, _>>()
    );
    party["battles"]["grade"] = json!(i64::MIN);

    let mut party = load(value, &data)?;
    assert_eq!(
        (party.gald, party.grade_hundredths),
        (99_999_999, 99_999_999)
    );
    assert_eq!((party.game_clears, party.unison_gauge), (100, 200));
    assert_eq!(party.items, [(key(1), 20), (key(3), 1)].into());
    assert_eq!(party.recent_items.len(), 32);
    assert_eq!(party.encounter_modifier.as_ref().unwrap().remaining, 3600);
    let member = &party.members[0];
    assert_eq!((member.hp, member.tp), (100, 20));
    assert_eq!(
        (member.level, member.overlimit, member.technique_balance),
        (4, 100, -100)
    );
    assert_eq!(
        member.cooking,
        (0..resonance_content::menu_data::RECIPE_COUNT)
            .map(|id| (key(id as u16), 8))
            .collect::<std::collections::BTreeMap<_, _>>()
    );
    assert_eq!(
        member.technique_uses[&key(10)],
        resonance_content::arte::MAX_USES
    );
    assert_eq!(
        party.members[1].base_stats,
        [9999, 999, 32767, 32767, 32767, 32767, 32767]
    );
    assert_eq!(
        (party.battles.total, party.battles.hunting_streak),
        (9999, u8::MAX)
    );
    assert_eq!(
        party.battles.deaths,
        (0..9).map(|id| (key(id), 250)).collect()
    );
    assert_eq!(party.battles.grade, i32::MIN);
    // Repeating admission cannot change an already repaired save.
    let repaired = serde_json::to_value(&party)?;
    party.recover(&data)?;
    assert_eq!(serde_json::to_value(&party)?, repaired);
    Ok(())
}

#[test]
fn zero_and_negative_amounts_do_not_revive_or_invent_items() -> anyhow::Result<()> {
    let data = super::super::tests::data();
    let mut value = saved(&data);
    value["party"]["gald"] = json!(-10);
    value["party"]["items"] = json!({(key::<ItemEntry>(1).as_str()):-10});
    value["party"]["members"][0]["hp"] = json!(0);
    value["party"]["members"][0]["tp"] = json!(-10);
    value["party"]["members"][0]["level"] = json!(0);
    value["party"]["encounter_modifier"] = json!({"rate": 1, "remaining": 0});
    let party = load(value, &data)?;
    assert_eq!(party.gald, 0);
    assert!(party.items.is_empty());
    assert_eq!(
        (
            party.members[0].hp,
            party.members[0].tp,
            party.members[0].level
        ),
        (0, 0, 1)
    );
    assert!(party.encounter_modifier.is_none());
    Ok(())
}

#[test]
fn item_recovery_honors_new_game_plus_and_unique_items() -> anyhow::Result<()> {
    let data = super::super::tests::data();
    let mut value = saved(&data);
    value["party"]["new_game_plus"]["benefits"] = json!(["thirty_items"]);
    value["party"]["items"] =
        json!({(key::<ItemEntry>(1).as_str()):999,(key::<ItemEntry>(3).as_str()):999});
    let party = load(value, &data)?;
    assert_eq!(party.items, [(key(1), 30), (key(3), 1)].into());
    Ok(())
}

#[test]
fn recovery_uses_equipment_and_ex_skill_vital_bonuses() -> anyhow::Result<()> {
    use resonance_content::menu_data::{ExStat, ExStatBonus, Item};
    let mut data = super::super::tests::data();
    let mut menu = super::super::tests::technique_menu();
    menu.ex_skills
        .skills
        .get_mut(&key(31))
        .unwrap()
        .stat_bonuses = vec![
        ExStatBonus {
            stat: ExStat::MaxHp,
            percent: 50,
        },
        ExStatBonus {
            stat: ExStat::MaxTp,
            percent: 50,
        },
    ];
    let mut item: Item = serde_json::from_value(json!({
        "category": 0, "battle_usable": false, "equipment_stats": ([0; 7]),
        "price": 0, "transforms_to": null, "field_use": null, "attention": null
    }))?;
    item.properties.stat_bonuses = vec![
        ExStatBonus {
            stat: ExStat::MaxHp,
            percent: 25,
        },
        ExStatBonus {
            stat: ExStat::MaxTp,
            percent: 25,
        },
    ];
    menu.items = data
        .items
        .keys()
        .cloned()
        .map(|key| (key, item.clone()))
        .collect();
    data.rules = Some(std::sync::Arc::new(menu));
    let mut value = saved(&data);
    value["party"]["members"][0]["ex_gems"] = json!([1, 0, 0, 0]);
    value["party"]["members"][0]["ex_skills"] = json!([
        key::<resonance_content::ex_skills::Skill>(31),
        null,
        null,
        null
    ]);
    value["party"]["members"][0]["equipment"] =
        json!([key::<ItemEntry>(1), null, null, null, null, null]);
    value["party"]["members"][0]["hp"] = json!(9999);
    value["party"]["members"][0]["tp"] = json!(9999);
    let party = load(value, &data)?;
    assert_eq!((party.members[0].hp, party.members[0].tp), (175, 35));
    let mut without = data.clone();
    std::sync::Arc::make_mut(without.rules.as_mut().unwrap())
        .ex_skills
        .characters
        .remove(&key(0));
    let round_trip =
        |party, data: &SessionData| load(serde_json::to_value(SavedProgress::new(party))?, data);
    let parked = round_trip(party, &without)?;
    assert_eq!(parked.members[0].ex_gems, [0; 4]);
    let restored = round_trip(round_trip(parked, &without)?, &data)?;
    assert_eq!(restored.members[0].ex_gems, [1, 0, 0, 0]);
    assert_eq!(restored.members[0].ex_skills[0], Some(key(31)));
    Ok(())
}

fn doll_session() -> anyhow::Result<SessionData> {
    use resonance_content::session::NARIKIRI_KIND;

    let mut data = super::super::tests::data();
    let mut menu = super::super::tests::technique_menu();
    let doll = key::<ItemEntry>(3);
    let base = key::<ArteEntry>(0);
    let variant = key::<ArteEntry>(1);
    let hidden = key::<ArteEntry>(2);
    let reward = key::<ArteEntry>(3);
    // The first wearer can also learn the finisher's key outside the doll.
    data.characters
        .get_mut(&key(0))
        .unwrap()
        .allowed_techniques
        .push(hidden.clone());
    data.items.get_mut(&doll).unwrap().equipment_kind = Some(NARIKIRI_KIND);
    data.initial.items.insert(doll.clone(), 1);
    data.initial.formation.push(key(1));
    menu.techniques.get_mut(&variant).unwrap().elemental = true;
    let board = &menu.ex_skills.characters[&key(0)];
    menu.items.insert(
        doll.clone(),
        serde_json::from_value(json!({
            "category": symphonia_constants::ItemCategory::Doll.raw(),
            "battle_usable": false, "equipment_stats": [0,0,0,0,0,0,0], "price": 0,
            "properties": {"battle_form": {
                "model": "battle/party/test", "profile": "battle/profiles/test",
                "overlimit_links": [{"after": [base], "finisher": hidden, "hold_attack": true}],
                "artes": [base, variant, hidden, reward], "guard": base, "normal_combo_limit": 3,
                "shortcuts": [base, null, null, null],
                "ex_skills": {
                    "name": "Test", "board": board,
                    "initial": board.levels.each_ref().map(|level| &level[0])
                }
            }}
        }))?,
    );
    let form = menu
        .items
        .get_mut(&doll)
        .unwrap()
        .properties
        .battle_form
        .as_mut()
        .unwrap();
    form.hidden.insert(hidden);
    form.learnable.extend([variant, reward]);
    data.rules = Some(std::sync::Arc::new(menu));
    Ok(data)
}

#[test]
fn doll_field_casts_and_spell_costs_follow_the_active_wearer() -> anyhow::Result<()> {
    use resonance_content::{menu_data::ex_effect as ex, session::NARIKIRI_SLOT};
    use symphonia_constants::ServiceCue;

    let mut data = doll_session()?;
    let doll = key::<ItemEntry>(3);
    let first_aid = key::<ArteEntry>(4);
    let spell = key::<ArteEntry>(5);
    let attack = key::<ArteEntry>(6);
    let personal_heal = key::<ArteEntry>(7);
    let menu = std::sync::Arc::make_mut(data.rules.as_mut().unwrap());
    let form = menu.items[&doll].properties.battle_form.as_mut().unwrap();
    form.artes
        .extend([first_aid.clone(), spell.clone(), attack.clone()]);
    for id in [&first_aid, &spell, &attack] {
        menu.techniques[id].tp = 13;
    }
    menu.techniques[&spell].field_use = None;
    menu.techniques[&attack].spell = false;
    menu.ex_skills
        .skills
        .get_mut(&key(31))
        .unwrap()
        .effects
        .extend([ex::PHYSICAL_ARTE_BOOST, ex::TP_COST_REDUCTION]);
    menu.items.insert(
        key(1),
        serde_json::from_value(json!({
            "category":0, "battle_usable":false, "equipment_stats":[0,0,0,0,0,0,0],
            "price":0, "properties":{"tp_discount":"third"}
        }))?,
    );
    data.characters.get_mut(&key(1)).unwrap().equipment[0] = Some(key(1));
    let caster = data.characters.get_mut(&key(0)).unwrap();
    caster.allowed_techniques.push(personal_heal.clone());
    caster.techniques.insert(personal_heal.clone());
    let mut party = Party::new(&data, Default::default())?;
    let menu = data.rules.as_ref().unwrap();
    party.members[0].hp = 1;
    assert!(party.equip_slot(&data, 0, NARIKIRI_SLOT, Some(&doll))?);
    assert_eq!(party.members[0].technique_cost(menu, &first_aid, true), 1);
    assert_eq!(party.members[0].technique_cost(menu, &spell, false), 12);
    assert_eq!(party.members[0].technique_cost(menu, &attack, false), 15);
    assert_eq!(
        party
            .cast_technique(menu, 0, 0, &personal_heal, true)
            .unwrap(),
        None
    );
    assert_eq!(
        party.cast_technique(menu, 0, 0, &first_aid, false).unwrap(),
        Some(ServiceCue::Recovery)
    );
    assert_eq!((party.members[0].hp, party.members[0].tp), (31, 8));

    assert!(party.equip_slot(&data, 0, NARIKIRI_SLOT, None)?);
    assert!(party.equip_slot(&data, 1, NARIKIRI_SLOT, Some(&doll))?);
    party.members[0].tp = 13;
    assert_eq!(
        party.cast_technique(menu, 0, 0, &first_aid, false).unwrap(),
        None
    );
    // The second wearer's gear reduces 13 to 8 before Technical reduces it to 7.
    assert_eq!(party.members[1].technique_cost(menu, &spell, false), 7);
    assert_eq!(party.members[1].technique_cost(menu, &attack, false), 10);
    party.members[1].tp = 7;
    assert_eq!(
        party.cast_technique(menu, 1, 0, &first_aid, false).unwrap(),
        Some(ServiceCue::Recovery)
    );
    assert_eq!((party.members[0].hp, party.members[0].tp), (61, 13));
    assert_eq!(party.members[1].tp, 0);
    party.validate(&data)
}

#[test]
fn doll_progress_follows_the_item_through_save_and_transfer() -> anyhow::Result<()> {
    use resonance_content::input::{InputChord, PhysicalInput};
    use resonance_content::session::NARIKIRI_SLOT;

    let data = doll_session()?;
    let doll = key::<ItemEntry>(3);
    let base = key::<ArteEntry>(0);
    let variant = key::<ArteEntry>(1);
    let hidden = key::<ArteEntry>(2);
    let reward = key::<ArteEntry>(3);
    let mut party = Party::new(&data, Default::default())?;
    assert!(party.equip_slot(&data, 0, NARIKIRI_SLOT, Some(&doll))?);
    assert_eq!(party.members[0].active_shortcuts()[0], Some(base.clone()));
    assert!(!party.members[0].active_arte(&variant));
    assert!(!party.members[0].active_arte(&hidden));
    assert!(!party.members[0].active_arte(&reward));
    let command = TechniqueShortcut {
        character: key(0),
        technique: variant.clone(),
    };
    let chord = InputChord(vec![PhysicalInput::Key("F11".into())]);
    assert!(
        party
            .record_arte_binding(1, command.clone(), chord.clone(), None)
            .is_err()
    );
    let progress = party.members[0].doll_progress.as_mut().unwrap();
    progress.learned.extend([variant.clone(), reward.clone()]);
    progress.uses.insert(base.clone(), 42);
    progress.skills[0] = Some(key(32));
    party.members[0].set_active_shortcuts([
        Some(variant.clone()),
        Some(reward.clone()),
        None,
        None,
    ]);
    party
        .record_arte_binding(1, command.clone(), chord, None)
        .map_err(anyhow::Error::msg)?;
    let available = |party: &Party| {
        let owner = &party.members[1];
        let binding = owner
            .recorded_binding(&command.character, &command.technique)
            .unwrap();
        party.active_binding_caster(owner, binding).is_some()
    };
    assert!(available(&party));
    assert!(party.equip_slot(&data, 0, NARIKIRI_SLOT, None)?);
    assert!(!available(&party));
    assert!(!party.members[0].active_arte(&variant));
    assert!(party.members[0].technique_uses.is_empty());

    let mut party = load(serde_json::to_value(SavedProgress::new(party))?, &data)?;
    assert!(party.equip_slot(&data, 1, NARIKIRI_SLOT, Some(&doll))?);
    let wearer = &party.members[1];
    assert!(wearer.active_arte(&variant));
    assert_eq!(wearer.active_shortcuts()[0], Some(variant.clone()));
    assert_eq!(wearer.active_skills()[0], Some(key(32)));
    assert_eq!(wearer.doll_progress.as_ref().unwrap().uses[&base], 42);
    assert!(wearer.techniques.is_empty());
    // The command still addresses the original caster, even when its owner wears the doll.
    assert!(!available(&party));
    party.validate(&data)?;
    // Progress from an uninstalled mod stays dormant until that mod returns.
    let absent = key::<ItemEntry>(97);
    let unknown = key::<ArteEntry>(999);
    party
        .stored_dolls
        .entry(absent.clone())
        .or_default()
        .learned
        .insert(unknown.clone());
    party.forget_elemental_artes();
    assert!(party.members[1].recorded_bindings().next().is_none());
    assert!(party.stored_dolls[&absent].learned.contains(&unknown));
    let wearer = &party.members[1];
    assert!(!wearer.active_arte(&variant));
    assert!(!wearer.active_arte(&hidden));
    assert!(wearer.active_arte(&reward));
    assert_eq!(wearer.active_shortcuts(), [None, Some(reward), None, None]);
    party.validate(&data)
}

#[test]
fn linked_finishers_keep_usage_but_lose_old_assignments_on_load() -> anyhow::Result<()> {
    use resonance_content::input::{ArteBinding, InputChord, PhysicalInput};
    use resonance_content::session::NARIKIRI_SLOT;

    let data = doll_session()?;
    let doll = key::<ItemEntry>(3);
    let mut party = Party::new(&data, Default::default())?;
    assert!(party.equip_slot(&data, 0, NARIKIRI_SLOT, Some(&doll))?);
    let base = key::<ArteEntry>(0);
    let finisher = key::<ArteEntry>(2);
    let shortcut = |technique| TechniqueShortcut {
        character: key(0),
        technique,
    };
    assert!(!party.members[0].active_arte(&finisher));
    for (member, slot) in [(0, 1), (1, 4)] {
        assert!(
            party
                .assign_technique(member, slot, Some(shortcut(finisher.clone())))
                .is_err()
        );
    }

    // Simulate a save made when both artes could be assigned directly.
    let wearer = &mut party.members[0];
    let progress = wearer.doll_progress.as_mut().unwrap();
    progress.arte_bindings.push(ArteBinding {
        chord: InputChord::shortcut(1).unwrap(),
        technique: finisher.clone(),
        caster: None,
    });
    progress.uses.insert(finisher.clone(), 42);
    for (technique, button) in [(&base, "F10"), (&finisher, "F11")] {
        wearer.disabled_techniques.insert(technique.clone());
        wearer.arte_bindings.push(ArteBinding {
            caster: None,
            technique: technique.clone(),
            chord: InputChord(vec![PhysicalInput::Key(button.into())]),
        });
    }
    for (slot, technique) in [(4, finisher.clone()), (5, base.clone())] {
        party.members[1].arte_bindings.push(ArteBinding {
            chord: InputChord::shortcut(slot).unwrap(),
            technique,
            caster: Some(key(0)),
        });
    }
    let mut party = load(serde_json::to_value(SavedProgress::new(party))?, &data)?;
    let wearer = &party.members[0];
    assert_eq!(
        wearer.active_shortcuts(),
        [Some(base.clone()), None, None, None]
    );
    assert_eq!(wearer.doll_progress.as_ref().unwrap().uses[&finisher], 42);
    assert!(party.equip_slot(&data, 0, NARIKIRI_SLOT, None)?);
    let party = load(serde_json::to_value(SavedProgress::new(party))?, &data)?;
    let owner = &party.members[0];
    assert_eq!(owner.disabled_techniques, [base.clone()].into());
    assert_eq!(owner.arte_bindings.len(), 1);
    assert_eq!(owner.arte_bindings[0].technique, base);
    assert_eq!(
        party.members[1].assist_shortcuts(),
        [None, Some(shortcut(base))]
    );
    Ok(())
}

#[test]
fn shared_arte_assignments_wait_for_a_bindable_doll_to_return() -> anyhow::Result<()> {
    use resonance_content::input::{InputChord, PhysicalInput};
    use resonance_content::session::NARIKIRI_SLOT;
    use std::sync::Arc;

    let mut data = doll_session()?;
    let linked = key::<ItemEntry>(3);
    let ordinary = key::<ItemEntry>(4);
    let shared = key::<ArteEntry>(2);
    data.items
        .insert(ordinary.clone(), data.items[&linked].clone());
    data.initial.items.insert(ordinary.clone(), 1);
    let rules = Arc::make_mut(data.rules.as_mut().unwrap());
    let mut item = rules.items[&linked].clone();
    let form = item.properties.battle_form.as_mut().unwrap();
    form.overlimit_links.clear();
    form.hidden.clear();
    rules.items.insert(ordinary.clone(), item);

    let mut party = Party::new(&data, Default::default())?;
    assert!(party.equip_slot(&data, 0, NARIKIRI_SLOT, Some(&ordinary))?);
    let chord = InputChord(vec![PhysicalInput::Key("F11".into())]);
    let assist = TechniqueShortcut {
        character: key(0),
        technique: shared.clone(),
    };
    assert_eq!(
        party.assign_arte_binding(0, shared.clone(), chord.clone()),
        Ok(true)
    );
    assert_eq!(party.assign_technique(1, 4, Some(assist.clone())), Ok(true));
    party.members[0].disabled_techniques.insert(shared.clone());
    party.validate(&data)?;

    let mut reduced = data.clone();
    for doll in [ordinary, linked] {
        reduced.items.remove(&doll);
        reduced.initial.items.remove(&doll);
        Arc::make_mut(reduced.rules.as_mut().unwrap())
            .items
            .shift_remove(&doll);
        party = load(serde_json::to_value(SavedProgress::new(party))?, &reduced)?;
        assert!(party.members[0].arte_bindings.is_empty());
        assert!(!party.members[0].disabled_techniques.contains(&shared));
        assert_eq!(party.members[1].assist_shortcuts()[0], None);
    }
    let party = load(serde_json::to_value(SavedProgress::new(party))?, &data)?;
    assert_eq!(party.arte_binding_target(0, &chord), Some(assist.clone()));
    assert!(party.members[0].disabled_techniques.contains(&shared));
    assert_eq!(party.members[1].assist_shortcuts()[0], Some(assist));
    Ok(())
}

#[test]
fn a_naturally_learned_finisher_keeps_its_dormant_assignments() -> anyhow::Result<()> {
    use resonance_content::session::NARIKIRI_SLOT;

    let data = doll_session()?;
    let doll = key::<ItemEntry>(3);
    let finisher = key::<ArteEntry>(2);
    let mut party = Party::new(&data, Default::default())?;
    party.members[0].techniques.insert(finisher.clone());
    party.members[0]
        .disabled_techniques
        .insert(finisher.clone());
    let assist = TechniqueShortcut {
        character: key(0),
        technique: finisher.clone(),
    };
    assert_eq!(party.assign_technique(1, 4, Some(assist.clone())), Ok(true));
    assert!(party.equip_slot(&data, 0, NARIKIRI_SLOT, Some(&doll))?);
    let mut party = load(serde_json::to_value(SavedProgress::new(party))?, &data)?;
    assert!(!party.members[0].active_arte(&finisher));
    assert!(party.equip_slot(&data, 0, NARIKIRI_SLOT, None)?);
    assert!(party.members[0].active_arte(&finisher));
    assert!(party.members[0].disabled_techniques.contains(&finisher));
    assert_eq!(party.members[1].assist_shortcuts()[0], Some(assist));
    Ok(())
}

#[test]
fn valid_saves_are_unchanged_and_structural_errors_still_fail() -> anyhow::Result<()> {
    let data = super::super::tests::data();
    let original = saved(&data);
    let party = load(original.clone(), &data)?;
    assert_eq!(serde_json::to_value(&party)?, original["party"]);
    let mut localized = original.clone();
    let preset = resonance_content::menu_data::StrategyPreset {
        name: "Défense renforcée".into(),
        members: party
            .members
            .iter()
            .map(|m| (m.character.clone(), m.strategy))
            .collect(),
    };
    localized["party"]["strategy_presets"] = json!(vec![preset; 3]);
    localized["party"]["strategy_presets"][1]
        .as_object_mut()
        .unwrap()
        .remove("name");
    assert_eq!(
        serde_json::to_value(load(localized.clone(), &data)?)?,
        localized["party"]
    );
    let mut empty = original.clone();
    empty["party"]["formation"] = json!([]);
    empty["party"]["field_leader"] = json!(null);
    assert!(load(empty, &data).is_err());
    let mut incomplete = original.clone();
    incomplete["party"]["strategy_presets"] = json!(vec![json!({"name":"Rush","members":{}}); 3]);
    assert!(load(incomplete, &data).is_err());
    for (path, invalid) in [
        ("/party/formation", json!([key::<CharacterEntry>(99)])),
        ("/party/members", json!([])),
        ("/script_globals", json!([])),
        ("/party/gald", json!("999999999")),
        ("/party/members/0/tp", json!(1.5)),
        ("/party/members/0/tp", json!(1.0)),
        ("/party/members/0/base_stats", json!([100, 20])),
    ] {
        let mut edited = original.clone();
        *edited.pointer_mut(path).unwrap() = invalid;
        assert!(load(edited, &data).is_err(), "{path}");
    }
    Ok(())
}

#[test]
fn disabled_content_survives_resaving_without_replacing_new_choices() -> anyhow::Result<()> {
    use resonance_content::input::{ArteBinding, InputChord, PhysicalInput};
    let mut data = super::super::tests::data();
    data.characters
        .get_mut(&key(0))
        .unwrap()
        .allowed_techniques
        .push(key(11));
    let mut party = Party::new(&data, Default::default())?;
    party.formation = vec![key(1), key(0)];
    party.field_leader = Some(key(1));
    party.cooking.chef = key(1);
    party.items.insert(key(1), 3);
    let member = &mut party.members[0];
    member.equipment[0] = Some(key(1));
    member.techniques.extend([key(10), key(11)]);
    member.technique_uses.insert(key(11), 73);
    member.disabled_techniques.insert(key(11));
    member.set_active_shortcuts([Some(key(11)), None, None, None]);
    member.unison_arte = Some(key(11));
    let chord = InputChord(vec![PhysicalInput::Button("East".into())]);
    member.arte_bindings.push(ArteBinding {
        caster: None,
        technique: key(11),
        chord: chord.clone(),
    });
    party
        .assign_technique(
            2,
            4,
            Some(TechniqueShortcut {
                character: key(0),
                technique: key(11),
            }),
        )
        .map_err(anyhow::Error::msg)?;
    let command = TechniqueShortcut {
        character: key(0),
        technique: key(10),
    };
    let button = InputChord(vec![PhysicalInput::Key("F11".into())]);
    party
        .record_arte_binding(1, command, button, None)
        .map_err(anyhow::Error::msg)?;
    party.validate(&data)?;
    let mut base = data.clone();
    base.characters.remove(&key(1));
    base.items.remove(&key(1));
    base.characters
        .get_mut(&key(0))
        .unwrap()
        .allowed_techniques
        .pop();
    let round_trip =
        |party, data: &SessionData| load(serde_json::to_value(SavedProgress::new(party))?, data);
    let mut party = round_trip(party, &base)?;
    // The absent character's command must not outlive the caster's knowledge.
    let mut forgotten = party.clone();
    forgotten.remove_technique(0, &key(10));
    assert!(
        round_trip(forgotten, &data)?.members[1]
            .arte_bindings
            .is_empty()
    );
    let mut cleared = party.clone();
    base.initial.members.retain(|id| id != &key(1));
    cleared.new_game_plus.purchases = Some([resonance_content::grade::Benefit::Tech].into());
    cleared.start_new_game_plus(&base)?;
    let carried = round_trip(cleared, &data)?;
    assert!(carried.members[0].techniques.contains(&key(11)));
    assert!(carried.members[0].technique_uses.is_empty());
    assert_eq!(carried.formation, base.initial.formation);
    assert!(carried.member(&key(1)).is_some());
    assert_eq!(party.formation, [key(0)]);
    assert_eq!(party.field_leader, Some(key(0)));
    assert_eq!(party.cooking.chef, key(0));
    assert!(party.items.is_empty());
    assert_eq!(party.member(&key(2)).unwrap().assist_shortcuts()[0], None);
    let member = &mut party.members[0];
    assert_eq!(member.equipment[0], None);
    assert_eq!(member.techniques, [key(10)].into());
    assert!(member.arte_bindings.is_empty());
    member.equipment[0] = Some(key(2));
    member.set_active_shortcuts([Some(key(10)), None, None, None]);
    member.arte_bindings.push(ArteBinding {
        caster: None,
        technique: key(10),
        chord,
    });
    let party = round_trip(round_trip(party, &base)?, &data)?;
    assert!(party.formation.contains(&key(1)));
    assert_eq!(party.items[&key(1)], 4);
    let member = &party.members[0];
    assert_eq!(member.equipment[0], Some(key(2)));
    assert_eq!(member.active_shortcuts()[0], Some(key(10)));
    assert_eq!(member.arte_bindings.len(), 2);
    assert_eq!(
        member.recorded_bindings().next().unwrap().technique,
        key(10)
    );
    assert_eq!(member.unison_arte, Some(key(11)));
    assert_eq!(member.technique_uses[&key(11)], 73);
    assert!(member.disabled_techniques.contains(&key(11)));
    assert!(party.member(&key(2)).unwrap().assist_shortcuts()[0].is_some());
    assert!(party.inactive.is_empty());
    Ok(())
}

#[test]
fn inactive_bindings_restore_in_order_when_the_arte_returns() -> anyhow::Result<()> {
    use resonance_content::input::{InputChord, PhysicalInput};
    let base = super::super::tests::data();
    let mut data = base.clone();
    let owner = key::<CharacterEntry>(0);
    let initial = data.characters.get_mut(&owner).unwrap();
    initial.allowed_techniques.push(key(11));
    initial.techniques.extend([key(10), key(11)]);
    initial.shortcuts[1] = Some(key(11));
    let mut party = Party::new(&data, Default::default())?;
    assert_eq!(party.members[0].active_shortcuts()[1], Some(key(11)));
    for (id, button) in [(11, "F12"), (10, "F11")] {
        let chord = InputChord(vec![PhysicalInput::Key(button.into())]);
        party
            .assign_arte_binding(0, key(id), chord)
            .map_err(anyhow::Error::msg)?;
    }
    let assist = TechniqueShortcut {
        character: owner.clone(),
        technique: key(11),
    };
    party
        .assign_technique(2, 5, Some(assist.clone()))
        .map_err(anyhow::Error::msg)?;
    let chord = InputChord(vec![PhysicalInput::Key("F12".into())]);
    party
        .record_arte_binding(2, assist.clone(), chord.clone(), None)
        .map_err(anyhow::Error::msg)?;
    let original = party.members[0].arte_bindings.clone();
    let parked = load(serde_json::to_value(SavedProgress::new(party))?, &base)?;
    assert_eq!(parked.members[0].active_shortcuts()[1], None);
    assert_eq!(parked.members[0].arte_bindings, original[2..]);
    assert_eq!(parked.members[2].assist_shortcuts()[1], None);
    assert_eq!(parked.arte_binding_target(2, &chord), None);
    let saved = serde_json::to_value(SavedProgress::new(parked))?;
    let mut invalid = saved.clone();
    invalid["party"]["inactive"]["loadouts"][owner.as_str()]["assist_shortcuts"] =
        json!([null, assist]);
    assert!(load(invalid, &base).is_err());
    let restored = load(saved, &data)?;
    assert!(restored.inactive.is_empty());
    assert_eq!(restored.members[0].arte_bindings, original);
    assert_eq!(
        restored.arte_binding_target(2, &chord),
        Some(assist.clone())
    );
    assert_eq!(restored.members[2].assist_shortcuts()[1], Some(assist));
    Ok(())
}

#[test]
fn partial_roster_restoration_preserves_battle_order() -> anyhow::Result<()> {
    let mut data = super::super::tests::data();
    let mut party = Party::new(&data, Default::default())?;
    let original: Vec<_> = (0..5).map(key).collect();
    party.formation = original.clone();
    let second = data.characters.remove(&key(1)).unwrap();
    let fourth = data.characters.remove(&key(3)).unwrap();
    let resume =
        |party, data: &SessionData| load(serde_json::to_value(SavedProgress::new(party))?, data);
    party = resume(party, &data)?;
    data.characters.insert(key(3), fourth);
    party = resume(party, &data)?;
    assert_eq!(party.formation, [key(0), key(2), key(3), key(4)]);
    data.characters.insert(key(1), second);
    party = resume(party, &data)?;
    assert_eq!(party.formation, original);
    assert!(
        party
            .members
            .iter()
            .map(|m| &m.character)
            .eq(&data.initial.members)
    );
    Ok(())
}

#[test]
fn optional_event_record_metadata_cannot_block_save_loading() -> anyhow::Result<()> {
    let data = super::super::tests::data();
    let mut value = saved(&data);
    value["tick"] = json!(50);
    value["event_records"] = json!({"12":{"value":2,"extra":3,"tick":99,"level":99,"recorded_at":-1},"201":{"value":1,"extra":0,"tick":1}});
    let progress: SavedProgress = serde_json::from_slice(&serde_json::to_vec(&value)?)?;
    let state = progress.into_state(&data)?;
    assert_eq!(state.event_records.len(), 1);
    let record = &state.event_records[&12];
    assert_eq!((record.value, record.extra, record.tick), (2, 3, 50));
    assert_eq!((record.level, record.recorded_at), (None, None));
    Ok(())
}
