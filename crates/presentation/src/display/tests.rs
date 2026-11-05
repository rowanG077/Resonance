use super::*;
use crate::{anti_aliasing::AntiAliasingSettings, config::Preferences, saves::title::TitleMenu};
use bevy::camera::CameraProjection;
use bevy::input::{ButtonState, keyboard::KeyboardInput};
use bevy::window::PrimaryMonitor;
use resonance_content::menu_data::{CustomizeSettings, DISPLAY_MODE_OPTION};
use resonance_game::field::FieldInput;
use resonance_game::menu::{Menu, customize::DisplayPreview};

/// An interactive session with a single primary window. All tests read back the
/// original image handle so accidentally replacing the target fails the tests.
struct DisplayHost {
    app: App,
    window: Entity,
    source: Handle<Image>,
}

impl DisplayHost {
    fn new() -> Self {
        let mut app = App::new();
        app.add_plugins(bevy::input::InputPlugin)
            .init_resource::<Preferences>()
            .init_resource::<InteractiveDisplay>()
            .init_resource::<AntiAliasingSettings>()
            .init_resource::<Display>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<crate::materials::TitleOutput>>();
        crate::input::install(&mut app);
        install(&mut app);
        let size = Resolution::default();
        let targets = Targets::new(
            &mut app.world_mut().resource_mut::<Assets<Image>>(),
            size,
            false,
        );
        let source = targets.source.clone();
        let window = app.world_mut().spawn((window(size), PrimaryWindow)).id();
        app.insert_resource(targets)
            .insert_resource(TitleMenu(customize_menu(default())));
        app.update();
        Self {
            app,
            window,
            source,
        }
    }

    fn attach_monitor(&mut self, screen: Monitor) -> Entity {
        let monitor = self.app.world_mut().spawn(screen).id();
        self.on_monitor(monitor);
        monitor
    }

    fn on_monitor(&mut self, monitor: Entity) {
        self.app
            .world_mut()
            .entity_mut(self.window)
            .insert(OnMonitor(monitor));
    }

    fn detach_monitor(&mut self) {
        self.app
            .world_mut()
            .entity_mut(self.window)
            .remove::<OnMonitor>();
    }

    fn window(&self) -> &Window {
        self.app.world().get::<Window>(self.window).unwrap()
    }

    fn title(&self) -> &Menu {
        &self.app.world().resource::<TitleMenu>().0
    }

    fn title_mut(&mut self) -> &mut Menu {
        &mut self
            .app
            .world_mut()
            .resource_mut::<TitleMenu>()
            .into_inner()
            .0
    }

    fn close_title(&mut self) -> Menu {
        self.app
            .world_mut()
            .remove_resource::<TitleMenu>()
            .unwrap()
            .0
    }

    fn saved(&self) -> &CustomizeSettings {
        &self.app.world().resource::<Preferences>().settings
    }

    fn saved_mut(&mut self) -> &mut CustomizeSettings {
        &mut self
            .app
            .world_mut()
            .resource_mut::<Preferences>()
            .into_inner()
            .settings
    }

    fn display(&self) -> &InteractiveDisplay {
        self.app.world().resource()
    }

    fn resolution(&self) -> Resolution {
        self.app.world().resource::<Display>().0
    }

    fn image_size(&self) -> UVec2 {
        self.app
            .world()
            .resource::<Assets<Image>>()
            .get(&self.source)
            .unwrap()
            .size()
    }

    fn key(&mut self, key_code: KeyCode, state: ButtonState, repeat: bool) {
        self.app.world_mut().write_message(KeyboardInput {
            key_code,
            logical_key: bevy::input::keyboard::Key::Character("test".into()),
            state,
            text: None,
            repeat,
            window: self.window,
        });
        self.app.update();
    }

    fn menu_press(&mut self, input: FieldInput) {
        let title = self.title_mut();
        title.step(input);
        for _ in 0..40 {
            title.step(default());
        }
        self.app.update();
    }

    fn change_display_mode(&mut self) {
        self.title_mut()
            .ui
            .set_instance("menu::customize_state::row", DISPLAY_MODE_OPTION as i32);
        self.menu_press(FieldInput {
            direction: [1., 0.],
            ..default()
        });
    }

    fn preview(&mut self, mode: DisplayMode, size: [u32; 2], revision: u64) {
        let state = &mut self.title_mut().customize;
        state.display_preview = Some(DisplayPreview {
            previous: state.display_state(),
            remaining_secs: 15,
            revision,
        });
        state.draft.display_mode = mode;
        state.draft.resolution = size;
        self.app.update();
    }

    fn age_confirmation(&mut self, seconds: u64) {
        self.app
            .world_mut()
            .resource_mut::<InteractiveDisplay>()
            .confirmation
            .as_mut()
            .unwrap()
            .2 = std::time::Instant::now() - std::time::Duration::from_secs(seconds);
        self.app.update();
    }
}

fn shortcut_host() -> (DisplayHost, Entity) {
    let mut host = DisplayHost::new();
    let monitor = host.attach_monitor(monitor([1920, 1080], &[[640, 480], [800, 600]]));
    (host, monitor)
}

