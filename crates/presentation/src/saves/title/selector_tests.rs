use super::*;
use resonance_content::{
    library::{DESCRIPTOR, Descriptor, GAME, Source, VERSION},
    preparation,
    prepared::Files,
};
use resonance_game::{
    MenuInput, TitleSession,
    menu::script::{Catalog, Draw, UiState, paint::art::WindowStyle},
};
use std::sync::Arc;

pub(crate) fn selector(replacement: Option<&str>) -> Result<Selector> {
    prepared(replacement, None, default(), &[])
}

pub(crate) fn stock(values: &[(&str, i32)]) -> Result<Selector> {
    prepared(None, None, default(), values)
}

pub(crate) fn revealed(selected: i32) -> Selector {
    stock(&[
        ("menu::title_state::selected", selected),
        ("menu::title_state::revealed", 1),
        ("menu::title_state::opacity", 255),
    ])
    .unwrap()
}

pub(crate) fn sample(world: &World, key: &str) -> i32 {
    value(world.resource(), key)
}

pub(crate) fn prepared(
    replacement: Option<&str>,
    paint: Option<&str>,
    session: TitleSession,
    values: &[(&str, i32)],
) -> Result<Selector> {
    let descriptor = serde_json::to_string(&Descriptor {
        version: VERSION,
        game: GAME.into(),
    })?;
    let screen = include_str!("../../../../../menus/title/screen.jsonc");
    let stock = include_str!("../../../../../scripts/menu/title.sym");
    let state = include_str!("../../../../../scripts/menu/title_state.sym");
    let artwork = include_str!("../../../../../scripts/menu/paint/title.sym");
    let sources = [
        (DESCRIPTOR, descriptor.as_str()),
        ("menus/title/screen.jsonc", screen),
        ("scripts/menu/title.sym", replacement.unwrap_or(stock)),
        ("scripts/menu/title_state.sym", state),
        ("scripts/menu/paint/title.sym", paint.unwrap_or(artwork)),
    ];
    let base = Source::memory(
        "title",
        sources
            .into_iter()
            .map(|(path, text)| (path.into(), Arc::from(text.as_bytes())))
            .collect(),
    )?;
    let mut snapshot = Library::from_sources(base, &[])?.snapshot();
    let diagnostics = resonance_content::diagnostics::Diagnostics::new(true);
    resonance_content::menu_screen::capture_images(&mut snapshot, &diagnostics, &|| false)?;
    preparation::scripts(&mut snapshot, &|| false)?;
    let files = Files::from_snapshot(snapshot, || false, diagnostics)?;
    let mut ui = UiState::default();
    for &(key, value) in values {
        if key == "menu::title_state::opacity" {
            ui.retain(key, value);
        } else {
            ui.set(key, value);
        }
    }
    Selector::open(Arc::new(Catalog::prepare(&files)?), session, ui)
}

const CONFIRM: MenuInput = MenuInput {
    reveal: true,
    accept: true,
    up: false,
    down: false,
};

const UP: MenuInput = MenuInput {
    up: true,
    accept: false,
    ..CONFIRM
};
const DOWN: MenuInput = MenuInput {
    down: true,
    accept: false,
    ..CONFIRM
};

fn value(menu: &Selector, key: &str) -> i32 {
    menu.ui().get(&format!("menu::title_state::{key}"), -1)
}

fn step(
    menu: &mut Selector,
    state: &mut TitleSession,
    input: MenuInput,
) -> Result<Option<TitleAction>> {
    Ok(menu.step(state, input, input, input, default())?.0)
}

#[test]
fn title_reveals_on_press_or_tick_843_and_accepts_after_the_fade() -> Result<()> {
    use TitleAction::*;
    for (has_saves, reveal, first) in [(false, 1, NewGame), (true, 843, Load)] {
        let mut state = TitleSession {
            has_saves,
            ..default()
        };
        let mut menu = prepared(None, None, state, &[])?;
        let frame = menu.frame().unwrap();
        assert!(frame.paint.is_some() && frame.commands.is_empty());
        for tick in 1..=reveal {
            let input = if reveal == 1 { CONFIRM } else { default() };
            assert_eq!(step(&mut menu, &mut state, input)?, None);
            assert_eq!(value(&menu, "revealed"), i32::from(tick == reveal));
        }
        assert_eq!(state.tick, reveal);
        assert_eq!(value(&menu, "opacity"), 0);
        // Confirm is still blocked on the tick that reaches opacity 128.
        for opacity in (8..=128).step_by(8) {
            assert_eq!(step(&mut menu, &mut state, CONFIRM)?, None);
            assert_eq!(value(&menu, "opacity"), opacity);
        }
        assert_eq!(step(&mut menu, &mut state, CONFIRM)?, Some(first));
        if has_saves {
            assert_eq!(step(&mut menu, &mut state, UP)?, None);
        }
        for (input, row, expected) in [
            (UP, 2, None),
            (CONFIRM, 2, Some(Customize)),
            (DOWN, 0, None),
            (
                MenuInput {
                    down: true,
                    ..CONFIRM
                },
                1,
                Some(Load),
            ),
        ] {
            assert_eq!(step(&mut menu, &mut state, input)?, expected);
            assert_eq!(value(&menu, "selected"), row);
        }
    }
    Ok(())
}

