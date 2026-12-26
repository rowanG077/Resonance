//! Actual encounter preparation and Candidate global equipment projection.
use super::{
    equipment_model::{native_member, open_equipment},
    *,
};
use crate::menu::MenuAction;

#[test]
#[ignore = "requires cooked encounter and equipment assets; CPU only"]
fn magic_mist_equipment_page_refresh_preserves_all_divide_and_rng() -> Result<()> {
    const MAGIC_MIST: u16 = 456;
    const ALL_DIVIDE: u16 = 38;

    let PreparedFixture {
        mut candidate,
        mut battle,
        field,
        ..
    } = prepared_fixture_with_party(&[1, 2, 4], 0, &[], |party, session, _| {
        let lloyd = native_member(party, session, 1)?;
        let kratos = native_member(party, session, 9)?;
        party.members[lloyd].equipment[3] = None;
        party.members[kratos].equipment[3] = Some(native_item(session, MAGIC_MIST)?);
        for item in [ALL_DIVIDE, MAGIC_MIST] {
            party
                .change_item(session, &native_item(session, item)?, 1)
                .map_err(anyhow::Error::msg)?;
        }
        Ok(())
    })?;
    let magic_mist = native_item(&candidate.session, MAGIC_MIST)?;
    let all_divide = native_item_id(&candidate.session, ALL_DIVIDE)?;
    let lloyd = native_member(&candidate.party, &candidate.session, 1)?;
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
        open_equipment(&mut candidate, &mut battle)?;
        // Accessory1 is overview row4, backed by saved equipment slot3.
        for _ in 0..4 {
            candidate.update_editor(&mut battle, Some(MenuAction::Down))?;
        }
        assert_eq!(candidate.editor_value("menu::equip_state::slot"), 4);
        if equipped {
            for _ in 0..2 {
                candidate.update_editor(&mut battle, Some(MenuAction::Confirm))?;
            }
        } else {
            candidate.update_editor(&mut battle, Some(MenuAction::Alternate))?;
        }
        let draft = candidate.menu_party.as_ref().unwrap();
        assert_eq!(
            draft.members[lloyd].equipment[3].as_ref(),
            equipped.then_some(&magic_mist)
        );
        assert_eq!(
            draft.items.get(&magic_mist).copied().unwrap_or(0),
            u8::from(!equipped)
        );
        assert_eq!(
            candidate.party.members[lloyd].equipment,
            committed_equipment
        );
        assert_eq!(candidate.party.items, committed_inventory);
        assert!(candidate.menu_party.is_some());
        close_equipment(&mut candidate, &mut battle)?;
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
