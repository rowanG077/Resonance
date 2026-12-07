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
use resonance_content::menu_data::DisplayMode;
#[cfg(test)]
use resonance_content::menu_data::{AntiAliasing, CustomizeSettings};
use resonance_content::{HEIGHT, SCENE_HEIGHT, WIDTH};

#[cfg(test)]
#[path = "display_gpu_tests.rs"]
mod gpu_tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Resolution {
    pub width: u32,
    pub height: u32,
}
impl From<[u32; 2]> for Resolution {
    fn from([width, height]: [u32; 2]) -> Self {
        Self { width, height }
    }
}
impl Default for Resolution {
    fn default() -> Self {
        [WIDTH, HEIGHT].into()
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
    pub(crate) fn ui_projection(self) -> Projection {
        let Vec2 {
            x: width,
            y: height,
        } = self.ui_size();
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::Fixed { width, height },
            ..OrthographicProjection::default_2d()
        })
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
    confirmation: Option<(MenuOwner, u64, std::time::Instant)>,
    fullscreen_mode: Option<DisplayMode>,
    /// Confirmed session override; pending display modes belong to Customize.
    shortcut_mode: Option<DisplayMode>,
    menu: Option<MenuOwner>,
}

/// Apply host display changes before fixed updates and camera target preparation.
pub(super) fn install(app: &mut App) {
    app.add_systems(
        PreUpdate,
        preview_preferences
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
    fn toggle(&mut self, current: DisplayMode) -> DisplayMode {
        // Remember the visible variant before cancelling an unconfirmed mode.
        let next = if current == DisplayMode::Windowed {
            self.fullscreen_mode.unwrap_or(DisplayMode::Borderless)
        } else {
            self.fullscreen_mode = Some(current);
            DisplayMode::Windowed
        };
        self.shortcut_mode = Some(next);
        next
    }

    /// Keep a wall clock for the active revision. Pausing, changing game
    /// speed or running several fixed ticks cannot stretch a preview.
    fn remaining(&mut self, owner: MenuOwner, revision: u64) -> u8 {
        use resonance_game::menu::customize::DISPLAY_CONFIRMATION_SECONDS;
        use std::time::{Duration, Instant};
        let confirmation = self
            .confirmation
            .get_or_insert_with(|| (owner, revision, Instant::now()));
        if (confirmation.0, confirmation.1) != (owner, revision) {
            *confirmation = (owner, revision, Instant::now());
        }
        Duration::from_secs(DISPLAY_CONFIRMATION_SECONDS.into())
            .saturating_sub(confirmation.2.elapsed())
            .as_secs_f64()
            .ceil() as u8
    }

    fn preview(
        &mut self,
        owner: MenuOwner,
        menu: &mut Mut<resonance_game::menu::Menu>,
        monitor: Option<&Monitor>,
        limit: u32,
        toggle: bool,
    ) {
        // Map without marking. Polling a still menu must not invalidate predictions.
        if self.menu != Some(owner) {
            menu.customize.display_mode_override = self.shortcut_mode;
            self.menu = Some(owner);
        }
        if toggle {
            // Derive intent first: F1 must exit an unconfirmed fullscreen mode.
            let mode = self.toggle(menu.customize.display_mode());
            menu.customize.revert_display_change();
            menu.customize.display_mode_override = Some(mode);
            self.confirmation = None;
        }
        let size = menu.customize.draft.resolution;
        let (choices, native) = monitor_resolutions(monitor, size, limit);
        if menu.customize.resolution_choices() != choices
            || menu.customize.native_resolution() != native
        {
            menu.customize.set_resolution_choices(choices, native);
        }
        if let Some(preview) = &menu.customize.display_preview {
            let remaining = self.remaining(owner, preview.revision);
            let invalid = Resolution::from(size).validate(limit).is_err();
            if invalid || remaining == 0 {
                menu.customize.revert_display_change();
                if invalid {
                    let labels = menu.customize_data().map_or_else(
                        |_| &resonance_content::options::engine().labels,
                        |data| &data.document.labels,
                    );
                    menu.notice = labels.get("display_unsupported").cloned();
                }
            } else {
                self.shortcut_mode = preview.previous.mode_override;
                if remaining != preview.remaining_secs {
                    menu.customize
                        .display_preview
                        .as_mut()
                        .unwrap()
                        .remaining_secs = remaining;
                }
                return;
            }
        }
        self.confirmation = None;
        self.shortcut_mode = menu.customize.display_mode_override;
    }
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
    choices.retain(|&size| Resolution::from(size).validate(limit.min(8192)).is_ok());
    choices.sort_unstable();
    choices.dedup();
    let native = native.filter(|size| choices.contains(size));
    (choices, native)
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
    preferences: Res<'w, crate::config::Preferences>,
    aa: ResMut<'w, crate::anti_aliasing::AntiAliasingSettings>,
    display: ResMut<'w, Display>,
    targets: Res<'w, Targets>,
    images: ResMut<'w, Assets<Image>>,
    outputs: ResMut<'w, Assets<crate::materials::TitleOutput>>,
}

/// Shortcuts and the active draft select the settings for this frame.
/// Apply the selection before fixed ticks, without storing a second preview.
/// Menu-only callers can prepare monitor choices without a window or renderer.
#[allow(clippy::too_many_arguments)]
pub(super) fn preview_preferences(
    mut applied: ResMut<InteractiveDisplay>,
    session: Option<ResMut<crate::new_game::Session>>,
    title: Option<ResMut<crate::saves::title::TitleMenu>>,
    input: Option<Res<crate::input::HostInput>>,
    output: Option<DisplayOutput>,
    mut windows: PrimaryWindows<'_, '_>,
    monitors: Query<&Monitor>,
    device: Option<Res<bevy::render::renderer::RenderDevice>>,
) {
    let window = windows.single_mut().ok();
    let monitor_entity = window.as_ref().and_then(|(_, on, _)| on.map(|m| m.0));
    let monitor = monitor_entity.and_then(|id| monitors.get(id).ok().map(|m| (id, m)));
    let limit = device
        .as_ref()
        .map_or(8192, |device| device.limits().max_texture_dimension_2d);
    let toggle =
        input.is_some_and(|i| i.pressed(resonance_content::input::StandardAction::Fullscreen));
    let mut menu = crate::input::active_menu(
        session.and_then(|s| s.filter_map_unchanged(|session| session.menu_mut())),
        title.map(|t| t.map_unchanged(|title| &mut title.0)),
    )
    .filter(|(_, menu)| menu.page() == resonance_game::menu::Page::Customize);
    if let Some((owner, menu)) = &mut menu {
        applied.preview(*owner, menu, monitor.map(|(_, m)| m), limit, toggle);
    } else {
        applied.confirmation = None;
        applied.menu = None;
        if toggle && let Some(output) = &output {
            let current = applied
                .shortcut_mode
                .unwrap_or(output.preferences.settings.display_mode);
            applied.toggle(current);
        }
    }
    let (Some((mut window, _, handle)), Some(output)) = (window, output) else {
        return;
    };
    let DisplayOutput {
        preferences,
        mut aa,
        mut display,
        targets,
        mut images,
        mut outputs,
    } = output;
    let (settings, selected) = match &menu {
        Some((_, menu)) => (&menu.customize.draft, menu.customize.display_mode()),
        None => (
            &preferences.settings,
            applied
                .shortcut_mode
                .unwrap_or(preferences.settings.display_mode),
        ),
    };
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
    let desired = (selected, settings.resolution);
    if selected != DisplayMode::Windowed {
        applied.fullscreen_mode = Some(selected);
    }
    // Monitor information can arrive after the first window frame. Re-select
    // the exclusive video mode when it becomes available or the window moves.
    if applied.applied == Some(desired) && applied.monitor == monitor_entity {
        return;
    }
    let size = Resolution::from(desired.1);
    if let Err(error) = size.validate(limit) {
        error!("Display settings could not be applied: {error:#}");
        applied.applied = Some(desired);
        applied.monitor = monitor_entity;
        return;
    }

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
    let size = Resolution::from([960, 720]);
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
            targets.spawn_output(&mut commands, &mut meshes, &mut outputs, None);
        },
    );
}

