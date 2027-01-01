use super::*;
use crate::SavedProgress;
use crate::party::tests::{cast, data, key, keys, roster, snapshot, table};
use resonance_content::observe;
use resonance_content::{
    arte::document::Entry as ArteEntry,
    characters::Entry as CharacterEntry,
    cooking::Recipe,
    input::{ArteBinding, AxisDirection::*, InputChord, PhysicalInput},
    items::Entry as ItemEntry,
    session::NARIKIRI_SLOT,
};
use serde_json::{Value, json};
use std::sync::Arc;
use symphonia_constants::ServiceCue::Recovery;

fn saved(data: &SessionData) -> Value {
    snapshot(&SavedProgress::new(roster(data)))
}

fn load(value: Value, data: &SessionData) -> anyhow::Result<Party> {
    // Exercise JSON byte decoding as well as admission, including values too
    // large for the serialized field's Rust storage type.
    let saved: SavedProgress = serde_json::from_slice(&serde_json::to_vec(&value)?)?;
    Ok(saved.into_state(data)?.story.party.unwrap())
}

fn round_trip(party: Party, data: &SessionData) -> anyhow::Result<Party> {
    load(serde_json::to_value(SavedProgress::new(party))?, data)
}

fn binding_party() -> (SessionData, Party) {
    let mut data = data();
    data.characters.get_mut(&key(0)).unwrap().allowed_techniques = vec![key(10), key(11)].into();
    let mut party = roster(&data);
    party.members[0]
        .training
        .techniques
        .extend([key(10), key(11)]);
    (data, party)
}

fn saved_binding(
    technique: ArteKey,
    chord: InputChord,
    caster: Option<CharacterKey>,
) -> ArteBinding {
    ArteBinding {
        technique,
        chord,
        caster,
    }
}

fn binding(technique: u16, input: PhysicalInput) -> ArteBinding {
    let chord = InputChord(vec![PhysicalInput::Button("East".into()), input]);
    saved_binding(key(technique), chord, None)
}

#[test]
fn horizontal_assignments_conflict_only_on_the_same_character() -> anyhow::Result<()> {
    use PhysicalInput::{Axis, Button, Key};
    for (left, right) in [
        (Axis(LeftLeft), Axis(LeftRight)),
        (Key("ArrowLeft".into()), Key("ArrowRight".into())),
        (Button("DPadLeft".into()), Button("DPadRight".into())),
    ] {
        for other_member in [0, 1] {
            let (data, mut party) = binding_party();
            party.members[other_member]
                .training
                .techniques
                .insert(key(10));
            for (index, arte, input) in [(0, 11, &left), (other_member, 10, &right)] {
                party.members[index]
                    .training
                    .arte_bindings
                    .push(binding(arte, input.clone()));
            }
            assert_eq!(party.validate(&data).is_err(), other_member == 0);
            assert_eq!(round_trip(party, &data).is_err(), other_member == 0);
        }
    }
    Ok(())
}

#[test]
fn invalid_saved_arte_assignments_are_rejected() -> anyhow::Result<()> {
    use PhysicalInput::Axis;
    for (technique, axis) in [(999, LeftRight), (10, LeftRight), (11, LeftLeft)] {
        let (data, mut party) = binding_party();
        party.members[0].training.arte_bindings =
            vec![binding(10, Axis(LeftLeft)), binding(technique, Axis(axis))];
        let saved: Party = super::super::tests::round_trip(&party);
        assert!(saved.validate(&data).is_err(), "arte {technique}");
        let recovered = round_trip(saved, &data);
        if technique == 999 {
            // An absent mod's assignment is invalid live but survives in the save.
            let recovered = recovered?;
            observe!(
                recovered.members[0].training.arte_bindings => party.members[0].training.arte_bindings[..1],
                !recovered.inactive.is_empty(),
            );
        } else {
            assert!(recovered.is_err(), "arte {technique}");
        }
    }
    Ok(())
}

#[test]
fn combined_stick_assignments_are_rejected_on_load() -> anyhow::Result<()> {
    let (data, mut party) = binding_party();
    let mut combined = binding(10, PhysicalInput::Axis(LeftLeft));
    combined.chord.0.push(PhysicalInput::Axis(LeftUp));
    party.members[0].training.arte_bindings = vec![combined];
    assert!(party.validate(&data).is_err());
    assert!(round_trip(party, &data).is_err());
    Ok(())
}

