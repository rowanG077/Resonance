//! Physical render sizes and a centered, authored UI coordinate system.
use anyhow::{Result, ensure};
use bevy::{
    camera::{RenderTarget, ScalingMode, visibility::RenderLayers},
    core_pipeline::tonemapping::Tonemapping,
    image::ImageSampler,
    prelude::*,
    render::render_resource::{TextureFormat, TextureUsages},
    window::{
        EnabledButtons, Monitor, MonitorSelection, OnMonitor, PresentMode, PrimaryWindow,
        RawHandleWrapper, VideoModeSelection, WindowMode, WindowResizeConstraints,
        WindowResolution,
    },
};

use crate::input::MenuOwner;
#[cfg(test)]
use bevy::input::{ButtonState, keyboard::KeyboardInput};
use raw_window_handle::RawDisplayHandle;
use resonance_content::menu_data::{DisplayMode, FramePacing};
use resonance_content::{HEIGHT, SCENE_HEIGHT, WIDTH};

#[cfg(test)]
#[path = "display_gpu_tests.rs"]
mod gpu_tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Resolution {
    pub width: u32,
    pub height: u32,
}
impl Default for Resolution {
    fn default() -> Self {
        Self {
            width: WIDTH,
            height: HEIGHT,
        }
    }
}
impl std::str::FromStr for Resolution {
    type Err = String;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let (width, height) = value.split_once('x').ok_or("expected WIDTHxHEIGHT")?;
        let size = Self {
            width: width.parse().map_err(|_| "invalid resolution width")?,
            height: height.parse().map_err(|_| "invalid resolution height")?,
        };
        if size.width == 0 || size.height == 0 {
            return Err("resolution must be nonzero".into());
        }
        Ok(size)
    }
}
impl Resolution {
    pub fn validate(self, limit: u32) -> Result<()> {
        ensure!(
            self.width > 0 && self.height > 0 && self.width <= limit && self.height <= limit,
            "resolution {}x{} exceeds GPU target limits (1..={limit})",
            self.width,
            self.height
        );
        Ok(())
    }
    pub fn aspect(self) -> f32 {
        self.width as f32 / self.height as f32
    }
    pub fn scene_height(self) -> u32 {
        ((u64::from(self.height) * u64::from(SCENE_HEIGHT) + u64::from(HEIGHT / 2))
            / u64::from(HEIGHT))
        .max(1) as u32
    }
    pub fn ui_size(self) -> Vec2 {
        let aspect = self.aspect();
        let (width, height) = (WIDTH as f32, HEIGHT as f32);
        Vec2::new((height * aspect).max(width), (width / aspect).max(height))
    }
    /// Visible bounds in authored coordinates, including overlay alignment.
    pub(super) fn ui_rect(self) -> [f32; 4] {
        let alignment = super::camera::overlay_alignment().translation;
        let center =
            Vec2::new(WIDTH as f32, HEIGHT as f32) * 0.5 + Vec2::new(alignment.x, -alignment.y);
        let half = self.ui_size() * 0.5;
        [
            center.x - half.x,
            center.y - half.y,
            center.x + half.x,
            center.y + half.y,
        ]
    }
}

#[derive(Resource, Clone, Copy, Debug, Default)]
/// Render resolution. Compositor-imposed window geometry does not change it.
pub(super) struct Display(pub Resolution);

/// Distinguishes offscreen captures from interactive output.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum OutputStage {
    Framebuffer,
    Scanout,
}

pub(super) fn window(size: Resolution) -> Window {
    Window {
        title: "Resonance".into(),
        resolution: WindowResolution::new(size.width, size.height).with_scale_factor_override(1.),
        resizable: false,
        resize_constraints: WindowResizeConstraints {
            min_width: size.width as f32,
            max_width: size.width as f32,
            min_height: size.height as f32,
            max_height: size.height as f32,
        },
        enabled_buttons: EnabledButtons {
            maximize: false,
            ..default()
        },
        present_mode: PresentMode::AutoNoVsync,
        ..default()
    }
}

/// Only interactive player sessions follow config.toml. Replays and captures keep
/// their explicitly requested render size and never change the host display.
#[derive(Resource, Default)]
pub(super) struct InteractiveDisplay {
    pub(super) frame_pacing: FramePacing,
    applied: Option<(resonance_content::menu_data::DisplayMode, [u32; 2])>,
    monitor: Option<Entity>,
    preview: Option<GraphicsPreview>,
    confirmation: Option<(MenuOwner, u64, std::time::Instant)>,
    fullscreen_mode: Option<DisplayMode>,
    /// Confirmed session override; pending display modes live in `preview`.
    shortcut_mode: Option<DisplayMode>,
    menu: Option<MenuOwner>,
}

/// Apply host display changes before fixed updates and camera target preparation.
pub(super) fn install(app: &mut App) {
    app.add_systems(
        PreUpdate,
        (toggle_fullscreen, preview_preferences, apply_preferences)
            .chain()
            .in_set(crate::input::HostActions)
            .run_if(resource_exists::<InteractiveDisplay>),
    )
    .add_systems(
        PreUpdate,
        (
            crate::field_ui::pause::resize
                .run_if(resource_exists::<crate::field_ui::pause::Target>),
            initialize,
        )
            .chain()
            .after(crate::input::HostActions)
            .run_if(resource_changed::<Display>),
    );
}

impl InteractiveDisplay {
    fn enter_customize(
        &mut self,
        owner: MenuOwner,
        customize: &mut resonance_game::menu::customize::Customize,
    ) {
        // Customize owns explicit choices and rollback while it is open.
        if self.menu != Some(owner) {
            customize.display_mode_override = self.shortcut_mode;
            self.menu = Some(owner);
        }
    }
}

#[derive(Clone, Copy)]
struct GraphicsPreview {
    display_mode: resonance_content::menu_data::DisplayMode,
    resolution: [u32; 2],
    anti_aliasing: resonance_content::menu_data::AntiAliasing,
    frame_pacing: FramePacing,
}

impl From<&resonance_content::menu_data::CustomizeSettings> for GraphicsPreview {
    fn from(settings: &resonance_content::menu_data::CustomizeSettings) -> Self {
        Self {
            display_mode: settings.display_mode,
            resolution: settings.resolution,
            anti_aliasing: settings.anti_aliasing,
            frame_pacing: settings.frame_pacing,
        }
    }
}

/// The configured fullscreen shortcut changes only this interactive session. The normal display
/// application path still owns monitor selection, geometry and Wayland fallback.
pub(super) fn toggle_fullscreen(
    input: Res<crate::input::HostInput>,
    preferences: Res<crate::config::Preferences>,
    mut display: ResMut<InteractiveDisplay>,
    mut session: Option<ResMut<crate::new_game::Session>>,
    mut title: Option<ResMut<crate::saves::title::TitleMenu>>,
) {
    if !input.pressed(resonance_content::input::StandardAction::Fullscreen) {
        return;
    }
    let mut menu = crate::input::active_menu(
        session
            .as_deref_mut()
            .and_then(|session| session.menu_mut()),
        title.as_deref_mut().map(|title| &mut title.0),
    )
    .filter(|(_, menu)| menu.page() == resonance_game::menu::Page::Customize);
    let current = if let Some((owner, menu)) = menu.as_mut() {
        display.enter_customize(*owner, &mut menu.customize);
        menu.customize.display_mode()
    } else {
        display
            .shortcut_mode
            .unwrap_or(preferences.settings.display_mode)
    };
    let next = if current == DisplayMode::Windowed {
        display.fullscreen_mode.unwrap_or(DisplayMode::Borderless)
    } else {
        DisplayMode::Windowed
    };
    if let Some((_, menu)) = menu {
        // Derive intent before cancelling: F1 must exit a fullscreen preview,
        // rather than re-enter it after restoring its windowed baseline.
        menu.customize.revert_display_change();
        menu.customize.display_mode_override = Some(next);
        display.confirmation = None;
    }
    // Remember the visible variant before cancelling the preview.
    if current != DisplayMode::Windowed {
        display.fullscreen_mode = Some(current);
    }
    display.shortcut_mode = Some(next);
}

fn monitor_resolutions(
    monitor: Option<&Monitor>,
    current: [u32; 2],
    limit: u32,
) -> (Vec<[u32; 2]>, Option<[u32; 2]>) {
    let native = monitor.map(|monitor| monitor.physical_size().to_array());
    let mut choices = resonance_content::menu_data::DISPLAY_RESOLUTIONS.to_vec();
    choices.push(current);
    choices.extend(native);
    if let Some(monitor) = monitor {
        choices.extend(
            monitor
                .video_modes
                .iter()
                .map(|mode| mode.physical_size.to_array()),
        );
    }
    // Match both the renderer's allocation limit and the saved-settings limit.
    choices.retain(|size| {
        Resolution {
            width: size[0],
            height: size[1],
        }
        .validate(limit.min(8192))
        .is_ok()
    });
    (choices, native)
}

