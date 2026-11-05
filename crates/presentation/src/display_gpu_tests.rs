//! Exercise live resizing and recovery through a real field menu and GPU.
use super::*;
use crate::test_support::gpu;
use resonance_content::{diagnostics::Diagnostics, library::Library, prepared::Files};
use resonance_events::input::Button;
use resonance_game::{
    field::FieldInput,
    menu::{Menu, customize::DisplayPreview},
};

#[test]
#[ignore = "requires cooked assets and native 2x MSAA; checks live resolution preview, popup, Keep and timeout"]
fn live_resolution_preview_recovers_in_an_open_field_menu() -> Result<()> {
    let root = crate::test_support::installed_assets()?;
    let library = Library::open(&root, &[])?;
    let mut snapshot = library.snapshot();
    resonance_content::preparation::scripts(&mut snapshot, &|| false)?;
    let diagnostics = Diagnostics::new(true);
    resonance_content::preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
    let files = Files::from_snapshot(snapshot, || false, diagnostics)?;
    let mut checkpoint = crate::test_support::field_checkpoint(&files)?;
    let data = resonance_content::options::load(&files)?;
    let work = tempfile::tempdir()?;
    let save = work.path().join("checkpoint.json");
    crate::saves::prepare_checkpoint_fixture(&library, checkpoint.clone(), &save)?;
    // Desktop settings are deliberately omitted from game saves. Load a real
    // temporary user configuration so session activation mirrors interactive play.
    let config = work.path().join("config.toml");
    let initial = CustomizeSettings {
        anti_aliasing: AntiAliasing::SmaaS2x,
        ..default()
    };
    std::fs::write(&config, toml::to_string_pretty(&initial)?)?;
    let output = std::env::var_os("RESONANCE_DISPLAY_CAPTURE_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| work.path().join("captures"));
    std::fs::create_dir_all(&output)?;
    let mut options = crate::test_support::run_options(root);
    options.capture = Some(output.join("unused.png"));
    options.saves.directory = Some(work.path().join("slots"));
    options.saves.load = Some(save);
    let (mut app, _) = crate::build_app_with_display(options, Resolution::default())?;
    app.insert_resource(InteractiveDisplay::default());
    // A logical window exercises the production display system without changing
    // the user's desktop. Actual cameras continue rendering to offscreen targets.
    let native = [3024, 1964];
    let monitor = app
        .world_mut()
        .spawn(Monitor {
            name: Some("Native resolution regression".into()),
            physical_width: native[0],
            physical_height: native[1],
            physical_position: IVec2::ZERO,
            refresh_rate_millihertz: Some(60000),
            scale_factor: 2.,
            video_modes: vec![bevy::window::VideoMode {
                physical_size: UVec2::from_array(native),
                bit_depth: 24,
                refresh_rate_millihertz: 60000,
            }],
        })
        .id();
    app.world_mut().spawn((
        window(Resolution::default()),
        PrimaryWindow,
        OnMonitor(monitor),
    ));
    app.insert_resource(crate::config::Preferences::load(config.clone())?);
    gpu::warm_field(&mut app, 0)?;
    anyhow::ensure!(
        app.world()
            .resource::<crate::anti_aliasing::AntiAliasingCapabilities>()
            .supports(AntiAliasing::SmaaS2x),
        "native S2x is required"
    );
    assert_eq!(
        app.world()
            .resource::<crate::anti_aliasing::AntiAliasingSettings>()
            .0,
        AntiAliasing::SmaaS2x,
    );
    let preferences = app
        .world()
        .resource::<crate::config::Preferences>()
        .settings
        .clone();
    checkpoint.progress.party.settings.preferences = preferences.clone();
    let mut menu = Menu::title_customize(preferences.clone(), data.document)?;
    menu.checkpoint = Some(resonance_game::Checkpoint::Field(checkpoint));
    let row = resonance_content::menu_data::RESOLUTION_OPTION as i32;
    menu.ui.set_instance("menu::customize_state::fade", 0);
    menu.ui.set_instance("menu::customize_state::row", row);
    menu.ui
        .set_instance("menu::customize_state::first", row - 8);
    menu.install_scripts(std::sync::Arc::new(
        resonance_game::menu::script::Catalog::prepare(&files)?,
    ))?;
    menu.prime_page()?;
    assert_eq!(menu.script_key().unwrap().as_str(), "menus/customize");
    assert!(menu.script_frame().unwrap().themed());
    app.world_mut()
        .resource_mut::<crate::new_game::Session>()
        .field_mut()
        .menu = Some(menu);
    // Let the restored scene's loading fade finish before the first capture.
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        resonance_game::clock::UPDATE_STEP,
    ));
    settle(&mut app)?;
    assert!(
        !app.world()
            .contains_resource::<crate::new_game::scene_fade::Fade>()
    );
    {
        let mut session = app.world_mut().resource_mut::<crate::new_game::Session>();
        let menu = session.menu_mut().unwrap();
        menu.step(button(Button::Accept));
        menu.step(default());
        menu.step(FieldInput {
            direction: [0., 1.],
            ..default()
        });
    }
    settle(&mut app)?;
    assert_resolution(&app, [640, 480]);
    assert!(
        app.world()
            .resource::<InteractiveDisplay>()
            .confirmation
            .is_none()
    );
    gpu::capture_held(&mut app, output.join("resolution-dropdown.png"))?;
    app.world_mut()
        .resource_mut::<crate::new_game::Session>()
        .menu_mut()
        .unwrap()
        .step(button(Button::Cancel));
    change_resolution(&mut app);
    settle(&mut app)?;
    assert_resolution(&app, [800, 600]);
    assert_eq!(
        app.world()
            .resource::<crate::config::Preferences>()
            .settings
            .resolution,
        [640, 480]
    );
    assert_eq!(
        crate::config::Preferences::load(config)?
            .settings
            .resolution,
        [640, 480]
    );
    gpu::capture_held(&mut app, output.join("resolution-preview.png"))?;
    elapse_confirmation(&mut app, 14);
    app.update();
    assert!(matches!(
        app.world()
            .resource::<crate::new_game::Session>()
            .menu()
            .unwrap()
            .customize
            .display_preview,
        Some(DisplayPreview {
            remaining_secs: 1,
            ..
        })
    ));
    elapse_confirmation(&mut app, 15);
    settle(&mut app)?;
    assert_resolution(&app, [640, 480]);
    assert_eq!(
        app.world()
            .resource::<crate::new_game::Session>()
            .menu()
            .unwrap()
            .customize
            .display_preview,
        None
    );
    gpu::capture_held(&mut app, output.join("resolution-reverted.png"))?;
    change_resolution(&mut app);
    settle(&mut app)?;
    app.world_mut()
        .resource_mut::<crate::new_game::Session>()
        .menu_mut()
        .unwrap()
        .step(button(Button::Accept));
    settle(&mut app)?;
    assert_resolution(&app, [800, 600]);
    assert!(
        app.world()
            .resource::<InteractiveDisplay>()
            .confirmation
            .is_none()
    );
    gpu::capture_held(&mut app, output.join("resolution-kept.png"))?;
    {
        let mut session = app.world_mut().resource_mut::<crate::new_game::Session>();
        let state = &mut session.menu_mut().unwrap().customize;
        assert_eq!(state.native_resolution(), Some(native));
        assert!(state.resolution_choices().contains(&native));
        state.display_preview = Some(DisplayPreview {
            previous: state.display_state(),
            remaining_secs: resonance_game::menu::customize::DISPLAY_CONFIRMATION_SECONDS,
            revision: 3,
        });
        state.draft.display_mode = DisplayMode::Fullscreen;
        state.draft.resolution = native;
    }
    settle(&mut app)?;
    assert_resolution(&app, native);
    gpu::capture_held(&mut app, output.join("resolution-native.png"))?;
    elapse_confirmation(&mut app, 15);
    settle(&mut app)?;
    assert_resolution(&app, [800, 600]);
    Ok(())
}

