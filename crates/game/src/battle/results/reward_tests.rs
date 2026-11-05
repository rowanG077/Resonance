//! Candidate-level reward effect extraction. These fixtures exercise the
//! prepared party and live actor namespaces separately from reward arithmetic.
use super::test_support::{
    Display, Scenario, native_battle, native_fixture, native_key, native_session, preserves,
};
use super::test_support::{effect, equipped};
use super::{Character, CharacterKey, ItemKey, ResultNotice, Selection};
use anyhow::Result;
use resonance_battle::{Battle, Side};
use resonance_content::{
    menu_data::{EquipmentProperties, MenuData, ex_effect as ex},
    session::SessionData,
};
use resonance_events::party::Party;
use std::sync::Arc;

fn item(id: u32) -> ItemKey {
    ItemKey::new(format!("items/reward-{id}")).unwrap()
}
fn properties(menus: &mut MenuData, id: u32) -> &mut EquipmentProperties {
    &mut menus.items.get_mut(&item(id)).unwrap().properties
}
fn character(role: Character) -> CharacterKey {
    native_key(native_session(), u32::from(u8::from(role))).unwrap()
}
fn gear(ids: [u32; 6]) -> [Option<ItemKey>; 6] {
    ids.map(|id| (id != 0).then(|| item(id)))
}

fn local_fixture(
    formation: &[u8],
    configure: impl FnOnce(&mut Party, &SessionData, &mut MenuData) -> Result<()>,
) -> Result<Scenario> {
    native_fixture(
        formation,
        |field, session, menus| {
            properties(menus, 1).gald_one_and_a_half = true;
            properties(menus, 2).gald_double = true;
            for member in &mut field.members {
                member.ex_gems = [5; 4];
            }
            configure(field, session, menus)
        },
        |mut actors, _| {
            for actor in &mut actors {
                if actor.side == Side::Enemy {
                    actor.hp = 0;
                }
            }
            native_battle(actors)
        },
    )
}

fn forget_compounds(fixture: &mut Scenario, index: usize) {
    let member = &mut fixture.candidate.party.members[index];
    member.compound_ex_skills.clear();
    member.recent_compound_ex_skills.clear();
}

fn grade_fixture(enemy_grade: i16, formations: usize, increased: bool) -> Result<Scenario> {
    let mut fixture = local_fixture(&[1], |party, _, _| {
        if increased {
            party
                .new_game_plus
                .benefits
                .insert(resonance_content::grade::Benefit::IncreasedGrade);
        }
        Ok(())
    })?;
    let setup = Arc::get_mut(&mut fixture.candidate.setup).unwrap();
    setup.formation_count = formations;
    setup.enemies[0].grade = enemy_grade;
    fixture.candidate.party.grade_hundredths = 100_000;
    Ok(fixture)
}

#[track_caller]
fn assert_grade(fixture: &Scenario, expected: i32) {
    let candidate = &fixture.candidate;
    assert_eq!(candidate.results.as_ref().unwrap().grade, expected);
    assert_eq!(candidate.party.battles.grade, expected);
    assert_eq!(
        candidate.party.grade_hundredths,
        (100_000 + expected) as u32
    );
}

#[test]
fn grade_shop_doubles_signed_grade_in_results_records_and_balance() -> Result<()> {
    for enemy_grade in [-500, 1000] {
        for formations in [1, 2, 3] {
            let mut ordinary = None;
            for enabled in [false, true] {
                let mut fixture = grade_fixture(enemy_grade, formations, enabled)?;
                fixture.victory()?;
                fixture.award()?;
                let grade = fixture.candidate.results.as_ref().unwrap().grade;
                let expected = *ordinary.get_or_insert(grade) * if enabled { 2 } else { 1 };
                assert_grade(&fixture, expected);
            }
        }
    }
    Ok(())
}

