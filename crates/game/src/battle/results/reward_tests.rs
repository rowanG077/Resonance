//! Candidate-level reward effect extraction. These fixtures exercise the
//! prepared party and live actor namespaces separately from reward arithmetic.
use super::{test_support::*, *};
use resonance_battle::Side;
use resonance_content::menu_data::EquipmentProperties;
use resonance_content::menu_data::ExEffect as Ex;

fn item(id: u32) -> ItemKey {
    ItemKey::new(format!("items/reward-{id}")).unwrap()
}
use crate::menu_fixture::rules_mut as rules;

fn properties(menus: &mut MenuData, id: u32) -> &mut EquipmentProperties {
    &mut menus.items.get_mut(&item(id)).unwrap().properties
}
fn character(role: Character) -> CharacterKey {
    native_key(native_session(), u32::from(u8::from(role))).unwrap()
}
fn gear(ids: [u32; 6]) -> [Option<ItemKey>; 6] {
    ids.map(|id| (id != 0).then(|| item(id)))
}

fn reward_fixture(formation: &[u8]) -> Result<Native> {
    let mut native = Native::new(formation)?;
    properties(&mut native.menus, 1).gald_one_and_a_half = true;
    properties(&mut native.menus, 2).gald_double = true;
    for member in &mut native.party.members {
        member.training.ex_gems = [5; 4];
    }
    Ok(native)
}

impl Native {
    fn with_defeated_enemies(self) -> Result<Scenario> {
        self.stage(|actors, _| {
            for enemy in actors.iter_mut().filter(|actor| actor.side == Side::Enemy) {
                enemy.hp = 0;
            }
        })
    }
}

impl Scenario {
    fn modifiers(&self) -> Result<super::RewardModifiers> {
        self.live().setup.reward_modifiers(
            &self.snapshot()?,
            &self.live().session,
            self.battle.actors(),
        )
    }
}

fn forget_compounds(fixture: &mut Scenario, index: usize) {
    let member = &mut fixture.lifecycle.live_mut().party.members[index];
    member.training.compound_ex_skills.clear();
    member.training.recent_compound_ex_skills.clear();
}

fn grade_fixture(enemy_grade: i16, formations: usize, increased: bool) -> Result<Scenario> {
    let mut native = reward_fixture(&[1])?;
    if increased {
        native
            .party
            .new_game_plus
            .benefits
            .insert(resonance_content::grade::Benefit::IncreasedGrade);
    }
    let mut fixture = native.with_defeated_enemies()?;
    let setup = Arc::get_mut(&mut fixture.lifecycle.live_mut().setup).unwrap();
    setup.formation_count = formations;
    setup.enemies[0].grade = enemy_grade;
    fixture.lifecycle.live_mut().party.grade_hundredths = 100_000;
    Ok(fixture)
}

#[track_caller]
fn assert_grade(fixture: &Scenario, expected: i32) {
    let candidate = fixture.live();
    observe!("grade settlement";
        candidate.results.as_ref().unwrap().grade => expected;
        candidate.party.battles.grade => expected;
        candidate.party.grade_hundredths => (100_000 + expected) as u32;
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
                let grade = fixture.live().results.as_ref().unwrap().grade;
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
            let reward = &mut Arc::get_mut(&mut fixture.lifecycle.live_mut().setup)
                .unwrap()
                .enemies[0]
                .reward;
            reward.experience = 19;
            reward.gald = 101;
            let before_experience = fixture.live().party.members[0].experience;
            let before_gald = fixture.live().party.gald;
            fixture.victory()?;
            fixture.award()?;
            let results = fixture.live().results.as_ref().unwrap();
            assert_eq!(
                (results.rewards.experience, results.rewards.gald),
                (experience, gald)
            );
            assert_eq!(
                fixture.live().party.members[0].experience,
                before_experience + experience + results.rewards.combo_experience
            );
            assert_eq!(fixture.live().party.gald, before_gald + gald);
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
        let mut fixture =
            Native::new(&[1])?.stage(|_, setup| setup.formation_count = formations)?;
        for _ in 0..1201 {
            fixture.lifecycle.live_mut().world_update(
                &mut fixture.battle,
                resonance_battle::BattleInput::default(),
            )?;
        }
        let saved = fixture.escape_save()?;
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
        let mut native = reward_fixture(&[2, 1])?;
        native.party.battle_rules.modifiers = resonance_events::battle::Rules::EXPERIENCE_DOUBLE
            | resonance_events::battle::Rules::GALD_DOUBLE
            | resonance_events::battle::Rules::ITEM_DROP_BONUS;
        let member = &mut native.party.members[1];
        member.equipment[3] = (item != 0).then(|| self::item(item));
        member.training.ex_skills = equipped(skills);
        if fallen {
            member.hp = 0;
        }
        let mut fixture = native.with_defeated_enemies()?;
        forget_compounds(&mut fixture, 1);
        let modifiers = fixture.modifiers()?;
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
        let mut native = reward_fixture(if active { &[4, 1] } else { &[1] })?;
        native.party.members[3].training.ex_skills[0] = Some(effect(Ex::Happiness));
        native.party.members[0].training.ex_skills = equipped([1, 2, 6, 0]);
        let mut fixture = native.with_defeated_enemies()?;
        forget_compounds(&mut fixture, 0);
        if !active {
            let active = fixture.lifecycle.live_mut();
            let member = &active.party.members[3];
            let alternate = resonance_content::costumes::Key::new("costumes/reward-inactive-alt")?;
            assert_ne!(alternate, member.costume);
            assert_eq!(
                active
                    .session
                    .catalogue::<resonance_content::costumes::Entry>()?
                    .get(&alternate)?
                    .character,
                member.character
            );
            rules(&mut active.session)
                .titles
                .get_mut(&member.title)
                .unwrap()
                .costume = Some(alternate);
        }
        let modifiers = fixture.modifiers()?;
        observe!("Happiness availability";
            modifiers.happiness_luck.is_some() => active;
            modifiers.happiness_recipient_luck.is_some();
            modifiers.members[&character(Character::Lloyd)].vital_growth => [true; 2];
        );
        let unavailable = fixture.live().setup.reward_modifiers(
            &fixture.snapshot()?,
            &fixture.live().session,
            &[],
        )?;
        assert!(unavailable.happiness_luck.is_none());
        assert!(unavailable.happiness_recipient_luck.is_some());
    }
    Ok(())
}

