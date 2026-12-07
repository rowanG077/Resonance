//! Headless GPU test scenes with the native renderer and real image readback.
use crate::anti_aliasing::{AntiAliasingCapabilities, AntiAliasingPlugin};
use crate::test_support::TestApp;
use bevy::{
    camera::RenderTarget,
    image::ToExtents,
    mesh::{VertexAttributeValues, skinning::SkinnedMeshInverseBindposes},
    prelude::*,
    render::{
        RenderApp,
        render_resource::*,
        renderer::{RenderDevice, RenderQueue},
    },
};
use resonance_content::menu_data::AntiAliasing;
use std::{
    collections::HashSet,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

/// The portable feature set plus `features`, so software adapters qualify.
pub(crate) fn app(features: wgpu::Features) -> App {
    use bevy::render::{
        RenderPlugin,
        settings::{Backends, WgpuSettings, WgpuSettingsPriority},
    };
    let backends = (if cfg!(target_os = "macos") {
        Backends::METAL
    } else if cfg!(target_os = "windows") {
        Backends::DX12
    } else {
        Backends::VULKAN
    })
    .with_env();
    let plugins = crate::renderer::render_plugins(RenderPlugin {
        render_creation: WgpuSettings {
            backends: Some(backends),
            features,
            priority: WgpuSettingsPriority::WebGPU,
            ..default()
        }
        .into(),
        synchronous_pipeline_compilation: true,
        ..default()
    })
    .set(WindowPlugin {
        primary_window: None,
        exit_condition: bevy::window::ExitCondition::DontExit,
        ..default()
    })
    .disable::<bevy::render::pipelined_rendering::PipelinedRenderingPlugin>()
    .disable::<bevy::winit::WinitPlugin>()
    .disable::<bevy::gilrs::GilrsPlugin>();
    let mut app = App::new();
    app.add_plugins(plugins);
    app
}

pub(crate) fn target(app: &mut App, width: u32, height: u32) -> Handle<Image> {
    app.add_asset(Image::new_target_texture(
        width,
        height,
        crate::renderer::SCENE_COLOR_FORMAT,
        None,
    ))
}

/// Give scene cameras the game's target format and a separate, unused framebuffer.
pub(crate) fn scene(app: &mut App, width: u32, height: u32) -> Handle<Image> {
    let scene = target(app, width, height);
    if !app
        .world()
        .contains_resource::<crate::materials::SurfaceRecords>()
    {
        crate::materials::install_surface_material(app);
    }
    if !app.is_plugin_added::<AntiAliasingPlugin>() {
        app.add_plugins(AntiAliasingPlugin);
    }
    let framebuffer = app.add_asset(Image::new_target_texture(
        1,
        1,
        TextureFormat::Bgra8UnormSrgb,
        None,
    ));
    crate::set_display_targets(
        app.world_mut(),
        scene.clone(),
        RenderTarget::Image(framebuffer.into()),
    );
    scene
}

pub(crate) fn resize(app: &mut App, target: &Handle<Image>, size: UVec2) {
    app.edit_asset(target).resize(size.to_extents());
}

pub(crate) fn rgba(app: &mut App, width: u32, height: u32, pixels: Vec<u8>) -> Handle<Image> {
    app.add_asset(Image::new(
        UVec2::new(width, height).to_extents(),
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8Unorm,
        default(),
    ))
}

pub(crate) fn square(app: &mut App, width: f32) -> Handle<Mesh> {
    app.add_asset(Mesh::from(Rectangle::new(width, width)))
}

/// Scene, overlay and preview cameras share one target and differ in when
/// they clear it. Leave layers, projection and sample count explicit in each case.
pub(crate) fn view(
    target: &Handle<Image>,
    order: isize,
    clear_color: ClearColorConfig,
) -> impl Bundle {
    (
        RenderTarget::Image(target.clone().into()),
        Camera {
            order,
            clear_color,
            ..default()
        },
    )
}

pub(crate) fn modes(app: &App) -> Vec<AntiAliasing> {
    app.read_resource::<AntiAliasingCapabilities>()
        .available_modes()
        .to_vec()
}

pub(crate) fn white(app: &mut App) -> Handle<Image> {
    rgba(app, 1, 1, vec![255; 4])
}

/// A two-unit view of the origin with black margins around a unit draw.
pub(crate) fn unit_view(target: &Handle<Image>, active: bool) -> impl Bundle {
    (
        Camera {
            is_active: active,
            clear_color: Color::BLACK.into(),
            ..default()
        },
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: bevy::camera::ScalingMode::Fixed {
                width: 2.,
                height: 2.,
            },
            ..OrthographicProjection::default_3d()
        }),
        RenderTarget::Image(target.clone().into()),
        Transform::from_xyz(0., 0., 4.).looking_at(Vec3::ZERO, Vec3::Y),
    )
}