#[test]
fn fullscreen_and_resolution_changes_apply_before_fixed_updates() {
    #[derive(Resource, Default)]
    struct Observed(Vec<(WindowMode, Resolution)>);

    let (mut host, monitor) = shortcut_host();
    host.app
        .add_plugins(bevy::time::TimePlugin)
        .init_resource::<Observed>()
        .insert_resource(Time::<Fixed>::from_duration(
            resonance_game::clock::UPDATE_STEP,
        ))
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            resonance_game::clock::UPDATE_STEP * 2,
        ))
        .add_systems(
            FixedUpdate,
            |window: Single<&Window, With<PrimaryWindow>>,
             display: Res<Display>,
             mut observed: ResMut<Observed>| {
                observed.0.push((window.mode, display.0));
            },
        );
    host.app.update(); // Initialize the real clock before advancing fixed time.
    assert!(host.app.world().resource::<Observed>().0.is_empty());
    host.title_mut().customize.draft.resolution = [800, 600];

    host.key(KeyCode::F1, ButtonState::Pressed, false);

    assert_eq!(
        host.app.world().resource::<Observed>().0,
        vec![
            (
                WindowMode::BorderlessFullscreen(MonitorSelection::Entity(monitor)),
                Resolution {
                    width: 800,
                    height: 600,
                },
            );
            2
        ]
    );
}

#[test]
fn fullscreen_follows_its_binding_and_stays_idle_during_controls_capture() {
    use resonance_content::input::{PhysicalInput, StandardAction};
    let (mut host, monitor) = shortcut_host();
    host.title_mut()
        .customize
        .draft
        .keymap
        .assign(StandardAction::Fullscreen, PhysicalInput::Key("F2".into()));
    host.key(KeyCode::F1, ButtonState::Pressed, false);
    assert_eq!(host.window().mode, WindowMode::Windowed);
    host.key(KeyCode::F1, ButtonState::Released, false);
    host.key(KeyCode::F2, ButtonState::Pressed, false);
    let fullscreen = WindowMode::BorderlessFullscreen(MonitorSelection::Entity(monitor));
    assert_eq!(host.window().mode, fullscreen);
    host.key(KeyCode::F2, ButtonState::Released, false);
    {
        let title = host.title_mut();
        title.ui.set_instance("menu::customize_state::panel", 6);
        title.ui.set_instance("menu::customize_state::row", 6);
        title.prime_page().unwrap();
        assert!(title.default_keymap());
    }
    host.key(KeyCode::F2, ButtonState::Pressed, false);
    assert_eq!(host.window().mode, fullscreen);
    host.key(KeyCode::F2, ButtonState::Released, false);
    {
        let title = host.title_mut();
        title.ui.set_instance("menu::customize_state::panel", 0);
        title.step(default());
        assert!(!title.default_keymap());
        title
            .customize
            .draft
            .keymap
            .clear(StandardAction::Fullscreen)
            .unwrap();
    }
    host.key(KeyCode::F2, ButtonState::Pressed, false);
    assert_eq!(host.window().mode, fullscreen);
}

fn customize_menu(settings: CustomizeSettings) -> Menu {
    let data = resonance_content::test_support::options(resonance_content::options::DIFFICULTIES);
    let mut menu = Menu::title_customize(settings, data).unwrap();
    menu.ui.set_instance("menu::customize_state::fade", 0);
    menu
}

#[test]
fn kept_display_choice_replaces_the_shortcut_and_persists_on_exit() {
    use resonance_events::input::Button;
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("config.toml");
    let preferences = Preferences::load(path.clone()).unwrap();
    let mut expected = preferences.settings.clone();
    let menu = customize_menu(expected.clone());
    let (mut host, monitor) = shortcut_host();
    host.app.insert_resource(preferences);
    host.app.insert_resource(TitleMenu(menu));
    host.key(KeyCode::F1, ButtonState::Pressed, false);
    host.key(KeyCode::F1, ButtonState::Released, false);
    host.change_display_mode();
    host.menu_press(FieldInput {
        pressed_buttons: [Button::Accept].into(),
        ..default()
    });
    let title = host.title();
    assert!(title.customize.display_preview.is_none());
    assert_eq!(title.ui.get("menu::customize_state::panel", 0), 0);
    expected.display_mode = DisplayMode::Fullscreen;
    assert_eq!(title.customize.draft, expected);
    assert_eq!(title.customize.display_mode_override, None);
    assert!(matches!(host.window().mode,
        WindowMode::Fullscreen(MonitorSelection::Entity(entity), _) if entity == monitor));

    host.menu_press(FieldInput {
        pressed_buttons: [Button::Cancel].into(),
        ..default()
    });
    let title = host.close_title();
    assert!(title.closed);
    host.app
        .world_mut()
        .resource_mut::<Preferences>()
        .commit(title.customize.draft)
        .unwrap();
    host.app.update();
    assert_eq!(Preferences::load(path).unwrap().settings, expected);
    assert_eq!(host.display().shortcut_mode, None);
    assert!(matches!(host.window().mode,
        WindowMode::Fullscreen(MonitorSelection::Entity(entity), _) if entity == monitor));
}

#[test]
fn remapped_f1_config_load_preserves_keyboard_confirm_without_toggling_fullscreen() {
    use resonance_content::input::{PhysicalInput, StandardAction};
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("config.toml");
    let mut expected = CustomizeSettings::default();
    expected
        .keymap
        .assign(StandardAction::Confirm, PhysicalInput::Key("F1".into()));
    expected
        .keymap
        .assign(StandardAction::Skit, PhysicalInput::Key("KeyJ".into()));
    expected.keymap.clear(StandardAction::Fullscreen).unwrap();
    std::fs::write(&path, toml::to_string_pretty(&expected).unwrap()).unwrap();
    let loaded = Preferences::load(path.clone()).unwrap();
    assert_eq!(loaded.settings, expected);
    assert!(
        loaded
            .settings
            .keymap
            .get(StandardAction::Fullscreen)
            .is_empty()
    );
    let menu = customize_menu(loaded.settings.clone());
    let (mut host, _) = shortcut_host();
    host.app.insert_resource(loaded);
    host.app.insert_resource(TitleMenu(menu));
    host.app
        .init_resource::<crate::field_view::Controls>()
        .add_systems(PreUpdate, crate::field_view::gather_controls);
    host.title_mut()
        .ui
        .set_instance("menu::customize_state::row", 6);
    host.key(KeyCode::F1, ButtonState::Pressed, false);
    let input = host
        .app
        .world_mut()
        .resource_mut::<crate::field_view::Controls>()
        .consume();
    host.title_mut().step(input);
    assert!(host.title().default_keymap());
    assert_eq!(host.window().mode, WindowMode::Windowed);
    host.app
        .world_mut()
        .resource_mut::<Preferences>()
        .commit(expected.clone())
        .unwrap();
    assert_eq!(Preferences::load(path).unwrap().settings, expected);
}

