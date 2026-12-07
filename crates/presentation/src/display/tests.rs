use super::*;
use crate::test_support::{observe, scenarios};
use crate::{anti_aliasing::AntiAliasingSettings, config::Preferences, saves::title::TitleMenu};
use crate::{field_view::Controls, input::fixture};
use crate::{input::fixture::customize_menu, test_support::TestApp};
use DisplayMode::{Borderless, Fullscreen, Windowed};
use KeyCode::{F1, F2};
use bevy::camera::CameraProjection;
use bevy::input::ButtonState::{self, Pressed, Released};
use bevy::window::PrimaryMonitor;
use bevy::window::{VideoMode, WindowPosition};
use resonance_game::{field::tap as button, menu::customize::Customize};
const PANEL: &str = "menu::customize_state::panel";
const ROW: &str = "menu::customize_state::row";
const CHOICE: &str = "menu::customize_state::choice";
const HEIGHT_CHOICE: &str = "menu::customize_state::height";

const VGA: [u32; 2] = [640, 480];
const SVGA: [u32; 2] = [800, 600];
const HD: [u32; 2] = [1920, 1080];
const CUSTOM: [u32; 2] = [1279, 719];
const PRIMARY: [u32; 2] = [3024, 1964];
const SECONDARY: [u32; 2] = [2561, 1441];

fn ortho() -> Projection {
    Projection::Orthographic(OrthographicProjection::default_2d())
}
fn desktop(monitor: Entity) -> WindowMode {
    WindowMode::Fullscreen(
        MonitorSelection::Entity(monitor),
        VideoModeSelection::Current,
    )
}

use resonance_content::input::{PhysicalInput, StandardAction as Action};
use resonance_content::menu_data::{ANTI_ALIASING_OPTION, RESOLUTION_OPTION};
use resonance_content::menu_data::{CustomizeSettings, DISPLAY_MODE_OPTION, GraphicsBackend};
use resonance_events::input::Button::{Accept, Cancel};
use resonance_game::field::FieldInput;
use resonance_game::menu::{
    Menu,
    customize::{DISPLAY_CONFIRMATION_SECONDS, DisplayPreview},
};

/// An interactive session with a single primary window. All tests read back the
/// original image handle so accidentally replacing the target fails the tests.
struct DisplayHost {
    app: App,
    window: Entity,
    source: Handle<Image>,
}

impl DisplayHost {
    fn new() -> Self {
        let size = Resolution::default();
        let (mut app, window) = fixture::host(window(size));
        app.init_resource::<InteractiveDisplay>()
            .init_resource::<AntiAliasingSettings>()
            .init_resource::<Display>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<crate::materials::TitleOutput>>();
        install(&mut app);
        let targets = Targets::new(&mut app.edit_resource::<Assets<Image>>(), size, false);
        let source = targets.source.clone();
        app.insert_resource(targets)
            .insert_resource(TitleMenu(customize_menu(default())));
        app.update();
        Self {
            app,
            window,
            source,
        }
    }

    fn persisted(config: &std::path::Path) -> (Self, Entity) {
        let preferences = Preferences::load(config.to_owned()).unwrap();
        let menu = customize_menu(preferences.settings.clone());
        let (mut host, monitor) = shortcut_host();
        host.app
            .insert_resource(preferences)
            .insert_resource(TitleMenu(menu));
        (host, monitor)
    }

    fn exclusive(&self) -> VideoMode {
        match self.mode() {
            WindowMode::Fullscreen(_, VideoModeSelection::Specific(video)) => video,
            mode => panic!("expected an exclusive video mode, got {mode:?}"),
        }
    }

    fn attach_monitor(&mut self, screen: Monitor) -> Entity {
        let monitor = self.app.spawn_node(screen);
        self.on_monitor(monitor);
        monitor
    }