/// Preview accepted graphics choices; dropdown highlights never change the draft.
/// Preferences stay untouched until Customize exits; abandoned menus fall back to
/// them with the confirmed session override.
/// Instant keeps the timeout independent of gameplay speed, pause and fixed ticks.
pub(super) fn preview_preferences(
    mut display: ResMut<InteractiveDisplay>,
    session: Option<ResMut<crate::new_game::Session>>,
    title: Option<ResMut<crate::saves::title::TitleMenu>>,
    device: Option<Res<bevy::render::renderer::RenderDevice>>,
    windows: Query<Option<&OnMonitor>, With<PrimaryWindow>>,
    monitors: Query<&Monitor>,
) {
    use resonance_game::menu::customize::DisplayPreview;
    // Map without marking: the session and title only change if the menu does.
    let menu = crate::input::active_menu(
        session.and_then(|session| session.filter_map_unchanged(|session| session.menu_mut())),
        title.map(|title| title.map_unchanged(|title| &mut title.0)),
    )
    .filter(|(_, menu)| menu.page() == resonance_game::menu::Page::Customize);
    let Some((owner, mut menu)) = menu else {
        display.preview = None;
        display.confirmation = None;
        display.menu = None;
        return;
    };
    if display.menu != Some(owner) {
        display.enter_customize(owner, &mut menu.customize);
    }
    let monitor = windows
        .single()
        .ok()
        .flatten()
        .and_then(|on_monitor| monitors.get(on_monitor.0).ok());
    let limit = device
        .as_ref()
        .map_or(8192, |device| device.limits().max_texture_dimension_2d);
    let (mut choices, native) =
        monitor_resolutions(monitor, menu.customize.draft.resolution, limit);
    choices.sort_unstable();
    choices.dedup();
    let native = native.filter(|size| choices.contains(size));
    if menu.customize.resolution_choices() != choices
        || menu.customize.native_resolution() != native
    {
        menu.customize.set_resolution_choices(choices, native);
    }
    if let Some(DisplayPreview {
        revision,
        remaining_secs,
        ..
    }) = menu.customize.display_preview
    {
        let [width, height] = menu.customize.draft.resolution;
        let valid = Resolution { width, height }.validate(limit);
        if display
            .confirmation
            .as_ref()
            .is_none_or(|(source, id, _)| *source != owner || *id != revision)
        {
            display.confirmation = Some((owner, revision, std::time::Instant::now()));
        }
        let remaining = std::time::Duration::from_secs(u64::from(
            resonance_game::menu::customize::DISPLAY_CONFIRMATION_SECONDS,
        ))
        .saturating_sub(display.confirmation.as_ref().unwrap().2.elapsed());
        if valid.is_err() || remaining.is_zero() {
            menu.customize.revert_display_change();
            if valid.is_err() {
                menu.notice = menu
                    .customize_data()
                    .map_or_else(
                        |_| &resonance_content::options::engine().labels,
                        |data| &data.document.labels,
                    )
                    .get("display_unsupported")
                    .cloned();
            }
            display.confirmation = None;
        } else {
            let seconds = remaining.as_secs_f64().ceil() as u8;
            if seconds != remaining_secs
                && let Some(DisplayPreview { remaining_secs, .. }) =
                    &mut menu.customize.display_preview
            {
                *remaining_secs = seconds;
            }
        }
    } else {
        display.confirmation = None;
    }
    display.shortcut_mode = match menu.customize.display_preview {
        Some(DisplayPreview { previous, .. }) => previous.mode_override,
        None => menu.customize.display_mode_override,
    };
    display.preview = Some(GraphicsPreview {
        display_mode: menu.customize.display_mode(),
        ..GraphicsPreview::from(&menu.customize.draft)
    });
}

fn mode(
    selected: resonance_content::menu_data::DisplayMode,
    size: [u32; 2],
    monitor: Option<(Entity, &Monitor)>,
    wayland: bool,
) -> Option<WindowMode> {
    use resonance_content::menu_data::DisplayMode;
    Some(match selected {
        DisplayMode::Windowed => WindowMode::Windowed,
        DisplayMode::Fullscreen if !wayland => {
            let (entity, monitor) = monitor?;
            let video = monitor
                .video_modes
                .iter()
                .filter(|video| video.physical_size == UVec2::from_array(size))
                .max_by_key(|video| (video.refresh_rate_millihertz, video.bit_depth));
            WindowMode::Fullscreen(
                MonitorSelection::Entity(entity),
                video
                    .copied()
                    .map_or(VideoModeSelection::Current, VideoModeSelection::Specific),
            )
        }
        // Winit ignores exclusive fullscreen on Wayland. Desktop fullscreen
        // still fills this monitor while the render target retains its own size.
        DisplayMode::Borderless | DisplayMode::Fullscreen => {
            WindowMode::BorderlessFullscreen(MonitorSelection::Entity(monitor?.0))
        }
    })
}

type PrimaryWindows<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Window,
        Option<&'static OnMonitor>,
        Option<&'static RawHandleWrapper>,
    ),
    With<PrimaryWindow>,
>;

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct DisplayOutput<'w> {
    display: ResMut<'w, Display>,
    targets: Res<'w, Targets>,
    images: ResMut<'w, Assets<Image>>,
    outputs: ResMut<'w, Assets<crate::materials::TitleOutput>>,
}

/// Apply the current display preview or committed settings. Keeping handles stable
/// lets every scene, movie and UI camera retain its target across a size change.
pub(super) fn apply_preferences(
    preferences: Res<crate::config::Preferences>,
    mut applied: ResMut<InteractiveDisplay>,
    mut aa: ResMut<crate::anti_aliasing::AntiAliasingSettings>,
    DisplayOutput {
        mut display,
        targets,
        mut images,
        mut outputs,
    }: DisplayOutput,
    mut windows: PrimaryWindows<'_, '_>,
    monitors: Query<&Monitor>,
    device: Option<Res<bevy::render::renderer::RenderDevice>>,
) {
    let Ok((mut window, on_monitor, handle)) = windows.single_mut() else {
        return;
    };
    let monitor_entity = on_monitor.map(|m| m.0);
    let settings = applied.preview.unwrap_or_else(|| GraphicsPreview {
        display_mode: applied
            .shortcut_mode
            .unwrap_or(preferences.settings.display_mode),
        ..GraphicsPreview::from(&preferences.settings)
    });
    aa.set_if_neq(crate::anti_aliasing::AntiAliasingSettings(
        settings.anti_aliasing,
    ));
    applied.frame_pacing = settings.frame_pacing;
    let present_mode = match settings.frame_pacing {
        FramePacing::Off => PresentMode::AutoNoVsync,
        FramePacing::Vsync | FramePacing::SmartVsync => PresentMode::Fifo,
    };
    if window.present_mode != present_mode {
        window.present_mode = present_mode;
    }
    let desired = (settings.display_mode, settings.resolution);
    if settings.display_mode != DisplayMode::Windowed {
        applied.fullscreen_mode = Some(settings.display_mode);
    }
    // Monitor information can arrive after the first window frame. Re-select
    // the exclusive video mode when it becomes available or the window moves.
    if applied.applied == Some(desired) && applied.monitor == monitor_entity {
        return;
    }
    let size = Resolution {
        width: desired.1[0],
        height: desired.1[1],
    };
    let limit = device
        .as_ref()
        .map_or(8192, |device| device.limits().max_texture_dimension_2d);
    if let Err(error) = size.validate(limit) {
        error!("Display settings could not be applied: {error:#}");
        applied.applied = Some(desired);
        applied.monitor = monitor_entity;
        return;
    }
    let monitor = monitor_entity
        .and_then(|entity| monitors.get(entity).ok().map(|monitor| (entity, monitor)));
    // Wayland assigns the output after window creation. Winit panics if exclusive
    // fullscreen is requested before then. Leave the request pending and retry;
    // an explicit monitor also avoids resolving Current again in Winit's system.
    let wayland = handle
        .is_some_and(|handle| matches!(handle.get_display_handle(), RawDisplayHandle::Wayland(_)));
    let Some(window_mode) = mode(desired.0, desired.1, monitor, wayland) else {
        // Bevy refreshes OnMonitor only for changed windows. Keep polling even
        // when the compositor assigns the output without a resize/focus event.
        window.set_changed();
        return;
    };
    // Update constraints before the physical size, including when leaving fullscreen.
    window.resize_constraints = WindowResizeConstraints {
        min_width: size.width as f32,
        max_width: size.width as f32,
        min_height: size.height as f32,
        max_height: size.height as f32,
    };
    window
        .resolution
        .set_physical_resolution(size.width, size.height);
    window.mode = window_mode;
    if display.0 != size {
        images
            .get_mut(&targets.source)
            .expect("scene render target")
            .resize(bevy::render::render_resource::Extent3d {
                width: size.width,
                height: size.scene_height(),
                depth_or_array_layers: 1,
            });
        // Resizing replaces the GPU texture view. Re-extract materials that
        // sample it so their bind groups do not keep the previous image.
        let refresh: Vec<_> = outputs
            .iter()
            .filter_map(|(id, output)| (output.source == targets.source).then_some(id))
            .collect();
        for id in refresh {
            outputs.get_mut(id).unwrap().source = targets.source.clone();
        }
        display.0 = size;
    }
    applied.applied = Some(desired);
    applied.monitor = monitor_entity;
}

