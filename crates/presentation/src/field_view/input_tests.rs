use super::*;
use crate::testing::Controls as Testing;
use crate::{config::Preferences, test_support::TestApp};
use GamepadAxis::{LeftStickX, LeftStickY, RightStickX, RightStickY};
use KeyCode::{
    ArrowLeft, ArrowRight, BracketLeft, BracketRight, Enter, KeyE, KeyM, KeyQ, KeyX, KeyZ,
    PageDown, PageUp, ShiftLeft, Space,
};
use resonance_content::input::{PhysicalInput, StandardAction};
use resonance_game::menu::{Menu, Page};

/// A render frame gathers current device state. Only a fixed update consumes it.
struct InputApp {
    app: App,
    pad: Entity,
}
impl InputApp {
    fn new() -> Self {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Controls>()
            .add_systems(Update, crate::input::gather);
        let pad = app.spawn_node(Gamepad::default());
        Self { app, pad }
    }
    fn keys(&mut self) -> Mut<'_, ButtonInput<KeyCode>> {
        self.app.edit_resource()
    }
    fn pad(&mut self) -> Mut<'_, Gamepad> {
        self.app.edit_component(self.pad)
    }
    fn gather(&mut self) -> FieldInput {
        self.app.update();
        self.app.read_resource::<Controls>().field
    }
    fn tick(&mut self) -> FieldInput {
        self.app.edit_resource::<Controls>().consume()
    }
    fn sample(&mut self, input: &mut resonance_events::input::Input) -> Buttons {
        let frame = self.tick();
        input.sample(frame.held_buttons, frame.pressed_buttons);
        input.pressed
    }
    fn accept(&mut self) -> (bool, bool) {
        let input = self.tick();
        (
            input.pressed(Button::Accept),
            input.held_buttons.contains(Button::Accept),
        )
    }
    fn buttons(&mut self, keys: &[KeyCode], down: bool) -> FieldInput {
        self.keys().clear();
        for &key in keys {
            if down {
                self.keys().press(key);
            } else {
                self.keys().release(key);
            }
        }
        self.gather()
    }
    fn idle(&mut self) {
        for _ in 0..60 {
            self.keys().clear();
            self.gather();
        }
    }
}

const SELECTED: &str = "menu::main_state::selected";
fn menu() -> Menu {
    let mut menu = Menu::new(Page::Main, None, false);
    menu.ui.set(SELECTED, 2);
    menu
}

const NONE: [bool; 2] = [false; 2];
const FIRST: [bool; 2] = [true, false];
const SECOND: [bool; 2] = [false, true];