#[test]
fn combined_bonus_reaches_results_and_party_including_signed_grade() -> Result<()> {
    for enemy_grade in [-500, 1000] {
        let mut ordinary_grade = None;
        for (formation_count, experience, gald) in
            [(1, 19, 101), (2, 28, 151), (3, 38, 202), (128, 1225, 6514)]
        {
            let mut fixture = grade_fixture(enemy_grade, formation_count, false)?;
            let reward = &mut Arc::get_mut(&mut fixture.candidate.setup).unwrap().enemies[0].reward;
            reward.experience = 19;
            reward.gald = 101;
            let before_experience = fixture.candidate.party.members[0].experience;
            let before_gald = fixture.candidate.party.gald;
            fixture.victory()?;
            fixture.award()?;
            let results = fixture.candidate.results.as_ref().unwrap();
            assert_eq!(
                (results.rewards.experience, results.rewards.gald),
                (experience, gald)
            );
            assert_eq!(
                fixture.candidate.party.members[0].experience,
                before_experience + experience + results.rewards.combo_experience
            );
            assert_eq!(fixture.candidate.party.gald, before_gald + gald);
            let grade =
                *ordinary_grade.get_or_insert(results.grade) * (formation_count as i32 + 1) / 2;
            assert_grade(&fixture, grade);
        }
    }
    Ok(())
}

#[test]
fn field_handoff_preserves_battle_duration_and_formation_count() -> Result<()> {
    for formations in [1, 2, 3, 5] {
        let mut fixture = native_fixture(
            &[1],
            |_, _, _| Ok(()),
            |actors, setup| {
                setup.formation_count = formations;
                native_battle(actors)
            },
        )?;
        for _ in 0..1201 {
            fixture.candidate.world_update(
                &mut fixture.battle,
                resonance_battle::BattleInput::default(),
            )?;
        }
        let saved = fixture.candidate.escape_save(&mut fixture.battle)?;
        assert_eq!(fixture.battle.ledger().combat_ticks, 1201);
        assert_eq!(saved.battles.combat_ticks, 1201);
        assert_eq!(saved.battles.formation_count, formations as u32);
    }
    Ok(())
}

#[test]
fn equipment_and_floor_reward_modifiers_compose_independently_of_skills() -> Result<()> {
    // Defeated owners retain gear multipliers, but cannot supply global skills.
    for (item, skills, fallen, expected) in [
        (1, [0; 4], false, (0, true, false, false)),
        (2, [0; 4], false, (0, false, true, false)),
        (0, [1, 2, 0, 0], false, (10, false, false, false)),
        (0, [1, 6, 0, 0], false, (0, false, false, true)),
        (2, [1, 6, 0, 0], true, (0, false, true, false)),
    ] {
        let mut fixture = local_fixture(&[2, 1], |party, _, _| {
            party.battle_rules.modifiers = resonance_events::battle::Rules::EXPERIENCE_DOUBLE
                | resonance_events::battle::Rules::GALD_DOUBLE
                | resonance_events::battle::Rules::ITEM_DROP_BONUS;
            let member = &mut party.members[1];
            member.equipment[3] = (item != 0).then(|| self::item(item));
            member.ex_skills = equipped(skills);
            if fallen {
                member.hp = 0;
            }
            Ok(())
        })?;
        forget_compounds(&mut fixture, 1);
        let modifiers = fixture.candidate.reward_modifiers(&fixture.battle)?;
        assert!(modifiers.floor_experience_double);
        assert!(modifiers.floor_gald_double);
        assert_eq!(
            (
                modifiers.item_drop_bonus,
                modifiers.gald_one_and_a_half,
                modifiers.gald_double,
                modifiers.gald_finder
            ),
            (expected.0 + 25, expected.1, expected.2, expected.3),
            "item {item}, skills {skills:?}, fallen {fallen}"
        );
    }
    Ok(())
}