    fn monitors(&mut self, modes: &[[u32; 2]]) -> (Entity, Entity) {
        let first = self
            .app
            .spawn_node((monitor(PRIMARY, modes), PrimaryMonitor));
        let other = self.app.spawn_node(monitor(SECONDARY, &[]));
        (first, other)
    }
    fn resolve_monitor(&mut self, monitor: Entity) {
        self.on_monitor(monitor);
        self.app.update();
    }
    fn select_monitor(&mut self, monitor: Entity) -> &Customize {
        self.resolve_monitor(monitor);
        &self.title().customize
    }
    fn saved_size(&mut self, mode: DisplayMode, resolution: [u32; 2]) {
        let saved = self.saved_mut();
        saved.display_mode = mode;
        saved.resolution = resolution;
    }
    fn paused() -> Self {
        let mut host = Self::new();
        host.app
            .insert_resource(Time::<Virtual>::default())
            .edit_resource::<Time<Virtual>>()
            .pause();
        host
    }
    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.app.update();
        }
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
        self.app.component::<Window>(self.window)
    }

    fn title(&self) -> &Menu {
        &self.app.read_resource::<TitleMenu>().0
    }

    fn title_mut(&mut self) -> &mut Menu {
        &mut self.app.edit_resource::<TitleMenu>().into_inner().0
    }

    fn close_title(&mut self) -> Menu {
        self.app
            .world_mut()
            .remove_resource::<TitleMenu>()
            .unwrap()
            .0
    }

    fn saved(&self) -> &CustomizeSettings {
        &self.app.read_resource::<Preferences>().settings
    }

    fn saved_mut(&mut self) -> &mut CustomizeSettings {
        &mut self
            .app
            .edit_resource::<Preferences>()
            .into_inner()
            .settings
    }

    fn display(&self) -> &InteractiveDisplay {
        self.app.read_resource()
    }

    fn resolution(&self) -> Resolution {
        self.app.read_resource::<Display>().0
    }

    fn image_size(&self) -> UVec2 {
        self.app.asset(&self.source).size()
    }

    fn key(&mut self, code: KeyCode, state: ButtonState, repeat: bool) {
        fixture::key(&mut self.app, self.window, code, state, repeat);
    }

    fn f1(&mut self, states: &[ButtonState]) {
        for &state in states {
            self.key(F1, state, false);
        }
    }

    fn highlight(&mut self, [width, height]: [u32; 2]) {
        self.focus(RESOLUTION_OPTION as i32, width as i32);
        self.title_mut()
            .ui
            .set_instance(HEIGHT_CHOICE, height as i32);
    }

    fn focus(&mut self, panel: i32, choice: i32) {
        let ui = &mut self.title_mut().ui;
        ui.set_instance(PANEL, panel);
        ui.set_instance(CHOICE, choice);
    }

    fn aa(&self) -> AntiAliasing {
        self.app.read_resource::<AntiAliasingSettings>().0
    }

    fn remaining(&self) -> Option<u8> {
        self.title()
            .customize
            .display_preview
            .as_ref()
            .map(|p| p.remaining_secs)
    }

    fn commit(&mut self, settings: CustomizeSettings) {
        self.app
            .edit_resource::<Preferences>()
            .commit(settings)
            .unwrap();
    }

    fn menu_press(&mut self, input: FieldInput) {
        let title = self.title_mut();
        title.step(input);
        for _ in 0..40 {
            title.step(default());
        }
        self.app.update();
    }

    fn dismiss(&mut self) {
        self.close_title();
        self.app.update();
    }

    fn mode(&self) -> WindowMode {
        self.window().mode
    }

    fn draft(&mut self) -> &mut CustomizeSettings {
        &mut self.title_mut().customize.draft
    }

    fn change_display_mode(&mut self) {
        self.title_mut()
            .ui
            .set_instance(ROW, DISPLAY_MODE_OPTION as i32);
        self.menu_press(FieldInput {
            direction: [1., 0.],
            ..default()
        });
    }

    fn preview(&mut self, mode: DisplayMode, size: [u32; 2], revision: u64) {
        preview(self.title_mut(), mode, size, revision);
        self.app.update();
    }

    fn age_confirmation(&mut self, seconds: u64) {
        elapse_confirmation(&mut self.app, seconds);
        self.app.update();
    }
}

pub(super) fn preview(menu: &mut Menu, mode: DisplayMode, size: [u32; 2], revision: u64) {
    let state = &mut menu.customize;
    state.display_preview = Some(DisplayPreview {
        previous: state.display_state(),
        remaining_secs: DISPLAY_CONFIRMATION_SECONDS,
        revision,
    });
    state.draft.display_mode = mode;
    state.draft.resolution = size;
}