/// Standalone previews use the same scene target and output conversion as the game.
pub(super) fn preview_window(app: &mut App) {
    let size = Resolution {
        width: 960,
        height: 720,
    };
    let mut window = window(size);
    window.present_mode = bevy::window::PresentMode::AutoVsync;
    let renderer = crate::renderer::plugin(app, false);
    app.add_plugins(
        crate::render_plugins(renderer)
            .set(WindowPlugin {
                primary_window: Some(window),
                ..default()
            })
            .disable::<bevy::log::LogPlugin>()
            .disable::<bevy::gilrs::GilrsPlugin>(),
    )
    .add_plugins((
        crate::materials::install,
        crate::install_surface_material,
        crate::anti_aliasing::AntiAliasingPlugin,
    ))
    .insert_resource(Display(size))
    .insert_resource(ClearColor(Color::srgb(0.055, 0.075, 0.12)));
    let targets = Targets::new(
        &mut app.world_mut().resource_mut::<Assets<Image>>(),
        size,
        false,
    );
    app.insert_resource(targets);
    app.add_systems(
        Startup,
        |mut commands: Commands,
         targets: Res<Targets>,
         mut meshes: ResMut<Assets<Mesh>>,
         mut outputs: ResMut<Assets<crate::TitleOutput>>| {
            targets.spawn_output(
                &mut commands,
                &mut meshes,
                &mut outputs,
                Camera {
                    order: 1,
                    ..default()
                },
            );
        },
    );
}

#[derive(Resource)]
pub(super) struct Targets {
    pub source: Handle<Image>,
    pub output: Option<Handle<Image>>,
}
impl Targets {
    /// Scene art is combined in encoded color space, then converted once for display.
    pub(super) fn new(images: &mut Assets<Image>, size: Resolution, offscreen: bool) -> Self {
        let output = offscreen.then(|| {
            let mut image = Image::new_target_texture(
                size.width,
                size.height,
                TextureFormat::Bgra8UnormSrgb,
                None,
            );
            image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
            images.add(image)
        });
        let mut scene = Image::new_target_texture(
            size.width,
            size.scene_height(),
            TextureFormat::Bgra8Unorm,
            None,
        );
        scene.sampler = ImageSampler::linear();
        scene.texture_descriptor.usage |= TextureUsages::COPY_SRC;
        Self {
            source: images.add(scene),
            output,
        }
    }

    fn projection() -> Projection {
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::Fixed {
                width: WIDTH as f32,
                height: HEIGHT as f32,
            },
            ..OrthographicProjection::default_2d()
        })
    }

    pub(super) fn spawn_overlay(&self, commands: &mut Commands, order: isize) {
        self.spawn_ui(
            commands,
            Camera {
                order,
                clear_color: ClearColorConfig::None,
                ..default()
            },
        );
    }

    pub(super) fn spawn_ui(&self, commands: &mut Commands, camera: Camera) {
        commands.spawn((
            Camera2d,
            Tonemapping::Linear,
            Msaa::Off,
            camera,
            crate::FieldOverlayCamera,
            crate::camera::overlay_alignment(),
            RenderTarget::Image(self.source.clone().into()),
            Self::projection(),
        ));
    }

    pub(super) fn spawn_output(
        &self,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        outputs: &mut Assets<crate::materials::TitleOutput>,
        camera: Camera,
    ) -> (Entity, Entity) {
        let target = self
            .output
            .as_ref()
            .map_or_else(RenderTarget::default, |image| {
                RenderTarget::Image(image.clone().into())
            });
        commands.insert_resource(crate::Framebuffer(target.clone()));
        let quad = commands
            .spawn((
                Mesh2d(meshes.add(Rectangle::new(WIDTH as f32, HEIGHT as f32))),
                crate::MeshMaterial2d(outputs.add(crate::materials::TitleOutput {
                    overlay: None,
                    source: self.source.clone(),
                    brightness: Vec4::new(1., 0., 0., 0.),
                })),
                RenderLayers::layer(2),
            ))
            .id();
        let camera = commands
            .spawn((
                Camera2d,
                Tonemapping::Linear,
                Msaa::Off,
                RenderLayers::layer(2),
                camera,
                target,
                Self::projection(),
            ))
            .id();
        (quad, camera)
    }

    pub(super) fn capture(
        commands: &mut Commands,
        images: &mut Assets<Image>,
        meshes: &mut Assets<Mesh>,
        outputs: &mut Assets<crate::materials::TitleOutput>,
        size: Resolution,
    ) -> (Handle<Image>, Entity) {
        let targets = Self::new(images, size, true);
        targets.spawn_overlay(commands, 0);
        let (quad, output_camera) = targets.spawn_output(
            commands,
            meshes,
            outputs,
            Camera {
                order: 1,
                ..default()
            },
        );
        commands.entity(output_camera).insert(OutputCamera);
        // The native renderer selects cameras by these targets, including offscreen.
        let source = targets.source.clone();
        commands.insert_resource(targets);
        (source, quad)
    }
}
#[derive(Component)]
pub(super) struct OutputQuad;
#[derive(Component)]
pub(super) struct OutputCamera;

/// Full-screen UI uses authored framing even when it has its own render target.
#[derive(Component)]
pub(super) struct UiCamera;

type DisplayCameras<'w, 's> = Query<
    'w,
    's,
    (
        &'static bevy::camera::RenderTarget,
        &'static mut Projection,
        Has<OutputCamera>,
        Has<super::FieldCamera>,
        Has<UiCamera>,
    ),
>;

