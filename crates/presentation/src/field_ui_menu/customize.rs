//! Rendering and input integration tests for the settings editor.
use super::test_support::Fixture;
use super::*;
use resonance_content::input::StandardAction;
use resonance_content::menu_data::{
    ANTI_ALIASING_OPTION, AUDIO_LANGUAGE_OPTION, DISPLAY_MODE_OPTION, LEARN_ELEMENTAL_ARTES_OPTION,
};
use resonance_content::options;

const VISIBLE_OPTIONS: usize = 9;

fn set(menu: &mut Menu, key: &str, value: i32) {
    menu.ui
        .set_instance(&format!("menu::customize_state::{key}"), value);
}

// At tick zero the last cursor image has no bob. Recover its anchor from
// the top-right vertex, ignoring earlier trail copies and the shadow.
fn active_cursor(draw: &Drawing<'_>) -> [f32; 2] {
    let (_, batch) = draw
        .batches
        .iter()
        .rev()
        .find(|((_, role, _), _)| *role == DrawRole::Cursor)
        .unwrap();
    let [x, y, _] = batch.positions[batch.positions.len() - 3];
    [x + 320. - 4., ((240. - y) * 448. / 480. - 8.).round()]
}

fn select(menu: &mut Menu, row: usize, panel: i32) {
    let first = row.saturating_sub(VISIBLE_OPTIONS - 1);
    set(menu, "row", row as i32);
    set(menu, "first", first as i32);
    set(menu, "panel", panel);
}

#[test]
#[ignore = "requires current menu artwork/options; CPU drawing only"]
fn customize_renders_modded_labels_dropdown_and_confirmation() -> Result<()> {
    use resonance_content::localization::{Language, TextLanguage};
    use resonance_content::options::Document;
    let fixture = Fixture::load()?;
    let mut doc: Document = fixture.files.json(options::PATH)?;
    doc.options.get_mut("combined_battles").unwrap().name = "Nearby Battles".into();
    doc.confirmations
        .insert("forget_artes".into(), "Forget both kinds?".into());
    let mut menu = Menu::title_customize(
        resonance_content::menu_data::CustomizeSettings {
            learn_elemental_artes: true,
            learn_both_arte_paths: true,
            ..doc.validated_defaults()?
        },
        doc,
    )?;
    menu.install_scripts(fixture.scripts.clone())?;
    set(&mut menu, "fade", 0);
    // A mod label may require a font that is only available after switching.
    let languages = |id: &str, label: &str| {
        [
            Language::English.into(),
            TextLanguage {
                id: id.into(),
                label: label.into(),
            },
        ]
    };
    menu.customize.set_languages(
        &languages("custom", "🙂"),
        &languages("japanese", "Japanese"),
    );
    menu.customize.draft.text_language = "custom".into();
    menu.customize.draft.audio_language = "japanese".into();
    for row in 0..=AUDIO_LANGUAGE_OPTION {
        select(&mut menu, row, 0);
        let first = row.saturating_sub(VISIBLE_OPTIONS - 1);
        assert_eq!(
            active_cursor(&fixture.paint(&menu)?),
            [32., 70. + (row - first) as f32 * 26.]
        );
    }
    select(&mut menu, ANTI_ALIASING_OPTION, ANTI_ALIASING_OPTION as i32);
    let mut transparent = menu.customize.draft.clone();
    transparent.colors.menu[3] = 0;
    let mut drawing = fixture.drawing(0);
    drawing.preferences = Some(&transparent);
    drawing.paint_menu_test(&menu)?;
    let backing = &drawing.batches[&(2, DrawRole::Background, FONT)];
    assert!(backing.colors.iter().all(|color| color[3] == 1.));
    assert!(drawing.batches.contains_key(&(3, DrawRole::Text, FONT)));
    select(&mut menu, 13, 0);
    fixture.paint(&menu)?;
    menu.customize.draft.learn_elemental_artes = false;
    menu.customize.draft.learn_both_arte_paths = false;
    set(&mut menu, "panel", -1);
    assert_eq!(
        menu.customize_data()?
            .document
            .confirmation(menu.customize.forget_confirmation_key().unwrap())?,
        "Forget both kinds?"
    );
    fixture.paint(&menu)?;
    Ok(())
}

fn keymap(fixture: &Fixture) -> Result<Menu> {
    let mut menu = Menu::title_customize(
        Default::default(),
        fixture.files.json::<options::Document>(options::PATH)?,
    )?;
    menu.install_scripts(fixture.scripts.clone())?;
    set(&mut menu, "fade", 0);
    select(&mut menu, 6, 6);
    Ok(menu)
}