resonance_content::scenarios! {
    setup { let data = data(); }
    integer_amounts_beyond_64_bits_recover_without_float_rounding {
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
            let party = progress.into_state(&data)?.story.party.unwrap();
            assert_eq!(party.gald, expected);
        }
    }

    experience_recovers_to_its_gameplay_cap_and_stays_stable_on_gain {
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
    }
}

/// Edit the same save before admission so cross-field limits use the repaired
/// values. Each case names a party field, its input, and its serialized result.
fn check_edits(data: &SessionData, edits: &[(&str, Value, Value)]) -> anyhow::Result<Party> {
    let mut value = saved(data);
    for &(path, ref input, _) in edits {
        let (owner, field) = path.rsplit_once('/').unwrap();
        value["party"].pointer_mut(owner).unwrap()[field] = input.clone();
    }
    let party = load(value, data)?;
    let repaired = snapshot(&party);
    for (path, input, expected) in edits {
        assert_eq!(
            repaired.pointer(path).unwrap_or(&Value::Null),
            expected,
            "{path} after loading {input}"
        );
    }
    Ok(party)
}

// A single admission may depend on several other edited fields. Keep the
// input and expected wire value on the same row, including missing options.
macro_rules! edits {
    ($session:expr; $($path:literal: $input:expr => $expected:expr;)+) => {
        check_edits($session, &[$(($path, snapshot(&$input), snapshot(&$expected)),)+])
    };
}

fn inventory(stacks: &[(u16, i32)]) -> Value {
    snapshot(
        &stacks
            .iter()
            .map(|&(id, count)| (key::<ItemEntry>(id), count))
            .collect::<BTreeMap<_, _>>(),
    )
}

#[test]
fn edited_amounts_recover_through_normal_save_admission() -> anyhow::Result<()> {
    let data = data();
    let recipes = 0..resonance_content::menu_data::RECIPE_COUNT as u16;
    let cooking = |amount| snapshot(&table::<Recipe, _>(recipes.clone(), |_| amount));
    let deaths = |amount| snapshot(&table::<CharacterEntry, _>(0..9, |_| amount));
    let mastery = |amount| json!({(key::<ArteEntry>(10).as_str()):amount});
    let duration = |remaining| json!({"rate":1,"remaining":remaining});
    let mut party = edits! { &data;
        "/gald": u64::MAX => 99_999_999;
        "/grade_hundredths": 1_000_000_000 => 99_999_999;
        "/game_clears": 1000 => 100;
        "/unison_gauge": 999 => 200;
        "/members/0/hp": 99999 => 100;
        "/members/0/tp": 99999 => 20;
        "/members/0/level": 999 => 4;
        "/members/0/overlimit": 999 => 100;
        "/members/0/training/technique_balance": -1000 => -100;
        "/members/0/cooking": cooking(999) => cooking(8);
        "/members/0/training/technique_uses": mastery(999999) => mastery(i32::from(MAX_USES));
        "/members/1/base_stats": [999999; 7] => [9999, 999, 32767, 32767, 32767, 32767, 32767];
        "/battles/total": 999999 => 9999;
        "/battles/hunting_streak": 999 => u8::MAX;
        "/battles/deaths": deaths(999) => deaths(250);
        "/battles/grade": i64::MIN => i32::MIN;
        "/encounter_modifier": duration(99999) => duration(3600);
        "/items": inventory(&[(1, 99999), (2, 0), (3, 999)]) => inventory(&[(1, 20), (3, 1)]);
        "/recent_items": vec![key::<ItemEntry>(1); 40] => vec![key::<ItemEntry>(1); 32];
    }?;
    // Repeating admission cannot change an already repaired save.
    let repaired = snapshot(&party);
    party.recover(&data)?;
    assert_eq!(snapshot(&party), repaired);
    Ok(())
}

#[test]
fn zero_and_negative_amounts_do_not_revive_or_invent_items() -> anyhow::Result<()> {
    let party = edits! { &data();
        "/gald": -10 => 0;
        "/items": inventory(&[(1, -10)]) => inventory(&[]);
        "/members/0/hp": 0 => 0;
        "/members/0/tp": -10 => 0;
        "/members/0/level": 0 => 1;
        "/encounter_modifier": json!({"rate":1,"remaining":0}) => Value::Null;
    }?;
    assert!(party.encounter_modifier.is_none());
    Ok(())
}