#[test]
fn f1_toggles_once_per_physical_press_and_preserves_display_preferences() {
    for selected in DisplayMode::ALL {
        let (mut host, monitor) = shortcut_host();
        host.close_title();
        let settings = CustomizeSettings {
            display_mode: selected,
            resolution: [800, 600],
            ..default()
        };
        *host.saved_mut() = settings.clone();
        host.app
            .world_mut()
            .get_mut::<Window>(host.window)
            .unwrap()
            .position = bevy::window::WindowPosition::At(IVec2::new(37, 51));
        host.app.update();
        let initial = host.window().mode;
        let fullscreen = if selected == DisplayMode::Windowed {
            WindowMode::BorderlessFullscreen(MonitorSelection::Entity(monitor))
        } else {
            initial
        };
        let toggled = if selected == DisplayMode::Windowed {
            fullscreen
        } else {
            WindowMode::Windowed
        };
        host.key(KeyCode::F1, ButtonState::Pressed, false);
        assert_eq!(host.window().mode, toggled);
        for _ in 0..4 {
            host.app.update();
        }
        // Repeated OS events and duplicate down events are not new presses.
        for repeat in [true, false, true] {
            host.key(KeyCode::F1, ButtonState::Pressed, repeat);
            assert_eq!(host.window().mode, toggled);
        }
        host.key(KeyCode::F1, ButtonState::Released, false);
        assert_eq!(host.window().mode, toggled);
        // Even if a repeat arrives after cached state was released, ignore it.
        host.key(KeyCode::F1, ButtonState::Pressed, true);
        assert_eq!(host.window().mode, toggled);
        host.key(KeyCode::F1, ButtonState::Released, false);
        host.key(KeyCode::F1, ButtonState::Pressed, false);
        assert_eq!(host.window().mode, initial);
        let restored = host.window();
        assert_eq!(
            restored.position,
            bevy::window::WindowPosition::At(IVec2::new(37, 51))
        );
        assert_eq!(restored.resolution.physical_size(), UVec2::new(800, 600));
        assert_eq!(
            host.app.world().get::<OnMonitor>(host.window).unwrap().0,
            monitor
        );
        assert_eq!(host.saved(), &settings);
    }
}

#[test]
fn f1_waits_for_the_window_monitor_and_can_cancel_a_pending_request() {
    let (mut host, monitor) = shortcut_host();
    host.close_title();
    host.detach_monitor();
    host.key(KeyCode::F1, ButtonState::Pressed, false);
    for _ in 0..3 {
        host.app.update();
    }
    assert_eq!(host.window().mode, WindowMode::Windowed);
    host.on_monitor(monitor);
    host.app.update();
    assert_eq!(
        host.window().mode,
        WindowMode::BorderlessFullscreen(MonitorSelection::Entity(monitor))
    );
    host.key(KeyCode::F1, ButtonState::Released, false);
    host.key(KeyCode::F1, ButtonState::Pressed, false);
    host.detach_monitor();
    host.key(KeyCode::F1, ButtonState::Released, false);
    host.key(KeyCode::F1, ButtonState::Pressed, false);
    host.key(KeyCode::F1, ButtonState::Released, false);
    host.key(KeyCode::F1, ButtonState::Pressed, false);
    host.on_monitor(monitor);
    host.app.update();
    assert_eq!(host.window().mode, WindowMode::Windowed);
}

#[test]
fn f1_restores_exclusive_fullscreen_when_the_render_size_has_no_video_mode() {
    let (mut host, monitor) = shortcut_host();
    host.close_title();
    {
        let settings = host.saved_mut();
        settings.display_mode = DisplayMode::Fullscreen;
        settings.resolution = [1279, 719];
    }
    host.app.update();
    let fullscreen = WindowMode::Fullscreen(
        MonitorSelection::Entity(monitor),
        VideoModeSelection::Current,
    );
    assert_eq!(host.window().mode, fullscreen);
    let source = host.app.world().resource::<Targets>().source.clone();
    host.key(KeyCode::F1, ButtonState::Pressed, false);
    assert_eq!(host.window().mode, WindowMode::Windowed);
    assert_eq!(
        host.window().resolution.physical_size(),
        UVec2::new(1279, 719)
    );
    host.key(KeyCode::F1, ButtonState::Released, false);
    host.key(KeyCode::F1, ButtonState::Pressed, false);
    assert_eq!(host.window().mode, fullscreen);
    assert_eq!(host.app.world().resource::<Targets>().source, source);
    assert_eq!(
        host.resolution(),
        Resolution {
            width: 1279,
            height: 719
        }
    );
}