#[test]
fn happiness_keeps_inactive_owner_separate_from_active_reward_traits() -> Result<()> {
    for active in [false, true] {
        let mut fixture = local_fixture(if active { &[4, 1] } else { &[1] }, |party, _, _| {
            party.members[3].ex_skills[0] = Some(effect(ex::HAPPINESS));
            party.members[0].ex_skills = equipped([1, 2, 6, 0]);
            Ok(())
        })?;
        forget_compounds(&mut fixture, 0);
        if !active {
            let member = &fixture.candidate.party.members[3];
            let alternate = resonance_content::costumes::Key::new("costumes/reward-inactive-alt")?;
            assert_ne!(alternate, member.costume);
            assert_eq!(
                fixture
                    .candidate
                    .session
                    .catalogue::<resonance_content::costumes::Entry>()?
                    .get(&alternate)?
                    .character,
                member.character
            );
            Arc::make_mut(&mut fixture.candidate.menus)
                .titles
                .get_mut(&member.title)
                .unwrap()
                .costume = Some(alternate);
        }
        let modifiers = fixture.candidate.reward_modifiers(&fixture.battle)?;
        assert_eq!(modifiers.happiness_luck.is_some(), active);
        assert!(modifiers.happiness_recipient_luck.is_some());
        assert_eq!(
            modifiers.maximum_vital_growth[&character(Character::Lloyd)],
            [true; 2]
        );
        let unavailable = fixture.candidate.reward_modifiers_with(|_| (false, 0, 1))?;
        assert!(unavailable.happiness_luck.is_none());
        assert!(unavailable.happiness_recipient_luck.is_some());
    }
    Ok(())
}

#[test]
fn invalid_reward_resources_do_not_publish_party_randomness_or_results() -> Result<()> {
    for invalid_drop in [false, true] {
        let mut fixture = local_fixture(&[1, 4], |party, session, _| {
            let member = &mut party.members[0];
            member.experience = session.experience[usize::from(member.level) + 1] - 1;
            Ok(())
        })?;
        fixture.victory()?;
        Arc::get_mut(&mut fixture.candidate.setup).unwrap().enemies[0]
            .reward
            .experience = 100;
        if invalid_drop {
            let reward = &mut Arc::make_mut(&mut fixture.candidate.setup).enemies[0].reward;
            reward.drops[0] = Some(ItemKey::new("items/missing")?);
            reward.drop_chances[0] = 100;
        } else {
            Arc::make_mut(&mut fixture.candidate.menus)
                .titles
                .retain(|_, title| title.character != character(Character::Lloyd));
        }
        let error = preserves!(fixture.award();
            fixture.party_value()?, fixture.candidate.gameplay_random,
            fixture.battle.random_state(), fixture.battle.actors()
        )
        .unwrap_err();
        let expected = if invalid_drop {
            "missing awarded item"
        } else {
            "missing or foreign party title"
        };
        assert!(error.to_string().contains(expected), "{error:#}");
        assert!(fixture.candidate.results.is_none());
    }
    Ok(())
}

#[test]
fn reward_transaction_recovers_tp_once_using_active_skills() -> Result<()> {
    let balances = |battle: &Battle| {
        battle
            .actors()
            .iter()
            .map(|actor| actor.tp)
            .collect::<Vec<_>>()
    };
    for (active_skill, initial, sheena_gain, lloyd_gain) in
        [(true, 0, 32, 20), (false, 0, 20, 20), (true, 249, 1, 1)]
    {
        let mut fixture = local_fixture(&[5, 1], |party, _, _| {
            for index in [4, 0] {
                party.members[index].base_stats[1] = 250;
                party.members[index].tp = initial;
            }
            party.members[4]
                .compound_ex_skills
                .insert(effect(ex::SPIRIT_HEALER));
            if active_skill {
                party.members[4].ex_skills = equipped([1, 2, 0, 0]);
            }
            Ok(())
        })?;
        fixture.victory()?;
        if active_skill {
            forget_compounds(&mut fixture, 4);
        }
        fixture.award()?;
        let sheena = fixture
            .candidate
            .actor_for(Character::Sheena.raw().into())?;
        let notices = &fixture.candidate.results.as_ref().unwrap().notices;
        for (role, amount) in [
            (Character::Sheena, sheena_gain),
            (Character::Lloyd, lloyd_gain),
        ] {
            assert!(notices.contains(&ResultNotice::TpRecovery {
                character: character(role),
                amount
            }));
        }
        let actor = fixture.actor(sheena);
        assert_eq!(actor.equipment.max_tp, 250);
        assert_eq!(actor.tp, initial + sheena_gain);
        assert!(
            preserves!(fixture.award(); fixture.party_value()?, balances(&fixture.battle)).is_err()
        );
        assert_eq!(
            fixture.candidate.party.members[4].tp,
            fixture.actor(sheena).tp
        );
    }
    Ok(())
}