#[test]
fn item_recovery_honors_new_game_plus_and_unique_items() -> anyhow::Result<()> {
    edits! { &data();
        "/new_game_plus/benefits": ["thirty_items"] => ["thirty_items"];
        "/items": inventory(&[(1, 999), (3, 999)]) => inventory(&[(1, 30), (3, 1)]);
    }?;
    Ok(())
}

#[test]
fn recovery_uses_equipment_and_ex_skill_vital_bonuses() -> anyhow::Result<()> {
    use resonance_content::menu_data::{ExStat, ExStatBonus};
    let mut data = data();
    let menu = Arc::make_mut(&mut data.rules);
    let bonuses = |percent| {
        [ExStat::MaxHp, ExStat::MaxTp]
            .map(|stat| ExStatBonus { stat, percent })
            .to_vec()
    };
    menu.ex_skills
        .skills
        .get_mut(&key(31))
        .unwrap()
        .stat_bonuses = bonuses(50);
    for id in 0..4 {
        menu.items[&key(id)].properties.stat_bonuses = bonuses(25);
    }
    let mut value = saved(&data);
    let member = &mut value["party"]["members"][0];
    member["training"]["ex_gems"][0] = json!(1);
    member["training"]["ex_skills"][0] = json!(key::<resonance_content::ex_skills::Skill>(31));
    member["equipment"][0] = json!(key::<ItemEntry>(1));
    member["hp"] = json!(9999);
    member["tp"] = json!(9999);
    let party = load(value, &data)?;
    assert_eq!((party.members[0].hp, party.members[0].tp), (175, 35));
    let mut without = data.clone();
    let rules = Arc::make_mut(&mut without.rules);
    rules.ex_skills.characters.remove(&key(0));
    let parked = round_trip(party, &without)?;
    assert_eq!(parked.members[0].training.ex_gems, [0; 4]);
    let restored = round_trip(round_trip(parked, &without)?, &data)?;
    assert_eq!(restored.members[0].training.ex_gems, [1, 0, 0, 0]);
    assert_eq!(restored.members[0].training.ex_skills[0], Some(key(31)));
    Ok(())
}

fn shortcut(technique: ArteKey) -> TechniqueShortcut {
    TechniqueShortcut {
        character: key(0),
        technique,
    }
}

fn doll_session() -> anyhow::Result<SessionData> {
    let mut data = data();
    let menu = Arc::make_mut(&mut data.rules);
    let doll = key::<ItemEntry>(3);
    let [base, variant, hidden, reward] = [0, 1, 2, 3].map(key::<ArteEntry>);
    // The first wearer can also learn the finisher's key outside the doll.
    let wearer = data.characters.get_mut(&key(0)).unwrap();
    std::sync::Arc::make_mut(&mut wearer.allowed_techniques).push(hidden.clone());
    data.initial.items.insert(doll.clone(), 1);
    data.initial.formation.push(key(1));
    menu.techniques
        .get_mut(&variant)
        .unwrap()
        .menu
        .elemental_base = Some(base.clone());
    let board = &menu.ex_skills.characters[&key(0)];
    menu.items.insert(
        doll.clone(),
        serde_json::from_value(json!({
            "category": symphonia_constants::ItemCategory::Doll, "stack_limit":1, "characters":"all",
            "properties": {"battle_form": {
                "model": "battle/party/test", "profile": "battle/profiles/test",
                "overlimit_links": [{"trigger":{"follow_up":{"after":[base], "hold_attack":true}}, "finisher": hidden}],
                "artes": [base, variant, hidden, reward], "guard": base, "normal_combo_limit": 3,
                "shortcuts": [base, null, null, null],
                "ex_skills": {
                    "name": "Test", "board": board,
                    "initial": board.levels.each_ref().map(|level| &level[0])
                }
            }}
        }))?,
    );
    let form = Arc::make_mut(menu.items[&doll].properties.battle_form.as_mut().unwrap());
    form.hidden.insert(hidden);
    form.learnable.extend([variant, reward]);
    Ok(data)
}