pub(super) fn elapse_confirmation(app: &mut App, seconds: u64) {
    let mut display = app.edit_resource::<InteractiveDisplay>();
    display.confirmation.as_mut().unwrap().2 =
        std::time::Instant::now() - std::time::Duration::from_secs(seconds);
}

fn borderless(output: Entity) -> WindowMode {
    WindowMode::BorderlessFullscreen(MonitorSelection::Entity(output))
}

fn video(size: [u32; 2], rate: u32) -> VideoMode {
    VideoMode {
        physical_size: UVec2::from_array(size),
        bit_depth: 24,
        refresh_rate_millihertz: rate,
    }
}

fn shortcut_host() -> (DisplayHost, Entity) {
    let mut host = DisplayHost::new();
    let monitor = host.attach_monitor(monitor(HD, &[VGA, SVGA]));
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
    assert!(host.app.read_resource::<Observed>().0.is_empty());
    host.draft().resolution = [800, 600];

    host.f1(&[Pressed]);

    assert_eq!(
        host.app.read_resource::<Observed>().0,
        vec![(borderless(monitor), Resolution::from([800, 600]),); 2]
    );
}

scenarios! {
    fullscreen_follows_its_binding_and_stays_idle_during_controls_capture((host, monitor) = shortcut_host()) {
        {
            let fullscreen = borderless(*monitor);
            host.draft().keymap.assign(Action::Fullscreen, PhysicalInput::Key("F2".into()));
            host.f1(&[Pressed]);
        } => [host.mode() => WindowMode::Windowed];
        {
            host.f1(&[Released]);
            host.key(F2, Pressed, false);
        } => [host.mode() => fullscreen];
        {
            host.key(F2, Released, false);
            let title = host.title_mut();
            title.ui.set_instance(PANEL, 6);
            title.ui.set_instance(ROW, 6);
            title.prime_page().unwrap();
        } => [title.default_keymap()];
        { host.key(F2, Pressed, false); } => [host.mode() => fullscreen];
        {
            host.key(F2, Released, false);
            let title = host.title_mut();
            title.ui.set_instance(PANEL, 0);
            title.step(default());
        } => [!title.default_keymap()];
        {
            title.customize.draft.keymap.clear(Action::Fullscreen).unwrap();
            host.key(F2, Pressed, false);
        } => [host.mode() => fullscreen];
    }
}

scenarios! {
    kept_display_choice_replaces_the_shortcut_and_persists_on_exit(root = tempfile::tempdir()?) {
        {
            let path = root.path().join("config.toml");
            let (mut host, monitor) = DisplayHost::persisted(&path);
            let mut expected = host.saved().clone();
            let fullscreen = |host: &DisplayHost| matches!(host.mode(),
                WindowMode::Fullscreen(MonitorSelection::Entity(output), _) if output == monitor);
            host.f1(&[Pressed, Released]);
            host.change_display_mode();
            host.menu_press(button(Accept));
            expected.display_mode = Fullscreen;
            let title = host.title();
        } => [
            title.customize.display_preview.is_none(), title.ui.get(PANEL, 0) => 0,
            title.customize.draft => expected, title.customize.display_mode_override => None,
            fullscreen(&host),
        ];
        {
            host.menu_press(button(Cancel));
            let title = host.close_title();
        } => [title.closed];
        {
            host.commit(title.customize.draft);
            host.app.update();
        } => [
            Preferences::load(path)?.settings => expected,
            host.display().shortcut_mode => None, fullscreen(&host),
        ];
    }

    remapped_f1_config_load_preserves_keyboard_confirm_without_toggling_fullscreen(root = tempfile::tempdir()?) {
        {
            let path = root.path().join("config.toml");
            let mut expected = CustomizeSettings::default();
            expected.keymap.assign(Action::Confirm, PhysicalInput::Key("F1".into()));
            expected.keymap.assign(Action::Skit, PhysicalInput::Key("KeyJ".into()));
            expected.keymap.clear(Action::Fullscreen).unwrap();
            std::fs::write(&path, toml::to_string_pretty(&expected)?)?;
            let (mut host, _) = DisplayHost::persisted(&path);
        } => [host.saved() => &expected, host.saved().keymap.get(Action::Fullscreen).is_empty()];
        {
            host.app.init_resource::<Controls>().add_systems(PreUpdate, crate::field_view::gather_controls);
            host.title_mut().ui.set_instance(ROW, 6);
            host.f1(&[Pressed]);
            let input = host.app.edit_resource::<Controls>().consume();
            host.title_mut().step(input);
        } => [host.title().default_keymap(), host.mode() => WindowMode::Windowed];
        { host.commit(expected.clone()); } => [Preferences::load(path)?.settings => expected];
    }
}

