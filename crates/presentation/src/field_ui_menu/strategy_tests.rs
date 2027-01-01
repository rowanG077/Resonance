use super::test_support::{Fixture, Probe};
use super::*;
use resonance_game::menu::script::UiState;

// Tags in menu::paint::strategy_layout::Focus.
const SETTING: i32 = 1;
const OPTIONS: i32 = 2;
const PRESETS: i32 = 3;
const PRESET_CHARACTER: i32 = 4;
const PRESET_SETTING: i32 = 5;
const RENAME: i32 = 7;

#[test]
fn strategy_cursor_anchors_follow_page_slides_and_nested_focus() -> Result<()> {
    let (session, mut party) = crate::menu_fixture::fixture();
    party.formation.clear();
    let menu = crate::menu_fixture::field_menu(Page::Strategy, session, party);
    let mut state = UiState::default();
    let mut check = |settings: &[(&str, i32)], expected: &[[i32; 5]]| -> Result<()> {
        for &(name, value) in settings {
            state.set_instance(&format!("menu::strategy_state::view.{name}"), value);
        }
        let trace = Probe::field(&menu).run(&state, Page::Strategy)?;
        assert_eq!(trace.trails, expected, "{settings:?}");
        Ok(())
    };
    for fade in (0..=255).rev() {
        let x = 32 - fade * 436 / 256;
        check(&[("fade", fade)], &[[x, 100, 255, 2, 255 - fade]])?;
    }
    check(&[("character", 5), ("first", 2)], &[[32, 307, 255, 2, 255]])?;
    check(
        &[("focus", SETTING), ("group", 2)],
        &[[240, 308, 255, 2, 255]],
    )?;
    check(&[("focus", PRESET_SETTING)], &[[264, 308, 255, 1, 255]])?;
    check(
        &[("focus", OPTIONS), ("option", 4)],
        &[[452, 184, 255, 2, 255]],
    )?;
    check(
        &[("focus", PRESETS), ("preset", 2)],
        &[[396, -27, 255, 3, 0]],
    )?;
    check(
        &[
            ("focus", RENAME),
            ("preset_opacity", 255),
            ("rename_opacity", 255),
            ("column", 5),
            ("row", 4),
        ],
        &[[396, 28, 127, 3, 255], [250, 248, 255, 5, 255]],
    )?;
    check(
        &[
            ("column", 10),
            ("row", 8),
            ("focus", PRESETS),
            ("rename_opacity", 1),
        ],
        &[[396, 28, 255, 3, 255], [414, 360, 255, 5, 1]],
    )?;
    check(&[("rename_opacity", 0)], &[[396, 28, 255, 3, 255]])?;
    Ok(())
}

#[test]
#[ignore = "requires locally cooked menus; CPU drawing only"]
fn preset_backing_covers_its_heading_and_fades_in() -> Result<()> {
    let fixture = Fixture::load()?;
    let menu = fixture.menu(Page::Strategy);
    let page = battle_editor(&menu);
    let mut previous_alpha = 0.;
    let mut state = UiState::default();
    state.set_instance("menu::strategy_state::view.focus", PRESET_CHARACTER);
    for opacity in [0, 127, 255] {
        state.set_instance("menu::strategy_state::view.preset_opacity", opacity);
        let drawing = fixture.stock(Owner::Battle(page), &state, 0)?;
        let backing = drawing.batches[&(2, DrawRole::Background, FONT)]
            .last()
            .unwrap();
        let alpha = backing
            .colors
            .iter()
            .map(|color| color[3])
            .fold(0., f32::max);
        assert!((previous_alpha..=1.).contains(&alpha));
        if opacity == 0 {
            assert_eq!(alpha, 0.);
        } else {
            assert!(alpha > previous_alpha);
        }
        previous_alpha = alpha;
        if opacity == 255 {
            let [left, top, _] = backing.positions[0];
            let [right, bottom, _] = backing.positions[2];
            assert!(left <= 100. - 320. && right >= 540. - 320.);
            let screen_y = |y: f32| 240. - y * HEIGHT as f32 / SCENE_HEIGHT as f32;
            assert!(bottom <= screen_y(48.) + 0.01 && top >= screen_y(16.) - 0.01);
        }
    }
    let personal = fixture.stock(Owner::Battle(page), &Default::default(), 0)?;
    assert!(
        personal
            .batches
            .get(&(2, DrawRole::Background, FONT))
            .is_none_or(|batch| batch.is_empty())
    );
    Ok(())
}