#[test]
fn doll_field_casts_and_spell_costs_follow_the_active_wearer() -> anyhow::Result<()> {
    use resonance_content::menu_data::ExEffect as Ex;

    let mut data = doll_session()?;
    let doll = key::<ItemEntry>(3);
    let [first_aid, spell, attack, personal_heal] = [4, 5, 6, 7].map(key::<ArteEntry>);
    let menu = Arc::make_mut(&mut data.rules);
    let form = Arc::make_mut(menu.items[&doll].properties.battle_form.as_mut().unwrap());
    form.artes
        .extend([first_aid.clone(), spell.clone(), attack.clone()]);
    for id in [&first_aid, &spell, &attack] {
        menu.techniques.get_mut(id)?.rules.tp_cost = 13;
    }
    menu.techniques.get_mut(&spell)?.menu.field_use = None;
    menu.techniques.get_mut(&attack)?.rules.capabilities.spell = false;
    let skill = menu.ex_skills.skills.get_mut(&key(31)).unwrap();
    skill
        .effects
        .extend([Ex::PhysicalArteBoost, Ex::TpCostReduction]);
    menu.items[&key(1)].properties.tp_discount = resonance_content::menu_data::TpDiscount::Third;
    data.characters
        .get_mut(&key(1))
        .unwrap()
        .initial
        .equipment
        .insert(resonance_content::titles::Slot::Weapon, key(1));
    let caster = data.characters.get_mut(&key(0)).unwrap();
    std::sync::Arc::make_mut(&mut caster.allowed_techniques).push(personal_heal.clone());
    caster.initial.techniques.push(personal_heal.clone());
    let mut party = roster(&data);
    let menu = &data.rules;
    party.members[0].hp = 1;
    assert!(party.equip_slot(&data, 0, NARIKIRI_SLOT, Some(&doll))?);
    assert_eq!(party.members[0].technique_cost(menu, &first_aid, true), 1);
    assert_eq!(party.members[0].technique_cost(menu, &spell, false), 12);
    assert_eq!(party.members[0].technique_cost(menu, &attack, false), 15);
    cast(&mut party, menu, 0, 0, 7, true, None);
    cast(&mut party, menu, 0, 0, 4, false, Some(Recovery));
    assert_eq!((party.members[0].hp, party.members[0].tp), (31, 8));

    assert!(party.equip_slot(&data, 0, NARIKIRI_SLOT, None)?);
    assert!(party.equip_slot(&data, 1, NARIKIRI_SLOT, Some(&doll))?);
    party.members[0].tp = 13;
    cast(&mut party, menu, 0, 0, 4, false, None);
    // The second wearer's gear reduces 13 to 8 before Technical reduces it to 7.
    assert_eq!(party.members[1].technique_cost(menu, &spell, false), 7);
    assert_eq!(party.members[1].technique_cost(menu, &attack, false), 10);
    party.members[1].tp = 7;
    cast(&mut party, menu, 1, 0, 4, false, Some(Recovery));
    observe!((party.members[0].hp, party.members[0].tp) => (61, 13), party.members[1].tp => 0);
    party.validate(&data)
}

