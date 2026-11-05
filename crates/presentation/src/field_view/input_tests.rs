use super::*;
use bevy::ecs::system::RunSystemOnce;

fn input_app() -> App {
    let mut app = App::new();
    app.init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<Controls>()
        .add_systems(Update, gather_controls);
    app
}

fn input_world() -> World {
    let mut world = World::new();
    world.init_resource::<Controls>();
    world.init_resource::<ButtonInput<KeyCode>>();
    world
}

fn keys(world: &mut World) -> Mut<'_, ButtonInput<KeyCode>> {
    world.resource_mut()
}

fn gather(world: &mut World) -> FieldInput {
    world.run_system_once(gather_controls).unwrap();
    world.resource::<Controls>().current()
}

#[test]
fn movement_follows_the_stick_and_walks_only_with_the_modifier() {
    let mut world = input_world();
    keys(&mut world).press(KeyCode::ArrowRight);
    assert!(gather(&mut world).run);
    keys(&mut world).press(KeyCode::ShiftLeft);
    assert!(!gather(&mut world).run);
    keys(&mut world).reset_all();
    let pad = world.spawn(Gamepad::default()).id();
    for (x, y, length) in [
        (0.2, 0., 0.),
        (0.4, 0., 0.25),
        (0.36, 0.48, 0.5),
        (1., 0., 1.),
        (-0.8, 0., 0.75),
    ] {
        let mut gamepad = world.get_mut::<Gamepad>(pad).unwrap();
        gamepad.analog_mut().set(GamepadAxis::LeftStickX, x);
        gamepad.analog_mut().set(GamepadAxis::LeftStickY, y);
        let input = gather(&mut world);
        assert!(input.run, "stick {x}, {y}");
        let direction = Vec2::from_array(input.direction);
        assert!((direction.length() - length).abs() < 1e-5, "stick {x}, {y}");
        assert!(
            length == 0. || direction.angle_to(Vec2::new(x, y)).abs() < 1e-5,
            "stick {x}, {y}"
        );
    }
    let mut gamepad = world.get_mut::<Gamepad>(pad).unwrap();
    gamepad.analog_mut().set(GamepadAxis::LeftStickX, 1.);
    gamepad.digital_mut().press(GamepadButton::LeftTrigger2);
    assert!(!gather(&mut world).run);
    world
        .get_mut::<Gamepad>(pad)
        .unwrap()
        .digital_mut()
        .reset_all();
    world.init_resource::<crate::config::Preferences>();
    world
        .resource_mut::<crate::config::Preferences>()
        .settings
        .keymap
        .assign(
            resonance_content::input::StandardAction::Walk,
            resonance_content::input::PhysicalInput::Key("KeyM".into()),
        );
    keys(&mut world).press(KeyCode::KeyM);
    assert!(!gather(&mut world).run);
    keys(&mut world).reset_all();
    assert!(gather(&mut world).run);
}

#[test]
fn pause_menu_consumes_a_tap_after_many_render_frames_without_a_tick() {
    let mut world = input_world();
    let mut menu = resonance_game::menu::Menu::new(resonance_game::menu::Page::Main, None, false);
    menu.ui.set("menu::main_state::selected", 2);
    for _ in 0..2 {
        keys(&mut world).press(KeyCode::ArrowLeft);
        gather(&mut world);
        let mut predicted = menu.clone();
        predicted.step(world.resource::<Controls>().current());
        keys(&mut world).release(KeyCode::ArrowLeft);
        for _ in 0..60 {
            keys(&mut world).clear();
            gather(&mut world);
        }
        let input = world.resource_mut::<Controls>().consume();
        assert_eq!(input.direction, [0.; 2]);
        menu.step(input);
        assert_eq!(
            menu.ui.get("menu::main_state::selected", -1),
            predicted.ui.get("menu::main_state::selected", -1)
        );
        menu.step(world.resource_mut::<Controls>().consume());
        assert_eq!(
            menu.ui.get("menu::main_state::selected", -1),
            predicted.ui.get("menu::main_state::selected", -1)
        );
    }
    assert_eq!(menu.ui.get("menu::main_state::selected", -1), 0);
}

#[test]
fn pause_menu_retains_short_tilts_without_retriggering_at_full_tilt() {
    let mut app = input_app();
    let pad = app.world_mut().spawn(Gamepad::default()).id();
    let mut menu = resonance_game::menu::Menu::new(resonance_game::menu::Page::Main, None, false);
    menu.ui.set("menu::main_state::selected", 2);
    let mut step = |tilts: &[f32]| {
        for &tilt in tilts {
            app.world_mut()
                .get_mut::<Gamepad>(pad)
                .unwrap()
                .analog_mut()
                .set(GamepadAxis::LeftStickX, tilt);
            app.update();
        }
        menu.step(app.world_mut().resource_mut::<Controls>().consume());
        menu.ui.get("menu::main_state::selected", -1)
    };
    // A short deflection can end before the next menu tick.
    assert_eq!(step(&[-1., 0., 0., 0.]), 1);
    assert_eq!(step(&[0.]), 1);
    for (tilt, selected) in [(0.65, 2), (1., 2), (0.65, 2), (1., 2), (0., 2), (1., 3)] {
        assert_eq!(step(&[tilt]), selected, "stick at {tilt}");
    }
}

