//! Exercise live resizing and recovery through a real field menu and GPU.
use super::tests::{elapse_confirmation, preview};
use super::*;
use crate::test_support::TestApp;
use crate::test_support::gpu;
use crate::{
    anti_aliasing::{AntiAliasingCapabilities, AntiAliasingSettings},
    config::Preferences,
    new_game::Session,
};

use resonance_events::input::Button;
use resonance_game::{
    field::{FieldInput, tap as button},
    menu::{Menu, customize::DisplayPreview},
};

#[test]
#[ignore = "requires cooked assets and native 2x MSAA; checks live resolution preview, popup, Keep and timeout"]
fn live_resolution_preview_recovers_in_an_open_field_menu() -> Result<()> {
    let install = crate::test_support::Install::new()?;
    let (files, _) = crate::test_support::capture(&install.base, |snapshot, diagnostics| {
        resonance_content::preparation::scripts(snapshot, &|| false)?;
        resonance_content::preparation::gameplay(snapshot, diagnostics, &|| false)
    })?;
    let mut checkpoint = crate::test_support::field_checkpoint(&files)?;
    let data = resonance_content::options::load(&files)?;

    // Desktop settings are deliberately omitted from game saves. Load a real
    // temporary user configuration so session activation mirrors interactive play.
    let config = install.path("config.toml");
    let initial = CustomizeSettings {
        anti_aliasing: AntiAliasing::SmaaS2x,
        ..default()
    };
    std::fs::write(&config, toml::to_string_pretty(&initial)?)?;
    let output = std::env::var_os("RESONANCE_DISPLAY_CAPTURE_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| install.path("captures"));
    std::fs::create_dir_all(&output)?;
    let options = install.checkpoint_options(checkpoint.clone(), output.join("unused.png"))?;
    let (mut app, _) = crate::build_app_with_display(options, Resolution::default())?;
    app.insert_resource(InteractiveDisplay::default());
    // A logical window exercises the production display system without changing
    // the user's desktop. Actual cameras continue rendering to offscreen targets.
    let native = [3024, 1964];
    let mut screen = tests::monitor(native, &[native]);
    screen.name = Some("Native resolution regression".into());
    let monitor = app.spawn_node(screen);
    app.world_mut().spawn((
        window(Resolution::default()),
        PrimaryWindow,
        OnMonitor(monitor),
    ));
    app.insert_resource(Preferences::load(config.clone())?);
    gpu::warm_field(&mut app, 0)?;
    anyhow::ensure!(
        app.read_resource::<AntiAliasingCapabilities>()
            .supports(AntiAliasing::SmaaS2x),
        "native S2x is required"
    );
    assert_eq!(
        app.read_resource::<AntiAliasingSettings>().0,
        AntiAliasing::SmaaS2x,
    );
    let preferences = app.read_resource::<Preferences>().settings.clone();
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
    app.edit_resource::<Session>().field_mut().menu = Some(menu);
    // Let the restored scene's loading fade finish before the first capture.
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        resonance_game::clock::UPDATE_STEP,
    ));
    settle(&mut app)?;
    assert!(
        !app.world()
            .contains_resource::<crate::new_game::scene_fade::Fade>()
    );
    let settle_at = |app: &mut App, size| -> Result<()> {
        settle(app)?;
        assert_resolution(app, size);
        Ok(())
    };
    let confirmed = |app: &App| {
        app.read_resource::<InteractiveDisplay>()
            .confirmation
            .is_none()
    };
    let capture = |app: &mut App, stage: &str| {
        gpu::capture_held(app, output.join(format!("resolution-{stage}.png")))
    };
    let menu = live_menu(&mut app);
    menu.step(button(Button::Accept));
    menu.step(default());
    menu.step(FieldInput {
        direction: [0., 1.],
        ..default()
    });
    settle_at(&mut app, [640, 480])?;
    assert!(confirmed(&app));
    capture(&mut app, "dropdown")?;
    live_menu(&mut app).step(button(Button::Cancel));
    change_resolution(&mut app);
    settle_at(&mut app, [800, 600])?;
    let saved = app.read_resource::<Preferences>();
    assert_eq!(saved.settings.resolution, [640, 480]);
    assert_eq!(Preferences::load(config)?.settings.resolution, [640, 480]);
    capture(&mut app, "preview")?;
    elapse_confirmation(&mut app, 14);
    app.update();
    let menu = app.read_resource::<Session>().menu().unwrap();
    assert!(matches!(
        menu.customize.display_preview,
        Some(DisplayPreview {
            remaining_secs: 1,
            ..
        })
    ));
    elapse_confirmation(&mut app, 15);
    settle_at(&mut app, [640, 480])?;
    let menu = app.read_resource::<Session>().menu().unwrap();
    assert_eq!(menu.customize.display_preview, None);
    capture(&mut app, "reverted")?;
    change_resolution(&mut app);
    settle(&mut app)?;
    live_menu(&mut app).step(button(Button::Accept));
    settle_at(&mut app, [800, 600])?;
    assert!(confirmed(&app));
    capture(&mut app, "kept")?;
    let menu = live_menu(&mut app);
    assert_eq!(menu.customize.native_resolution(), Some(native));
    assert!(menu.customize.resolution_choices().contains(&native));
    preview(menu, DisplayMode::Fullscreen, native, 3);
    settle_at(&mut app, native)?;
    capture(&mut app, "native")?;
    elapse_confirmation(&mut app, 15);
    settle_at(&mut app, [800, 600])
}

fn live_menu(app: &mut App) -> &mut Menu {
    app.edit_resource::<Session>()
        .into_inner()
        .menu_mut()
        .unwrap()
}

fn change_resolution(app: &mut App) {
    let menu = live_menu(app);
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
    let display = app.read_resource::<Display>().0;
    assert_eq!([display.width, display.height], resolution);
    let target = &app.read_resource::<Targets>().source;
    let size = app.asset(target).size();
    assert_eq!(size, UVec2::new(display.width, display.scene_height()));
}