resonance_content::scenarios! {
    setup {
        let data = doll_session()?;
        let doll = key::<ItemEntry>(3);
        let mut party = roster(&data);
    }

    doll_progress_follows_the_item_through_save_and_transfer {
        let [base, variant, hidden, reward] = [0, 1, 2, 3].map(key::<ArteEntry>);
        assert!(party.equip_slot(&data, 0, NARIKIRI_SLOT, Some(&doll))?);
        assert_eq!(party.members[0].active_shortcuts()[0], Some(base.clone()));
        for id in [&variant, &hidden, &reward] {
            assert!(!party.members[0].active_arte(id), "{id}");
        }
        let command = shortcut(variant.clone());
        let chord = keys(["F11"]);
        assert!(
            party
                .record_arte_binding(1, command.clone(), chord.clone(), None)
                .is_err()
        );
        let progress = party.members[0].active_training_mut();
        progress.techniques.extend([variant.clone(), reward.clone()]);
        progress.technique_uses.insert(base.clone(), 42);
        progress.ex_skills[0] = Some(key(32));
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
        assert!(party.members[0].training.technique_uses.is_empty());

        let mut party = round_trip(party, &data)?;
        assert!(party.equip_slot(&data, 1, NARIKIRI_SLOT, Some(&doll))?);
        let wearer = &party.members[1];
        assert!(wearer.active_arte(&variant));
        assert_eq!(wearer.active_shortcuts()[0], Some(variant.clone()));
        assert_eq!(wearer.active_training().ex_skills[0], Some(key(32)));
        assert_eq!(wearer.active_training().technique_uses[&base], 42);
        assert!(wearer.training.techniques.is_empty());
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
            .techniques
            .insert(unknown.clone());
        party.forget_elemental_artes();
        assert!(party.members[1].recorded_bindings().next().is_none());
        assert!(party.stored_dolls[&absent].techniques.contains(&unknown));
        let wearer = &party.members[1];
        assert!(!wearer.active_arte(&variant));
        assert!(!wearer.active_arte(&hidden));
        assert!(wearer.active_arte(&reward));
        assert_eq!(wearer.active_shortcuts(), [None, Some(reward), None, None]);
        party.validate(&data)?;
    }

    linked_finishers_keep_usage_but_lose_old_assignments_on_load {
        assert!(party.equip_slot(&data, 0, NARIKIRI_SLOT, Some(&doll))?);
        let base = key::<ArteEntry>(0);
        let finisher = key::<ArteEntry>(2);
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
        let progress = wearer.active_training_mut();
        let chord = |slot| InputChord::shortcut(slot).unwrap();
        progress
            .arte_bindings
            .push(saved_binding(finisher.clone(), chord(1), None));
        progress.technique_uses.insert(finisher.clone(), 42);
        for (technique, button) in [(&base, "F10"), (&finisher, "F11")] {
            wearer.disabled_techniques.insert(technique.clone());
            wearer.training.arte_bindings
                .push(saved_binding(technique.clone(), keys([button]), None));
        }
        for (slot, technique) in [(4, finisher.clone()), (5, base.clone())] {
            let binding = saved_binding(technique, chord(slot), Some(key(0)));
            party.members[1].training.arte_bindings.push(binding);
        }
        let mut party = round_trip(party, &data)?;
        let wearer = &party.members[0];
        observe!(
            wearer.active_shortcuts() => [Some(base.clone()), None, None, None],
            wearer.active_training().technique_uses[&finisher] => 42,
            party.equip_slot(&data, 0, NARIKIRI_SLOT, None)?,
        );
        let party = round_trip(party, &data)?;
        let owner = &party.members[0];
    } => [
        owner.disabled_techniques => [base.clone()].into(),
        owner.training.arte_bindings.len() => 1,
        owner.training.arte_bindings[0].technique => base,
        party.members[1].assist_shortcuts() => [None, Some(shortcut(base))],
    ];

    a_naturally_learned_finisher_keeps_its_dormant_assignments {
        let finisher = key::<ArteEntry>(2);
        party.members[0].training.techniques.insert(finisher.clone());
        party.members[0]
            .disabled_techniques
            .insert(finisher.clone());
        let assist = shortcut(finisher.clone());
        assert_eq!(party.assign_technique(1, 4, Some(assist.clone())), Ok(true));
        assert!(party.equip_slot(&data, 0, NARIKIRI_SLOT, Some(&doll))?);
        let mut party = round_trip(party, &data)?;
    } => [
        !party.members[0].active_arte(&finisher),
        party.equip_slot(&data, 0, NARIKIRI_SLOT, None)?,
        party.members[0].active_arte(&finisher),
        party.members[0].disabled_techniques.contains(&finisher),
        party.members[1].assist_shortcuts()[0] => Some(assist),
    ];
}

