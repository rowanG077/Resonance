use super::*;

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
            let mut app = App::new();
            app.init_resource::<ButtonInput<KeyCode>>()
                .init_resource::<Controls>()
                .add_systems(Update, gather_controls);
            let pad = app.world_mut().spawn(Gamepad::default()).id();
            if analog {
                app.world_mut()
                    .get_mut::<Gamepad>(pad)
                    .unwrap()
                    .analog_mut()
                    .set(axis, value);
            } else {
                app.world_mut()
                    .resource_mut::<ButtonInput<KeyCode>>()
                    .press(key);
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
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .release(key);
            for _ in 0..60 {
                app.world_mut()
                    .resource_mut::<ButtonInput<KeyCode>>()
                    .clear();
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
    for key in [KeyCode::KeyZ, KeyCode::KeyQ, KeyCode::KeyE] {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Controls>()
            .add_systems(Update, gather_controls);
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::Enter);
        keys.press(key);
        app.update();
        // A later render may observe release before the next fixed update.
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.clear();
        keys.release(KeyCode::Enter);
        keys.release(key);
        app.update();
        let mut controls = app.world_mut().resource_mut::<Controls>();
        let input = controls.consume();
        assert!(input.pressed(resonance_events::input::Button::Accept));
        assert_eq!(
            input.pressed(resonance_events::input::Button::Skit),
            key == KeyCode::KeyZ
        );
        assert_eq!(
            input.pressed(resonance_events::input::Button::PreviousPage),
            key == KeyCode::KeyQ
        );
        assert_eq!(
            input.pressed(resonance_events::input::Button::NextPage),
            key == KeyCode::KeyE
        );
        let consumed = controls.consume();
        assert!(
            !consumed.pressed(resonance_events::input::Button::Accept)
                && !consumed.pressed(resonance_events::input::Button::Skit)
        );
        assert!(
            !consumed.pressed(resonance_events::input::Button::PreviousPage)
                && !consumed.pressed(resonance_events::input::Button::NextPage)
        );
    }
}

#[test]
fn consuming_field_edges_preserves_held_dialogue_acceleration() {
    let mut app = App::new();
    app.init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<Controls>()
        .add_systems(Update, gather_controls);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Enter);
    app.update();
    let mut controls = app.world_mut().resource_mut::<Controls>();
    let first = controls.consume();
    assert!(
        first.pressed(resonance_events::input::Button::Accept)
            && first
                .held_buttons
                .contains(resonance_events::input::Button::Accept)
    );
    let held = controls.consume();
    assert!(
        !held.pressed(resonance_events::input::Button::Accept)
            && held
                .held_buttons
                .contains(resonance_events::input::Button::Accept)
    );
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.clear();
    keys.release(KeyCode::Enter);
    app.update();
    let released = app.world_mut().resource_mut::<Controls>().consume();
    assert!(
        !released.pressed(resonance_events::input::Button::Accept)
            && !released
                .held_buttons
                .contains(resonance_events::input::Button::Accept)
    );
}
