use super::*;
use crate::native::MeshMaterial2d;
use crate::test_support::gpu;
use crate::test_support::prelude::*;

/// SMAA (or S2x) on the native frame: a white quad over a red clear, a green
/// UI glyph that SMAA must not filter, a resize and three simultaneous target
/// sizes retaining their GPU resources. Returns false when the adapter does
/// not support `mode`.
fn render_native_scene(mode: AntiAliasing) -> anyhow::Result<bool> {
    use bevy::camera::visibility::RenderLayers;
    const SIZE: u32 = 96;
    let mut app = gpu::app(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES);
    app.add_plugins(super::super::AntiAliasingPlugin);
    let target = gpu::scene(&mut app, SIZE, SIZE);
    crate::test_support::finish_app(&mut app)?;
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        std::time::Duration::ZERO,
    ));
    app.update();
    let caps = app.read_resource::<super::super::AntiAliasingCapabilities>();
    if !caps.supports(mode) {
        return Ok(false);
    }
    app.edit_resource::<super::super::AntiAliasingSettings>().0 = mode;
    let white = gpu::white(&mut app);
    app.spawn_node((
        Camera3d::default(),
        gpu::view(&target, 0, Color::srgb(1., 0., 0.).into()),
    ));
    // Preview and reflection cameras can keep sizes different from the scene
    // after a live resolution change. Both remain active under the menu.
    let offscreen_sizes = [UVec2::new(80, 64), UVec2::splat(48)];
    for (index, size) in offscreen_sizes.into_iter().enumerate() {
        let image = gpu::target(&mut app, size.x, size.y);
        app.spawn_node((
            Camera3d::default(),
            gpu::view(&image, -10 + index as isize, default()),
            crate::native::Offscreen,
        ));
    }
    // The title particles draw their texture with a fourfold gain: white.
    let mut glow = crate::glow::stream(white.clone());
    glow.pose = Transform::from_xyz(0., 0., -2.)
        .with_rotation(Quat::from_rotation_z(0.31))
        .into();
    let mut vertices = crate::weapon_geometry::Vertices::default();
    vertices.billboard(
        [
            [-0.5, 0.5, 0.],
            [0.5, 0.5, 0.],
            [0.5, -0.5, 0.],
            [-0.5, -0.5, 0.],
        ],
        [0., 0., 1., 1.],
        [1.; 4],
    );
    glow.draws()[0].update(&mut vertices);
    app.spawn_node(glow);
    let glyph = gpu::square(&mut app, 12.);
    let green = app.add_asset(
        crate::menu_backdrop::Material::visible(white).with_cover(Vec4::new(0., 1., 0., 1.)),
    );
    let ui_layer = RenderLayers::layer(1);
    app.spawn_node((
        Mesh2d(glyph),
        MeshMaterial2d(green),
        Transform::from_xyz(-32., 32., 0.),
        ui_layer.clone(),
    ));
    app.spawn_node((
        Camera2d,
        Msaa::Off,
        gpu::view(&target, 1, ClearColorConfig::None),
        ui_layer,
    ));
    for size in [UVec2::splat(SIZE), UVec2::new(128, 80)] {
        gpu::resize(&mut app, &target, size);
        gpu::advance(&mut app, 40, 2)?;
        gpu::wait_for_smaa(&mut app, mode, size)?;
        let textures = |app: &App| {
            crate::native::render::smaa(app)
                .unwrap()
                .0
                .iter()
                .map(|view| {
                    (
                        view.size,
                        [
                            view.passes.edges.texture().clone(),
                            view.passes.stencil.texture().clone(),
                            view.passes.weights.texture().clone(),
                        ],
                    )
                })
                .collect::<Vec<_>>()
        };
        let retained = textures(&app);
        for expected in offscreen_sizes.into_iter().chain([size]) {
            retained
                .iter()
                .any(|(size, _)| *size == expected)
                .require_with(|| {
                    format!("{mode:?}: simultaneous SMAA target {expected:?} was evicted")
                })?;
        }
        for _ in 0..8 {
            app.update();
            crate::playthrough::check_exit(&app)?;
            (textures(&app) == retained).require_with(|| {
                format!(
                    "{mode:?}: SMAA textures changed while all three target sizes stayed active"
                )
            })?;
        }
        let image = gpu::capture(&mut app, &target)?;
        (image.dimensions() == (size.x, size.y)).require("resize failed")?;
        image
            .get_pixel(size.x / 2, size.y / 2)
            .0
            .iter()
            .all(|channel| *channel >= 254)
            .require_with(|| {
                format!(
                    "{mode:?} {size:?}: failed to render opaque geometry: {:?}",
                    image.get_pixel(size.x / 2, size.y / 2).0
                )
            })?;
        (image
            .enumerate_pixels()
            // Keep the UI square out of the scene-edge check. Filtering
            // that square must not masquerade as smoothing the geometry.
            .filter(|(x, y, p)| {
                (*x > size.x / 2 - 24 || *y > size.y / 2 - 24) && p.0[1] > 1 && p.0[1] < 254
            })
            .count()
            > 10)
            .require_with(|| format!("{mode:?}: SMAA did not smooth the scene edge"))?;
        (image.get_pixel(0, 0).0 == [255, 0, 0, 255])
            .require_with(|| format!("{mode:?}: lost the scene clear color"))?;
        let glyph_center = UVec2::new(size.x / 2 - 32, size.y / 2 - 32);
        for y in glyph_center.y - 7..=glyph_center.y + 6 {
            for x in glyph_center.x - 7..=glyph_center.x + 6 {
                let inside = (glyph_center.x - 6..glyph_center.x + 6).contains(&x)
                    && (glyph_center.y - 6..glyph_center.y + 6).contains(&y);
                let expected = if inside {
                    [0, 255, 0, 255]
                } else {
                    [255, 0, 0, 255]
                };
                (image.get_pixel(x, y).0 == expected).require_with(|| {
                    format!(
                        "{mode:?}: UI edge ({x}, {y}) was filtered: {:?}, expected {expected:?}",
                        image.get_pixel(x, y).0
                    )
                })?;
            }
        }
    }
    app.edit_resource::<super::super::AntiAliasingSettings>().0 = AntiAliasing::Off;
    app.update();
    crate::native::render::smaa(&app)
        .unwrap()
        .0
        .is_empty()
        .require_with(|| format!("{mode:?}: disabling SMAA retained its render textures"))?;
    Ok(true)
}
#[test]
#[ignore = "requires a GPU; validates SMAA and S2x edges, UI, resize and three-target resource reuse"]
fn native_smaa_smooths_the_scene_and_keeps_ui() -> anyhow::Result<()> {
    for mode in [
        AntiAliasing::SmaaLow,
        AntiAliasing::SmaaMedium,
        AntiAliasing::SmaaHigh,
        AntiAliasing::SmaaUltra,
    ] {
        render_native_scene(mode)?.require_with(|| format!("{mode:?} must be supported"))?;
    }
    // S2x needs two-sample MSAA, which software adapters may lack.
    if !render_native_scene(AntiAliasing::SmaaS2x)? {
        println!("S2x unsupported on this adapter; skipped");
    }
    Ok(())
}
#[test]
fn all_spatial_shader_variants_validate() {
    let (shaders, mut cache) = crate::FrameShaders::validation();
    for handle in [&shaders.smaa, &shaders.spatial_io] {
        for mode in [
            AntiAliasing::SmaaLow,
            AntiAliasing::SmaaMedium,
            AntiAliasing::SmaaHigh,
            AntiAliasing::SmaaUltra,
            AntiAliasing::SmaaS2x,
        ] {
            for srgb in [false, true] {
                for phase in [
                    "SMAA_EDGE_DETECTION",
                    "SMAA_BLENDING_WEIGHT_CALCULATION",
                    "SMAA_NEIGHBORHOOD_BLENDING",
                    "SPLIT_SAMPLES",
                ] {
                    let mut defs = vec![phase.into(), Smaa(mode).preset().into()];
                    if mode == AntiAliasing::SmaaS2x {
                        defs.push("SMAA_S2X".into());
                    }
                    if srgb {
                        defs.push("SMAA_INPUT_SRGB".into());
                    }
                    cache
                        .get(0, handle.id(), &defs)
                        .unwrap_or_else(|error| panic!("{mode:?} {phase} sRGB={srgb}: {error:?}"));
                }
            }
        }
    }
}
