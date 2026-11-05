//! UI slices must join without holes or neighboring atlas pixels in every AA mode.
use super::super::{Surface, UiInterpolation};
use super::*;
use crate::anti_aliasing::{AntiAliasingCapabilities, AntiAliasingPlugin, AntiAliasingSettings};
use crate::native::MeshMaterial2d;
use crate::test_support::gpu;
use anyhow::Result;
use bevy::{
    camera::{RenderTarget, ScalingMode, visibility::RenderLayers},
    image::{ImageSampler, ToExtents},
    prelude::*,
    render::render_resource::{TextureDimension, TextureFormat},
};
use resonance_content::menu_data::AntiAliasing;

#[test]
#[ignore = "requires a GPU; checks dialogue masks and scaled atlas joins with SMAA and MSAA"]
fn dialogue_slices_have_no_aa_seams() -> Result<()> {
    let mut app = gpu::app(default());
    app.add_plugins(AntiAliasingPlugin);
    super::super::install(&mut app);
    let target = gpu::scene(&mut app, 64, 48);
    crate::gpu_prepare::install(&mut app);
    crate::test_support::finish_app(&mut app)?;
    app.update();
    let modes = app
        .world()
        .resource::<AntiAliasingCapabilities>()
        .available_modes()
        .to_vec();
    anyhow::ensure!(
        modes.contains(&AntiAliasing::SmaaUltra),
        "SMAA must be covered"
    );
    let white = gpu::rgba(&mut app, 1, 1, vec![255; 4]);
    let mut pattern = Image::new(
        UVec2::splat(2).to_extents(),
        TextureDimension::D2,
        vec![
            255, 255, 255, 255, 255, 255, 255, 0, 255, 255, 255, 0, 255, 255, 255, 255,
        ],
        TextureFormat::Rgba8Unorm,
        default(),
    );
    pattern.sampler = ImageSampler::nearest();
    let pattern = app.world_mut().resource_mut::<Assets<Image>>().add(pattern);
    // Use the production scene -> SMAA -> UI order. SMAA deliberately does
    // not filter the UI; its one-sample atlas joins still have to be seamless.
    let scene = app
        .world_mut()
        .spawn((
            Camera3d::default(),
            RenderTarget::Image(target.clone().into()),
            RenderLayers::layer(1),
            Camera {
                clear_color: Color::BLACK.into(),
                ..default()
            },
        ))
        .id();
    let ui = app
        .world_mut()
        .spawn((
            Camera2d,
            Msaa::Off,
            RenderTarget::Image(target.clone().into()),
            Camera {
                order: 1,
                clear_color: ClearColorConfig::None,
                ..default()
            },
            Projection::Orthographic(OrthographicProjection {
                scaling_mode: ScalingMode::Fixed {
                    width: 64.,
                    height: 48.,
                },
                ..OrthographicProjection::default_2d()
            }),
        ))
        .id();
    // Both slices are white, so their interior union must stay white. A dark
    // horizontal seam means the fill was discarded where no border sample drew.
    let seam = [292., 220., 348., 224.75];
    let textured = [296.3, 230.2, 344.6, 252.7];
    let mask = Coverage {
        count: 2,
        quads: [(seam, 2.), (textured, 0.)]
            .map(|(rect, atlas)| Quad {
                rect,
                uv: [0., 0., 1., 1.],
                properties: [atlas, 1., 0., 0.],
            })
            .into(),
    };
    let mut layers = Vec::new();
    for (rect, coverage, source, size, interpolation) in [
        (
            [292., 220., 348., 260.],
            mask,
            white.clone(),
            [1, 1],
            UiInterpolation::Sample,
        ),
        (
            seam,
            Coverage::default(),
            white.clone(),
            [1, 1],
            UiInterpolation::Sample,
        ),
        (
            textured,
            Coverage::default(),
            pattern.clone(),
            [2, 2],
            UiInterpolation::Sample,
        ),
        (
            [292., 260., 348., 264.],
            Coverage::default(),
            pattern.clone(),
            [2, 2],
            UiInterpolation::Center,
        ),
    ] {
        let mut batch = Batch::default();
        batch.quad(rect, [0., 0., size[0] as f32, size[1] as f32], [1.; 4]);
        let geometry = batch.geometry(size);
        let material = app
            .world_mut()
            .resource_mut::<Assets<Surface>>()
            .add(Surface {
                frame_mask: pattern.clone(),
                color_mask: white.clone(),
                coverage,
                interpolation,
                ..Surface::plain(source)
            });
        layers.push((batch, geometry, size, material));
    }
    // Nearest-filtered tiles must not read colored or transparent neighbors
    // when a subpixel join puts the pixel center outside the covered primitive.
    // Linear-filtered cells must also stay isolated when magnification places
    // a pixel center less than half a texel from a cell boundary. Native-scale
    // testing alone misses this: single-sample UI has an exact texel-center hit.
    for (coordinates, physical, sampler, [top, bottom], edges, clipped) in [
        (
            [3, 1],
            [3, 1],
            ImageSampler::nearest(),
            [217., 219.],
            [292., 320.25, 348.],
            false,
        ),
        (
            [26, 1],
            [26, 1],
            ImageSampler::linear(),
            [219., 220.],
            [292., 316., 340.],
            false,
        ),
        (
            [26, 4],
            [13, 2],
            ImageSampler::linear(),
            [254., 256.],
            [292., 314., 336.],
            false,
        ),
        (
            [26, 4],
            [52, 8],
            ImageSampler::linear(),
            [256., 258.],
            [292., 314., 336.],
            false,
        ),
        // The second strip is clipped; the first keeps the same source UVs.
        (
            [1, 4],
            [1, 4],
            ImageSampler::linear(),
            [257., 261.],
            [288., 290., 292.],
            true,
        ),
    ] {
        let mut tile = Image::new_fill(
            UVec2::from_array(physical).to_extents(),
            TextureDimension::D2,
            &[255; 4],
            TextureFormat::Rgba8Unorm,
            default(),
        );
        let replacement = coordinates != physical;
        let left = if clipped {
            0.
        } else if replacement {
            2.
        } else {
            1.
        };
        let right = coordinates[0] as f32 - left;
        let first = (left * physical[0] as f32 / coordinates[0] as f32) as u32;
        let end = (right * physical[0] as f32 / coordinates[0] as f32) as u32;
        let pixels = tile.data.as_mut().unwrap();
        for (i, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = i as u32 % physical[0];
            if clipped {
                pixel[..3].fill(if i < 2 { 0 } else { 255 });
            } else if x < first {
                pixel.copy_from_slice(&[255, 0, 255, 255]);
            } else if x >= end {
                pixel[3] = 0;
            } else if physical[0] > coordinates[0] && (x == first || x == end - 1) {
                // A doubled replacement must retain its first/last physical
                // texel, rather than flattening an entire coordinate texel.
                pixel.copy_from_slice(&[0, 0, 0, 255]);
            }
        }
        tile.sampler = sampler;
        let tile = app.world_mut().resource_mut::<Assets<Image>>().add(tile);
        let surface = super::super::battle_ui::test_tiled_surface(tile, coordinates);
        let material = app
            .world_mut()
            .resource_mut::<Assets<Surface>>()
            .add(surface);
        let mut tiled = Batch::default();
        for (index, edge) in edges.windows(2).enumerate() {
            let [u0, u1] = if replacement && index == 1 {
                [right, left]
            } else {
                [left, right]
            };
            tiled.quad(
                [edge[0], top, edge[1], bottom],
                [u0, 0., u1, coordinates[1] as f32],
                [1.; 4],
            );
        }
        if clipped {
            tiled.clip_vertical(4, 240. - (top + 1.25), 240. - bottom);
        }
        let geometry = tiled.geometry(coordinates);
        layers.push((tiled, geometry, coordinates, material));
    }
    // UI preparation has no Mesh asset. Warm every recipe before any draw
    // entity exists, then verify the pipelines selected by its actual draws.
    let preparation = crate::gpu_prepare::Shared::new(app.world());
    {
        let surfaces = app.world().resource::<Assets<Surface>>();
        let mut report = preparation.0.lock().unwrap();
        for (_, _, _, material) in &layers {
            for mode in &modes {
                report.prepare(
                    crate::gpu_prepare::View::Field,
                    None,
                    surfaces.get(material).unwrap(),
                    true,
                    Some(mode.samples()),
                );
            }
        }
        report.armed = true;
    }
    let warmed = gpu::warm(&mut app, &preparation, "UI recipes did not prewarm")?;
    let entities: Vec<_> = layers
        .iter()
        .enumerate()
        .map(|(index, (_, geometry, _, material))| {
            app.world_mut()
                .spawn((
                    geometry.clone(),
                    MeshMaterial2d(material.clone()),
                    Transform::from_xyz(0., 0., index as f32),
                ))
                .id()
        })
        .collect();
    for size in [UVec2::new(64, 48), UVec2::new(96, 72), UVec2::new(160, 120)] {
        gpu::resize(&mut app, &target, size);
        for opacity in [1.0f32, 0.5] {
            for (batch, geometry, size, material) in &mut layers {
                for color in &mut batch.colors {
                    color[3] = opacity;
                }
                geometry.replace(batch.vertices(*size));
                let mut materials = app.world_mut().resource_mut::<Assets<Surface>>();
                let coverage = &mut materials.get_mut(material.id()).unwrap().coverage;
                for quad in &mut Arc::make_mut(&mut coverage.quads)[..coverage.count] {
                    quad.properties[1] = opacity;
                }
            }
            let mut baseline = None;
            for &mode in &modes {
                app.world_mut().resource_mut::<AntiAliasingSettings>().0 = mode;
                gpu::wait_for_draws(&mut app, &entities, Some(&warmed), &format!("{mode:?} UI"))?;
                for camera in [scene, ui] {
                    anyhow::ensure!(
                        app.world().get::<Msaa>(camera).unwrap().samples() == mode.samples(),
                        "{mode:?}: camera did not use the requested sample count"
                    );
                }
                gpu::wait_for_smaa(&mut app, mode, size)?;
                let image = gpu::capture(&mut app, &target)?;
                if size == UVec2::new(64, 48) && opacity == 1. && mode == AntiAliasing::Off {
                    for _ in 0..4 {
                        app.update();
                        crate::playthrough::check_exit(&app)?;
                        let geometry = &gpu::drawn(&app).geometry;
                        anyhow::ensure!(geometry.ui_vertices > 0, "no UI geometry was rendered");
                        anyhow::ensure!(
                            geometry.ui_copied_vertices == 0 && geometry.ui_upload_bytes == 0,
                            "unchanged UI copied {} vertices and uploaded {} bytes",
                            geometry.ui_copied_vertices,
                            geometry.ui_upload_bytes
                        );
                    }
                }
                if let Some(directory) = std::env::var_os("RESONANCE_AA_CAPTURE_DIR") {
                    let directory = std::path::Path::new(&directory);
                    std::fs::create_dir_all(directory)?;
                    image.save(
                        directory.join(format!("{mode:?}-{}x{}-{opacity}.png", size.x, size.y)),
                    )?;
                }
                let scale = size.x as f32 / 64.;
                let expected = (opacity * 255.).round() as u8;
                // Clipping moves the quad's triangle diagonal. MSAA centroid
                // UVs can therefore differ even in a fully covered quad pixel.
                // Pixel-center equality isolates the source-bound regression.
                if mode.samples() == 1 {
                    let y = (42.25 * scale - 0.5).ceil() as u32;
                    let reference = image.get_pixel(scale as u32, y).0;
                    let clipped = image.get_pixel((3. * scale) as u32, y).0;
                    anyhow::ensure!(
                        clipped
                            .iter()
                            .zip(reference)
                            .all(|(actual, expected)| actual.abs_diff(expected) <= 1),
                        "{mode:?}, {size:?}, opacity={opacity}: clipping changed atlas sampling at row {y}: {clipped:?}, reference {reference:?}"
                    );
                }
                let px = |x: f32| (x * scale) as u32;
                let check = |x, y, level: u8, case: &str| -> Result<()> {
                    let pixel = image.get_pixel(x, y).0;
                    anyhow::ensure!(
                        pixel[..3].iter().all(|v| v.abs_diff(level) <= 1),
                        "{mode:?}, {size:?}, opacity={opacity}: {case} at {x},{y}: {pixel:?}, expected {level}"
                    );
                    Ok(())
                };
                for (case, rows, end) in [
                    ("dialogue slice seam", px(6.)..px(38.), px(58.)),
                    (
                        "tiled HUD artifact",
                        (1.5 * scale).ceil() as u32..px(3.),
                        px(58.),
                    ),
                    ("linear atlas bleed", px(3.5)..px(3.5) + 1, px(50.)),
                ] {
                    for y in rows {
                        for x in px(6.)..end {
                            check(x, y, expected, case)?;
                        }
                    }
                }
                if opacity == 1. {
                    // Both ordinary and flipped half-resolution cells must stay white.
                    for x in px(4.)..px(48.) {
                        check(x, px(39.), 255, "half-resolution atlas bleed")?;
                    }
                    if size.x == 160 {
                        // At 2.5x the doubled image must clamp to its black edge
                        // texel before the first texel center, including with flipped UVs.
                        for x in [4., 26.] {
                            check(px(x), px(41.), 0, "doubled atlas lost its edge texel")?;
                        }
                    }
                }
                if mode == AntiAliasing::Off {
                    baseline = Some(image);
                } else {
                    let reference = baseline.as_ref().unwrap();
                    for y in px(44.) + 1..size.y - 1 {
                        for x in px(6.)..px(58.) {
                            anyhow::ensure!(
                                image.get_pixel(x, y) == reference.get_pixel(x, y),
                                "{mode:?}: AA changed pixel-center text sampling at {x},{y}"
                            );
                        }
                    }
                }
                println!("{mode:?}, {size:?}, opacity={opacity}: UI slices have no artifacts");
            }
        }
    }
    Ok(())
}
