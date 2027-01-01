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
        let field = fixture.paint_at(&menu, 10)?;
        let battle = fixture.stock(Owner::Battle(battle_editor(&menu)), &menu.ui, 10)?;
        fixture.expect_layers(&field.batches, 10, if listing { 3 } else { 2 }, |draw| {
            draw.cursor_trail(anchor, 255)
        });
        fixture.expect_layers(&battle.batches, 10, if listing { 3 } else { 1 }, |draw| {
            draw.cursor(anchor, 255)
        });
    }
    Ok(())
}

#[test]
#[ignore = "requires locally cooked menus; verifies independent loadout drawing"]
fn loadout_has_one_arte_per_character_and_no_button_or_stick_slots() -> Result<()> {
    let mut fixture = Fixture::load()?;
    let mut menu = fixture.menu(Page::Unison);
    let member = menu.roster().unison_member(0).unwrap();
    assert!(menu.party().members[member].active_unison_arte().is_some());
    let first = fixture.paint(&menu)?;
    fixture.export_drawing(&first, "RESONANCE_UNISON_PREVIEW")?;
    let first = first.batches;
    // Changing regular assignments cannot change this page's chosen arte.
    fixture.party.members[0].training.arte_bindings.clear();
    menu = fixture.menu(Page::Unison);
    let second = fixture.paint(&menu)?;
    assert!(first == second.batches);
    for ((_, _, material), [_, y], _) in second.vertices() {
        if material == InputIcons {
            assert!(y >= 312., "physical input icon leaked into loadout rows");
        }
    }
    menu.ui.set_instance("menu::unison_state::listing", 1);
    let drawing = fixture.paint(&menu)?;
    fixture.export_drawing(&drawing, "RESONANCE_UNISON_LIST_PREVIEW")?;
    Ok(())
}
