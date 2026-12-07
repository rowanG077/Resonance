//! Saved backend selection and discovery of compatible native adapters.
use bevy::{
    prelude::*,
    render::{RenderPlugin, renderer::RenderAdapterInfo, settings::WgpuSettings},
};
use resonance_content::menu_data::GraphicsBackend;

const NATIVE_BACKENDS: wgpu::Backends = wgpu::Backends::PRIMARY;

#[derive(Resource)]
struct Candidates(Vec<wgpu::AdapterInfo>);

#[derive(Resource)]
struct Capabilities {
    choices: Vec<GraphicsBackend>,
    active: GraphicsBackend,
    overridden: bool,
}

fn native_default() -> GraphicsBackend {
    if cfg!(target_os = "windows") {
        GraphicsBackend::Dx12
    } else if cfg!(target_os = "macos") {
        GraphicsBackend::Metal
    } else {
        GraphicsBackend::Vulkan
    }
}

fn backends(backend: GraphicsBackend) -> wgpu::Backends {
    match backend {
        GraphicsBackend::Automatic => NATIVE_BACKENDS,
        GraphicsBackend::Dx12 => wgpu::Backends::DX12,
        GraphicsBackend::Vulkan => wgpu::Backends::VULKAN,
        GraphicsBackend::Metal => wgpu::Backends::METAL,
    }
}

fn from_wgpu(backend: wgpu::Backend) -> Option<GraphicsBackend> {
    match backend {
        wgpu::Backend::Dx12 => Some(GraphicsBackend::Dx12),
        wgpu::Backend::Vulkan => Some(GraphicsBackend::Vulkan),
        wgpu::Backend::Metal => Some(GraphicsBackend::Metal),
        _ => None,
    }
}

fn resolve(
    preference: GraphicsBackend,
    default: GraphicsBackend,
    available: &[GraphicsBackend],
) -> GraphicsBackend {
    if preference != GraphicsBackend::Automatic && available.contains(&preference) {
        preference
    } else if available.contains(&default) {
        default
    } else {
        available.first().copied().unwrap_or(default)
    }
}

pub(super) fn default_settings() -> WgpuSettings {
    let mut settings = WgpuSettings::default();
    // Let Vulkan drivers reporting a zero conformance version (e.g. Borealis)
    // reach the same feature and limit checks as other drivers.
    settings
        .instance_flags
        .insert(wgpu::InstanceFlags::ALLOW_UNDERLYING_NONCOMPLIANT_ADAPTER);
    settings
}

fn filter_adapters(adapters: &mut Vec<wgpu::AdapterInfo>, name: Option<&str>, fallback: bool) {
    // Match Bevy: a matching name wins; an unmatched name falls back to normal
    // selection. Hardware takes precedence over software unless fallback is
    // requested, so Automatic never chooses WARP over a working Vulkan GPU.
    if let Some(name) = name.map(str::to_lowercase)
        && adapters
            .iter()
            .any(|info| info.name.to_lowercase().contains(&name))
    {
        adapters.retain(|info| info.name.to_lowercase().contains(&name));
    } else if fallback {
        adapters.retain(|info| info.device_type == wgpu::DeviceType::Cpu);
    } else if adapters
        .iter()
        .any(|info| info.device_type != wgpu::DeviceType::Cpu)
    {
        adapters.retain(|info| info.device_type != wgpu::DeviceType::Cpu);
    }
}

pub(super) fn force_fallback(settings: &WgpuSettings) -> bool {
    std::env::var("WGPU_FORCE_FALLBACK_ADAPTER").map_or(settings.force_fallback_adapter, |value| {
        !(value.is_empty() || value == "0" || value == "false")
    })
}