#[derive(Resource)]
pub(super) struct Targets {
    pub source: Handle<Image>,
    pub output: Option<Handle<Image>>,
}
pub(crate) fn layer_camera(
    target: RenderTarget,
    layer: usize,
    order: isize,
    is_active: bool,
    clear_color: ClearColorConfig,
) -> impl Bundle {
    (
        Camera2d,
        Msaa::Off,
        Camera {
            order,
            is_active,
            clear_color,
            ..default()
        },
        target,
        RenderLayers::layer(layer),
    )
}

impl Targets {
    /// Scene art is combined in encoded color space, then converted once for display.
    pub(super) fn new(images: &mut Assets<Image>, size: Resolution, offscreen: bool) -> Self {
        let mut target = |height, format, sampler| {
            let mut image = Image::new_target_texture(size.width, height, format, None);
            image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
            if let Some(sampler) = sampler {
                image.sampler = sampler;
            }
            images.add(image)
        };
        use TextureFormat::{Bgra8Unorm, Bgra8UnormSrgb};
        let output = offscreen.then(|| target(size.height, Bgra8UnormSrgb, None));
        let source = target(
            size.scene_height(),
            Bgra8Unorm,
            Some(ImageSampler::linear()),
        );
        Self { source, output }
    }

    /// Both full-screen startup layers use the same alignment, order and black clear.
    pub(super) fn intro(
        &self,
        commands: &mut Commands,
        layer: usize,
        active: bool,
        quad: impl Bundle,
        marker: impl Component,
    ) {
        commands.spawn((quad, RenderLayers::layer(layer)));
        commands.spawn((
            layer_camera(
                RenderTarget::Image(self.source.clone().into()),
                layer,
                -2,
                active,
                Color::BLACK.into(),
            ),
            Resolution::default().ui_projection(),
            crate::camera::overlay_alignment(),
            marker,
        ));
    }

    fn camera(camera: Camera, target: RenderTarget) -> impl Bundle {
        (
            Camera2d,
            Tonemapping::Linear,
            Msaa::Off,
            camera,
            target,
            Resolution::default().ui_projection(),
        )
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
        let target = RenderTarget::Image(self.source.clone().into());
        commands.spawn((
            Self::camera(camera, target),
            crate::FieldOverlayCamera,
            crate::camera::overlay_alignment(),
        ));
    }

    pub(super) fn spawn_output(
        &self,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        outputs: &mut Assets<crate::materials::TitleOutput>,
        camera: Option<Camera>,
    ) -> (Entity, Entity) {
        let camera = camera.unwrap_or_else(|| Camera {
            order: 1,
            ..default()
        });
        let target = self
            .output
            .clone()
            .map(|image| RenderTarget::Image(image.into()))
            .unwrap_or_default();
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
            .spawn((Self::camera(camera, target), RenderLayers::layer(2)))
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
        let (quad, output_camera) = targets.spawn_output(commands, meshes, outputs, None);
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
            && let Some(p) = p.get_mut::<super::camera::SceneProjection>()
            && p.1 == super::camera::Framing::Scene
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
