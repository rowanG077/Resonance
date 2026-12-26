use super::item_tests::{
    Display, PreparedFixture, close_equipment, enter_battle, native_item,
    prepared_fixture_with_party,
};
use super::*;
use crate::menu::Page;
use resonance_content::diagnostics::Diagnostics;

fn wooden_blade_fixture() -> Result<PreparedFixture> {
    prepared_fixture_with_party(&[1, 2], 2, &[], |party, session, _| {
        party.members[0].equipment[0] = Some(native_item(session, 135)?);
        party
            .change_item(session, &native_item(session, 136)?, 1)
            .map_err(anyhow::Error::msg)?;
        Ok(())
    })
}

fn change_weapons(f: &mut PreparedFixture, weapons: &[u16]) -> Result<()> {
    f.candidate.open_editor(&f.battle, Page::Equip, 0)?;
    for &weapon in weapons {
        equip(&mut f.candidate, weapon)?;
    }
    close_equipment(&mut f.candidate, &mut f.battle)
}

fn equip(candidate: &mut Candidate, weapon: u16) -> Result<()> {
    let weapon = native_item(&candidate.session, weapon)?;
    let draft = candidate.menu_party.as_mut().unwrap();
    ensure!(
        draft.equip_slot(&candidate.session, 0, 0, Some(&weapon))?,
        "weapon edit did not change inventory"
    );
    Ok(())
}

#[test]
#[ignore = "requires cooked equipment, titles and encounter assets; CPU only"]
fn zelos_entry_award_takes_priority_over_completed_equipment_set() -> Result<()> {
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
    let zelos = candidate.setup.actors[0].1.clone();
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
        fixture
            .lifecycle
            .step(battle, Default::default(), candidate, &mut Display)?;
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
    assert_eq!(titles, ["titles/zelos/casanova"]);
    Ok(())
}

#[test]
#[ignore = "requires current prepared battle assets; CPU only"]
fn wooden_blade_equip_history_commits_only_final_changed_weapon_and_survives_return() -> Result<()>
{
    let mut fixture = wooden_blade_fixture()?;
    enter_battle(&mut fixture.candidate, &mut fixture.battle)?;
    let random = fixture.battle.random_state();
    change_weapons(&mut fixture, &[136, 135])?;
    assert!(!fixture.candidate.party.battles.lloyd_non_wooden_blade_used);
    assert_eq!(fixture.battle.ledger().achievements[0].weapon_changes, 0);
    change_weapons(&mut fixture, &[136])?;
    assert!(fixture.candidate.party.battles.lloyd_non_wooden_blade_used);
    change_weapons(&mut fixture, &[135])?;
    assert!(fixture.candidate.party.battles.lloyd_non_wooden_blade_used);
    assert_eq!(fixture.battle.ledger().achievements[0].weapon_changes, 2);
    assert!(!fixture.field.battles.lloyd_non_wooden_blade_used);
    assert_eq!(
        fixture.field.members[0].equipment[0],
        Some(native_item(&fixture.candidate.session, 135)?)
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
        } = wooden_blade_fixture()?;
        battle.set_diagnostics(Diagnostics::new(paranoid));
        enter_battle(&mut candidate, &mut battle)?;
        candidate.open_editor(&battle, Page::Equip, 0)?;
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
        let closed = close_equipment(&mut candidate, &mut battle);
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
