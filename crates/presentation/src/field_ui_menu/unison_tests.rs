use super::test_support::Fixture;
use super::*;

#[test]
#[ignore = "requires locally cooked menus; verifies scripted cursor geometry"]
fn unison_cursor_follows_the_character_and_arte_list() -> Result<()> {
    let fixture = Fixture::load()?;
    let mut menu = fixture.menu(Page::Unison);
    for (slot, listing, row, first, anchor) in [
        (0, false, 0, 0, [32., 88.]),
        (3, false, 0, 0, [32., 250.]),
        (0, true, 9, 3, [280., 248.]),
    ] {
        menu.ui.retain("menu::unison_state::slot", slot);
        menu.ui
            .set_instance("menu::unison_state::listing", listing.into());
        menu.ui.set_instance("menu::unison_state::row", row);
        menu.ui.set_instance("menu::unison_state::first", first);
        let mut field = fixture.drawing(10);
        field.paint_menu_test(&menu)?;
        let mut battle = fixture.drawing(10);
        battle.paint_battle_ui_test(BattlePage::Editor(&menu, menu.tech_page()), &menu.ui)?;
        for (drawing, combat) in [(field, false), (battle, true)] {
            let mut expected = fixture.drawing(10);
            expected.plane = if listing {
                3
            } else if combat {
                1
            } else {
                2
            };
            if combat {
                expected.cursor(anchor, 255);
            } else {
                expected.cursor_trail(anchor, 255);
            }
            for (key, batch) in expected.batches {
                assert!(
                    drawing.batches.get(&key) == Some(&batch),
                    "{key:?} at {anchor:?}"
                );
            }
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires locally cooked menus; verifies independent loadout drawing"]
fn loadout_has_one_arte_per_character_and_no_button_or_stick_slots() -> Result<()> {
    let mut fixture = Fixture::load()?;
    let mut menu = fixture.menu(Page::Unison);
    let member = menu.unison_page().member_at(0).unwrap();
    assert!(menu.party().members[member].active_unison_arte().is_some());
    let first = fixture.paint(&menu)?;
    fixture.export_drawing(&first, "RESONANCE_UNISON_PREVIEW")?;
    let first = first.batches;
    // Changing regular assignments cannot change this page's chosen arte.
    fixture.party.members[0].arte_bindings.clear();
    menu = fixture.menu(Page::Unison);
    let second = fixture.paint(&menu)?;
    assert!(first == second.batches);
    for ((_, _, material), batch) in &second.batches {
        if *material == MaterialKey::InputIcons {
            for p in &batch.positions {
                assert!(
                    (240. - p[1]) * 448. / 480. >= 312.,
                    "physical input icon leaked into loadout rows"
                );
            }
        }
    }
    menu.ui.set_instance("menu::unison_state::listing", 1);
    let drawing = fixture.paint(&menu)?;
    fixture.export_drawing(&drawing, "RESONANCE_UNISON_LIST_PREVIEW")?;
    Ok(())
}