#[test]
fn shared_arte_assignments_wait_for_a_bindable_doll_to_return() -> anyhow::Result<()> {
    let mut data = doll_session()?;
    let linked = key::<ItemEntry>(3);
    let ordinary = key::<ItemEntry>(4);
    let shared = key::<ArteEntry>(2);
    data.initial.items.insert(ordinary.clone(), 1);
    let rules = Arc::make_mut(&mut data.rules);
    let mut item = rules.items[&linked].clone();
    let form = Arc::make_mut(item.properties.battle_form.as_mut().unwrap());
    form.overlimit_links.clear();
    form.hidden.clear();
    rules.items.insert(ordinary.clone(), item);

    let mut party = roster(&data);
    assert!(party.equip_slot(&data, 0, NARIKIRI_SLOT, Some(&ordinary))?);
    let chord = keys(["F11"]);
    let assist = shortcut(shared.clone());
    observe!(
        party.assign_arte_binding(0, shared.clone(), chord.clone()) => Ok(true),
        party.assign_technique(1, 4, Some(assist.clone())) => Ok(true),
    );
    party.members[0].disabled_techniques.insert(shared.clone());
    party.validate(&data)?;

    let mut reduced = data.clone();
    for doll in [ordinary, linked] {
        reduced.initial.items.remove(&doll);
        Arc::make_mut(&mut reduced.rules).items.remove(&doll);
        party = round_trip(party, &reduced)?;
        assert!(party.members[0].training.arte_bindings.is_empty());
        assert!(!party.members[0].disabled_techniques.contains(&shared));
        assert_eq!(party.members[1].assist_shortcuts()[0], None);
    }
    let party = round_trip(party, &data)?;
    assert_eq!(party.arte_binding_target(0, &chord), Some(assist.clone()));
    assert!(party.members[0].disabled_techniques.contains(&shared));
    assert_eq!(party.members[1].assist_shortcuts()[0], Some(assist));
    Ok(())
}

#[test]
fn valid_saves_are_unchanged_and_structural_errors_still_fail() -> anyhow::Result<()> {
    let data = data();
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
    let (data, mut party) = binding_party();
    party.formation = vec![key(1), key(0)];
    party.field_leader = Some(key(1));
    party.cooking.chef = key(1);
    party.items.insert(key(1), 3);
    let member = &mut party.members[0];
    member.equipment[0] = Some(key(1));
    member.training.technique_uses.insert(key(11), 73);
    member.disabled_techniques.insert(key(11));
    member.set_active_shortcuts([Some(key(11)), None, None, None]);
    member.training.unison_arte = Some(key(11));
    let chord = InputChord(vec![PhysicalInput::Button("East".into())]);
    member.training.arte_bindings.push(ArteBinding {
        caster: None,
        technique: key(11),
        chord: chord.clone(),
    });
    party
        .assign_technique(2, 4, Some(shortcut(key(11))))
        .map_err(anyhow::Error::msg)?;
    let command = shortcut(key(10));
    let button = keys(["F11"]);
    party
        .record_arte_binding(1, command, button, None)
        .map_err(anyhow::Error::msg)?;
    party.validate(&data)?;
    let mut base = data.clone();
    base.characters.remove(&key(1));
    Arc::make_mut(&mut base.rules).items.remove(&key(1));
    let definition = base.characters.get_mut(&key(0)).unwrap();
    std::sync::Arc::make_mut(&mut definition.allowed_techniques).pop();
    let mut party = round_trip(party, &base)?;
    // The absent character's command must not outlive the caster's knowledge.
    let mut forgotten = party.clone();
    forgotten.remove_technique(0, &key(10));
    let forgotten = round_trip(forgotten, &data)?;
    assert!(forgotten.members[1].training.arte_bindings.is_empty());
    let mut cleared = party.clone();
    base.initial.members.retain(|id| id != &key(1));
    cleared.new_game_plus.purchases = Some([resonance_content::grade::Benefit::Tech].into());
    cleared.start_new_game_plus(&base)?;
    let carried = round_trip(cleared, &data)?;
    assert!(carried.members[0].training.techniques.contains(&key(11)));
    assert!(carried.members[0].training.technique_uses.is_empty());
    assert_eq!(carried.formation, base.initial.formation);
    assert!(carried.member(&key(1)).is_some());
    assert_eq!(party.formation, [key(0)]);
    assert_eq!(party.field_leader, Some(key(0)));
    assert_eq!(party.cooking.chef, key(0));
    assert!(party.items.is_empty());
    assert_eq!(party.member(&key(2)).unwrap().assist_shortcuts()[0], None);
    let member = &mut party.members[0];
    assert_eq!(member.equipment[0], None);
    assert_eq!(member.training.techniques, [key(10)].into());
    assert!(member.training.arte_bindings.is_empty());
    member.equipment[0] = Some(key(2));
    member.set_active_shortcuts([Some(key(10)), None, None, None]);
    member.training.arte_bindings.push(ArteBinding {
        caster: None,
        technique: key(10),
        chord,
    });
    let party = round_trip(round_trip(party, &base)?, &data)?;
    observe!(party.formation.contains(&key(1)), party.items[&key(1)] => 4);
    let member = &party.members[0];
    assert_eq!(member.equipment[0], Some(key(2)));
    assert_eq!(member.active_shortcuts()[0], Some(key(10)));
    assert_eq!(member.training.arte_bindings.len(), 2);
    let recorded = member.recorded_bindings().next().unwrap();
    assert_eq!(recorded.technique, key(10));
    assert_eq!(member.training.unison_arte, Some(key(11)));
    assert_eq!(member.training.technique_uses[&key(11)], 73);
    assert!(member.disabled_techniques.contains(&key(11)));
    assert!(party.member(&key(2)).unwrap().assist_shortcuts()[0].is_some());
    assert!(party.inactive.is_empty());
    Ok(())
}

