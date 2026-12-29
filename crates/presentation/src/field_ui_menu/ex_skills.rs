//! Rich descriptions for stable EX skill handles.
use super::*;

#[test]
#[ignore = "requires cooked menus, CPU drawing only"]
fn max_gem_confirmation_and_preview_crossfade() -> Result<()> {
    use resonance_events::input::Button;
    use resonance_game::field::FieldInput;

    let fixture = super::test_support::Fixture::load()?;
    let mut menu = fixture.menu(Page::ExSkills);
    let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
    for item in &fixture.data.ex_skills.gem_items {
        party.items.insert(item.clone(), 1);
    }
    menu.prime_page()?;
    // Select the third slot and open the Max gem confirmation. Let its
    // popup reach half opacity before checking the two cursor layers.
    use Button::{Accept, Down};
    test_support::press(&mut menu, &[Down, Down, Accept], 8)?;
    menu.step(FieldInput {
        scroll_pressed: [false, true],
        ..Default::default()
    });
    test_support::press(&mut menu, &[Down, Down, Down, Accept], 3)?;
    assert_eq!(menu.ui.get("menu::ex_state::view.popup", 0), 128);
    let modal = fixture.paint(&menu)?;
    let mut expected = fixture.drawing(0);
    // Name, selected slot and last visible gem remain under the confirmation.
    for anchor in [[32., 72.], [32., 152.], [32., 301.]] {
        expected.cursor(anchor, 127);
    }
    let cursor = modal.cursor_texture().0;
    let underlying = (1, DrawRole::Cursor, cursor);
    assert!(modal.batches[&underlying] == expected.batches[&underlying]);
    let question = (3, DrawRole::Cursor, cursor);
    assert_eq!(modal.batches[&question].colors[4][3], 128. / 255.);

    test_support::press(&mut menu, &[Accept], 0)?;
    assert_eq!(menu.ui.get("menu::ex_state::view.focus", -1), 4);
    assert_eq!(menu.ex_choices(menu.member().active_gems()[2]).len(), 16);
    for tick in 1..=8 {
        menu.step(Default::default());
        let mut draw = fixture.drawing(tick);
        draw.paint_menu_test(&menu)?;
        assert!(!draw.batches.contains_key(&question));
        // The large incoming list always scrolls. A second arrow slides out
        // with the outgoing preview until the last frame of the crossfade.
        let arrows = &draw.batches[&(1, DrawRole::Scroll, MaterialKey::Texture(SCROLL_DOWN))];
        assert_eq!(arrows.positions.len(), if tick == 8 { 4 } else { 8 });
    }
    Ok(())
}