#[test]
fn fourth_row_animation_survives_restart_but_only_opacity_is_retained() -> Result<()> {
    let mut state = TitleSession {
        sound_test: true,
        reveal_requested: true,
        ..default()
    };
    let mut menu = prepared(None, None, state, &[("menu::title_state::opacity", 120)])?;
    let chord = MenuInput {
        up: true,
        down: true,
        ..CONFIRM
    };
    assert_eq!(
        menu.step(&mut state, chord, chord, chord, default())?,
        (None, Some(1))
    );
    assert_eq!(value(&menu, "selected"), 3);
    assert_eq!(value(&menu, "growth[3]"), 60);
    assert_eq!(value(&menu, "pulse"), 90);
    let before = menu.ui().clone();
    assert_eq!(before.retained().snapshot().len(), 1);
    assert_eq!(before.retained().get("menu::title_state::opacity", -1), 128);
    menu.restart(state)?;
    assert_eq!(menu.ui(), &before);
    assert_eq!(step(&mut menu, &mut state, CONFIRM)?, None);
    assert_eq!(value(&menu, "growth[3]"), 54);
    assert_eq!(value(&menu, "pulse"), 91);
    assert_eq!(step(&mut menu, &mut state, DOWN)?, None);
    assert_eq!(value(&menu, "selected"), 0);
    for _ in 0..15 {
        step(&mut menu, &mut state, default())?;
    }
    assert_eq!(value(&menu, "opacity"), 255);
    assert_eq!(value(&menu, "growth[0]"), 0);
    Ok(())
}

#[test]
fn invalid_launches_do_not_commit_a_tick() -> Result<()> {
    let launch = "title::launch(Destination::Load);";
    let script = |body: &str| {
        selector(Some(&format!(
            r#"
        script menu;
        use game::title;
        use game::title::Destination;
        use game::ui;
        pub task run() {{ {body} }}
    "#
        )))
    };
    let error = script(launch).err().expect("launch during opening");
    assert!(format!("{error:#}").contains("cannot launch from the opening title layout"));
    let mut menu = script(&format!("await ui::next_tick(); {launch} {launch}"))?;
    let mut state = TitleSession::default();
    let error = step(&mut menu, &mut state, CONFIRM).unwrap_err();
    assert!(format!("{error:#}").contains("only one title launch"));
    assert_eq!(state, TitleSession::default());
    Ok(())
}

#[test]
fn returning_an_integer_never_launches_a_title_action() -> Result<()> {
    for wait in ["", "await ui::next_tick();"] {
        let mut menu = selector(Some(&format!(
            "script menu; use game::ui; pub task run() {{ {wait} ui::set_result(1); }}"
        )))?;
        let mut state = TitleSession::default();
        assert_eq!(step(&mut menu, &mut state, default())?, None);
        assert_eq!(state.tick, 1);
    }
    Ok(())
}

#[test]
fn custom_title_restarts_with_neutral_input_on_return_or_escape() -> Result<()> {
    use resonance_events::input::Button;
    let escape = resonance_game::field::FieldInput {
        held_buttons: [Button::Menu, Button::Cancel].into(),
        ..default()
    };
    let mut state = TitleSession::default();
    let mut menu = selector(Some(
        r#"
        script menu;
        use game::paint;
        use game::title;
        use game::title::Destination;
        use game::ui;
        use game::ui::Action;
        pub task run() {
            if ui::action() != Action::Confirm { paint::cursor(48.0,52.0,paint::Cursor::Animated); }
            await ui::next_tick();
            while true {
                if ui::action() == Action::Confirm { title::launch(Destination::Load); return; }
                paint::frame(16.0, 20.0, 200.0, 80.0, false, false, paint::WindowStyle::Normal);
                if ui::button(Action::Confirm).held { paint::cursor(48.0,52.0,paint::Cursor::Animated); }
                await ui::next_tick();
            }
        }
    "#,
    ))?;
    let cursor = Draw::Cursor(
        [48., 52.],
        resonance_game::menu::script::paint::art::Cursor::Animated,
    );
    let window = Draw::Frame {
        rect: [16., 20., 200., 80.],
        ornament: false,
        decorated_left: false,
        style: WindowStyle::Normal,
    };
    menu.step(&mut state, default(), default(), CONFIRM, default())?;
    assert_eq!(
        menu.frame().unwrap().commands,
        [window.clone(), cursor.clone()]
    );
    assert_eq!(
        step(&mut menu, &mut state, CONFIRM)?,
        Some(TitleAction::Load)
    );
    assert_eq!(menu.frame().unwrap().commands, [cursor.clone()]);
    for _ in 0..119 {
        menu.step(&mut state, default(), default(), default(), escape)?;
    }
    assert_eq!(menu.frame().unwrap().commands, [window]);
    menu.step(&mut state, default(), default(), default(), escape)?;
    assert_eq!(menu.frame().unwrap().commands, [cursor]);
    Ok(())
}