#[test]
fn inactive_bindings_restore_in_order_when_the_arte_returns() -> anyhow::Result<()> {
    let base = data();
    let mut data = base.clone();
    let owner = key::<CharacterEntry>(0);
    let character = data.characters.get_mut(&owner).unwrap();
    std::sync::Arc::make_mut(&mut character.allowed_techniques).push(key(11));
    character.initial.techniques.extend([key(10), key(11)]);
    character
        .initial
        .shortcuts
        .insert(resonance_content::characters::Direction::Up, key(11));
    let mut party = roster(&data);
    assert_eq!(party.members[0].active_shortcuts()[1], Some(key(11)));
    for (id, button) in [(11, "F12"), (10, "F11")] {
        let chord = keys([button]);
        party
            .assign_arte_binding(0, key(id), chord)
            .map_err(anyhow::Error::msg)?;
    }
    let assist = shortcut(key(11));
    party
        .assign_technique(2, 5, Some(assist.clone()))
        .map_err(anyhow::Error::msg)?;
    let chord = keys(["F12"]);
    party
        .record_arte_binding(2, assist.clone(), chord.clone(), None)
        .map_err(anyhow::Error::msg)?;
    let original = party.members[0].training.arte_bindings.clone();
    let parked = round_trip(party, &base)?;
    assert_eq!(parked.members[0].active_shortcuts()[1], None);
    assert_eq!(parked.members[0].training.arte_bindings, original[2..]);
    assert_eq!(parked.members[2].assist_shortcuts()[1], None);
    assert_eq!(parked.arte_binding_target(2, &chord), None);
    let saved = serde_json::to_value(SavedProgress::new(parked))?;
    let mut invalid = saved.clone();
    invalid["party"]["inactive"]["loadouts"][owner.as_str()]["assist_shortcuts"] =
        json!([null, assist]);
    assert!(load(invalid, &base).is_err());
    let restored = load(saved, &data)?;
    observe!(
        restored.inactive.is_empty(),
        restored.members[0].training.arte_bindings => original,
        restored.arte_binding_target(2, &chord) => Some(assist.clone()),
        restored.members[2].assist_shortcuts()[1] => Some(assist),
    );
    Ok(())
}

#[test]
fn partial_roster_restoration_preserves_battle_order() -> anyhow::Result<()> {
    let mut data = data();
    let mut party = roster(&data);
    let original: Vec<_> = (0..5).map(key).collect();
    party.formation = original.clone();
    let second = data.characters.remove(&key(1)).unwrap();
    let fourth = data.characters.remove(&key(3)).unwrap();
    party = round_trip(party, &data)?;
    data.characters.insert(key(3), fourth);
    party = round_trip(party, &data)?;
    assert_eq!(party.formation, [key(0), key(2), key(3), key(4)]);
    data.characters.insert(key(1), second);
    party = round_trip(party, &data)?;
    assert_eq!(party.formation, original);
    let restored = party.members.iter().map(|m| &m.character);
    assert!(restored.eq(&data.initial.members));
    Ok(())
}

#[test]
fn optional_event_record_metadata_cannot_block_save_loading() -> anyhow::Result<()> {
    let data = data();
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