resonance_content::scenarios! {
    movement_follows_the_stick_and_walks_only_with_the_modifier(d = InputApp::new()) {
        {} => [d.buttons(&[ArrowRight], true).run, !d.buttons(&[ShiftLeft], true).run];
        {
            d.keys().reset_all();
            for (x, y, length) in [
                (0.2, 0., 0.), (0.4, 0., 0.25), (0.36, 0.48, 0.5),
                (1., 0., 1.), (-0.8, 0., 0.75),
            ] {
                d.pad().analog_mut().set(LeftStickX, x);
                d.pad().analog_mut().set(LeftStickY, y);
                let input = d.gather();
                let direction = Vec2::from_array(input.direction);
                resonance_content::observe! { format_args!("stick {x}, {y}");
                    input.run;
                    (direction.length() - length).abs() < 1e-5;
                    length == 0. || direction.angle_to(Vec2::new(x, y)).abs() < 1e-5;
                }
            }
            d.pad().analog_mut().set(LeftStickX, 1.);
            d.pad().digital_mut().press(GamepadButton::LeftTrigger2);
        } => [!d.gather().run];
        {
            d.pad().digital_mut().reset_all();
            d.app.init_resource::<Preferences>();
            let map = &mut d.app.edit_resource::<Preferences>().into_inner().settings.keymap;
            map.assign(StandardAction::Walk, PhysicalInput::Key("KeyM".into()));
        } => [!d.buttons(&[KeyM], true).run];
        { d.keys().reset_all(); } => [d.gather().run];
    }

    pause_menu_consumes_a_tap_after_many_render_frames_without_a_tick(d = InputApp::new()) {
        {
            let mut menu = menu();
            for _ in 0..2 {
                let mut predicted = menu.clone();
                predicted.step(d.buttons(&[ArrowLeft], true));
                d.keys().release(ArrowLeft);
                d.idle();
                let input = d.tick();
                assert_eq!(input.direction, [0.; 2]);
                let expected = predicted.ui.get(SELECTED, -1);
                for input in [input, d.tick()] {
                    menu.step(input);
                    assert_eq!(menu.ui.get(SELECTED, -1), expected);
                }
            }
        } => [menu.ui.get(SELECTED, -1) => 0];
    }

    pause_menu_retains_short_tilts_without_retriggering_at_full_tilt(d = InputApp::new()) {
        {
            let mut menu = menu();
            let mut step = |tilts: &[f32]| {
                for &tilt in tilts {
                    d.pad().analog_mut().set(LeftStickX, tilt);
                    d.gather();
                }
                menu.step(d.tick());
                menu.ui.get(SELECTED, -1)
            };
            // A short deflection can end before the next menu tick.
        } => [step(&[-1., 0., 0., 0.]) => 1, step(&[0.]) => 1];
        {} => [
            step(&[0.65]) => 2, step(&[1.]) => 2,
            step(&[0.65]) => 2, step(&[1.]) => 2,
            step(&[0.]) => 2, step(&[1.]) => 3,
        ];
    }

    field_buttons_survive_short_taps_without_repeating_after_pause(d = InputApp::new()) {
        {
            d.app.init_resource::<Testing>();
            let mut input = resonance_events::input::Input::default();
            let keys = [Space, KeyX];
            let buttons = Buttons::from([Button::Accept, Button::Ring]);
            d.buttons(&keys, true);
        } => [d.sample(&mut input) => buttons];
        {
            d.keys().clear();
            for paused in [true, false] {
                d.app.edit_resource::<Testing>().paused = paused;
                d.gather();
            }
        } => [d.sample(&mut input) => Buttons::default()];
        {
            // Release, press and release again before the next simulation update.
            for down in [false, true, false] {
                d.buttons(&keys, down);
            }
        } => [d.sample(&mut input) => buttons, d.sample(&mut input) => Buttons::default()];
    }

    page_scroll_and_position_taps_survive_until_fixed_update(
        d = InputApp::new(); (analog, (key, axis, value, scroll, position)) in
            [false, true].into_iter().flat_map(|analog| [
                (PageUp, RightStickY, 1., FIRST, NONE),
                (PageDown, RightStickY, -1., SECOND, NONE),
                (BracketLeft, RightStickX, -1., NONE, FIRST),
                (BracketRight, RightStickX, 1., NONE, SECOND),
            ].map(|input| (analog, input)))
    ) {
        {
            let edges = |input: FieldInput| (input.scroll_pressed, input.position_pressed);
            if analog {
                d.pad().analog_mut().set(axis, value);
            } else {
                d.keys().press(key);
            }
        } => [edges(d.gather()) => (scroll, position)];
        {
            d.pad().analog_mut().set(axis, 0.);
            d.keys().release(key);
            d.idle();
            let input = d.tick();
        } => [
            input.scroll_direction => 0, input.preview_direction => [0.; 2],
            edges(input) => (scroll, position), edges(d.tick()) => (NONE, NONE),
        ];
    }

    field_producer_latches_combined_edges_until_one_consumer(
        d = InputApp::new(); (key, button) in [
            (KeyZ, Button::Skit), (KeyQ, Button::PreviousPage), (KeyE, Button::NextPage),
        ]
    ) {
        {
            // A later render may observe release before the next fixed update.
            d.buttons(&[Enter, key], true);
            d.buttons(&[Enter, key], false);
        } => [
            d.tick().pressed_buttons => Buttons::from([Button::Accept, button]),
            d.tick().pressed_buttons => Buttons::default(),
        ];
    }

    consuming_field_edges_preserves_held_dialogue_acceleration(d = InputApp::new()) {
        { d.buttons(&[Enter], true); } => [d.accept() => (true, true), d.accept() => (false, true)];
        { d.buttons(&[Enter], false); } => [d.accept() => (false, false)];
    }
}
