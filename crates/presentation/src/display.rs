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
use raw_window_handle::RawDisplayHandle;
use resonance_content::menu_data::{AntiAliasing, CustomizeSettings, DisplayMode};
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
    fn constraints(self) -> WindowResizeConstraints {
        WindowResizeConstraints {
            min_width: self.width as f32,
            max_width: self.width as f32,
            min_height: self.height as f32,
            max_height: self.height as f32,
        }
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
        resize_constraints: size.constraints(),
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
    applied: Option<(DisplayMode, [u32; 2])>,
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
    display_mode: DisplayMode,
    resolution: [u32; 2],
    anti_aliasing: AntiAliasing,
    vsync: bool,
}

impl GraphicsPreview {
    fn new(settings: &CustomizeSettings, mode: Option<DisplayMode>) -> Self {
        Self {
            display_mode: mode.unwrap_or(settings.display_mode),
            resolution: settings.resolution,
            anti_aliasing: settings.anti_aliasing,
            vsync: settings.vsync,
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
    display.preview = Some(GraphicsPreview::new(
        &menu.customize.draft,
        menu.customize.display_mode_override,
    ));
}

fn mode(
    selected: DisplayMode,
    size: [u32; 2],
    monitor: Option<(Entity, &Monitor)>,
    wayland: bool,
) -> Option<WindowMode> {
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
    let settings = applied
        .preview
        .unwrap_or_else(|| GraphicsPreview::new(&preferences.settings, applied.shortcut_mode));
    aa.set_if_neq(crate::anti_aliasing::AntiAliasingSettings(
        settings.anti_aliasing,
    ));
    let present_mode = if settings.vsync {
        PresentMode::Fifo
    } else {
        PresentMode::AutoNoVsync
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
    window.resize_constraints = size.constraints();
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
mod tests;