#[test]
fn field_buttons_survive_short_taps_without_repeating_after_pause() {
    let mut world = input_world();
    world.init_resource::<crate::testing::Controls>();
    let mut input = resonance_events::input::Input::default();
    let sample = |world: &mut World, input: &mut resonance_events::input::Input| {
        let next = world.resource_mut::<Controls>().consume();
        input.sample(next.held_buttons, next.pressed_buttons);
        input.pressed
    };
    let buttons = [Button::Accept, Button::Ring].into();
    for key in [KeyCode::Space, KeyCode::KeyX] {
        keys(&mut world).press(key);
    }
    gather(&mut world);
    assert_eq!(sample(&mut world, &mut input), buttons);
    keys(&mut world).clear();

    world.resource_mut::<crate::testing::Controls>().paused = true;
    gather(&mut world);
    world.resource_mut::<crate::testing::Controls>().paused = false;
    gather(&mut world);
    assert_eq!(sample(&mut world, &mut input), Buttons::default());

    // Release, press and release again before the next simulation update.
    for down in [false, true, false] {
        let mut keys = keys(&mut world);
        keys.clear();
        for key in [KeyCode::Space, KeyCode::KeyX] {
            if down {
                keys.press(key);
            } else {
                keys.release(key);
            }
        }
        gather(&mut world);
    }
    assert_eq!(sample(&mut world, &mut input), buttons);
    assert_eq!(sample(&mut world, &mut input), Buttons::default());
}

#[test]
fn page_scroll_and_position_taps_survive_until_fixed_update() {
    use GamepadAxis::{RightStickX, RightStickY};
    for analog in [false, true] {
        let none = [false; 2];
        for (key, axis, value, scroll, position) in [
            (KeyCode::PageUp, RightStickY, 1., [true, false], none),
            (KeyCode::PageDown, RightStickY, -1., [false, true], none),
            (KeyCode::BracketLeft, RightStickX, -1., none, [true, false]),
            (KeyCode::BracketRight, RightStickX, 1., none, [false, true]),
        ] {
            let mut app = input_app();
            let pad = app.world_mut().spawn(Gamepad::default()).id();
            if analog {
                app.world_mut()
                    .get_mut::<Gamepad>(pad)
                    .unwrap()
                    .analog_mut()
                    .set(axis, value);
            } else {
                keys(app.world_mut()).press(key);
            }
            app.update();
            let input = app.world().resource::<Controls>().input;
            assert_eq!(input.scroll_pressed, scroll);
            assert_eq!(input.position_pressed, position);
            app.world_mut()
                .get_mut::<Gamepad>(pad)
                .unwrap()
                .analog_mut()
                .set(axis, 0.);
            keys(app.world_mut()).release(key);
            for _ in 0..60 {
                keys(app.world_mut()).clear();
                app.update();
            }
            let mut controls = app.world_mut().resource_mut::<Controls>();
            let input = controls.consume();
            assert_eq!(input.scroll_direction, 0);
            assert_eq!(input.preview_direction, [0.; 2]);
            assert_eq!(input.scroll_pressed, scroll);
            assert_eq!(input.position_pressed, position);
            let consumed = controls.consume();
            assert_eq!(consumed.scroll_pressed, none);
            assert_eq!(consumed.position_pressed, none);
        }
    }
}

#[test]
fn field_producer_latches_combined_edges_until_one_consumer() {
    for (key, button) in [
        (KeyCode::KeyZ, Button::Skit),
        (KeyCode::KeyQ, Button::PreviousPage),
        (KeyCode::KeyE, Button::NextPage),
    ] {
        let mut app = input_app();
        keys(app.world_mut()).press(KeyCode::Enter);
        keys(app.world_mut()).press(key);
        app.update();
        // A later render may observe release before the next fixed update.
        let mut keys = keys(app.world_mut());
        keys.clear();
        keys.release(KeyCode::Enter);
        keys.release(key);
        app.update();
        let mut controls = app.world_mut().resource_mut::<Controls>();
        assert_eq!(
            controls.consume().pressed_buttons,
            Buttons::from([Button::Accept, button])
        );
        assert_eq!(controls.consume().pressed_buttons, Buttons::default());
    }
}

#[test]
fn consuming_field_edges_preserves_held_dialogue_acceleration() {
    let mut app = input_app();
    keys(app.world_mut()).press(KeyCode::Enter);
    app.update();
    let accept = |input: FieldInput| {
        (
            input.pressed(Button::Accept),
            input.held_buttons.contains(Button::Accept),
        )
    };
    let mut controls = app.world_mut().resource_mut::<Controls>();
    assert_eq!(accept(controls.consume()), (true, true));
    assert_eq!(accept(controls.consume()), (false, true));
    keys(app.world_mut()).clear();
    keys(app.world_mut()).release(KeyCode::Enter);
    app.update();
    assert_eq!(
        accept(app.world_mut().resource_mut::<Controls>().consume()),
        (false, false)
    );
}