pub(crate) fn skinned_quad(app: &mut App) -> Handle<Mesh> {
    let mut mesh = Mesh::from(Rectangle::new(1., 1.));
    let count = mesh.count_vertices();
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_JOINT_INDEX,
        VertexAttributeValues::Uint16x4(vec![[0; 4]; count]),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, vec![[1., 0., 0., 0.]; count]);
    app.add_asset(mesh)
}

pub(crate) fn identity_bindpose(app: &mut App) -> Handle<SkinnedMeshInverseBindposes> {
    app.add_asset(SkinnedMeshInverseBindposes::from(vec![Mat4::IDENTITY]))
}

/// Only the multisampling cases, including the single-sample baseline.
pub(crate) fn msaa_modes(app: &App) -> anyhow::Result<Vec<AntiAliasing>> {
    let modes = app
        .read_resource::<AntiAliasingCapabilities>()
        .available_modes()
        .iter()
        .copied()
        .filter(|mode| {
            matches!(
                mode,
                AntiAliasing::Off | AntiAliasing::Msaa2 | AntiAliasing::Msaa4 | AntiAliasing::Msaa8
            )
        })
        .collect::<Vec<_>>();
    anyhow::ensure!(
        modes.iter().any(|mode| mode.samples() > 1),
        "this test requires native MSAA support"
    );
    Ok(modes)
}

/// Keep explicit frame budgets for cases that observe retained resources and history.
pub(crate) fn advance(app: &mut App, frames: usize, sleep_ms: u64) -> anyhow::Result<()> {
    for _ in 0..frames {
        app.update();
        crate::playthrough::check_exit(app)?;
        if sleep_ms > 0 {
            std::thread::sleep(Duration::from_millis(sleep_ms));
        }
    }
    Ok(())
}

pub(crate) fn render_until(
    app: &mut App,
    message: &str,
    ready: impl Fn(&App) -> bool,
) -> anyhow::Result<()> {
    super::until(120, 1, message, || {
        advance(app, 1, 0)?;
        Ok(ready(app).then_some(()))
    })
}

pub(crate) fn requests(
    app: &App,
    issue: impl FnOnce(&mut crate::gpu_prepare::Report),
) -> crate::gpu_prepare::Shared {
    let owner = crate::gpu_prepare::Shared::new(app.world());
    {
        let mut report = owner.0.lock().unwrap();
        issue(&mut report);
        report.armed = true;
    }
    owner
}

pub(crate) fn warm(
    app: &mut App,
    preparation: &crate::gpu_prepare::Shared,
    message: &str,
) -> anyhow::Result<HashSet<CachedRenderPipelineId>> {
    render_until(app, message, |_| {
        let report = preparation.0.lock().unwrap();
        assert!(report.error.is_none(), "{:?}", report.error);
        report.completed.load(Ordering::Acquire)
    })?;
    Ok(preparation.0.lock().unwrap().pipelines.clone())
}

pub(crate) fn drawn(app: &App) -> &crate::native::Drawn {
    app.sub_app(RenderApp).read_resource()
}

/// Require actual draws. Where recipes were prepared, first use must reuse them.
pub(crate) fn wait_for_draws(
    app: &mut App,
    entities: &[Entity],
    warmed: Option<&HashSet<CachedRenderPipelineId>>,
    context: &str,
) -> anyhow::Result<()> {
    render_until(app, &format!("{context}: draws did not render"), |app| {
        let cache = app.sub_app(RenderApp).read_resource::<PipelineCache>();
        let draws = &drawn(app).draws;
        entities.iter().all(|entity| {
            draws.iter().any(|(draw, pipeline)| {
                if draw.id() != *entity {
                    return false;
                }
                if let Some(warmed) = warmed {
                    assert!(
                        warmed.contains(pipeline),
                        "{context}: first use compiled {pipeline:?}"
                    );
                }
                cache.get_render_pipeline(*pipeline).is_some()
            })
        })
    })
}