scenarios! {
    f1_toggles_once_per_physical_press_and_preserves_display_preferences(
        (host, monitor) = shortcut_host(); selected in DisplayMode::ALL
    ) {
        {
            host.close_title();
            let settings = CustomizeSettings { display_mode: selected, resolution: SVGA, ..default() };
            *host.saved_mut() = settings.clone();
            let position = WindowPosition::At(IVec2::new(37, 51));
            host.app.edit_component::<Window>(host.window).position = position;
            host.app.update();
            let initial = host.mode();
            let toggled = if selected == Windowed { borderless(*monitor) } else { WindowMode::Windowed };
            host.f1(&[Pressed]);
        } => [host.mode() => toggled];
        {
            host.frames(4);
            // Repeated OS events and duplicate down events are not new presses.
            for repeat in [true, false, true] {
                host.key(F1, Pressed, repeat);
                assert_eq!(host.mode(), toggled);
            }
            host.f1(&[Released]);
        } => [host.mode() => toggled];
        // Ignore repeats even after cached state has been released.
        { host.key(F1, Pressed, true); } => [host.mode() => toggled];
        { host.f1(&[Released, Pressed]); } => [
            host.mode() => initial, host.window().position => position,
            host.window().resolution.physical_size() => UVec2::from_array(SVGA),
            host.app.component::<OnMonitor>(host.window).0 => *monitor, host.saved() => &settings,
        ];
    }

    f1_waits_for_the_window_monitor_and_can_cancel_a_pending_request((host, monitor) = shortcut_host()) {
        {
            host.close_title();
            host.detach_monitor();
            host.f1(&[Pressed]);
            host.frames(3);
        } => [host.mode() => WindowMode::Windowed];
        { host.resolve_monitor(*monitor); } => [host.mode() => borderless(*monitor)];
        {
            host.f1(&[Released, Pressed]);
            host.detach_monitor();
            host.f1(&[Released, Pressed, Released, Pressed]);
            host.resolve_monitor(*monitor);
        } => [host.mode() => WindowMode::Windowed];
    }

    f1_restores_exclusive_fullscreen_when_the_render_size_has_no_video_mode((host, monitor) = shortcut_host()) {
        {
            host.close_title();
            host.saved_size(Fullscreen, CUSTOM);
            host.app.update();
        } => [host.mode() => desktop(*monitor)];
        {
            let source = host.app.read_resource::<Targets>().source.clone();
            host.f1(&[Pressed]);
        } => [
            host.mode() => WindowMode::Windowed,
            host.window().resolution.physical_size() => UVec2::from_array(CUSTOM),
        ];
        { host.f1(&[Released, Pressed]); } => [
            host.mode() => desktop(*monitor), host.app.read_resource::<Targets>().source => source,
            host.resolution() => Resolution::from(CUSTOM),
        ];
    }

    resolution_previews_keep_the_f1_override_without_adopting_it_into_saved_settings((host, monitor) = shortcut_host()) {
        {
            let expected = borderless(*monitor);
            host.f1(&[Pressed]);
            host.preview(Windowed, SVGA, 1);
        } => [host.mode() => expected, host.resolution().width => 800];
        {
            host.age_confirmation(15);
            let customize = &host.title().customize;
        } => [
            customize.display_mode() => Borderless, customize.draft.display_mode => Windowed,
            customize.draft.resolution => VGA, host.mode() => expected,
        ];
        { host.dismiss(); } => [host.mode() => expected, host.saved().display_mode => Windowed];
    }

    f1_exits_unconfirmed_fullscreen_and_restores_the_confirmed_resolution((host, _) = shortcut_host()) {
        { host.preview(Fullscreen, SVGA, 1); } => [host.resolution().width => 800];
        {
            host.f1(&[Pressed]);
            let customize = &host.title().customize;
        } => [
            customize.display_preview.is_none(), customize.display_mode() => Windowed,
            customize.draft.resolution => VGA, host.mode() => WindowMode::Windowed,
            host.resolution() => Resolution::default(), host.display().confirmation.is_none(),
        ];
        // Leaving the menu keeps the session choice and preserves preferences.
        { host.dismiss(); } => [host.mode() => WindowMode::Windowed];
        { host.f1(&[Released, Pressed]); } => [
            matches!(host.mode(), WindowMode::Fullscreen(..)), host.saved().display_mode => Windowed,
        ];
    }

    f1_remembers_the_visible_fullscreen_variant_after_cancelling_a_preview(
        (host, _) = shortcut_host(); (baseline, pending) in [(Fullscreen, Borderless), (Borderless, Fullscreen)]
    ) {
        {
            host.saved_mut().display_mode = baseline;
            host.draft().display_mode = baseline;
            host.app.update();
            host.preview(pending, SVGA, 1);
            host.f1(&[Pressed]);
        } => [host.mode() => WindowMode::Windowed, host.resolution() => Resolution::default()];
        {
            host.frames(3);
            host.f1(&[Released, Pressed]);
            let customize = &host.title().customize;
        } => [
            customize.display_mode() => pending, customize.draft.display_mode => baseline,
            host.display().applied => Some((pending, VGA)),
        ];
    }

    vsync_previews_reverts_and_applies_saved_settings(host = DisplayHost::new()) {
        {} => [host.window().present_mode => PresentMode::AutoNoVsync];
        {
            host.draft().vsync = true;
            host.app.update();
        } => [host.window().present_mode => PresentMode::Fifo, !host.saved().vsync];
        {
            host.title_mut().closed = true;
            host.app.update();
        } => [host.window().present_mode => PresentMode::AutoNoVsync];
        {
            host.saved_mut().vsync = true;
            host.app.update();
        } => [host.window().present_mode => PresentMode::Fifo];
    }
}

