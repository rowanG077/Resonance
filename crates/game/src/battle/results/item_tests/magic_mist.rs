//! Actual encounter preparation and Candidate global equipment projection.
use super::*;
use crate::menu::MenuAction;

#[test]
#[ignore = "requires cooked encounter and equipment assets; CPU only"]
fn magic_mist_equipment_page_refresh_preserves_all_divide_and_rng() -> Result<()> {
    use crate::menu::Input;
    const MAGIC_MIST: u16 = 456;
    const ALL_DIVIDE: u16 = 38;

    let PreparedFixture {
        mut candidate,
        mut battle,
        field,
        ..
    } = prepared_fixture_with_party(&[1, 2, 4], 0, &[], |party, session, _| {
        let lloyd = party
            .member_index(&native_key::<CharacterEntry>(session, 1)?)
            .map_err(anyhow::Error::msg)?;
        let kratos = party
            .member_index(&native_key::<CharacterEntry>(session, 9)?)
            .map_err(anyhow::Error::msg)?;
        party.members[lloyd].equipment[3] = None;
        party.members[kratos].equipment[3] = Some(native_item(session, MAGIC_MIST)?);
        party
            .change_item(session, &native_item(session, ALL_DIVIDE)?, 1)
            .map_err(anyhow::Error::msg)?;
        party
            .change_item(session, &native_item(session, MAGIC_MIST)?, 1)
            .map_err(anyhow::Error::msg)?;
        Ok(())
    })?;
    let magic_mist = native_item(&candidate.session, MAGIC_MIST)?;
    let all_divide = native_item_id(&candidate.session, ALL_DIVIDE)?;
    let lloyd = candidate
        .party
        .member_index(&native_key::<CharacterEntry>(&candidate.session, 1)?)
        .map_err(anyhow::Error::msg)?;
    enter_battle(&mut candidate, &mut battle)?;
    let user = candidate.setup.actors[0].0;
    release(
        &mut candidate,
        &mut battle,
        Release {
            user,
            target: user,
            item: all_divide,
        },
    )?;
    assert!(battle.all_divide_active());
    battle.toggle_escape(user)?;
    let mut growth = Vec::new();

    for equipped in [true, false, true] {
        let random = battle.random_state();
        let committed_equipment = candidate.party.members[lloyd].equipment.clone();
        let committed_inventory = candidate.party.items.clone();
        let (mut page, mut character) = candidate.begin_equipment(&mut battle, 0)?;
        for _ in 0..12 {
            candidate.step_equipment(&mut battle, &mut page, &mut character, Input::default())?;
        }
        // Accessory1 is overview row4, backed by saved equipment slot3.
        for _ in 0..4 {
            candidate.step_equipment(
                &mut battle,
                &mut page,
                &mut character,
                Some(MenuAction::Down),
            )?;
        }
        assert_eq!(page.slot, 4);
        if equipped {
            for _ in 0..2 {
                candidate.step_equipment(
                    &mut battle,
                    &mut page,
                    &mut character,
                    Some(MenuAction::Confirm),
                )?;
            }
        } else {
            candidate.step_equipment(
                &mut battle,
                &mut page,
                &mut character,
                Some(MenuAction::Alternate),
            )?;
        }
        assert_eq!(
            candidate.menu_party.as_ref().unwrap().members[lloyd].equipment[3],
            if equipped {
                Some(magic_mist.clone())
            } else {
                None
            }
        );
        assert_eq!(
            candidate
                .menu_party
                .as_ref()
                .unwrap()
                .items
                .get(&magic_mist)
                .copied()
                .unwrap_or(0),
            u8::from(!equipped)
        );
        assert_eq!(
            candidate.party.members[lloyd].equipment,
            committed_equipment
        );
        assert_eq!(candidate.party.items, committed_inventory);
        assert!(candidate.menu_party.is_some());
        close_equipment(&mut candidate, &mut battle, &mut page, &mut character)?;
        assert!(battle.all_divide_active());
        assert_eq!(battle.random_state(), random);
        assert!(candidate.menu_party.is_none());
        let before = step(&mut candidate, &mut battle)?.escape.unwrap().gauge;
        let after = step(&mut candidate, &mut battle)?.escape.unwrap().gauge;
        growth.push(after - before);
    }
    // Reserve gear cannot supply the bonus after the combatant unequips it.
    assert!(growth[1] > 0 && growth[0] > growth[1]);
    assert_eq!(growth[0], growth[2], "re-equipping must restore the bonus");
    assert_eq!(field.members[lloyd].equipment[3], None);
    assert_eq!(field.items[&magic_mist], 1);
    assert!(battle.all_divide_active());
    assert!(!battle.is_diagnostic());
    Ok(())
}