#[test]
fn invalid_reward_resources_do_not_publish_party_randomness_or_results() -> Result<()> {
    for invalid_drop in [false, true] {
        let mut native = reward_fixture(&[1, 4])?;
        let member = &mut native.party.members[0];
        member.experience = native_session().experience[usize::from(member.level) + 1] - 1;
        let mut fixture = native.with_defeated_enemies()?;
        fixture.victory()?;
        Arc::get_mut(&mut fixture.lifecycle.live_mut().setup)
            .unwrap()
            .enemies[0]
            .reward
            .experience = 100;
        if invalid_drop {
            let reward =
                &mut Arc::make_mut(&mut fixture.lifecycle.live_mut().setup).enemies[0].reward;
            reward.drops[0] = Some(resonance_content::monster::ItemDrop {
                item: ItemKey::new("items/missing")?,
                chance: 100,
            });
        } else {
            let title = fixture.live().party.members[0].title.clone();
            rules(&mut fixture.lifecycle.live_mut().session)
                .titles
                .remove(&title);
        }
        let error = preserves!(fixture.award();
            fixture.party_value()?, fixture.live().gameplay_random,
            fixture.battle.random_state(), fixture.battle.actors()
        )
        .unwrap_err();
        let expected = if invalid_drop {
            "missing awarded item"
        } else {
            "missing or foreign party title"
        };
        assert!(error.to_string().contains(expected), "{error:#}");
        assert!(fixture.live().results.is_none());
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
        let mut native = reward_fixture(&[5, 1])?;
        for index in [4, 0] {
            native.party.members[index].base_stats[1] = 250;
            native.party.members[index].tp = initial;
        }
        native.party.members[4]
            .training
            .compound_ex_skills
            .insert(effect(Ex::SpiritHealer));
        if active_skill {
            native.party.members[4].training.ex_skills = equipped([1, 2, 0, 0]);
        }
        let mut fixture = native.with_defeated_enemies()?;
        fixture.victory()?;
        if active_skill {
            forget_compounds(&mut fixture, 4);
        }
        fixture.award()?;
        let sheena = fixture.live().actor_for(Character::Sheena.raw().into())?;
        let notices = &fixture.live().results.as_ref().unwrap().notices;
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
        observe!("post-growth vitals";
            actor.equipment.max_tp => 250;
            actor.tp => initial + sheena_gain;
            preserves!(fixture.award(); fixture.party_value()?, balances(&fixture.battle)).is_err();
            fixture.live().party.members[4].tp => fixture.actor(sheena).tp;
        );
    }
    Ok(())
}