pub(super) fn monitor(size: [u32; 2], video_sizes: &[[u32; 2]]) -> Monitor {
    Monitor {
        name: None,
        physical_width: size[0],
        physical_height: size[1],
        physical_position: IVec2::ZERO,
        refresh_rate_millihertz: Some(60000),
        scale_factor: 2.,
        video_modes: video_sizes.iter().map(|size| video(*size, 60000)).collect(),
    }
}

scenarios! {
    monitor_sizes_include_physical_native_and_modes_within_gpu_limits(customize = Customize::default()) {
        {
            let screen = monitor(PRIMARY, &[PRIMARY, PRIMARY, [1512, 982], [9000, 4000], [0, 600]]);
            let (choices, native) = monitor_resolutions(Some(&screen), CUSTOM, 4096);
            customize.set_resolution_choices(choices, native);
            let choices = customize.resolution_choices();
        } => [
            customize.native_resolution() => Some(PRIMARY),
            choices.contains(&PRIMARY), choices.contains(&[1512, 982]),
            choices.contains(&HD), choices.contains(&CUSTOM),
            choices.windows(2).all(|pair| pair[0] < pair[1]),
            choices.iter().flatten().all(|value| (1..=4096).contains(value)),
        ];
        {
            let (choices, native) = monitor_resolutions(Some(&screen), PRIMARY, 2048);
            customize.set_resolution_choices(choices, native);
        } => [customize.native_resolution() => None, !customize.resolution_choices().contains(&PRIMARY)];
    }

    resolution_choices_follow_the_current_monitor_without_changing_the_draft(host = DisplayHost::new()) {
        {
            let (primary, other) = host.monitors(&[PRIMARY, [1512, 982]]);
            let customize = host.select_monitor(primary);
        } => [
            customize.native_resolution() => Some(PRIMARY),
            customize.resolution_choices().contains(&[1512, 982]),
        ];
        { let customize = host.select_monitor(other); } => [
            customize.native_resolution() => Some(SECONDARY), customize.draft.resolution => VGA,
            !customize.resolution_choices().contains(&PRIMARY), host.resolution() => Resolution::default(),
        ];
        // Odd-sized fullscreen selects its exact advertised mode and still rolls back.
        {
            host.on_monitor(primary);
            host.preview(Fullscreen, PRIMARY, 1);
        } => [host.resolution() => Resolution::from(PRIMARY), host.exclusive().physical_size.to_array() => PRIMARY];
        { host.age_confirmation(15); } => [host.resolution() => Resolution::default()];
    }

    dropdown_highlights_do_not_apply_resolution_or_antialiasing(host = DisplayHost::new()) {
        {
            host.highlight(HD);
            host.app.update();
        } => [host.resolution() => Resolution::default(), host.display().confirmation.is_none()];
        {
            host.focus(ANTI_ALIASING_OPTION as i32, AntiAliasing::SmaaLow as i32);
            host.app.update();
        } => [host.aa() => AntiAliasing::Msaa4];
        // Confirm accepts the choice into the draft. Browsing only changes focus.
        { host.title_mut().step(button(Accept)); } => [host.title().ui.get(PANEL, 0) => 0];
        { host.app.update(); } => [host.aa() => AntiAliasing::SmaaLow, host.saved().anti_aliasing => AntiAliasing::Msaa4];
        { host.dismiss(); } => [host.aa() => AntiAliasing::Msaa4];
    }

    fullscreen_startup_waits_for_a_resolved_window_monitor(host = DisplayHost::new(); selected in [Fullscreen, Borderless]) {
        {
            host.close_title();
            host.saved_size(selected, HD);
            // Winit must wait for the output assignment on Wayland.
            for _ in 0..3 {
                host.app.update();
                observe!(host.mode() => WindowMode::Windowed, host.display().applied != Some((selected, HD)));
            }
            // A relationship alone is insufficient until its Monitor exists.
            let output = host.app.spawn_node(());
            host.resolve_monitor(output);
        } => [host.mode() => WindowMode::Windowed];
        {
            host.app.world_mut().entity_mut(output).insert(monitor(HD, &[HD]));
            host.app.update();
            let expected = match selected {
                Fullscreen => WindowMode::Fullscreen(MonitorSelection::Entity(output), VideoModeSelection::Specific(video(HD, 60000))),
                Borderless => borderless(output),
                Windowed => unreachable!(),
            };
        } => [host.mode() => expected, host.resolution() => Resolution::from(HD)];
    }
}