fn elapse_confirmation(app: &mut App, seconds: u64) {
    app.world_mut()
        .resource_mut::<InteractiveDisplay>()
        .confirmation
        .as_mut()
        .unwrap()
        .2 = std::time::Instant::now() - std::time::Duration::from_secs(seconds);
}

fn button(button: Button) -> FieldInput {
    FieldInput {
        pressed_buttons: [button].into(),
        ..default()
    }
}

fn change_resolution(app: &mut App) {
    let mut session = app.world_mut().resource_mut::<crate::new_game::Session>();
    let menu = session.menu_mut().unwrap();
    menu.step(default());
    for input in [
        button(Button::Accept),
        FieldInput {
            direction: [0., -1.],
            ..default()
        },
        button(Button::Accept),
    ] {
        menu.step(input);
        menu.step(default());
    }
    assert!(menu.customize.display_preview.is_some());
}
fn settle(app: &mut App) -> Result<()> {
    gpu::advance(app, 40, 0)
}
fn assert_resolution(app: &App, resolution: [u32; 2]) {
    let display = app.world().resource::<Display>().0;
    assert_eq!([display.width, display.height], resolution);
    let target = &app.world().resource::<Targets>().source;
    let size = app
        .world()
        .resource::<Assets<Image>>()
        .get(target)
        .unwrap()
        .size();
    assert_eq!(size, UVec2::new(display.width, display.scene_height()));
}