#[test]
fn result_advancement_stages_level_up_recipients_and_times_their_feedback() -> Result<()> {
    use crate::battle::lifecycle::Input;
    use resonance_battle::{BattlePhase, Cue};
    let mut fixture = native_fixture(
        &[1, 2, 3],
        |_, _, _| Ok(()),
        |mut actors, _| {
            actors[2].availability = resonance_battle::ActorAvailability::Absent;
            actors.last_mut().unwrap().hp = 0;
            native_battle(actors)
        },
    )?;
    let mut display = Display;
    for _ in 0..50 {
        fixture.visit(Input::default(), &mut display)?;
        if fixture.candidate.pending_results().is_some() {
            break;
        }
    }
    assert_eq!(fixture.battle.phase(), BattlePhase::Results);
    let level = |role| ResultNotice::Level {
        character: character(role),
        level: 2,
    };
    let compound = |role| ResultNotice::CompoundEx {
        character: character(role),
    };
    fixture.candidate.results.as_mut().unwrap().notices = vec![
        level(Character::Lloyd),
        level(Character::Colette),
        level(Character::Genis),
        compound(Character::Genis),
        compound(Character::Colette),
    ];
    let lloyd = fixture.candidate.actor_for(Character::Lloyd.raw().into())?;
    let colette = fixture
        .candidate
        .actor_for(Character::Colette.raw().into())?;
    let winner = Selection {
        actor: colette,
        character: character(Character::Colette),
        ..*fixture.candidate.selection().unwrap()
    };
    assert_eq!(
        fixture
            .candidate
            .result_foreground(&fixture.battle, &winner)?,
        [colette, lloyd]
    );
    for age in 0..=181 {
        if age == 100 {
            let paused = fixture.visit(Input::with_pause(true), &mut display)?;
            assert!(
                !paused
                    .cues
                    .iter()
                    .any(|cue| matches!(cue, Cue::ResultAdvancement { .. }))
            );
        }
        let frame = fixture.visit(Input::default(), &mut display)?;
        let batches: Vec<_> = frame
            .cues
            .iter()
            .filter_map(|cue| match cue {
                Cue::ResultAdvancement { actors, .. } => Some(actors.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            batches,
            match age {
                100 => vec![vec![lloyd, colette]],
                180 => vec![vec![colette]],
                _ => vec![],
            },
            "result age {age}"
        );
    }
    Ok(())
}

#[test]
fn zelos_and_kratos_increase_recipes_apply_only_to_the_active_recipient() -> Result<()> {
    for character in [6, 9] {
        let mut fixture = local_fixture(&[character, 1, 2, 3, 5], |party, _, _| {
            party.members[usize::from(character - 1)].ex_skills = equipped([1, 2, 0, 0]);
            Ok(())
        })?;
        let index = usize::from(character - 1);
        forget_compounds(&mut fixture, index);
        let modifiers = fixture.candidate.reward_modifiers(&fixture.battle)?;
        let mut expected = [0; 9];
        expected[index] = 10;
        let actual: [u8; 9] = std::array::from_fn(|index| {
            modifiers
                .experience_bonus_percent
                .get(&fixture.candidate.party.members[index].character)
                .copied()
                .unwrap_or(0)
        });
        assert_eq!(actual, expected);
    }
    Ok(())
}

#[test]
fn presea_tough_recipe_reads_live_hp_bands() -> Result<()> {
    let mut fixture = local_fixture(&[7, 1], |party, _, _| {
        party.members[6].ex_skills = equipped([1, 2, 0, 0]);
        Ok(())
    })?;
    let presea = fixture
        .candidate
        .actor_for(Character::Presea.raw().into())?;

    for (hp, expected) in [(249, 15), (250, 10), (500, 5), (750, 0), (1000, 0)] {
        fixture.battle.set_actor_vitals(presea, hp, 1000, 0, 100)?;
        let modifiers = fixture.candidate.reward_modifiers(&fixture.battle)?;
        assert_eq!(
            modifiers.experience_bonus_percent[&character(Character::Presea)],
            expected
        );
        assert_eq!(
            modifiers.experience_bonus_percent[&character(Character::Lloyd)],
            0
        );
    }
    Ok(())
}

#[test]
fn reward_modifiers_follow_committed_equipment() -> Result<()> {
    let mut fixture = local_fixture(&[1], |party, _, menus| {
        party.members[0].equipment[3] = Some(item(1));
        properties(menus, 1).experience_percent = 50;
        properties(menus, 2).experience_percent = 100;
        Ok(())
    })?;
    let before = fixture.candidate.reward_modifiers(&fixture.battle)?;
    assert_eq!(
        before.equipment_experience_percent[&character(Character::Lloyd)],
        50
    );
    assert!(before.gald_one_and_a_half && !before.gald_double);
    let mut next = fixture.candidate.party.clone();
    next.members[0].equipment[3] = Some(item(2));
    assert_eq!(fixture.candidate.reward_modifiers(&fixture.battle)?, before);
    fixture
        .candidate
        .commit_equipment(&mut fixture.battle, next)?;
    let after = fixture.candidate.reward_modifiers(&fixture.battle)?;
    assert_eq!(
        after.equipment_experience_percent[&character(Character::Lloyd)],
        100
    );
    assert!(!after.gald_one_and_a_half && after.gald_double);
    assert_eq!(fixture.field.members[0].equipment[3], Some(item(1)));
    Ok(())
}

#[test]
fn consumed_rescue_slots_snapshot_once_and_equipment_replacement_keeps_new_gear() -> Result<()> {
    use resonance_battle::{EquipmentReplacement, RescueEquipment};
    use resonance_content::menu_data::EquipmentRescue;
    let mut f = local_fixture(&[1], |party, _, _| {
        party.members[0].equipment = gear([3, 4, 5, 1, 1, 6]);
        Ok(())
    })?;
    let menus = Arc::make_mut(&mut f.candidate.menus);
    properties(menus, 1).rescue = Some(EquipmentRescue::Consumable);
    properties(menus, 2).rescue = Some(EquipmentRescue::Chance);
    let id = f.leader();
    let set_rescue = |battle: &mut Battle, equipment| {
        let live = &battle.actors()[id.index()];
        let mut attributes = live.equipment.clone();
        attributes.recovery.lethal.equipment = equipment;
        battle.replace_equipment_batch(vec![EquipmentReplacement {
            actor: id,
            attributes,
            conditions: live.conditions.clone(),
            equipment: None,
        }])
    };
    set_rescue(
        &mut f.battle,
        [
            Some(RescueEquipment::Consumed(3)),
            Some(RescueEquipment::Consumable(4)),
            None,
        ],
    )?;
    let first = f.candidate.snapshot_party(&f.battle)?;
    assert_eq!(first.members[0].equipment, gear([3, 4, 5, 0, 1, 6]));
    assert_eq!(
        serde_json::to_value(f.candidate.snapshot_party(&f.battle)?)?,
        serde_json::to_value(&first)?
    );
    let mut next = first;
    next.members[0].equipment[3] = Some(item(2));
    f.candidate.commit_equipment(&mut f.battle, next)?;
    assert_eq!(
        f.candidate.snapshot_party(&f.battle)?.members[0].equipment,
        gear([3, 4, 5, 2, 1, 6])
    );
    set_rescue(
        &mut f.battle,
        [Some(RescueEquipment::Consumed(u8::MAX)), None, None],
    )?;
    let before = serde_json::to_value(&f.candidate.party)?;
    assert!(f.candidate.sync_party(&f.battle).is_err());
    assert_eq!(serde_json::to_value(&f.candidate.party)?, before);
    Ok(())
}