#[test]
fn custom_resolution_stays_selected_when_monitor_choices_refresh() {
    let mut host = DisplayHost::new();
    host.saved_mut().resolution = CUSTOM;
    host.draft().resolution = CUSTOM;
    host.highlight(CUSTOM);
    let check = |host: &mut DisplayHost| {
        host.app.update();
        let menu = host.title();
        let ui = |key| menu.ui.get(key, 0);
        let selected = menu
            .customize
            .graphics_index(ui(PANEL) as usize, ui(CHOICE), ui(HEIGHT_CHOICE))
            .unwrap();
        let choices = menu.customize.resolution_choices();
        observe! {
            choices[selected] => CUSTOM,
            choices.iter().filter(|size| **size == CUSTOM).count() => 1,
            host.display().confirmation.is_none(), host.resolution() => Resolution::from(CUSTOM),
        }
    };
    check(&mut host);
    host.attach_monitor(monitor(HD, &[HD]));
    check(&mut host);
    host.detach_monitor();
    check(&mut host);
}

#[test]
fn unknown_window_monitor_uses_presets_without_guessing_a_native_size() {
    let mut host = DisplayHost::new();
    let (primary, other) = host.monitors(&[[1512, 982]]);
    let check = |host: &mut DisplayHost| {
        host.app.update();
        let state = &host.title().customize;
        observe! {
            state.native_resolution() => None, state.draft.resolution => VGA,
            state.resolution_choices() => &resonance_content::menu_data::DISPLAY_RESOLUTIONS,
        }
    };
    check(&mut host);
    // An arbitrary monitor is no safer a guess than the primary monitor.
    host.app
        .world_mut()
        .entity_mut(primary)
        .remove::<PrimaryMonitor>();
    check(&mut host);
    let unavailable = host.app.spawn_node(());
    host.on_monitor(unavailable);
    check(&mut host);
    assert_eq!(
        host.select_monitor(other).native_resolution(),
        Some(SECONDARY)
    );
    host.detach_monitor();
    check(&mut host);
}

