use super::item_tests::{
    PreparedFixture, close_equipment as finish_equipment, enter_battle, prepared_fixture_with_party,
};
use super::*;
use resonance_content::diagnostics::Diagnostics;

fn close_equipment(
    fixture: &mut PreparedFixture,
    edit: impl FnOnce(&mut Candidate) -> Result<()>,
) -> Result<()> {
    let (mut page, mut character) = fixture.candidate.begin_equipment(&mut fixture.battle, 0)?;
    edit(&mut fixture.candidate)?;
    finish_equipment(
        &mut fixture.candidate,
        &mut fixture.battle,
        &mut page,
        &mut character,
    )
}

fn equip(candidate: &mut Candidate, weapon: u16) -> Result<()> {
    let weapon = super::test_support::native_key::<resonance_content::items::Entry>(
        &candidate.session,
        u32::from(weapon),
    )?;
    ensure!(
        candidate
            .menu_party
            .as_mut()
            .unwrap()
            .equip_slot(&candidate.session, 0, 0, Some(&weapon))
            .map_err(anyhow::Error::msg)?,
        "weapon edit did not change inventory"
    );
    Ok(())
}

#[test]
#[ignore = "requires cooked equipment, titles and encounter assets; CPU only"]
fn zelos_victory_displays_gilgamesh_between_casanova_and_commander_in_chief() -> Result<()> {
    let mut fixture = prepared_fixture_with_party(&[6, 2, 4, 5], 2, &[], |party, _, _| {
        let member = &mut party.members[5];
        for (slot, item) in [
            (0, "items/excalibur"),
            (1, "items/golden-armor"),
            (2, "items/golden-helm"),
            (4, "items/jet-boots"),
            (5, "items/hyper-gauntlet"),
        ] {
            member.equipment[slot] = Some(ItemKey::new(item)?);
        }
        Ok(())
    })?;
    let candidate = &mut fixture.candidate;
    let battle = &mut fixture.battle;
    enter_battle(candidate, battle)?;
    let (actor, zelos) = candidate.setup.actors[0].clone();
    for _ in 0..4 {
        battle.record_strategy_order(actor);
    }
    for (actor, _) in &candidate.setup.actors {
        battle.set_control_mode(*actor, resonance_battle::Control::Auto)?;
    }
    for enemy in &candidate.setup.enemies {
        let target = &battle.actors()[enemy.actor.index()];
        battle.set_actor_vitals(
            enemy.actor,
            1,
            target.equipment.max_hp,
            0,
            target.equipment.max_tp,
        )?;
    }
    for _ in 0..4000 {
        fixture.lifecycle.step(
            battle,
            Default::default(),
            candidate,
            &mut super::test_support::Display,
        )?;
        if candidate.results().is_some() {
            break;
        }
    }
    let titles: Vec<_> = candidate
        .results()
        .context("victory did not reach the result screen")?
        .notices
        .iter()
        .filter_map(|notice| match notice {
            ResultNotice::Title { character, title } if character == &zelos => Some(title.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        titles,
        [
            "titles/zelos/casanova",
            "titles/zelos/gilgamesh",
            "titles/zelos/commander-in-chief"
        ]
    );
    Ok(())
}

#[test]
#[ignore = "requires current prepared battle assets; CPU only"]
fn wooden_blade_equip_history_commits_only_final_changed_weapon_and_survives_return() -> Result<()>
{
    let mut fixture = prepared_fixture_with_party(&[1, 2], 2, &[], |party, session, _| {
        party.members[0].equipment[0] = Some(super::test_support::native_key(session, 135)?);
        party
            .change_item(session, &super::test_support::native_key(session, 136)?, 1)
            .map_err(anyhow::Error::msg)?;
        Ok(())
    })?;
    enter_battle(&mut fixture.candidate, &mut fixture.battle)?;
    let random = fixture.battle.random_state();
    close_equipment(&mut fixture, |candidate| {
        equip(candidate, 136)?;
        equip(candidate, 135)
    })?;
    assert!(!fixture.candidate.party.battles.lloyd_non_wooden_blade_used);
    assert_eq!(fixture.battle.ledger().achievements[0].weapon_changes, 0);
    close_equipment(&mut fixture, |candidate| equip(candidate, 136))?;
    assert!(fixture.candidate.party.battles.lloyd_non_wooden_blade_used);
    close_equipment(&mut fixture, |candidate| equip(candidate, 135))?;
    assert!(fixture.candidate.party.battles.lloyd_non_wooden_blade_used);
    assert_eq!(fixture.battle.ledger().achievements[0].weapon_changes, 2);
    assert!(!fixture.field.battles.lloyd_non_wooden_blade_used);
    assert_eq!(
        fixture.field.members[0].equipment[0],
        Some(super::test_support::native_key(
            &fixture.candidate.session,
            135
        )?)
    );
    assert_eq!(fixture.battle.random_state(), random);
    Ok(())
}

#[test]
#[ignore = "requires current prepared battle assets; CPU only"]
fn rejected_equipment_keeps_party_actors_and_title_history_under_both_error_policies() -> Result<()>
{
    for paranoid in [false, true] {
        let PreparedFixture {
            mut candidate,
            mut battle,
            field,
            ..
        } = prepared_fixture_with_party(&[1, 2], 2, &[], |party, session, _| {
            party.members[0].equipment[0] = Some(super::test_support::native_key(session, 135)?);
            party
                .change_item(session, &super::test_support::native_key(session, 136)?, 1)
                .map_err(anyhow::Error::msg)?;
            Ok(())
        })?;
        battle.set_diagnostics(Diagnostics::new(paranoid));
        enter_battle(&mut candidate, &mut battle)?;
        let (mut page, mut character) = candidate.begin_equipment(&mut battle, 0)?;
        let party = serde_json::to_value(&candidate.party)?;
        let field_before = serde_json::to_value(&field)?;
        let random = battle.random_state();
        let actors = battle.actors().to_vec();
        equip(&mut candidate, 136)?;
        // Invalid data on the later actor must reject the entire draft.
        candidate.menu_party.as_mut().unwrap().members[1].ex_skills = [
            Some(resonance_content::ex_skills::Key::new("ex-skills/missing")?),
            None,
            None,
            None,
        ];
        let closed = finish_equipment(&mut candidate, &mut battle, &mut page, &mut character);
        assert_eq!(closed.is_err(), paranoid);
        assert!(
            battle
                .diagnostics()
                .entries()
                .iter()
                .any(|entry| entry.scope == "battle equipment"
                    && entry.message.contains("missing EX skill"))
        );
        assert_eq!(serde_json::to_value(&candidate.party)?, party);
        assert!(!candidate.party.battles.lloyd_non_wooden_blade_used);
        assert_eq!(battle.actors(), actors.as_slice());
        assert_eq!(battle.random_state(), random);
        assert_eq!(battle.ledger().achievements[0].weapon_changes, 0);
        assert!(candidate.menu_party.is_none());
        assert_eq!(serde_json::to_value(&field)?, field_before);
    }
    Ok(())
}