#[test]
fn resolution_previews_keep_the_f1_override_without_adopting_it_into_saved_settings() {
    let (mut host, monitor) = shortcut_host();
    host.key(KeyCode::F1, ButtonState::Pressed, false);
    host.preview(DisplayMode::Windowed, [800, 600], 1);
    let expected = WindowMode::BorderlessFullscreen(MonitorSelection::Entity(monitor));
    assert_eq!(host.window().mode, expected);
    assert_eq!(host.resolution().width, 800);
    host.age_confirmation(15);
    let customize = &host.title().customize;
    assert_eq!(customize.display_mode(), DisplayMode::Borderless);
    assert_eq!(customize.draft.display_mode, DisplayMode::Windowed);
    assert_eq!(customize.draft.resolution, [640, 480]);
    assert_eq!(host.window().mode, expected);
    host.close_title();
    host.app.update();
    assert_eq!(host.window().mode, expected);
    assert_eq!(host.saved().display_mode, DisplayMode::Windowed);
}

#[test]
fn f1_exits_unconfirmed_fullscreen_and_restores_the_confirmed_resolution() {
    let (mut host, _) = shortcut_host();
    host.preview(DisplayMode::Fullscreen, [800, 600], 1);
    assert_eq!(host.resolution().width, 800);
    host.key(KeyCode::F1, ButtonState::Pressed, false);
    let customize = &host.title().customize;
    assert!(customize.display_preview.is_none());
    assert_eq!(customize.display_mode(), DisplayMode::Windowed);
    assert_eq!(customize.draft.resolution, [640, 480]);
    assert_eq!(host.window().mode, WindowMode::Windowed);
    assert_eq!(host.resolution(), Resolution::default());
    assert!(host.display().confirmation.is_none());
    // Leaving the menu keeps F1's session choice; saved preferences are intact.
    host.close_title();
    host.app.update();
    assert_eq!(host.window().mode, WindowMode::Windowed);
    host.key(KeyCode::F1, ButtonState::Released, false);
    host.key(KeyCode::F1, ButtonState::Pressed, false);
    assert!(matches!(host.window().mode, WindowMode::Fullscreen(..)));
    assert_eq!(host.saved().display_mode, DisplayMode::Windowed);
}

#[test]
fn f1_remembers_the_visible_fullscreen_variant_after_cancelling_a_preview() {
    for baseline in [DisplayMode::Fullscreen, DisplayMode::Borderless] {
        let (mut host, _) = shortcut_host();
        host.saved_mut().display_mode = baseline;
        host.title_mut().customize.draft.display_mode = baseline;
        host.app.update();
        let pending = if baseline == DisplayMode::Fullscreen {
            DisplayMode::Borderless
        } else {
            DisplayMode::Fullscreen
        };
        host.preview(pending, [800, 600], 1);
        host.key(KeyCode::F1, ButtonState::Pressed, false);
        assert_eq!(host.window().mode, WindowMode::Windowed);
        assert_eq!(host.resolution(), Resolution::default());
        for _ in 0..3 {
            host.app.update();
        }
        host.key(KeyCode::F1, ButtonState::Released, false);
        host.key(KeyCode::F1, ButtonState::Pressed, false);
        let customize = &host.title().customize;
        assert_eq!(customize.display_mode(), pending);
        assert_eq!(customize.draft.display_mode, baseline);
        assert_eq!(host.display().applied, Some((pending, [640, 480])));
    }
}

#[test]
fn vsync_previews_reverts_and_applies_saved_settings() {
    let mut host = DisplayHost::new();
    assert_eq!(host.window().present_mode, PresentMode::AutoNoVsync);
    host.title_mut().customize.draft.vsync = true;
    host.app.update();
    assert_eq!(host.window().present_mode, PresentMode::Fifo);
    assert!(!host.saved().vsync);
    host.title_mut().closed = true;
    host.app.update();
    assert_eq!(host.window().present_mode, PresentMode::AutoNoVsync);
    host.saved_mut().vsync = true;
    host.app.update();
    assert_eq!(host.window().present_mode, PresentMode::Fifo);
}

fn monitor(size: [u32; 2], video_sizes: &[[u32; 2]]) -> Monitor {
    Monitor {
        name: None,
        physical_width: size[0],
        physical_height: size[1],
        physical_position: IVec2::ZERO,
        refresh_rate_millihertz: Some(60000),
        scale_factor: 2.,
        video_modes: video_sizes
            .iter()
            .map(|size| bevy::window::VideoMode {
                physical_size: UVec2::from_array(*size),
                bit_depth: 24,
                refresh_rate_millihertz: 60000,
            })
            .collect(),
    }
}