#[test]
fn wayland_fullscreen_uses_the_known_monitor_without_an_exclusive_mode_request() {
    let output = Entity::PLACEHOLDER;
    let monitor = monitor(PRIMARY, &[HD]);
    let selected = Some((output, &monitor));
    observe! {
        mode(Fullscreen, HD, None, true) => None,
        mode(Fullscreen, HD, selected, true) => Some(borderless(output)),
        matches!(mode(Fullscreen, HD, selected, false),
            Some(WindowMode::Fullscreen(MonitorSelection::Entity(entity), VideoModeSelection::Specific(video)))
            if entity == output && video.physical_size.to_array() == HD),
    }
}

#[test]
fn fullscreen_startup_keeps_polling_for_a_late_monitor_assignment() {
    let mut host = DisplayHost::new();
    host.close_title();
    host.saved_mut().display_mode = Fullscreen;
    let output = host.app.spawn_node(monitor(HD, &[]));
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
    host.frames(4);

    assert_eq!(host.mode(), desktop(output));
}

scenarios! {
    resolution_timeout_preserves_the_pending_backend_selection(host = DisplayHost::paused()) {
        {
            host.draft().graphics_backend = GraphicsBackend::Vulkan;
            host.preview(Windowed, SVGA, 1);
        } => [
            host.title().customize.draft.graphics_backend => GraphicsBackend::Vulkan,
            host.saved().graphics_backend => GraphicsBackend::Automatic,
        ];
        {
            host.age_confirmation(15);
            let state = &host.title().customize;
        } => [
            state.display_preview.is_none(), state.draft.graphics_backend => GraphicsBackend::Vulkan,
            host.resolution() => Resolution::default(),
        ];
    }

    resolution_preview_resizes_immediately_and_times_out_without_saving(host = DisplayHost::paused()) {
        { host.preview(Windowed, SVGA, 1); } => [
            host.resolution() => Resolution::from(SVGA), host.image_size() => UVec2::new(800, 560),
            host.saved().resolution => VGA,
        ];
        { host.age_confirmation(14); } => [host.remaining() => Some(1)];
        { host.age_confirmation(15); } => [
            host.resolution() => Resolution::default(), host.image_size() => UVec2::new(640, 448),
            host.title().customize.display_preview => None, host.saved().resolution => VGA,
        ];
    }

    another_preview_reverts_to_the_last_kept_settings_and_abandoned_menus_recover(host = DisplayHost::new()) {
        {
            host.preview(Windowed, SVGA, 1);
            host.title_mut().customize.display_preview = None;
            host.app.update();
        } => [host.display().confirmation.is_none()];
        { host.preview(Fullscreen, [1024, 768], 2); } => [host.remaining() => Some(15)];
        {
            host.age_confirmation(15);
            let state = &host.title().customize;
        } => [
            state.draft.resolution => SVGA, state.draft.display_mode => Windowed,
            host.resolution() => Resolution::from(SVGA),
        ];
        { host.dismiss(); } => [host.resolution() => Resolution::default()];

        // Discarding an unconfirmed mode must preserve the existing shortcut.
        {
            let (mut host, monitor) = shortcut_host();
            host.app.insert_resource(TitleMenu(customize_menu(default())));
            host.f1(&[Pressed]);
            host.change_display_mode();
        } => [matches!(host.mode(), WindowMode::Fullscreen(..))];
        { host.dismiss(); } => [host.mode() => borderless(monitor)];
    }

    invalid_display_preview_is_rejected_before_resizing(host = DisplayHost::new()) {
        {
            host.preview(Windowed, [8193, 480], 1);
            let menu = host.title();
        } => [
            menu.customize.draft.resolution => VGA, menu.notice.is_some(),
            host.resolution() => Resolution::default(),
        ];
    }
}