pub(crate) fn wait_for_smaa(app: &mut App, mode: AntiAliasing, size: UVec2) -> anyhow::Result<()> {
    render_until(app, "SMAA render resources were not prepared", |app| {
        crate::native::render::smaa_ready(app, mode, size)
    })
}

/// Capture the real rendered image; each call waits for its own GPU readback.
/// A channel per request keeps successive or in-flight readbacks independent.
pub(crate) fn readback(app: &mut App, target: RenderTarget) -> std::sync::mpsc::Receiver<Image> {
    use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
    let (send, receive) = std::sync::mpsc::channel();
    app.world_mut()
        .spawn(Screenshot(target))
        .observe(move |event: On<ScreenshotCaptured>| {
            let _ = send.send(event.image.clone());
        });
    receive
}

pub(crate) fn capture(app: &mut App, target: &Handle<Image>) -> anyhow::Result<image::RgbaImage> {
    let receive = readback(app, RenderTarget::Image(target.clone().into()));
    let image = super::until(120, 1, "GPU readback timed out", || {
        advance(app, 1, 0)?;
        Ok(receive.try_recv().ok())
    })?;
    Ok(image.try_into_dynamic()?.to_rgba8())
}

pub(crate) fn read_rows(
    world: &World,
    mut encoder: CommandEncoder,
    texture: &Texture,
) -> anyhow::Result<Vec<u8>> {
    let device = world.resource::<RenderDevice>();
    let size = texture.size();
    let (block_width, block_height) = texture.format().block_dimensions();
    let rows = size.height.div_ceil(block_height);
    let bytes = texture
        .format()
        .block_copy_size(None)
        .expect("color texture");
    let pitch = (size.width.div_ceil(block_width) * bytes)
        .next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let readback = device.create_buffer(&BufferDescriptor {
        label: None,
        size: u64::from(pitch) * u64::from(rows),
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        TexelCopyBufferInfo {
            buffer: &readback,
            layout: TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(pitch),
                rows_per_image: Some(rows),
            },
        },
        size,
    );
    world.resource::<RenderQueue>().submit([encoder.finish()]);
    readback
        .slice(..)
        .map_async(MapMode::Read, |result| result.unwrap());
    device.poll(wgpu::PollType::wait_indefinitely())?;
    Ok(readback.slice(..).get_mapped_range()?.to_vec())
}

/// Software GPUs can exceed the scenario recorder's normal startup budget.
/// Keep gameplay paused until the restored field and resident assets are ready.
pub(crate) fn warm_field(app: &mut App, sleep_ms: u64) -> anyhow::Result<()> {
    let began = Instant::now();
    super::finish_app(app)?;
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        Duration::ZERO,
    ));
    loop {
        anyhow::ensure!(began.elapsed().as_secs() < 180, "field warmup timed out");
        app.update();
        crate::playthrough::check_exit(app)?;
        if app
            .world()
            .get_resource::<crate::new_game::Session>()
            .is_some_and(|s| s.is_field() && s.ready_for_field)
            && app
                .read_resource::<crate::loading::Resident>()
                .active
                .load(Ordering::Acquire)
            && crate::new_game::scene_ready(app.world_mut())
        {
            return Ok(());
        }
        if sleep_ms > 0 {
            std::thread::sleep(Duration::from_millis(sleep_ms));
        }
    }
}

/// Use the game's held-frame capture and require exactly one successful write.
pub(crate) fn capture_held(
    app: &mut App,
    path: impl Into<std::path::PathBuf>,
) -> anyhow::Result<()> {
    let writes = Arc::new(crate::screenshot::Writes::default());
    crate::new_game_capture::screenshot_held(app, path.into(), &writes)?;
    assert!(!writes.failed.load(Ordering::Acquire));
    assert_eq!(writes.written.load(Ordering::Acquire), 1);
    Ok(())
}