#[test]
fn result_advancement_stages_level_up_recipients_and_times_their_feedback() -> Result<()> {
    use crate::battle::lifecycle::Input;
    use resonance_battle::{BattlePhase, Cue};
    use resonance_content::{assert_member, matching_values};
    let mut fixture = Native::new(&[1, 2, 3])?.stage(|actors, _| {
        actors[2].availability = resonance_battle::ActorAvailability::Absent;
        actors.last_mut().unwrap().hp = 0;
    })?;
    let mut display = Display;
    for _ in 0..50 {
        fixture.visit(Input::default(), &mut display)?;
        if fixture.lifecycle.pending_results().is_some() {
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
    fixture
        .lifecycle
        .live_mut()
        .results
        .as_mut()
        .unwrap()
        .notices = vec![
        level(Character::Lloyd),
        level(Character::Colette),
        level(Character::Genis),
        compound(Character::Genis),
        compound(Character::Colette),
    ];
    let lloyd = fixture.live().actor_for(Character::Lloyd.raw().into())?;
    let colette = fixture.live().actor_for(Character::Colette.raw().into())?;
    let winner = Selection {
        actor: colette,
        character: character(Character::Colette),
        ..*fixture.live().selection().unwrap()
    };
    assert_eq!(
        fixture.live().result_foreground(&fixture.battle, &winner)?,
        [colette, lloyd]
    );
    for age in 0..=181 {
        if age == 100 {
            let paused = fixture.visit(Input::with_pause(true), &mut display)?;
            assert_member!(not paused.cues, Cue::ResultAdvancement { .. });
        }
        let frame = fixture.visit(Input::default(), &mut display)?;
        let batches: Vec<_> =
            matching_values!(frame.cues, Cue::ResultAdvancement { actors, .. } => actors.clone())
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
        let mut native = reward_fixture(&[character, 1, 2, 3, 5])?;
        native.party.members[usize::from(character - 1)]
            .training
            .ex_skills = equipped([1, 2, 0, 0]);
        let mut fixture = native.with_defeated_enemies()?;
        let index = usize::from(character - 1);
        forget_compounds(&mut fixture, index);
        let modifiers = fixture.modifiers()?;
        let mut expected = [0; 9];
        expected[index] = 10;
        let actual: [u8; 9] = std::array::from_fn(|index| {
            modifiers
                .members
                .get(&fixture.live().party.members[index].character)
                .map_or(0, |bonus| bonus.skill_percent)
        });
        assert_eq!(actual, expected);
    }
    Ok(())
}

#[test]
fn presea_tough_recipe_reads_live_hp_bands() -> Result<()> {
    let mut native = reward_fixture(&[7, 1])?;
    native.party.members[6].base_stats[0] = 1000;
    native.party.members[6].training.ex_skills = equipped([1, 2, 0, 0]);
    let mut fixture = native.with_defeated_enemies()?;
    let presea = fixture.live().actor_for(Character::Presea.raw().into())?;

    for (hp, expected) in [(249, 15), (250, 10), (500, 5), (750, 0), (1000, 0)] {
        fixture.battle.set_actor_vitals(presea, hp, 1000, 0, 100)?;
        let modifiers = fixture.modifiers()?;
        observe!("local experience percentages";
            modifiers.members[&character(Character::Presea)].skill_percent => expected;
            modifiers.members[&character(Character::Lloyd)].skill_percent => 0;
        );
    }
    Ok(())
}

#[test]
fn reward_modifiers_follow_committed_equipment() -> Result<()> {
    let mut native = reward_fixture(&[1])?;
    native.party.members[0].equipment[3] = Some(item(1));
    properties(&mut native.menus, 1).experience_percent = 50;
    properties(&mut native.menus, 2).experience_percent = 100;
    let mut fixture = native.with_defeated_enemies()?;
    let before = fixture.modifiers()?;
    observe!("before loadout replacement";
        before.members[&character(Character::Lloyd)].equipment_percent => 50;
        before.gald_one_and_a_half && !before.gald_double;
    );
    let mut next = fixture.live().party.clone();
    next.members[0].equipment[3] = Some(item(2));
    assert_eq!(fixture.modifiers()?, before);
    fixture
        .lifecycle
        .live_mut()
        .commit_equipment(&mut fixture.battle, next)?;
    let after = fixture.modifiers()?;
    observe!("after loadout replacement";
        after.members[&character(Character::Lloyd)].equipment_percent => 100;
        !after.gald_one_and_a_half && after.gald_double;
        fixture.field.members[0].equipment[3] => Some(item(1));
    );
    Ok(())
}

#[test]
fn consumed_rescue_gear_settles_before_strategy_victory_and_escape() -> Result<()> {
    use resonance_battle::RescueEquipment;
    use resonance_content::menu_data::{EquipmentRescue, ExStat, ExStatBonus};
    for (page, escape) in [
        (None, false),
        (Some(Page::Strategy), false),
        (Some(Page::Equip), false),
        (None, true),
    ] {
        let mut native = reward_fixture(&[7])?;
        let member = &mut native.party.members[6];
        // A level increase has its own vitals clamp and would mask a failed settlement.
        member.level = native_session().max_level();
        member.experience = native_session().experience[usize::from(member.level)];
        member.equipment[3] = Some(item(2));
        member.training.ex_skills = equipped([1, 2, 0, 0]);
        member.hp = 75;
        member.base_stats[1] = 80;
        member.tp = 100;
        let doll = properties(&mut native.menus, 2);
        doll.rescue = Some(EquipmentRescue::Consumable);
        doll.experience_percent = 50;
        for stat in [ExStat::MaxHp, ExStat::MaxTp] {
            doll.stat_bonuses.push(ExStatBonus { stat, percent: 50 });
        }
        let mut f = native.stage(|actors, setup| {
            // A lethal rescue consumes the slot but leaves combat's old maxima.
            actors[0].equipment.rescue[1] = Some(RescueEquipment::Consumed(3));
            if !escape {
                defeat(actors, Side::Enemy);
            }
            setup.enemies[0].reward.experience = 20;
            setup.enemies[0].reward.gald = 101;
        })?;
        let session = f.live().session.clone();
        let check = |party: &Party| -> Result<()> {
            let member = &party.members[6];
            assert!(member.equipment[3].is_none());
            assert_eq!([member.hp, member.tp], [75, 80]);
            assert_eq!(member.maximum_vitals(), [100, 80]);
            party.validate(&session)
        };
        if let Some(page) = page {
            f.open(page, 0)?;
            check(f.draft())?;
            cancel_editor(f.lifecycle.live_mut(), &mut f.battle)?;
            f.lifecycle.live_mut().leave_editor();
        }
        let actor = f.actor(f.leader());
        assert_eq!((actor.hp, actor.equipment.max_hp), (75, 150));
        assert_eq!((actor.tp, actor.equipment.max_tp), (100, 120));
        let completed = if escape {
            f.settle_escape()?
        } else {
            for _ in 0..400 {
                if f.visit(lifecycle::Input::with_confirm(true), &mut Display)?
                    .outcome
                    .is_some()
                {
                    break;
                }
            }
            f.lifecycle.take_completed().context("missing victory")?
        };
        let party = &completed.party;
        check(party)?;
        // Tough Experience grants nothing at 75/100 HP. Grade measures the
        // original combat state, where neither vital was full.
        let experience = party.members[6].experience - f.field.members[6].experience;
        let gald = party.gald - f.field.gald;
        let grade = party.battles.grade - f.field.battles.grade;
        assert_eq!(
            (experience, gald, grade),
            if escape { (0, 0, 0) } else { (20, 101, 200) }
        );
    }
    Ok(())
}

#[test]
fn consumed_rescue_slots_snapshot_once_and_equipment_replacement_keeps_new_gear() -> Result<()> {
    use resonance_battle::{EquipmentReplacement, RescueEquipment};
    use resonance_content::menu_data::EquipmentRescue;
    let mut native = reward_fixture(&[1])?;
    native.party.members[0].equipment = gear([3, 4, 5, 1, 1, 6]);
    let mut f = native.with_defeated_enemies()?;
    let menus = rules(&mut f.lifecycle.live_mut().session);
    properties(menus, 1).rescue = Some(EquipmentRescue::Consumable);
    properties(menus, 2).rescue = Some(EquipmentRescue::Chance);
    let id = f.leader();
    let set_rescue = |battle: &mut Battle, equipment| {
        let live = &battle.actors()[id];
        let mut attributes = live.equipment.clone();
        attributes.rescue = equipment;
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
    let first = f.snapshot()?;
    assert_eq!(first.members[0].equipment, gear([3, 4, 5, 0, 1, 6]));
    assert_eq!(
        serde_json::to_value(f.snapshot()?)?,
        serde_json::to_value(&first)?
    );
    let mut next = first;
    next.members[0].equipment[3] = Some(item(2));
    f.lifecycle
        .live_mut()
        .commit_equipment(&mut f.battle, next)?;
    assert_eq!(f.snapshot()?.members[0].equipment, gear([3, 4, 5, 2, 1, 6]));
    set_rescue(
        &mut f.battle,
        [Some(RescueEquipment::Consumed(u8::MAX)), None, None],
    )?;
    let before = serde_json::to_value(&f.live().party)?;
    assert!(f.lifecycle.live_mut().sync_party(&f.battle).is_err());
    assert_eq!(serde_json::to_value(&f.live().party)?, before);
    Ok(())
}