pub(crate) fn plugin(app: &mut App, interactive: bool) -> RenderPlugin {
    info!(
        "Initializing graphics; interactive={interactive}, requested backend={:?}, adapter={:?}",
        std::env::var_os("WGPU_BACKEND"),
        std::env::var_os("WGPU_ADAPTER_NAME")
    );
    let mut settings = WgpuSettings {
        #[cfg(target_os = "windows")]
        backends: Some(wgpu::Backends::DX12.with_env()),
        ..default_settings()
    };
    if interactive {
        // Discover compatible backends once for the player settings menu;
        // headless captures keep Bevy's normal initialization.
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: NATIVE_BACKENDS,
            flags: settings.instance_flags,
            backend_options: wgpu::BackendOptions {
                dx12: wgpu::Dx12BackendOptions {
                    shader_compiler: settings.dx12_shader_compiler.clone(),
                    ..default()
                },
                ..default()
            },
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let mut candidates: Vec<_> =
            bevy::tasks::block_on(instance.enumerate_adapters(NATIVE_BACKENDS))
                .into_iter()
                .filter(|adapter| {
                    adapter.features().contains(settings.features)
                        && settings.limits.check_limits(&adapter.limits())
                        && adapter.get_downlevel_capabilities().is_webgpu_compliant()
                })
                .map(|adapter| adapter.get_info())
                .collect();
        let adapter_name = std::env::var("WGPU_ADAPTER_NAME").ok();
        let fallback = force_fallback(&settings);
        filter_adapters(&mut candidates, adapter_name.as_deref(), fallback);
        let available: Vec<_> = candidates
            .iter()
            .filter_map(|info| from_wgpu(info.backend))
            .collect();
        let preference = app
            .world()
            .resource::<crate::config::Preferences>()
            .settings
            .graphics_backend;
        let selected = resolve(preference, native_default(), &available);
        info!(
            "Graphics selection: saved={preference:?}, selected={selected:?}, adapters={candidates:?}, fallback={fallback}"
        );
        settings.backends = Some(backends(selected).with_env());
        app.insert_resource(Candidates(candidates))
            .add_systems(Startup, detect)
            .add_systems(First, constrain);
    }
    RenderPlugin {
        render_creation: settings.into(),
        ..default()
    }
}

fn same_gpu(a: &wgpu::AdapterInfo, b: &wgpu::AdapterInfo) -> bool {
    a.vendor == b.vendor && a.device == b.device && a.device_type == b.device_type
}

fn choices(candidates: &[wgpu::AdapterInfo], adapter: &wgpu::AdapterInfo) -> Vec<GraphicsBackend> {
    let mut choices = vec![GraphicsBackend::Automatic];
    // Do not offer support found only on a different GPU or software adapter.
    for backend in [
        native_default(),
        GraphicsBackend::Dx12,
        GraphicsBackend::Vulkan,
        GraphicsBackend::Metal,
    ] {
        if (from_wgpu(adapter.backend) == Some(backend)
            || candidates
                .iter()
                .any(|info| same_gpu(info, adapter) && from_wgpu(info.backend) == Some(backend)))
            && !choices.contains(&backend)
        {
            choices.push(backend);
        }
    }
    choices
}

fn detect(mut commands: Commands, candidates: Res<Candidates>, adapter: Res<RenderAdapterInfo>) {
    info!("Active graphics adapter: {:?}", **adapter);
    let Some(active) = from_wgpu(adapter.backend) else {
        return;
    };
    let choices = choices(&candidates.0, &adapter);
    info!("Available graphics backends: {choices:?}; active={active:?}");
    commands.remove_resource::<Candidates>();
    commands.insert_resource(Capabilities {
        choices,
        active,
        overridden: wgpu::Backends::from_env().is_some(),
    });
}

