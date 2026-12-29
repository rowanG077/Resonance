use super::test_support::Fixture;
use super::*;
use resonance_content::{menu_data::MenuData, menu_screen::Key};
use resonance_events::party::Party;
use resonance_game::menu::{
    script::{Catalog, UiState, paint},
    strategy::Page as StrategyPage,
};

// Tags in menu::paint::strategy_layout::Focus.
const SETTING: i32 = 1;
const OPTIONS: i32 = 2;
const PRESETS: i32 = 3;
const PRESET_CHARACTER: i32 = 4;
const PRESET_SETTING: i32 = 5;
const RENAME: i32 = 7;

// Observe the actual paint program without requiring textures or a cooked font.
#[derive(Default)]
struct Probe {
    strings: symphonia_script::stdlib::TextStore,
    plane: i32,
    opacity: i32,
    cursors: Vec<[i32; 5]>,
}

impl paint::query::View for Probe {
    fn frame(&mut self) -> Result<paint::query::Frame> {
        Ok(paint::query::Frame {
            opacity: self.opacity,
            ..Default::default()
        })
    }
}
impl paint::Canvas for Probe {
    fn text_store(&mut self) -> Option<&mut symphonia_script::stdlib::TextStore> {
        Some(&mut self.strings)
    }
    fn caption_override(&self, key: &str) -> Option<String> {
        Some(key.to_owned())
    }
    fn draw(&mut self, cmd: resonance_game::menu::script::Draw) -> Result<()> {
        if let resonance_game::menu::script::Draw::Cursor([x, y], paint_art::Cursor::Trail(alpha)) =
            cmd
        {
            self.cursors
                .push([x as i32, y as i32, alpha.into(), self.plane, self.opacity]);
        }
        Ok(())
    }

    fn party(&self) -> Result<&Party> {
        Ok(self.strategy_page()?.party)
    }
    fn strategy_page(&self) -> Result<StrategyPage<'_>> {
        static PAGE: std::sync::LazyLock<(MenuData, Party)> = std::sync::LazyLock::new(|| {
            let (_, data, mut party) = crate::menu_fixture::fixture();
            party.formation.clear();
            (data, party)
        });
        Ok(StrategyPage {
            party: &PAGE.1,
            data: &PAGE.0,
            draft_name: "",
        })
    }

    fn call(&mut self, op: paint::Operation) -> Result<i32> {
        match op {
            paint::Operation::Plane([n]) => self.plane = n,
            paint::Operation::Opacity([a]) => self.opacity = a,
            _ => {}
        }
        Ok(0)
    }
}

#[test]
fn strategy_cursor_anchors_follow_page_slides_and_nested_focus() -> Result<()> {
    let stock = Catalog::stock()?;
    let program = &stock.paints[&Key::new("menus/strategy")?];
    let cursors = |state: &UiState| -> Result<_> {
        let mut probe = Probe::default();
        program.run(state, &mut probe)?;
        Ok(probe.cursors)
    };
    let mut state = UiState::default();
    for fade in (0..=255).rev() {
        state.set_instance("menu::strategy_state::view.fade", fade);
        let x = 32 - fade * 436 / 256;
        assert_eq!(cursors(&state)?, [[x, 100, 255, 2, 255 - fade]]);
    }
    state.set_instance("menu::strategy_state::view.character", 5);
    state.set_instance("menu::strategy_state::view.first", 2);
    assert_eq!(cursors(&state)?, [[32, 307, 255, 2, 255]]);
    state.set_instance("menu::strategy_state::view.focus", SETTING);
    state.set_instance("menu::strategy_state::view.group", 2);
    assert_eq!(cursors(&state)?, [[240, 308, 255, 2, 255]]);
    state.set_instance("menu::strategy_state::view.focus", PRESET_SETTING);
    assert_eq!(cursors(&state)?, [[264, 308, 255, 1, 255]]);
    state.set_instance("menu::strategy_state::view.focus", OPTIONS);
    state.set_instance("menu::strategy_state::view.option", 4);
    assert_eq!(cursors(&state)?, [[452, 184, 255, 2, 255]]);
    state.set_instance("menu::strategy_state::view.focus", PRESETS);
    state.set_instance("menu::strategy_state::view.preset", 2);
    assert_eq!(cursors(&state)?, [[396, -27, 255, 3, 0]]);
    state.set_instance("menu::strategy_state::view.focus", RENAME);
    state.set_instance("menu::strategy_state::view.preset_opacity", 255);
    state.set_instance("menu::strategy_state::view.rename_opacity", 255);
    state.set_instance("menu::strategy_state::view.column", 5);
    state.set_instance("menu::strategy_state::view.row", 4);
    assert_eq!(
        cursors(&state)?,
        [[396, 28, 127, 3, 255], [250, 248, 255, 5, 255]]
    );
    state.set_instance("menu::strategy_state::view.column", 10);
    state.set_instance("menu::strategy_state::view.row", 8);
    state.set_instance("menu::strategy_state::view.focus", PRESETS);
    state.set_instance("menu::strategy_state::view.rename_opacity", 1);
    assert_eq!(
        cursors(&state)?,
        [[396, 28, 255, 3, 255], [414, 360, 255, 5, 1]]
    );
    state.set_instance("menu::strategy_state::view.rename_opacity", 0);
    assert_eq!(cursors(&state)?, [[396, 28, 255, 3, 255]]);
    Ok(())
}

#[test]
#[ignore = "requires locally cooked menus; CPU drawing only"]
fn preset_backing_covers_its_heading_and_fades_in() -> Result<()> {
    let fixture = Fixture::load()?;
    let menu = fixture.menu(Page::Strategy);
    let page = BattlePage::Editor(&menu, menu.tech_page());
    let mut previous_alpha = 0.;
    let mut state = UiState::default();
    state.set_instance("menu::strategy_state::view.focus", PRESET_CHARACTER);
    for opacity in [0, 127, 255] {
        state.set_instance("menu::strategy_state::view.preset_opacity", opacity);
        let mut drawing = fixture.drawing(0);
        drawing.paint_battle_ui_test(page, &state)?;
        let backing = &drawing.batches[&(2, DrawRole::Background, FONT)];
        let start = backing.positions.len() - 4;
        let alpha = backing.colors[start..]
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
            let [left, top, _] = backing.positions[start];
            let [right, bottom, _] = backing.positions[start + 2];
            assert!(left <= 100. - 320. && right >= 540. - 320.);
            let screen_y = |y: f32| 240. - y * HEIGHT as f32 / SCENE_HEIGHT as f32;
            assert!(bottom <= screen_y(48.) + 0.01 && top >= screen_y(16.) - 0.01);
        }
    }
    let mut personal = fixture.drawing(0);
    personal.paint_battle_test(page)?;
    assert!(
        personal
            .batches
            .get(&(2, DrawRole::Background, FONT))
            .is_none_or(|batch| batch.indices.is_empty())
    );
    Ok(())
}