/// Reframe on startup and after a render-size change. Only the final window
/// camera fits the compositor surface; previews retain their authored framing.
pub(super) fn initialize(
    display: Res<Display>,
    title: Option<Res<super::TitleActive>>,
    targets: Option<Res<Targets>>,
    mut cameras: DisplayCameras<'_, '_>,
    mut output: Query<&mut Transform, With<OutputQuad>>,
) {
    let desired = display.0;
    let size = desired.ui_size();
    for (target, mut projection, output_camera, field_camera, ui_camera) in &mut cameras {
        // Offscreen previews have their own authored framing.
        if field_camera
            && let Projection::Custom(p) = &mut *projection
            && let Some(p) = p.get_mut::<super::camera::TitleProjection>()
        {
            p.0.aspect_ratio = desired.aspect();
            if title.is_some() {
                p.0.fov = super::title_field::vertical_fov(desired.aspect());
            }
        }
        let game_target = match target {
            RenderTarget::Image(image) => targets.as_ref().is_none_or(|t| image.handle == t.source),
            _ => false,
        };
        if (output_camera || game_target || ui_camera)
            && let Projection::Orthographic(p) = &mut *projection
        {
            p.scaling_mode = if output_camera && matches!(target, RenderTarget::Window(_)) {
                // Tiling compositors may override our fixed-size request.
                // Fit the retained image, leaving the camera's black clear
                // visible outside the quad. This adds no intermediate copy.
                ScalingMode::AutoMin {
                    min_width: size.x,
                    min_height: size.y,
                }
            } else {
                ScalingMode::Fixed {
                    width: size.x,
                    height: size.y,
                }
            };
        }
    }
    for mut transform in &mut output {
        transform.scale = Vec3::new(size.x / WIDTH as f32, size.y / HEIGHT as f32, 1.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::camera::CameraProjection;
    use bevy::window::PrimaryMonitor;
    use resonance_content::menu_data::DisplayMode;
    use resonance_game::menu::{Menu, customize::DisplayPreview};

    fn preview_app() -> (App, Handle<Image>) {
        let mut app = App::new();
        app.add_plugins(bevy::input::InputPlugin)
            .init_resource::<crate::config::Preferences>()
            .init_resource::<InteractiveDisplay>()
            .init_resource::<crate::anti_aliasing::AntiAliasingSettings>()
            .init_resource::<Display>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<crate::materials::TitleOutput>>();
        crate::input::install(&mut app);
        install(&mut app);
        let source =
            app.world_mut()
                .resource_mut::<Assets<Image>>()
                .add(Image::new_target_texture(
                    640,
                    448,
                    bevy::render::render_resource::TextureFormat::Bgra8Unorm,
                    None,
                ));
        app.insert_resource(Targets {
            source: source.clone(),
            output: None,
        });
        app.world_mut()
            .spawn((window(Resolution::default()), PrimaryWindow));
        app.insert_resource(crate::saves::title::TitleMenu(customize_menu(default())));
        app.update();
        (app, source)
    }

    fn shortcut_app() -> (App, Entity, Entity) {
        let (mut app, _) = preview_app();
        let monitor = app
            .world_mut()
            .spawn(monitor([1920, 1080], &[[640, 480], [800, 600]]))
            .id();
        let window = app
            .world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        app.world_mut()
            .entity_mut(window)
            .insert(OnMonitor(monitor));
        (app, window, monitor)
    }

    fn key(app: &mut App, window: Entity, key_code: KeyCode, state: ButtonState, repeat: bool) {
        app.world_mut().write_message(KeyboardInput {
            key_code,
            logical_key: bevy::input::keyboard::Key::Character("test".into()),
            state,
            text: None,
            repeat,
            window,
        });
        app.update();
    }

    #[test]
    fn fullscreen_and_resolution_changes_apply_before_fixed_updates() {
        #[derive(Resource, Default)]
        struct Observed(Vec<(WindowMode, Resolution)>);

        let (mut app, window, monitor) = shortcut_app();
        app.add_plugins(bevy::time::TimePlugin)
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
        app.update(); // Initialize the real clock before advancing fixed time.
        assert!(app.world().resource::<Observed>().0.is_empty());
        app.world_mut()
            .resource_mut::<crate::saves::title::TitleMenu>()
            .0
            .customize
            .draft
            .resolution = [800, 600];

        key(&mut app, window, KeyCode::F1, ButtonState::Pressed, false);

        assert_eq!(
            app.world().resource::<Observed>().0,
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
        let (mut app, window, monitor) = shortcut_app();
        app.world_mut()
            .resource_mut::<crate::saves::title::TitleMenu>()
            .0
            .customize
            .draft
            .keymap
            .assign(StandardAction::Fullscreen, PhysicalInput::Key("F2".into()));
        key(&mut app, window, KeyCode::F1, ButtonState::Pressed, false);
        assert_eq!(
            app.world().get::<Window>(window).unwrap().mode,
            WindowMode::Windowed
        );
        key(&mut app, window, KeyCode::F1, ButtonState::Released, false);
        key(&mut app, window, KeyCode::F2, ButtonState::Pressed, false);
        let fullscreen = WindowMode::BorderlessFullscreen(MonitorSelection::Entity(monitor));
        assert_eq!(app.world().get::<Window>(window).unwrap().mode, fullscreen);
        key(&mut app, window, KeyCode::F2, ButtonState::Released, false);
        {
            let mut title = app
                .world_mut()
                .resource_mut::<crate::saves::title::TitleMenu>();
            title.0.ui.set_instance("menu::customize_state::panel", 6);
            title.0.ui.set_instance("menu::customize_state::row", 6);
            title.0.prime_page().unwrap();
            assert!(title.0.default_keymap());
        }
        key(&mut app, window, KeyCode::F2, ButtonState::Pressed, false);
        assert_eq!(app.world().get::<Window>(window).unwrap().mode, fullscreen);
        key(&mut app, window, KeyCode::F2, ButtonState::Released, false);
        {
            let mut title = app
                .world_mut()
                .resource_mut::<crate::saves::title::TitleMenu>();
            title.0.ui.set_instance("menu::customize_state::panel", 0);
            title.0.step(default());
            assert!(!title.0.default_keymap());
            title
                .0
                .customize
                .draft
                .keymap
                .clear(StandardAction::Fullscreen)
                .unwrap();
        }
        key(&mut app, window, KeyCode::F2, ButtonState::Pressed, false);
        assert_eq!(app.world().get::<Window>(window).unwrap().mode, fullscreen);
    }

    fn customize_menu(settings: resonance_content::menu_data::CustomizeSettings) -> Menu {
        let data =
            resonance_content::test_support::options(resonance_content::options::DIFFICULTIES);
        let mut menu = Menu::title_customize(settings, data).unwrap();
        menu.ui.set_instance("menu::customize_state::fade", 0);
        menu
    }

    fn menu_press(app: &mut App, input: resonance_game::field::FieldInput) {
        {
            let mut title = app
                .world_mut()
                .resource_mut::<crate::saves::title::TitleMenu>();
            title.0.step(input);
            for _ in 0..40 {
                title.0.step(default());
            }
        }
        app.update();
    }

    #[test]
    fn kept_display_choice_replaces_the_shortcut_and_persists_on_exit() {
        use resonance_content::menu_data::DISPLAY_MODE_OPTION;
        use resonance_events::input::Button;
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("config.toml");
        let preferences = crate::config::Preferences::load(path.clone()).unwrap();
        let mut expected = preferences.settings.clone();
        let menu = customize_menu(expected.clone());
        let (mut app, window, monitor) = shortcut_app();
        app.insert_resource(preferences);
        app.insert_resource(crate::saves::title::TitleMenu(menu));
        key(&mut app, window, KeyCode::F1, ButtonState::Pressed, false);
        key(&mut app, window, KeyCode::F1, ButtonState::Released, false);
        app.world_mut()
            .resource_mut::<crate::saves::title::TitleMenu>()
            .0
            .ui
            .set_instance("menu::customize_state::row", DISPLAY_MODE_OPTION as i32);
        menu_press(
            &mut app,
            resonance_game::field::FieldInput {
                direction: [1., 0.],
                ..default()
            },
        );
        menu_press(
            &mut app,
            resonance_game::field::FieldInput {
                pressed_buttons: [Button::Accept].into(),
                ..default()
            },
        );
        let title = &app.world().resource::<crate::saves::title::TitleMenu>().0;
        assert!(title.customize.display_preview.is_none());
        assert_eq!(title.ui.get("menu::customize_state::panel", 0), 0);
        expected.display_mode = DisplayMode::Fullscreen;
        assert_eq!(title.customize.draft, expected);
        assert_eq!(title.customize.display_mode_override, None);
        assert!(matches!(app.world().get::<Window>(window).unwrap().mode,
            WindowMode::Fullscreen(MonitorSelection::Entity(entity), _) if entity == monitor));

        menu_press(
            &mut app,
            resonance_game::field::FieldInput {
                pressed_buttons: [Button::Cancel].into(),
                ..default()
            },
        );
        let title = app
            .world_mut()
            .remove_resource::<crate::saves::title::TitleMenu>()
            .unwrap();
        assert!(title.0.closed);
        app.world_mut()
            .resource_mut::<crate::config::Preferences>()
            .commit(title.0.customize.draft)
            .unwrap();
        app.update();
        assert_eq!(
            crate::config::Preferences::load(path).unwrap().settings,
            expected
        );
        assert_eq!(
            app.world().resource::<InteractiveDisplay>().shortcut_mode,
            None
        );
        assert!(matches!(app.world().get::<Window>(window).unwrap().mode,
            WindowMode::Fullscreen(MonitorSelection::Entity(entity), _) if entity == monitor));
    }

    #[test]
    fn remapped_f1_config_load_preserves_keyboard_confirm_without_toggling_fullscreen() {
        use resonance_content::input::{PhysicalInput, StandardAction};
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("config.toml");
        let mut expected = resonance_content::menu_data::CustomizeSettings::default();
        expected
            .keymap
            .assign(StandardAction::Confirm, PhysicalInput::Key("F1".into()));
        expected
            .keymap
            .assign(StandardAction::Skit, PhysicalInput::Key("KeyJ".into()));
        expected.keymap.clear(StandardAction::Fullscreen).unwrap();
        std::fs::write(&path, toml::to_string_pretty(&expected).unwrap()).unwrap();
        let loaded = crate::config::Preferences::load(path.clone()).unwrap();
        assert_eq!(loaded.settings, expected);
        assert!(
            loaded
                .settings
                .keymap
                .get(StandardAction::Fullscreen)
                .is_empty()
        );
        let menu = customize_menu(loaded.settings.clone());
        let (mut app, window, _) = shortcut_app();
        app.insert_resource(loaded);
        app.insert_resource(crate::saves::title::TitleMenu(menu));
        app.init_resource::<crate::field_view::Controls>()
            .add_systems(PreUpdate, crate::field_view::gather_controls);
        app.world_mut()
            .resource_mut::<crate::saves::title::TitleMenu>()
            .0
            .ui
            .set_instance("menu::customize_state::row", 6);
        key(&mut app, window, KeyCode::F1, ButtonState::Pressed, false);
        let input = app
            .world_mut()
            .resource_mut::<crate::field_view::Controls>()
            .consume();
        app.world_mut()
            .resource_mut::<crate::saves::title::TitleMenu>()
            .0
            .step(input);
        assert!(
            app.world()
                .resource::<crate::saves::title::TitleMenu>()
                .0
                .default_keymap()
        );
        assert_eq!(
            app.world().get::<Window>(window).unwrap().mode,
            WindowMode::Windowed
        );
        app.world_mut()
            .resource_mut::<crate::config::Preferences>()
            .commit(expected.clone())
            .unwrap();
        assert_eq!(
            crate::config::Preferences::load(path).unwrap().settings,
            expected
        );
    }

    #[test]
    fn f1_toggles_once_per_physical_press_and_preserves_display_preferences() {
        for selected in DisplayMode::ALL {
            let (mut app, window, monitor) = shortcut_app();
            app.world_mut()
                .remove_resource::<crate::saves::title::TitleMenu>();
            let settings = resonance_content::menu_data::CustomizeSettings {
                display_mode: selected,
                resolution: [800, 600],
                ..default()
            };
            app.world_mut()
                .resource_mut::<crate::config::Preferences>()
                .settings = settings.clone();
            app.world_mut().get_mut::<Window>(window).unwrap().position =
                bevy::window::WindowPosition::At(IVec2::new(37, 51));
            app.update();
            let initial = app.world().get::<Window>(window).unwrap().mode;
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
            key(&mut app, window, KeyCode::F1, ButtonState::Pressed, false);
            assert_eq!(app.world().get::<Window>(window).unwrap().mode, toggled);
            for _ in 0..4 {
                app.update();
            }
            // Repeated OS events and duplicate down events are not new presses.
            for repeat in [true, false, true] {
                key(&mut app, window, KeyCode::F1, ButtonState::Pressed, repeat);
                assert_eq!(app.world().get::<Window>(window).unwrap().mode, toggled);
            }
            key(&mut app, window, KeyCode::F1, ButtonState::Released, false);
            assert_eq!(app.world().get::<Window>(window).unwrap().mode, toggled);
            // Even if a repeat arrives after cached state was released, ignore it.
            key(&mut app, window, KeyCode::F1, ButtonState::Pressed, true);
            assert_eq!(app.world().get::<Window>(window).unwrap().mode, toggled);
            key(&mut app, window, KeyCode::F1, ButtonState::Released, false);
            key(&mut app, window, KeyCode::F1, ButtonState::Pressed, false);
            assert_eq!(app.world().get::<Window>(window).unwrap().mode, initial);
            let restored = app.world().get::<Window>(window).unwrap();
            assert_eq!(
                restored.position,
                bevy::window::WindowPosition::At(IVec2::new(37, 51))
            );
            assert_eq!(restored.resolution.physical_size(), UVec2::new(800, 600));
            assert_eq!(app.world().get::<OnMonitor>(window).unwrap().0, monitor);
            assert_eq!(
                app.world()
                    .resource::<crate::config::Preferences>()
                    .settings,
                settings
            );
        }
    }

    #[test]
    fn f1_waits_for_the_window_monitor_and_can_cancel_a_pending_request() {
        let (mut app, window, monitor) = shortcut_app();
        app.world_mut()
            .remove_resource::<crate::saves::title::TitleMenu>();
        app.world_mut().entity_mut(window).remove::<OnMonitor>();
        key(&mut app, window, KeyCode::F1, ButtonState::Pressed, false);
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(
            app.world().get::<Window>(window).unwrap().mode,
            WindowMode::Windowed
        );
        app.world_mut()
            .entity_mut(window)
            .insert(OnMonitor(monitor));
        app.update();
        assert_eq!(
            app.world().get::<Window>(window).unwrap().mode,
            WindowMode::BorderlessFullscreen(MonitorSelection::Entity(monitor))
        );
        key(&mut app, window, KeyCode::F1, ButtonState::Released, false);
        key(&mut app, window, KeyCode::F1, ButtonState::Pressed, false);
        app.world_mut().entity_mut(window).remove::<OnMonitor>();
        key(&mut app, window, KeyCode::F1, ButtonState::Released, false);
        key(&mut app, window, KeyCode::F1, ButtonState::Pressed, false);
        key(&mut app, window, KeyCode::F1, ButtonState::Released, false);
        key(&mut app, window, KeyCode::F1, ButtonState::Pressed, false);
        app.world_mut()
            .entity_mut(window)
            .insert(OnMonitor(monitor));
        app.update();
        assert_eq!(
            app.world().get::<Window>(window).unwrap().mode,
            WindowMode::Windowed
        );
    }

    #[test]
    fn f1_restores_exclusive_fullscreen_when_the_render_size_has_no_video_mode() {
        let (mut app, window, monitor) = shortcut_app();
        app.world_mut()
            .remove_resource::<crate::saves::title::TitleMenu>();
        {
            let mut preferences = app.world_mut().resource_mut::<crate::config::Preferences>();
            preferences.settings.display_mode = DisplayMode::Fullscreen;
            preferences.settings.resolution = [1279, 719];
        }
        app.update();
        let fullscreen = WindowMode::Fullscreen(
            MonitorSelection::Entity(monitor),
            VideoModeSelection::Current,
        );
        assert_eq!(app.world().get::<Window>(window).unwrap().mode, fullscreen);
        let source = app.world().resource::<Targets>().source.clone();
        key(&mut app, window, KeyCode::F1, ButtonState::Pressed, false);
        assert_eq!(
            app.world().get::<Window>(window).unwrap().mode,
            WindowMode::Windowed
        );
        assert_eq!(
            app.world()
                .get::<Window>(window)
                .unwrap()
                .resolution
                .physical_size(),
            UVec2::new(1279, 719)
        );
        key(&mut app, window, KeyCode::F1, ButtonState::Released, false);
        key(&mut app, window, KeyCode::F1, ButtonState::Pressed, false);
        assert_eq!(app.world().get::<Window>(window).unwrap().mode, fullscreen);
        assert_eq!(app.world().resource::<Targets>().source, source);
        assert_eq!(
            app.world().resource::<Display>().0,
            Resolution {
                width: 1279,
                height: 719
            }
        );
    }

    #[test]
    fn resolution_previews_keep_the_f1_override_without_adopting_it_into_saved_settings() {
        let (mut app, window, monitor) = shortcut_app();
        key(&mut app, window, KeyCode::F1, ButtonState::Pressed, false);
        preview(&mut app, DisplayMode::Windowed, [800, 600], 1);
        app.update();
        let expected = WindowMode::BorderlessFullscreen(MonitorSelection::Entity(monitor));
        assert_eq!(app.world().get::<Window>(window).unwrap().mode, expected);
        assert_eq!(app.world().resource::<Display>().0.width, 800);
        age_confirmation(&mut app, 15);
        app.update();
        let customize = &app
            .world()
            .resource::<crate::saves::title::TitleMenu>()
            .0
            .customize;
        assert_eq!(customize.display_mode(), DisplayMode::Borderless);
        assert_eq!(customize.draft.display_mode, DisplayMode::Windowed);
        assert_eq!(customize.draft.resolution, [640, 480]);
        assert_eq!(app.world().get::<Window>(window).unwrap().mode, expected);
        app.world_mut()
            .remove_resource::<crate::saves::title::TitleMenu>();
        app.update();
        assert_eq!(app.world().get::<Window>(window).unwrap().mode, expected);
        assert_eq!(
            app.world()
                .resource::<crate::config::Preferences>()
                .settings
                .display_mode,
            DisplayMode::Windowed
        );
    }

    #[test]
    fn f1_exits_unconfirmed_fullscreen_and_restores_the_confirmed_resolution() {
        let (mut app, window, _) = shortcut_app();
        preview(&mut app, DisplayMode::Fullscreen, [800, 600], 1);
        app.update();
        assert_eq!(app.world().resource::<Display>().0.width, 800);
        key(&mut app, window, KeyCode::F1, ButtonState::Pressed, false);
        let customize = &app
            .world()
            .resource::<crate::saves::title::TitleMenu>()
            .0
            .customize;
        assert!(customize.display_preview.is_none());
        assert_eq!(customize.display_mode(), DisplayMode::Windowed);
        assert_eq!(customize.draft.resolution, [640, 480]);
        assert_eq!(
            app.world().get::<Window>(window).unwrap().mode,
            WindowMode::Windowed
        );
        assert_eq!(app.world().resource::<Display>().0, Resolution::default());
        assert!(
            app.world()
                .resource::<InteractiveDisplay>()
                .confirmation
                .is_none()
        );
        // Leaving the menu keeps F1's session choice; saved preferences are intact.
        app.world_mut()
            .remove_resource::<crate::saves::title::TitleMenu>();
        app.update();
        assert_eq!(
            app.world().get::<Window>(window).unwrap().mode,
            WindowMode::Windowed
        );
        key(&mut app, window, KeyCode::F1, ButtonState::Released, false);
        key(&mut app, window, KeyCode::F1, ButtonState::Pressed, false);
        assert!(matches!(
            app.world().get::<Window>(window).unwrap().mode,
            WindowMode::Fullscreen(..)
        ));
        assert_eq!(
            app.world()
                .resource::<crate::config::Preferences>()
                .settings
                .display_mode,
            DisplayMode::Windowed
        );
    }

    #[test]
    fn f1_remembers_the_visible_fullscreen_variant_after_cancelling_a_preview() {
        for baseline in [DisplayMode::Fullscreen, DisplayMode::Borderless] {
            let (mut app, window, _) = shortcut_app();
            app.world_mut()
                .resource_mut::<crate::config::Preferences>()
                .settings
                .display_mode = baseline;
            app.world_mut()
                .resource_mut::<crate::saves::title::TitleMenu>()
                .0
                .customize
                .draft
                .display_mode = baseline;
            app.update();
            let pending = if baseline == DisplayMode::Fullscreen {
                DisplayMode::Borderless
            } else {
                DisplayMode::Fullscreen
            };
            preview(&mut app, pending, [800, 600], 1);
            app.update();
            key(&mut app, window, KeyCode::F1, ButtonState::Pressed, false);
            assert_eq!(
                app.world().get::<Window>(window).unwrap().mode,
                WindowMode::Windowed
            );
            assert_eq!(app.world().resource::<Display>().0, Resolution::default());
            for _ in 0..3 {
                app.update();
            }
            key(&mut app, window, KeyCode::F1, ButtonState::Released, false);
            key(&mut app, window, KeyCode::F1, ButtonState::Pressed, false);
            let customize = &app
                .world()
                .resource::<crate::saves::title::TitleMenu>()
                .0
                .customize;
            assert_eq!(customize.display_mode(), pending);
            assert_eq!(customize.draft.display_mode, baseline);
            assert_eq!(
                app.world().resource::<InteractiveDisplay>().applied,
                Some((pending, [640, 480]))
            );
        }
    }

    fn preview(app: &mut App, mode: DisplayMode, size: [u32; 2], revision: u64) {
        let mut title = app
            .world_mut()
            .resource_mut::<crate::saves::title::TitleMenu>();
        let state = &mut title.0.customize;
        state.display_preview = Some(DisplayPreview {
            previous: state.display_state(),
            remaining_secs: 15,
            revision,
        });
        state.draft.display_mode = mode;
        state.draft.resolution = size;
    }

    fn age_confirmation(app: &mut App, seconds: u64) {
        app.world_mut()
            .resource_mut::<InteractiveDisplay>()
            .confirmation
            .as_mut()
            .unwrap()
            .2 = std::time::Instant::now() - std::time::Duration::from_secs(seconds);
    }

    #[test]
    fn frame_pacing_previews_reverts_and_applies_saved_settings() {
        let (mut app, _) = preview_app();
        let check = |app: &mut App, pacing, expected| {
            app.update();
            assert_eq!(
                app.world().resource::<InteractiveDisplay>().frame_pacing,
                pacing
            );
            let window = app
                .world_mut()
                .query_filtered::<&Window, With<PrimaryWindow>>()
                .single(app.world())
                .unwrap();
            assert_eq!(window.present_mode, expected);
        };
        check(&mut app, FramePacing::Off, PresentMode::AutoNoVsync);
        for pacing in [FramePacing::Vsync, FramePacing::SmartVsync] {
            app.world_mut()
                .resource_mut::<crate::saves::title::TitleMenu>()
                .0
                .customize
                .draft
                .frame_pacing = pacing;
            check(&mut app, pacing, PresentMode::Fifo);
            assert_eq!(
                app.world()
                    .resource::<crate::config::Preferences>()
                    .settings
                    .frame_pacing,
                FramePacing::Off
            );
        }
        app.world_mut()
            .resource_mut::<crate::saves::title::TitleMenu>()
            .0
            .closed = true;
        check(&mut app, FramePacing::Off, PresentMode::AutoNoVsync);
        app.world_mut()
            .resource_mut::<crate::config::Preferences>()
            .settings
            .frame_pacing = FramePacing::SmartVsync;
        check(&mut app, FramePacing::SmartVsync, PresentMode::Fifo);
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
        let (mut app, _) = preview_app();
        let custom = [1279, 719];
        app.world_mut()
            .resource_mut::<crate::config::Preferences>()
            .settings
            .resolution = custom;
        {
            let mut title = app
                .world_mut()
                .resource_mut::<crate::saves::title::TitleMenu>();
            title.0.customize.draft.resolution = custom;
            title.0.ui.set_instance(
                "menu::customize_state::panel",
                resonance_content::menu_data::RESOLUTION_OPTION as i32,
            );
            title
                .0
                .ui
                .set_instance("menu::customize_state::choice", custom[0] as i32);
            title
                .0
                .ui
                .set_instance("menu::customize_state::height", custom[1] as i32);
        }
        let assert_current = |app: &App| {
            let menu = &app.world().resource::<crate::saves::title::TitleMenu>().0;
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
            assert!(
                app.world()
                    .resource::<InteractiveDisplay>()
                    .confirmation
                    .is_none()
            );
            assert_eq!(
                app.world().resource::<Display>().0,
                Resolution {
                    width: custom[0],
                    height: custom[1]
                }
            );
        };
        app.update();
        assert_current(&app);
        let monitor = app
            .world_mut()
            .spawn(monitor([1920, 1080], &[[1920, 1080]]))
            .id();
        let window = app
            .world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        app.world_mut()
            .entity_mut(window)
            .insert(OnMonitor(monitor));
        app.update();
        assert_current(&app);
        app.world_mut().entity_mut(window).remove::<OnMonitor>();
        app.update();
        assert_current(&app);
    }

    #[test]
    fn unknown_window_monitor_uses_presets_without_guessing_a_native_size() {
        let (mut app, _) = preview_app();
        let primary = app
            .world_mut()
            .spawn((monitor([3024, 1964], &[[1512, 982]]), PrimaryMonitor))
            .id();
        let other = app.world_mut().spawn(monitor([2561, 1441], &[])).id();
        let window = app
            .world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        let assert_presets = |app: &App| {
            let state = &app
                .world()
                .resource::<crate::saves::title::TitleMenu>()
                .0
                .customize;
            assert_eq!(state.native_resolution(), None);
            assert_eq!(
                state.resolution_choices(),
                &resonance_content::menu_data::DISPLAY_RESOLUTIONS
            );
            assert_eq!(state.draft.resolution, [640, 480]);
        };
        app.update();
        assert_presets(&app);

        // An arbitrary monitor is no safer a guess than the primary monitor.
        app.world_mut()
            .entity_mut(primary)
            .remove::<PrimaryMonitor>();
        app.update();
        assert_presets(&app);

        let unavailable = app.world_mut().spawn_empty().id();
        app.world_mut()
            .entity_mut(window)
            .insert(OnMonitor(unavailable));
        app.update();
        assert_presets(&app);

        app.world_mut().entity_mut(window).insert(OnMonitor(other));
        app.update();
        assert_eq!(
            app.world()
                .resource::<crate::saves::title::TitleMenu>()
                .0
                .customize
                .native_resolution(),
            Some([2561, 1441])
        );
        app.world_mut().entity_mut(window).remove::<OnMonitor>();
        app.update();
        assert_presets(&app);
    }

    #[test]
    fn resolution_choices_follow_the_current_monitor_without_changing_the_draft() {
        let (mut app, _) = preview_app();
        let primary = app
            .world_mut()
            .spawn((
                monitor([3024, 1964], &[[3024, 1964], [1512, 982]]),
                PrimaryMonitor,
            ))
            .id();
        let other = app.world_mut().spawn(monitor([2561, 1441], &[])).id();
        let window = app
            .world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        app.world_mut()
            .entity_mut(window)
            .insert(OnMonitor(primary));
        app.update();
        let customize = &app
            .world()
            .resource::<crate::saves::title::TitleMenu>()
            .0
            .customize;
        assert_eq!(customize.native_resolution(), Some([3024, 1964]));
        assert!(customize.resolution_choices().contains(&[1512, 982]));
        app.world_mut().entity_mut(window).insert(OnMonitor(other));
        app.update();
        let customize = &app
            .world()
            .resource::<crate::saves::title::TitleMenu>()
            .0
            .customize;
        assert_eq!(customize.native_resolution(), Some([2561, 1441]));
        assert_eq!(customize.draft.resolution, [640, 480]);
        assert_eq!(app.world().resource::<Display>().0, Resolution::default());
        assert!(!customize.resolution_choices().contains(&[3024, 1964]));

        // Odd-sized fullscreen selects its exact advertised mode and still rolls back.
        app.world_mut()
            .entity_mut(window)
            .insert(OnMonitor(primary));
        preview(&mut app, DisplayMode::Fullscreen, [3024, 1964], 1);
        app.update();
        assert_eq!(
            app.world().resource::<Display>().0,
            Resolution {
                width: 3024,
                height: 1964
            }
        );
        assert!(matches!(app.world().get::<Window>(window).unwrap().mode,
            WindowMode::Fullscreen(_, VideoModeSelection::Specific(video))
            if video.physical_size == UVec2::new(3024, 1964)));
        age_confirmation(&mut app, 15);
        app.update();
        assert_eq!(app.world().resource::<Display>().0, Resolution::default());
    }

    #[test]
    fn dropdown_highlights_do_not_apply_resolution_or_antialiasing() {
        use resonance_content::menu_data::AntiAliasing;
        let (mut app, _) = preview_app();
        {
            let mut title = app
                .world_mut()
                .resource_mut::<crate::saves::title::TitleMenu>();
            title.0.ui.set_instance(
                "menu::customize_state::panel",
                resonance_content::menu_data::RESOLUTION_OPTION as i32,
            );
            title
                .0
                .ui
                .set_instance("menu::customize_state::choice", 1920);
            title
                .0
                .ui
                .set_instance("menu::customize_state::height", 1080);
        }
        app.update();
        assert_eq!(app.world().resource::<Display>().0, Resolution::default());
        assert!(
            app.world()
                .resource::<InteractiveDisplay>()
                .confirmation
                .is_none()
        );
        {
            let mut title = app
                .world_mut()
                .resource_mut::<crate::saves::title::TitleMenu>();
            title.0.ui.set_instance(
                "menu::customize_state::panel",
                resonance_content::menu_data::ANTI_ALIASING_OPTION as i32,
            );
            title.0.ui.set_instance(
                "menu::customize_state::choice",
                AntiAliasing::SmaaLow as i32,
            );
        }
        app.update();
        assert_eq!(
            app.world()
                .resource::<crate::anti_aliasing::AntiAliasingSettings>()
                .0,
            AntiAliasing::Msaa4
        );
        {
            // Confirm accepts the choice into the draft; browsing only changes focus.
            let mut title = app
                .world_mut()
                .resource_mut::<crate::saves::title::TitleMenu>();
            title.0.step(resonance_game::field::FieldInput {
                pressed_buttons: [resonance_events::input::Button::Accept].into(),
                ..default()
            });
            assert_eq!(title.0.ui.get("menu::customize_state::panel", 0), 0);
        }
        app.update();
        assert_eq!(
            app.world()
                .resource::<crate::anti_aliasing::AntiAliasingSettings>()
                .0,
            AntiAliasing::SmaaLow
        );
        assert_eq!(
            app.world()
                .resource::<crate::config::Preferences>()
                .settings
                .anti_aliasing,
            AntiAliasing::Msaa4
        );
        app.world_mut()
            .remove_resource::<crate::saves::title::TitleMenu>();
        app.update();
        assert_eq!(
            app.world()
                .resource::<crate::anti_aliasing::AntiAliasingSettings>()
                .0,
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
            let (mut app, _) = preview_app();
            app.world_mut()
                .remove_resource::<crate::saves::title::TitleMenu>();
            {
                let mut preferences = app.world_mut().resource_mut::<crate::config::Preferences>();
                preferences.settings.display_mode = selected;
                preferences.settings.resolution = [1920, 1080];
            }
            let window = app
                .world_mut()
                .query_filtered::<Entity, With<PrimaryWindow>>()
                .single(app.world())
                .unwrap();
            // Saved fullscreen settings must not reach Winit's Current selector
            // while Wayland is still assigning the newly created window an output.
            for _ in 0..3 {
                app.update();
                assert_eq!(
                    app.world().get::<Window>(window).unwrap().mode,
                    WindowMode::Windowed
                );
                assert_ne!(
                    app.world().resource::<InteractiveDisplay>().applied,
                    Some((selected, [1920, 1080]))
                );
            }
            // A relationship alone is insufficient until its Monitor exists.
            let output = app.world_mut().spawn_empty().id();
            app.world_mut().entity_mut(window).insert(OnMonitor(output));
            app.update();
            assert_eq!(
                app.world().get::<Window>(window).unwrap().mode,
                WindowMode::Windowed
            );
            app.world_mut()
                .entity_mut(output)
                .insert(monitor([1920, 1080], &[[1920, 1080]]));
            app.update();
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
            assert_eq!(app.world().get::<Window>(window).unwrap().mode, expected);
            assert_eq!(
                app.world().resource::<Display>().0,
                Resolution {
                    width: 1920,
                    height: 1080
                }
            );
        }
    }

    #[test]
    fn fullscreen_startup_keeps_polling_for_a_late_monitor_assignment() {
        let (mut app, _) = preview_app();
        app.world_mut()
            .remove_resource::<crate::saves::title::TitleMenu>();
        app.world_mut()
            .resource_mut::<crate::config::Preferences>()
            .settings
            .display_mode = DisplayMode::Fullscreen;
        let output = app.world_mut().spawn(monitor([1920, 1080], &[])).id();
        // Model Winit's Changed<Window> polling with a delayed output assignment.
        app.add_systems(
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
            app.update();
        }
        let mut windows = app
            .world_mut()
            .query_filtered::<&Window, With<PrimaryWindow>>();
        assert_eq!(
            windows.single(app.world()).unwrap().mode,
            WindowMode::Fullscreen(
                MonitorSelection::Entity(output),
                VideoModeSelection::Current
            )
        );
    }

    #[test]
    fn resolution_timeout_preserves_the_pending_backend_selection() {
        use resonance_content::menu_data::GraphicsBackend;
        let (mut app, _) = preview_app();
        app.insert_resource(Time::<Virtual>::default());
        app.world_mut().resource_mut::<Time<Virtual>>().pause();
        app.world_mut()
            .resource_mut::<crate::saves::title::TitleMenu>()
            .0
            .customize
            .draft
            .graphics_backend = GraphicsBackend::Vulkan;
        preview(&mut app, DisplayMode::Windowed, [800, 600], 1);
        app.update();
        assert_eq!(
            app.world()
                .resource::<crate::saves::title::TitleMenu>()
                .0
                .customize
                .draft
                .graphics_backend,
            GraphicsBackend::Vulkan
        );
        assert_eq!(
            app.world()
                .resource::<crate::config::Preferences>()
                .settings
                .graphics_backend,
            GraphicsBackend::Automatic
        );
        age_confirmation(&mut app, 15);
        app.update();
        let state = &app
            .world()
            .resource::<crate::saves::title::TitleMenu>()
            .0
            .customize;
        assert!(state.display_preview.is_none());
        assert_eq!(state.draft.graphics_backend, GraphicsBackend::Vulkan);
        assert_eq!(app.world().resource::<Display>().0, Resolution::default());
    }

    #[test]
    fn resolution_preview_resizes_immediately_and_times_out_without_saving() {
        let (mut app, source) = preview_app();
        app.insert_resource(Time::<Virtual>::default());
        app.world_mut().resource_mut::<Time<Virtual>>().pause();
        preview(&mut app, DisplayMode::Windowed, [800, 600], 1);
        app.update();
        assert_eq!(
            app.world().resource::<Display>().0,
            Resolution {
                width: 800,
                height: 600
            }
        );
        assert_eq!(
            app.world()
                .resource::<Assets<Image>>()
                .get(&source)
                .unwrap()
                .size(),
            UVec2::new(800, 560)
        );
        assert_eq!(
            app.world()
                .resource::<crate::config::Preferences>()
                .settings
                .resolution,
            [640, 480]
        );
        age_confirmation(&mut app, 14);
        app.update();
        assert!(matches!(
            app.world()
                .resource::<crate::saves::title::TitleMenu>()
                .0
                .customize
                .display_preview,
            Some(DisplayPreview {
                remaining_secs: 1,
                ..
            })
        ));
        age_confirmation(&mut app, 15);
        app.update();
        assert_eq!(app.world().resource::<Display>().0, Resolution::default());
        assert_eq!(
            app.world()
                .resource::<Assets<Image>>()
                .get(&source)
                .unwrap()
                .size(),
            UVec2::new(640, 448)
        );
        assert_eq!(
            app.world()
                .resource::<crate::saves::title::TitleMenu>()
                .0
                .customize
                .display_preview,
            None
        );
        assert_eq!(
            app.world()
                .resource::<crate::config::Preferences>()
                .settings
                .resolution,
            [640, 480]
        );
    }

    #[test]
    fn another_preview_reverts_to_the_last_kept_settings_and_abandoned_menus_recover() {
        let (mut app, _) = preview_app();
        preview(&mut app, DisplayMode::Windowed, [800, 600], 1);
        app.update();
        app.world_mut()
            .resource_mut::<crate::saves::title::TitleMenu>()
            .0
            .customize
            .display_preview = None;
        app.update();
        assert!(
            app.world()
                .resource::<InteractiveDisplay>()
                .confirmation
                .is_none()
        );
        preview(&mut app, DisplayMode::Fullscreen, [1024, 768], 2);
        app.update();
        assert!(matches!(
            app.world()
                .resource::<crate::saves::title::TitleMenu>()
                .0
                .customize
                .display_preview,
            Some(DisplayPreview {
                remaining_secs: 15,
                ..
            })
        ));
        age_confirmation(&mut app, 15);
        app.update();
        let state = &app
            .world()
            .resource::<crate::saves::title::TitleMenu>()
            .0
            .customize;
        assert_eq!(state.draft.resolution, [800, 600]);
        assert_eq!(state.draft.display_mode, DisplayMode::Windowed);
        assert_eq!(
            app.world().resource::<Display>().0,
            Resolution {
                width: 800,
                height: 600
            }
        );
        app.world_mut()
            .remove_resource::<crate::saves::title::TitleMenu>();
        app.update();
        assert_eq!(app.world().resource::<Display>().0, Resolution::default());

        // An unconfirmed explicit mode must not replace an existing F1 choice
        // if the menu is discarded before Keep, Revert or timeout.
        let (mut app, window, monitor) = shortcut_app();
        app.insert_resource(crate::saves::title::TitleMenu(customize_menu(default())));
        key(&mut app, window, KeyCode::F1, ButtonState::Pressed, false);
        app.world_mut()
            .resource_mut::<crate::saves::title::TitleMenu>()
            .0
            .ui
            .set_instance(
                "menu::customize_state::row",
                resonance_content::menu_data::DISPLAY_MODE_OPTION as i32,
            );
        menu_press(
            &mut app,
            resonance_game::field::FieldInput {
                direction: [1., 0.],
                ..default()
            },
        );
        assert!(matches!(
            app.world().get::<Window>(window).unwrap().mode,
            WindowMode::Fullscreen(..)
        ));
        app.world_mut()
            .remove_resource::<crate::saves::title::TitleMenu>();
        app.update();
        assert_eq!(
            app.world().get::<Window>(window).unwrap().mode,
            WindowMode::BorderlessFullscreen(MonitorSelection::Entity(monitor))
        );
    }

    #[test]
    fn invalid_display_preview_is_rejected_before_resizing() {
        let (mut app, _) = preview_app();
        preview(&mut app, DisplayMode::Windowed, [8193, 480], 1);
        app.update();
        let menu = &app.world().resource::<crate::saves::title::TitleMenu>().0;
        assert_eq!(menu.customize.draft.resolution, [640, 480]);
        assert!(menu.notice.is_some());
        assert_eq!(app.world().resource::<Display>().0, Resolution::default());
    }

    #[test]
    fn committed_display_settings_resize_targets_and_switch_window_modes() {
        use bevy::window::VideoMode;
        use resonance_content::menu_data::DisplayMode;
        let (mut app, source) = preview_app();
        app.world_mut()
            .remove_resource::<crate::saves::title::TitleMenu>();
        let monitor = app
            .world_mut()
            .spawn(Monitor {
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
            })
            .id();
        let window_id = app
            .world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        app.world_mut()
            .entity_mut(window_id)
            .insert(OnMonitor(monitor));
        let camera = app
            .world_mut()
            .spawn((
                RenderTarget::Image(source.clone().into()),
                Projection::Orthographic(OrthographicProjection::default_2d()),
            ))
            .id();
        let quad = app
            .world_mut()
            .spawn((OutputQuad, Transform::default()))
            .id();
        app.update();
        for selected in [
            DisplayMode::Borderless,
            DisplayMode::Fullscreen,
            DisplayMode::Windowed,
        ] {
            let mut preferences = app.world_mut().resource_mut::<crate::config::Preferences>();
            preferences.settings.display_mode = selected;
            preferences.settings.resolution = [1920, 1080];
            app.update();
            let window = app.world().get::<Window>(window_id).unwrap();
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
            let image = app
                .world()
                .resource::<Assets<Image>>()
                .get(&source)
                .unwrap();
            assert_eq!(image.size(), UVec2::new(1920, 1008));
            let Projection::Orthographic(projection) =
                app.world().get::<Projection>(camera).unwrap()
            else {
                panic!()
            };
            assert!(
                matches!(projection.scaling_mode, ScalingMode::Fixed { width, height }
                if (width - 480. * 1920. / 1080.).abs() < 0.001 && height == 480.)
            );
            assert!(
                (app.world().get::<Transform>(quad).unwrap().scale.x - 4. / 3.).abs() < 0.00001
            );
        }
        // A monitor-dependent request stays pending while its monitor is unknown.
        app.world_mut().entity_mut(window_id).remove::<OnMonitor>();
        app.world_mut()
            .resource_mut::<crate::config::Preferences>()
            .settings
            .display_mode = DisplayMode::Fullscreen;
        app.update();
        assert_eq!(
            app.world().get::<Window>(window_id).unwrap().mode,
            WindowMode::Windowed
        );
        app.world_mut()
            .entity_mut(window_id)
            .insert(OnMonitor(monitor));
        app.update();
        assert!(matches!(app.world().get::<Window>(window_id).unwrap().mode,
            WindowMode::Fullscreen(_, VideoModeSelection::Specific(video)) if video.refresh_rate_millihertz == 144000));
        // An unsupported exclusive mode retains the desktop mode but still renders
        // at the selected size. Returning to windowed restores its requested size.
        app.world_mut()
            .resource_mut::<crate::config::Preferences>()
            .settings
            .resolution = [1280, 960];
        app.world_mut()
            .resource_mut::<crate::config::Preferences>()
            .settings
            .display_mode = DisplayMode::Fullscreen;
        app.update();
        assert_eq!(
            app.world().get::<Window>(window_id).unwrap().mode,
            WindowMode::Fullscreen(
                MonitorSelection::Entity(monitor),
                VideoModeSelection::Current
            )
        );
        app.world_mut()
            .resource_mut::<crate::config::Preferences>()
            .settings
            .display_mode = DisplayMode::Windowed;
        app.update();
        assert_eq!(
            app.world()
                .get::<Window>(window_id)
                .unwrap()
                .resolution
                .physical_size(),
            UVec2::new(1280, 960)
        );
        assert_eq!(
            app.world()
                .resource::<Assets<Image>>()
                .get(&source)
                .unwrap()
                .size(),
            UVec2::new(1280, 896)
        );
    }

    #[test]
    fn display_frames_game_cameras_and_preserves_preview_framing() {
        for size in ["640x480", "1920x1080", "3440x1440"].map(|s| s.parse::<Resolution>().unwrap())
        {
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
                    (pixels.x - width as f32).abs() < 0.01
                        || (pixels.y - height as f32).abs() < 0.01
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
}