fn constrain(
    caps: Option<Res<Capabilities>>,
    title: Option<ResMut<crate::saves::title::TitleMenu>>,
    session: Option<ResMut<crate::new_game::Session>>,
) {
    let Some(caps) = caps else { return };
    let apply = |mut menu: Mut<resonance_game::menu::Menu>| {
        if menu.customize.backend_choices() != caps.choices
            || menu.customize.active_backend != Some(caps.active)
            || menu.customize.backend_override != caps.overridden
        {
            menu.customize
                .set_backend_choices(&caps.choices, caps.active, caps.overridden);
        }
    };
    if let Some(title) = title {
        apply(title.map_unchanged(|title| &mut title.0));
    }
    if let Some(menu) =
        session.and_then(|session| session.filter_map_unchanged(|session| session.menu_mut()))
    {
        apply(menu);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestApp;
    use crate::{display, field_audio, field_view, new_game::Session, saves::title::TitleMenu};
    use resonance_content::{
        input::{PhysicalInput, StandardAction},
        library::Library,
    };
    use resonance_game::menu::{Menu, Mode, Page, input_capture::Capture};

    fn polling_world(source: impl Resource) -> World {
        let mut world = World::new();
        world.insert_resource(source);
        world.init_resource::<ButtonInput<KeyCode>>();
        world.init_resource::<field_view::Controls>();
        world.init_resource::<display::InteractiveDisplay>();
        world.insert_resource(Capabilities {
            choices: vec![GraphicsBackend::Automatic, GraphicsBackend::Vulkan],
            active: GraphicsBackend::Vulkan,
            overridden: false,
        });
        world
    }

    fn game_world(session: Session) -> anyhow::Result<World> {
        let mut world = polling_world(session);
        world.init_resource::<crate::loading::Resident>();
        world.init_resource::<Assets<field_audio::FieldSource>>();
        assert!(field_audio::prepare_handoff(&mut world)?);
        Ok(world)
    }

    fn installed() -> anyhow::Result<Library> {
        Library::open(&crate::test_support::installed_assets()?, &[])
    }

    /// Check the same resource version on every pass, including the final one.
    /// A frame of audio handoff or menu polling must not invalidate prediction.
    fn poll<S: Resource<Mutability = bevy::ecs::component::Mutable>>(
        world: &mut World,
        frames: usize,
        mut check: impl FnMut(&mut World),
    ) -> anyhow::Result<()> {
        let version = world.resource_mut::<S>().last_changed();
        for _ in 0..frames {
            world.increment_change_tick();
            world.run_once(constrain);
            world.run_once(field_view::gather_controls);
            world.run_once(display::preview_preferences);
            if world.contains_resource::<Session>() {
                assert!(field_audio::prepare_handoff(world)?);
            }
            assert_eq!(world.resource_mut::<S>().last_changed(), version);
            check(world);
        }
        Ok(())
    }

    #[test]
    fn unchanged_graphics_menu_polling_does_not_invalidate_title_predictions() -> anyhow::Result<()>
    {
        let mut world = polling_world(TitleMenu::load(&Default::default()));
        world.run_once(constrain);
        for page in [
            Page::Slots(Mode::Load),
            Page::Main,
            Page::Customize,
            Page::Tech,
        ] {
            world.resource_mut::<TitleMenu>().0.start_at(page);
            // Entering Customize initializes the monitor choices once.
            world.run_once(display::preview_preferences);
            poll::<TitleMenu>(&mut world, 8, |_| {})?;
        }
        let source = world.resource_mut::<TitleMenu>().last_changed();
        world.resource_mut::<Capabilities>().overridden = true;
        world.run_once(constrain);
        assert_ne!(world.resource_mut::<TitleMenu>().last_changed(), source);
        assert!(world.resource::<TitleMenu>().0.customize.backend_override);

        // Captures still mutate the source and finish on release.
        {
            let mut menu = world.resource_mut::<TitleMenu>();
            menu.0.start_at(Page::Customize);
            menu.0.drafts_mut().key_capture =
                Some((StandardAction::Confirm, Capture::after_opening([])));
        }
        let source = world.resource_mut::<TitleMenu>().last_changed();
        world.increment_change_tick();
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::F10);
        world.run_once(field_view::gather_controls);
        assert_ne!(world.resource_mut::<TitleMenu>().last_changed(), source);
        *world.resource_mut::<ButtonInput<KeyCode>>() = Default::default();
        world.run_once(field_view::gather_controls);
        let menu = &world.resource::<TitleMenu>().0;
        assert!(menu.drafts().key_capture.is_none());
        assert!(
            menu.customize
                .draft
                .keymap
                .get(StandardAction::Confirm)
                .contains(&PhysicalInput::Key("F10".into()))
        );

        // A pending validation notice must also be delivered without a recorder.
        world
            .resource_mut::<TitleMenu>()
            .0
            .drafts_mut()
            .binding_error = Some("invalid binding".into());
        world.run_once(field_view::gather_controls);
        assert_eq!(
            world.resource::<TitleMenu>().0.notice.as_deref(),
            Some("invalid binding")
        );
        Ok(())
    }

    resonance_content::scenarios! { "requires RESONANCE_TEST_ASSETS; no window or audio device";
        setup {}
        gameplay_menu_polling_reuses_predictions_until_input_or_simulation_changes {
            use field_view::prediction::{Endpoint, Key, Prediction};

            let session = Session::iselia(&installed()?, true)?;
            let mut world = game_world(session)?;
            let key = |world: &mut World| {
                Key::Field(
                    world.resource_mut::<Session>().last_changed(),
                    world.resource::<field_view::Controls>().current(),
                )
            };
            let predict = |world: &mut World, prediction: &mut Prediction| {
                let key = key(world);
                let input = world.resource::<field_view::Controls>().current();
                prediction.predict(key, |sources| {
                    let field = world.resource::<Session>().field();
                    Ok(field
                        .predict_next(input, sources)?
                        .map_or(Endpoint::Hold, Endpoint::Field))
                });
            };
            // A live field has already prepared its scripts before prediction.
            // Compiling the stock catalogue inside the prediction arena would
            // measure startup allocations instead of the cost of a menu tick.
            let mut main = Menu::new(Page::Main, None, false);
            let content = world.resource::<Session>().menu_resources();
            main.install_scripts(content.scripts.clone().unwrap())?;
            main.prime_page()?;
            for menu in [None, Some(main)] {
                let open = menu.is_some();
                world.resource_mut::<Session>().field_mut().menu = menu;
                *world.resource_mut::<ButtonInput<KeyCode>>() = Default::default();
                world.run_once(constrain);
                world.run_once(field_view::gather_controls);
                let source = key(&mut world);
                let mut prediction = Prediction::default();
                prediction.reserve()?;
                predict(&mut world, &mut prediction);
                assert_eq!(prediction.counts(), [1, 0], "menu open: {open}");
                poll::<Session>(&mut world, 60, |world| {
                    assert_eq!(key(world), source);
                    prediction.predict(key(world), |_| panic!("polling rebuilt prediction"));
                })?;
                assert_eq!(prediction.counts(), [1, 60]);

                world
                    .resource_mut::<ButtonInput<KeyCode>>()
                    .press(KeyCode::ArrowRight);
                world.run_once(field_view::gather_controls);
                let input = world.resource::<field_view::Controls>().current();
                predict(&mut world, &mut prediction);
                assert_eq!(prediction.counts(), [2, 60]);
                world.resource_mut::<Session>().field_mut().step(input)?;
                predict(&mut world, &mut prediction);
                assert_eq!(prediction.counts(), [3, 60]);
            }
        }

        rheairds_menu_polling_preserves_the_world_source_and_committed_state {
            use resonance_content::overworld::{Mount, Position, TravelState, World as Map};
            let library = installed()?;
            let package = crate::overworld::Selection::default().capture(
                &library,
                &mut Default::default(),
                || false,
                Default::default(),
            )?;
            let prepared = &package.world;
            let mut persistent = crate::new_game::story_progress(&prepared.menu.session, 14_000_000)?;
            let namespace = prepared.resource_library()?;
            persistent.party.as_mut().unwrap().formation = (1..=4)
                .map(|id| namespace.native_key(id))
                .collect::<anyhow::Result<_>>()?;

            let position = Position::from_map([9770., 23500., 0.])?;
            let state = TravelState {
                mount: Mount::Rheairds,
                altitude: 600.,
                ..TravelState::standing(Map::Sylvarant, position)
            };
            let session = prepared.start(state, persistent, Default::default())?;
            let owner = Session::load_world_prepared(
                package,
                resonance_game::Checkpoint::World(session.checkpoint()?),
                &mut Default::default(),
                || false,
            )?;
            let mut world = game_world(owner)?;
            let checkpoint = |world: &World| -> anyhow::Result<serde_json::Value> {
                Ok(serde_json::to_value(
                    world
                        .resource::<Session>()
                        .overworld()
                        .unwrap()
                        .session
                        .checkpoint()?,
                )?)
            };
            let before = checkpoint(&world)?;
            poll::<Session>(&mut world, 60, |_| {})?;
            assert_eq!(checkpoint(&world)?, before);
        }
    }

    #[test]
    #[ignore = "opens a native graphics adapter; no game assets or window required"]
    fn native_backend_discovery_and_saved_backend_fallback() {
        let mut app = App::new();
        app.init_resource::<crate::config::Preferences>();
        // Exercise a saved backend that is unavailable on this platform.
        app.world_mut()
            .resource_mut::<crate::config::Preferences>()
            .settings
            .graphics_backend = if cfg!(target_os = "macos") {
            GraphicsBackend::Dx12
        } else {
            GraphicsBackend::Metal
        };
        let renderer = plugin(&mut app, true);
        app.add_plugins(
            super::super::render_plugins(renderer)
                .set(WindowPlugin {
                    primary_window: None,
                    ..default()
                })
                .disable::<bevy::winit::WinitPlugin>()
                .disable::<bevy::gilrs::GilrsPlugin>(),
        );
        app.finish();
        app.cleanup();
        app.update();
        let caps = app.world().resource::<Capabilities>();
        assert!(caps.choices.contains(&GraphicsBackend::Automatic));
        assert!(caps.choices.contains(&caps.active));
        assert_ne!(caps.active, GraphicsBackend::Automatic);
    }

    fn adapter(backend: wgpu::Backend, device: u32) -> wgpu::AdapterInfo {
        wgpu::AdapterInfo {
            name: format!("GPU {device}"),
            vendor: 1,
            device,
            device_type: wgpu::DeviceType::DiscreteGpu,
            device_pci_bus_id: String::new(),
            driver: String::new(),
            driver_info: String::new(),
            backend,
            subgroup_min_size: 32,
            subgroup_max_size: 32,
            transient_saves_memory: Some(false),
            limit_bucket: None,
        }
    }

    #[test]
    fn menu_backends_require_support_on_the_active_gpu() {
        use GraphicsBackend::*;
        let active = adapter(wgpu::Backend::Dx12, 1);
        let other_gpu = adapter(wgpu::Backend::Vulkan, 2);
        let mut software = adapter(wgpu::Backend::Vulkan, 1);
        software.device_type = wgpu::DeviceType::Cpu;
        assert_eq!(
            choices(&[other_gpu, software], &active),
            vec![Automatic, Dx12]
        );
        let supported = choices(&[adapter(wgpu::Backend::Vulkan, 1)], &active);
        resonance_content::observe!(supported.len() => 3, supported.contains(&Vulkan));
    }

    #[test]
    fn discovery_respects_named_and_software_adapter_selection() {
        let hardware = adapter(wgpu::Backend::Dx12, 1);
        let mut software = adapter(wgpu::Backend::Vulkan, 2);
        software.device_type = wgpu::DeviceType::Cpu;
        let mut candidates = vec![hardware.clone(), software.clone()];
        filter_adapters(&mut candidates, None, true);
        assert_eq!(candidates, [software.clone()]);
        candidates = vec![hardware.clone(), software.clone()];
        filter_adapters(&mut candidates, Some("gPu 1"), true);
        assert_eq!(candidates, std::slice::from_ref(&hardware));
        candidates = vec![hardware.clone(), software.clone()];
        filter_adapters(&mut candidates, Some("missing"), false);
        assert_eq!(candidates, [hardware]);

        // The native default must not select a software GPU over real hardware.
        let mut hardware = adapter(wgpu::Backend::Vulkan, 1);
        hardware.device_type = wgpu::DeviceType::IntegratedGpu;
        software.backend = wgpu::Backend::Dx12;
        candidates = vec![software, hardware];
        filter_adapters(&mut candidates, None, false);
        let available: Vec<_> = candidates
            .iter()
            .filter_map(|info| from_wgpu(info.backend))
            .collect();
        assert_eq!(
            resolve(
                GraphicsBackend::Automatic,
                GraphicsBackend::Dx12,
                &available
            ),
            GraphicsBackend::Vulkan
        );
    }

    #[test]
    fn field_capture_keeps_bevys_backend_selection_and_instance_flags() {
        let defaults = WgpuSettings::default();
        let settings = default_settings();
        assert_eq!(settings.backends, defaults.backends);
        assert_eq!(
            settings.instance_flags,
            defaults.instance_flags | wgpu::InstanceFlags::ALLOW_UNDERLYING_NONCOMPLIANT_ADAPTER
        );
    }

    #[test]
    fn headless_setup_needs_neither_preferences_nor_backend_discovery() {
        let mut app = App::new();
        plugin(&mut app, false);
        assert!(!app.world().contains_resource::<Candidates>());
    }

    #[test]
    fn selection_prefers_windows_native_but_honors_saved_choices_and_missing_drivers() {
        use GraphicsBackend::*;
        assert_eq!(resolve(Automatic, Dx12, &[Vulkan, Dx12]), Dx12);
        assert_eq!(resolve(Vulkan, Dx12, &[Vulkan, Dx12]), Vulkan);
        assert_eq!(resolve(Metal, Dx12, &[Vulkan, Dx12]), Dx12);
        assert_eq!(resolve(Automatic, Dx12, &[Vulkan]), Vulkan);
        assert_eq!(from_wgpu(wgpu::Backend::Gl), None);
    }
}