#[test]
#[ignore = "requires locally cooked menus; keymap navigation, capture and CPU drawing"]
fn keymap_scrolls_all_actions_and_records_physical_controller_axes() -> Result<()> {
    use resonance_content::input::{AxisDirection, PhysicalInput};
    let fixture = Fixture::load()?;
    let mut menu = keymap(&fixture)?;
    set(&mut menu, "button", StandardAction::Skit as i32);
    menu.prime_page()?;
    menu.drafts_mut().key_capture = Some((StandardAction::Skit, Default::default()));
    menu.capture_physical(&Default::default());
    let axis = PhysicalInput::Axis(AxisDirection::RightUp);
    menu.capture_physical(&[axis.clone()].into());
    menu.capture_physical(&Default::default());
    let inputs = menu.customize.draft.keymap.get(StandardAction::Skit);
    assert!(inputs.contains(&axis));
    assert!(inputs.contains(&PhysicalInput::Key("KeyZ".into())));
    let before = menu.customize.draft.keymap.clone();
    menu.drafts_mut().key_capture = Some((StandardAction::Skit, Default::default()));
    menu.capture_physical(&Default::default());
    menu.capture_physical(
        &[
            PhysicalInput::Key("KeyA".into()),
            PhysicalInput::Key("KeyB".into()),
        ]
        .into(),
    );
    menu.capture_physical(&Default::default());
    assert!(menu.notice.as_ref().unwrap().contains("Choose one"));
    assert_eq!(menu.ui.get("menu::popup_state::opacity", 0), 32);
    assert_eq!(menu.customize.draft.keymap, before);
    fixture.paint(&menu)?;
    Ok(())
}

#[test]
#[ignore = "requires locally cooked menus; checks keymap geometry, navigation and published cursors"]
fn keymap_scrolls_with_one_visible_cursor() -> Result<()> {
    use resonance_game::field::FieldInput;
    let fixture = Fixture::load()?;
    let mut menu = keymap(&fixture)?;
    for (steps, direction, row, first) in [
        (14, -1., 14, 6),
        (1, 1., 13, 6),
        (7, 1., 6, 6),
        (1, 1., 5, 5),
    ] {
        for _ in 0..steps {
            menu.step(FieldInput::default());
            menu.step(FieldInput {
                direction: [0., direction],
                ..Default::default()
            });
        }
        assert_eq!(menu.ui.get("menu::customize_state::button", -1), row);
        assert_eq!(
            menu.ui.get("menu::customize_state::button_first", -1),
            first
        );
    }
    let draw = fixture.paint(&menu)?;
    assert!((68. ..=308.).contains(&active_cursor(&draw)[1]));
    assert!(
        draw.batches
            .keys()
            .any(|key| key.2 == MaterialKey::InputIcons)
    );
    set(&mut menu, "button", 19);
    set(&mut menu, "button_first", 11);
    menu.step(Default::default());
    let mut world = World::new();
    let mut art = fixture.artwork(&mut world)?;
    fixture.render(&mut art, &mut world, Some(&menu), 0, None)?;
    let mut stream = crate::materials::GeometryFrame::default();
    let cursor_vertices: usize = art
        .layers
        .iter()
        .filter(|((_, role, _), layer)| *role == DrawRole::Cursor && layer.visible)
        .map(|(_, layer)| layer.geometry.append_to(&mut stream).len())
        .sum();
    assert_eq!(
        cursor_vertices, 12,
        "keymap must publish only one cursor and its shadow"
    );
    fixture.export_drawing(&fixture.paint(&menu)?, "RESONANCE_KEYMAP_PREVIEW")?;
    Ok(())
}

#[test]
#[ignore = "requires locally cooked menu artwork and options"]
fn scripted_customize_positions_cursors_for_editors_and_popups() -> Result<()> {
    let fixture = Fixture::load()?;
    let doc: options::Document = fixture.files.json(options::PATH)?;
    let template = Menu::title_customize(
        resonance_content::menu_data::CustomizeSettings {
            learn_elemental_artes: true,
            ..doc.validated_defaults()?
        },
        doc,
    )?;
    use resonance_events::input::Button::{Accept, Cancel, Down, Right, Up};
    let stereo = [432., 320.][usize::from(template.customize.draft.stereo)];
    for (row, buttons, expected) in [
        (4, &[Accept, Down, Down][..], Some([186., 364.])),
        (5, &[Accept, Up], Some([stereo, 412.])),
        (6, &[Accept], Some([32., 76.])),
        (DISPLAY_MODE_OPTION, &[Right, Down], None),
        (LEARN_ELEMENTAL_ARTES_OPTION, &[Cancel, Up], None),
    ] {
        let mut menu = template.clone();
        set(&mut menu, "fade", 0);
        select(&mut menu, row, 0);
        menu.customize.draft.learn_elemental_artes = false;
        menu.install_scripts(fixture.scripts.clone())?;
        menu.prime_page()?;
        test_support::press(&mut menu, buttons, 0)?;
        let draw = fixture.paint(&menu)?;
        if let Some(anchor) = expected {
            assert_eq!(active_cursor(&draw), anchor);
        } else {
            assert!(
                draw.batches
                    .keys()
                    .any(|(plane, role, _)| *plane == 3 && *role == DrawRole::Cursor)
            );
        }
    }
    Ok(())
}