#[test]
fn monitor_sizes_include_physical_native_and_modes_within_gpu_limits() {
    let native = [3024, 1964];
    let monitor = monitor(
        native,
        &[native, native, [1512, 982], [9000, 4000], [0, 600]],
    );
    let (choices, reported_native) = monitor_resolutions(Some(&monitor), [1279, 719], 4096);
    let mut customize = resonance_game::menu::customize::Customize::default();
    customize.set_resolution_choices(choices, reported_native);
    assert_eq!(customize.native_resolution(), Some(native));
    let choices = customize.resolution_choices();
    assert!(choices.contains(&native));
    assert!(choices.contains(&[1512, 982]));
    assert!(choices.contains(&[1920, 1080]));
    assert!(choices.contains(&[1279, 719]));
    assert!(choices.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(
        choices
            .iter()
            .all(|size| size.iter().all(|value| (1..=4096).contains(value)))
    );

    let (choices, native) = monitor_resolutions(Some(&monitor), native, 2048);
    customize.set_resolution_choices(choices, native);
    assert_eq!(customize.native_resolution(), None);
    assert!(!customize.resolution_choices().contains(&[3024, 1964]));
}

#[test]
fn custom_resolution_stays_selected_when_monitor_choices_refresh() {
    let mut host = DisplayHost::new();
    let custom = [1279, 719];
    host.saved_mut().resolution = custom;
    {
        let title = host.title_mut();
        title.customize.draft.resolution = custom;
        title.ui.set_instance(
            "menu::customize_state::panel",
            resonance_content::menu_data::RESOLUTION_OPTION as i32,
        );
        title
            .ui
            .set_instance("menu::customize_state::choice", custom[0] as i32);
        title
            .ui
            .set_instance("menu::customize_state::height", custom[1] as i32);
    }
    let assert_current = |host: &DisplayHost| {
        let menu = host.title();
        let state = &menu.customize;
        let selected = state
            .graphics_index(
                menu.ui.get("menu::customize_state::panel", 0) as usize,
                menu.ui.get("menu::customize_state::choice", 0),
                menu.ui.get("menu::customize_state::height", 0),
            )
            .unwrap();
        assert_eq!(state.resolution_choices()[selected], custom);
        assert_eq!(
            state
                .resolution_choices()
                .iter()
                .filter(|size| **size == custom)
                .count(),
            1
        );
        assert!(host.display().confirmation.is_none());
        assert_eq!(
            host.resolution(),
            Resolution {
                width: custom[0],
                height: custom[1]
            }
        );
    };
    host.app.update();
    assert_current(&host);
    host.attach_monitor(monitor([1920, 1080], &[[1920, 1080]]));
    host.app.update();
    assert_current(&host);
    host.detach_monitor();
    host.app.update();
    assert_current(&host);
}

#[test]
fn unknown_window_monitor_uses_presets_without_guessing_a_native_size() {
    let mut host = DisplayHost::new();
    let primary = host
        .app
        .world_mut()
        .spawn((monitor([3024, 1964], &[[1512, 982]]), PrimaryMonitor))
        .id();
    let other = host.app.world_mut().spawn(monitor([2561, 1441], &[])).id();
    let assert_presets = |host: &DisplayHost| {
        let state = &host.title().customize;
        assert_eq!(state.native_resolution(), None);
        assert_eq!(
            state.resolution_choices(),
            &resonance_content::menu_data::DISPLAY_RESOLUTIONS
        );
        assert_eq!(state.draft.resolution, [640, 480]);
    };
    host.app.update();
    assert_presets(&host);

    // An arbitrary monitor is no safer a guess than the primary monitor.
    host.app
        .world_mut()
        .entity_mut(primary)
        .remove::<PrimaryMonitor>();
    host.app.update();
    assert_presets(&host);

    let unavailable = host.app.world_mut().spawn_empty().id();
    host.on_monitor(unavailable);
    host.app.update();
    assert_presets(&host);

    host.on_monitor(other);
    host.app.update();
    assert_eq!(
        host.title().customize.native_resolution(),
        Some([2561, 1441])
    );
    host.detach_monitor();
    host.app.update();
    assert_presets(&host);
}

#[test]
fn resolution_choices_follow_the_current_monitor_without_changing_the_draft() {
    let mut host = DisplayHost::new();
    let primary = host
        .app
        .world_mut()
        .spawn((
            monitor([3024, 1964], &[[3024, 1964], [1512, 982]]),
            PrimaryMonitor,
        ))
        .id();
    let other = host.app.world_mut().spawn(monitor([2561, 1441], &[])).id();
    host.on_monitor(primary);
    host.app.update();
    let customize = &host.title().customize;
    assert_eq!(customize.native_resolution(), Some([3024, 1964]));
    assert!(customize.resolution_choices().contains(&[1512, 982]));
    host.on_monitor(other);
    host.app.update();
    let customize = &host.title().customize;
    assert_eq!(customize.native_resolution(), Some([2561, 1441]));
    assert_eq!(customize.draft.resolution, [640, 480]);
    assert_eq!(host.resolution(), Resolution::default());
    assert!(!customize.resolution_choices().contains(&[3024, 1964]));

    // Odd-sized fullscreen selects its exact advertised mode and still rolls back.
    host.on_monitor(primary);
    host.preview(DisplayMode::Fullscreen, [3024, 1964], 1);
    assert_eq!(
        host.resolution(),
        Resolution {
            width: 3024,
            height: 1964
        }
    );
    assert!(matches!(host.window().mode,
        WindowMode::Fullscreen(_, VideoModeSelection::Specific(video))
        if video.physical_size == UVec2::new(3024, 1964)));
    host.age_confirmation(15);
    assert_eq!(host.resolution(), Resolution::default());
}

#[test]
fn dropdown_highlights_do_not_apply_resolution_or_antialiasing() {
    use resonance_content::menu_data::AntiAliasing;
    let mut host = DisplayHost::new();
    {
        let title = host.title_mut();
        title.ui.set_instance(
            "menu::customize_state::panel",
            resonance_content::menu_data::RESOLUTION_OPTION as i32,
        );
        title.ui.set_instance("menu::customize_state::choice", 1920);
        title.ui.set_instance("menu::customize_state::height", 1080);
    }
    host.app.update();
    assert_eq!(host.resolution(), Resolution::default());
    assert!(host.display().confirmation.is_none());
    {
        let title = host.title_mut();
        title.ui.set_instance(
            "menu::customize_state::panel",
            resonance_content::menu_data::ANTI_ALIASING_OPTION as i32,
        );
        title.ui.set_instance(
            "menu::customize_state::choice",
            AntiAliasing::SmaaLow as i32,
        );
    }
    host.app.update();
    assert_eq!(
        host.app.world().resource::<AntiAliasingSettings>().0,
        AntiAliasing::Msaa4
    );
    {
        // Confirm accepts the choice into the draft; browsing only changes focus.
        let title = host.title_mut();
        title.step(FieldInput {
            pressed_buttons: [resonance_events::input::Button::Accept].into(),
            ..default()
        });
        assert_eq!(title.ui.get("menu::customize_state::panel", 0), 0);
    }
    host.app.update();
    assert_eq!(
        host.app.world().resource::<AntiAliasingSettings>().0,
        AntiAliasing::SmaaLow
    );
    assert_eq!(host.saved().anti_aliasing, AntiAliasing::Msaa4);
    host.close_title();
    host.app.update();
    assert_eq!(
        host.app.world().resource::<AntiAliasingSettings>().0,
        AntiAliasing::Msaa4
    );
}

#[test]
fn wayland_fullscreen_uses_the_known_monitor_without_an_exclusive_mode_request() {
    let output = Entity::PLACEHOLDER;
    let monitor = monitor([3024, 1964], &[[1920, 1080]]);
    assert_eq!(
        mode(DisplayMode::Fullscreen, [1920, 1080], None, true),
        None
    );
    assert_eq!(
        mode(
            DisplayMode::Fullscreen,
            [1920, 1080],
            Some((output, &monitor)),
            true
        ),
        Some(WindowMode::BorderlessFullscreen(MonitorSelection::Entity(
            output
        )))
    );
    assert!(
        matches!(mode(DisplayMode::Fullscreen, [1920, 1080], Some((output, &monitor)), false),
        Some(WindowMode::Fullscreen(MonitorSelection::Entity(entity), VideoModeSelection::Specific(video)))
        if entity == output && video.physical_size == UVec2::new(1920, 1080))
    );
}

#[test]
fn fullscreen_startup_waits_for_a_resolved_window_monitor() {
    for selected in [DisplayMode::Fullscreen, DisplayMode::Borderless] {
        let mut host = DisplayHost::new();
        host.close_title();
        {
            let settings = host.saved_mut();
            settings.display_mode = selected;
            settings.resolution = [1920, 1080];
        }
        // Saved fullscreen settings must not reach Winit's Current selector
        // while Wayland is still assigning the newly created window an output.
        for _ in 0..3 {
            host.app.update();
            assert_eq!(host.window().mode, WindowMode::Windowed);
            assert_ne!(host.display().applied, Some((selected, [1920, 1080])));
        }
        // A relationship alone is insufficient until its Monitor exists.
        let output = host.app.world_mut().spawn_empty().id();
        host.on_monitor(output);
        host.app.update();
        assert_eq!(host.window().mode, WindowMode::Windowed);
        host.app
            .world_mut()
            .entity_mut(output)
            .insert(monitor([1920, 1080], &[[1920, 1080]]));
        host.app.update();
        let expected = match selected {
            DisplayMode::Fullscreen => WindowMode::Fullscreen(
                MonitorSelection::Entity(output),
                VideoModeSelection::Specific(bevy::window::VideoMode {
                    physical_size: UVec2::new(1920, 1080),
                    bit_depth: 24,
                    refresh_rate_millihertz: 60000,
                }),
            ),
            DisplayMode::Borderless => {
                WindowMode::BorderlessFullscreen(MonitorSelection::Entity(output))
            }
            DisplayMode::Windowed => unreachable!(),
        };
        assert_eq!(host.window().mode, expected);
        assert_eq!(
            host.resolution(),
            Resolution {
                width: 1920,
                height: 1080
            }
        );
    }
}

#[test]
fn fullscreen_startup_keeps_polling_for_a_late_monitor_assignment() {
    let mut host = DisplayHost::new();
    host.close_title();
    host.saved_mut().display_mode = DisplayMode::Fullscreen;
    let output = host.app.world_mut().spawn(monitor([1920, 1080], &[])).id();
    // Model Winit's Changed<Window> polling with a delayed output assignment.
    host.app.add_systems(
        Last,
        move |mut commands: Commands,
              windows: Query<Entity, (With<PrimaryWindow>, Changed<Window>)>,
              mut polls: Local<u8>| {
            for window in &windows {
                *polls += 1;
                if *polls == 3 {
                    commands.entity(window).insert(OnMonitor(output));
                }
            }
        },
    );
    for _ in 0..4 {
        host.app.update();
    }

    assert_eq!(
        host.window().mode,
        WindowMode::Fullscreen(
            MonitorSelection::Entity(output),
            VideoModeSelection::Current
        )
    );
}

#[test]
fn resolution_timeout_preserves_the_pending_backend_selection() {
    use resonance_content::menu_data::GraphicsBackend;
    let mut host = DisplayHost::new();
    host.app.insert_resource(Time::<Virtual>::default());
    host.app.world_mut().resource_mut::<Time<Virtual>>().pause();
    host.title_mut().customize.draft.graphics_backend = GraphicsBackend::Vulkan;
    host.preview(DisplayMode::Windowed, [800, 600], 1);
    assert_eq!(
        host.title().customize.draft.graphics_backend,
        GraphicsBackend::Vulkan
    );
    assert_eq!(host.saved().graphics_backend, GraphicsBackend::Automatic);
    host.age_confirmation(15);
    let state = &host.title().customize;
    assert!(state.display_preview.is_none());
    assert_eq!(state.draft.graphics_backend, GraphicsBackend::Vulkan);
    assert_eq!(host.resolution(), Resolution::default());
}

#[test]
fn resolution_preview_resizes_immediately_and_times_out_without_saving() {
    let mut host = DisplayHost::new();
    host.app.insert_resource(Time::<Virtual>::default());
    host.app.world_mut().resource_mut::<Time<Virtual>>().pause();
    host.preview(DisplayMode::Windowed, [800, 600], 1);
    assert_eq!(
        host.resolution(),
        Resolution {
            width: 800,
            height: 600
        }
    );
    assert_eq!(host.image_size(), UVec2::new(800, 560));
    assert_eq!(host.saved().resolution, [640, 480]);
    host.age_confirmation(14);
    assert!(matches!(
        host.title().customize.display_preview,
        Some(DisplayPreview {
            remaining_secs: 1,
            ..
        })
    ));
    host.age_confirmation(15);
    assert_eq!(host.resolution(), Resolution::default());
    assert_eq!(host.image_size(), UVec2::new(640, 448));
    assert_eq!(host.title().customize.display_preview, None);
    assert_eq!(host.saved().resolution, [640, 480]);
}

#[test]
fn another_preview_reverts_to_the_last_kept_settings_and_abandoned_menus_recover() {
    let mut host = DisplayHost::new();
    host.preview(DisplayMode::Windowed, [800, 600], 1);
    host.title_mut().customize.display_preview = None;
    host.app.update();
    assert!(host.display().confirmation.is_none());
    host.preview(DisplayMode::Fullscreen, [1024, 768], 2);
    assert!(matches!(
        host.title().customize.display_preview,
        Some(DisplayPreview {
            remaining_secs: 15,
            ..
        })
    ));
    host.age_confirmation(15);
    let state = &host.title().customize;
    assert_eq!(state.draft.resolution, [800, 600]);
    assert_eq!(state.draft.display_mode, DisplayMode::Windowed);
    assert_eq!(
        host.resolution(),
        Resolution {
            width: 800,
            height: 600
        }
    );
    host.close_title();
    host.app.update();
    assert_eq!(host.resolution(), Resolution::default());

    // An unconfirmed explicit mode must not replace an existing F1 choice
    // if the menu is discarded before Keep, Revert or timeout.
    let (mut host, monitor) = shortcut_host();
    host.app
        .insert_resource(TitleMenu(customize_menu(default())));
    host.key(KeyCode::F1, ButtonState::Pressed, false);
    host.change_display_mode();
    assert!(matches!(host.window().mode, WindowMode::Fullscreen(..)));
    host.close_title();
    host.app.update();
    assert_eq!(
        host.window().mode,
        WindowMode::BorderlessFullscreen(MonitorSelection::Entity(monitor))
    );
}

#[test]
fn invalid_display_preview_is_rejected_before_resizing() {
    let mut host = DisplayHost::new();
    host.preview(DisplayMode::Windowed, [8193, 480], 1);
    let menu = host.title();
    assert_eq!(menu.customize.draft.resolution, [640, 480]);
    assert!(menu.notice.is_some());
    assert_eq!(host.resolution(), Resolution::default());
}

#[test]
fn committed_display_settings_resize_targets_and_switch_window_modes() {
    use bevy::window::VideoMode;
    let mut host = DisplayHost::new();
    host.close_title();
    let monitor = host.attach_monitor(Monitor {
        name: None,
        physical_width: 1920,
        physical_height: 1080,
        physical_position: IVec2::ZERO,
        refresh_rate_millihertz: Some(60000),
        scale_factor: 1.,
        video_modes: [60000, 144000]
            .map(|refresh_rate_millihertz| VideoMode {
                physical_size: UVec2::new(1920, 1080),
                bit_depth: 24,
                refresh_rate_millihertz,
            })
            .into(),
    });
    let camera = host
        .app
        .world_mut()
        .spawn((
            RenderTarget::Image(host.source.clone().into()),
            Projection::Orthographic(OrthographicProjection::default_2d()),
        ))
        .id();
    let quad = host
        .app
        .world_mut()
        .spawn((OutputQuad, Transform::default()))
        .id();
    host.app.update();
    for selected in [
        DisplayMode::Borderless,
        DisplayMode::Fullscreen,
        DisplayMode::Windowed,
    ] {
        let settings = host.saved_mut();
        settings.display_mode = selected;
        settings.resolution = [1920, 1080];
        host.app.update();
        let window = host.window();
        match selected {
            DisplayMode::Borderless => assert_eq!(
                window.mode,
                WindowMode::BorderlessFullscreen(MonitorSelection::Entity(monitor))
            ),
            DisplayMode::Fullscreen => assert!(matches!(window.mode,
                WindowMode::Fullscreen(_, VideoModeSelection::Specific(video)) if video.refresh_rate_millihertz == 144000)),
            DisplayMode::Windowed => assert_eq!(window.mode, WindowMode::Windowed),
        }
        assert_eq!(window.resolution.physical_size(), UVec2::new(1920, 1080));
        assert_eq!(window.resize_constraints.max_width, 1920.);
        assert_eq!(host.image_size(), UVec2::new(1920, 1008));
        let Projection::Orthographic(projection) =
            host.app.world().get::<Projection>(camera).unwrap()
        else {
            panic!()
        };
        assert!(
            matches!(projection.scaling_mode, ScalingMode::Fixed { width, height }
            if (width - 480. * 1920. / 1080.).abs() < 0.001 && height == 480.)
        );
        assert!(
            (host.app.world().get::<Transform>(quad).unwrap().scale.x - 4. / 3.).abs() < 0.00001
        );
    }
    // A monitor-dependent request stays pending while its monitor is unknown.
    host.detach_monitor();
    host.saved_mut().display_mode = DisplayMode::Fullscreen;
    host.app.update();
    assert_eq!(host.window().mode, WindowMode::Windowed);
    host.on_monitor(monitor);
    host.app.update();
    assert!(matches!(host.window().mode,
        WindowMode::Fullscreen(_, VideoModeSelection::Specific(video)) if video.refresh_rate_millihertz == 144000));
    // An unsupported exclusive mode retains the desktop mode but still renders
    // at the selected size. Returning to windowed restores its requested size.
    host.saved_mut().resolution = [1280, 960];
    host.saved_mut().display_mode = DisplayMode::Fullscreen;
    host.app.update();
    assert_eq!(
        host.window().mode,
        WindowMode::Fullscreen(
            MonitorSelection::Entity(monitor),
            VideoModeSelection::Current
        )
    );
    host.saved_mut().display_mode = DisplayMode::Windowed;
    host.app.update();
    assert_eq!(
        host.window().resolution.physical_size(),
        UVec2::new(1280, 960)
    );
    assert_eq!(host.image_size(), UVec2::new(1280, 896));
}

#[test]
fn display_frames_game_cameras_and_preserves_preview_framing() {
    for size in ["640x480", "1920x1080", "3440x1440"].map(|s| s.parse::<Resolution>().unwrap()) {
        let mut app = App::new();
        app.insert_resource(Display(size))
            .add_systems(Update, initialize);
        let window = window(size);
        assert!(!window.resizable && !window.enabled_buttons.maximize);
        assert!(window.enabled_buttons.minimize && window.enabled_buttons.close);
        assert_eq!(window.resize_constraints.min_width, size.width as f32);
        assert_eq!(window.resize_constraints.max_width, size.width as f32);
        assert_eq!(window.resize_constraints.min_height, size.height as f32);
        assert_eq!(window.resize_constraints.max_height, size.height as f32);
        let target = RenderTarget::Image(Handle::<Image>::default().into());
        let scene = app
            .world_mut()
            .spawn((
                super::super::FieldCamera,
                target.clone(),
                Projection::custom(super::super::camera::TitleProjection(
                    PerspectiveProjection::default(),
                )),
            ))
            .id();
        let preview_projection = Projection::custom(super::super::camera::TitleProjection(
            PerspectiveProjection {
                aspect_ratio: 10. / 7.,
                ..default()
            },
        ));
        let preview_clip = preview_projection.get_clip_from_view();
        let preview = app
            .world_mut()
            .spawn((target.clone(), preview_projection))
            .id();
        let ui = app
            .world_mut()
            .spawn((
                target,
                Projection::Orthographic(OrthographicProjection::default_2d()),
            ))
            .id();
        let present = app
            .world_mut()
            .spawn((
                OutputCamera,
                RenderTarget::default(),
                Projection::Orthographic(OrthographicProjection::default_2d()),
            ))
            .id();
        let quad = app
            .world_mut()
            .spawn((OutputQuad, Transform::default()))
            .id();
        app.update();
        let projection = |entity| app.world().get::<Projection>(entity).unwrap();
        assert_eq!(
            projection(preview).get_clip_from_view(),
            preview_clip,
            "display initialization changed the preview's authored framing"
        );
        let scene_clip = projection(scene).get_clip_from_view();
        assert!((scene_clip.y_axis.y / scene_clip.x_axis.x - size.aspect()).abs() < 0.00001);
        let bounds = size.ui_size();
        assert_eq!(
            app.world().get::<Transform>(quad).unwrap().scale,
            Vec3::new(bounds.x / WIDTH as f32, bounds.y / HEIGHT as f32, 1.)
        );
        let Projection::Orthographic(ui) = projection(ui) else {
            panic!("UI projection changed")
        };
        assert!(
            matches!(ui.scaling_mode, ScalingMode::Fixed { width, height }
            if width == bounds.x && height == bounds.y)
        );
        let Projection::Orthographic(mut present) = projection(present).clone() else {
            panic!("output projection changed")
        };
        for (width, height) in [
            (900, 900),
            (1200, 500),
            (400, 900),
            (size.width, size.height),
        ] {
            // Only the final camera fits compositor-imposed surface dimensions.
            present.update(width as f32, height as f32);
            let pixels = bounds / present.area.size() * Vec2::new(width as f32, height as f32);
            assert!((pixels.x / pixels.y - size.aspect()).abs() < 0.00001);
            assert!(pixels.x <= width as f32 + 0.01 && pixels.y <= height as f32 + 0.01);
            assert!(
                (pixels.x - width as f32).abs() < 0.01 || (pixels.y - height as f32).abs() < 0.01
            );
            assert!(present.area.center().length() < 0.001);
        }
        app.insert_resource(crate::TitleActive);
        app.update();
        let title = app
            .world()
            .get::<Projection>(scene)
            .unwrap()
            .get_clip_from_view();
        let native = crate::title_field::projection(4. / 3.).get_clip_from_view();
        assert!((title.x_axis.x - native.x_axis.x).abs() < 0.00001);
    }
}

#[test]
fn render_sizes_preserve_native_overscan_and_fit_authored_ui() {
    for (width, height) in [
        (640, 480),
        (1280, 960),
        (1920, 1080),
        (2560, 1440),
        (3440, 1440),
        (1279, 719),
        (480, 800),
    ] {
        let size = Resolution { width, height };
        size.validate(8192).unwrap();
        let ui = size.ui_size();
        assert!(ui.x >= 640. && ui.y >= 480.);
        assert!((ui.x / ui.y - size.aspect()).abs() < 0.00001);
    }
    assert_eq!(Resolution::default().scene_height(), 448);
    assert_eq!(
        "1920x1080".parse::<Resolution>().unwrap().scene_height(),
        1008
    );
    for invalid in ["0x480", "640x0", "1920", "-1x480", "1x2x3"] {
        assert!(invalid.parse::<Resolution>().is_err());
    }
    assert!(
        Resolution {
            width: 9000,
            height: 480
        }
        .validate(8192)
        .is_err()
    );
}