#[test]
fn committed_display_settings_resize_targets_and_switch_window_modes() {
    let mut host = DisplayHost::new();
    host.close_title();
    let mut screen = monitor(HD, &[HD]);
    screen.scale_factor = 1.;
    screen.video_modes.push(video(HD, 144000));
    let monitor = host.attach_monitor(screen);
    let camera = host
        .app
        .spawn_node((RenderTarget::Image(host.source.clone().into()), ortho()));
    let quad = host.app.spawn_node((OutputQuad, Transform::default()));
    host.app.update();
    for selected in [Borderless, Fullscreen, Windowed] {
        host.saved_size(selected, HD);
        host.app.update();
        let window = host.window();
        match selected {
            Borderless => assert_eq!(window.mode, borderless(monitor)),
            Fullscreen => assert_eq!(host.exclusive().refresh_rate_millihertz, 144000),
            Windowed => assert_eq!(window.mode, WindowMode::Windowed),
        }
        assert_eq!(window.resolution.physical_size(), UVec2::new(1920, 1080));
        assert_eq!(window.resize_constraints.max_width, 1920.);
        assert_eq!(host.image_size(), UVec2::new(1920, 1008));
        let Projection::Orthographic(projection) = host.app.component::<Projection>(camera) else {
            panic!()
        };
        assert!(
            matches!(projection.scaling_mode, ScalingMode::Fixed { width, height }
            if (width - 480. * 1920. / 1080.).abs() < 0.001 && height == 480.)
        );
        assert!((host.app.component::<Transform>(quad).scale.x - 4. / 3.).abs() < 0.00001);
    }
    // A monitor-dependent request stays pending while its monitor is unknown.
    host.detach_monitor();
    host.saved_mut().display_mode = Fullscreen;
    host.app.update();
    assert_eq!(host.mode(), WindowMode::Windowed);
    host.resolve_monitor(monitor);
    assert_eq!(host.exclusive().refresh_rate_millihertz, 144000);
    // An unsupported exclusive mode retains the desktop mode but still renders
    // at the selected size. Returning to windowed restores its requested size.
    host.saved_mut().resolution = [1280, 960];
    host.saved_mut().display_mode = Fullscreen;
    host.app.update();
    assert_eq!(host.mode(), desktop(monitor));
    host.saved_mut().display_mode = Windowed;
    host.app.update();
    observe!(
        host.window().resolution.physical_size() => UVec2::new(1280, 960),
        host.image_size() => UVec2::new(1280, 896),
    );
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
        let perspective = |projection| {
            Projection::custom(crate::camera::SceneProjection(
                projection,
                crate::camera::Framing::Scene,
            ))
        };
        let scene = app.spawn_node((crate::FieldCamera, target.clone(), perspective(default())));
        let projection = perspective(PerspectiveProjection {
            aspect_ratio: 10. / 7.,
            ..default()
        });
        let preview_clip = projection.get_clip_from_view();
        let preview = app.spawn_node((target.clone(), projection));
        let ui = app.spawn_node((target, ortho()));
        let present = app.spawn_node((OutputCamera, RenderTarget::default(), ortho()));
        let quad = app.spawn_node((OutputQuad, Transform::default()));
        app.update();
        let projection = |entity| app.component::<Projection>(entity);
        assert_eq!(
            projection(preview).get_clip_from_view(),
            preview_clip,
            "display initialization changed the preview's authored framing"
        );
        let scene_clip = projection(scene).get_clip_from_view();
        assert!((scene_clip.y_axis.y / scene_clip.x_axis.x - size.aspect()).abs() < 0.00001);
        let bounds = size.ui_size();
        assert_eq!(
            app.component::<Transform>(quad).scale,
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
        let title = app.component::<Projection>(scene).get_clip_from_view();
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
    observe!(
        Resolution::default().scene_height() => 448,
        "1920x1080".parse::<Resolution>().unwrap().scene_height() => 1008,
    );
    for invalid in ["0x480", "640x0", "1920", "-1x480", "1x2x3"] {
        assert!(invalid.parse::<Resolution>().is_err());
    }
    assert!(Resolution::from([9000, 480]).validate(8192).is_err());
}
