//! Opaque fades must cover every sample of the aligned overlay viewport.
use super::*;
use crate::anti_aliasing::{AntiAliasingPlugin, AntiAliasingSettings, SceneMsaa};
use crate::native::MeshMaterial2d;
use crate::test_support::gpu;
use bevy::camera::RenderTarget;

#[test]
#[ignore = "requires a GPU; checks full-screen fade coverage with the production camera alignment"]
fn full_screen_fades_cover_aligned_viewport_with_msaa() -> Result<()> {
    let mut app = gpu::app(default());
    app.add_plugins(AntiAliasingPlugin);
    super::super::install(&mut app);
    let target = gpu::scene(&mut app, 640, 448);
    crate::test_support::finish_app(&mut app)?;
    app.update();
    let modes = gpu::msaa_modes(&app)?;
    let [white, _] =
        Resident::default().images(&mut app.world_mut().resource_mut::<Assets<Image>>());
    let material = app
        .world_mut()
        .resource_mut::<Assets<Surface>>()
        .add(Surface::plain(white));
    let geometry = batch(
        &resonance_events::GameWorld::default(),
        crate::Resolution::default(),
        None,
    )
    .geometry([1, 1]);
    app.world_mut()
        .spawn((geometry.clone(), MeshMaterial2d(material)));
    let camera = app
        .world_mut()
        .spawn((
            Camera2d,
            SceneMsaa,
            crate::camera::overlay_alignment(),
            RenderTarget::Image(target.clone().into()),
            Camera {
                clear_color: Color::WHITE.into(),
                ..default()
            },
        ))
        .id();
    for (width, height) in [(640, 480), (1279, 719)] {
        let resolution = crate::Resolution { width, height };
        gpu::resize(
            &mut app,
            &target,
            UVec2::new(width, resolution.scene_height()),
        );
        geometry.replace(
            batch(&resonance_events::GameWorld::default(), resolution, None).vertices([1, 1]),
        );
        app.world_mut()
            .entity_mut(camera)
            .insert(crate::battle::overlay_projection(resolution));
        for &mode in &modes {
            app.world_mut().resource_mut::<AntiAliasingSettings>().0 = mode;
            gpu::advance(&mut app, 20, 0)?;
            let image = gpu::capture(&mut app, &target)?;
            for (x, y, pixel) in image.enumerate_pixels() {
                anyhow::ensure!(
                    pixel.0 == [0, 0, 0, 255],
                    "{mode:?}, {resolution:?}: opaque fade leaked at {x},{y}: {pixel:?}"
                );
            }
            println!("{mode:?}, {resolution:?}: opaque fade covers the viewport");
        }
    }
    Ok(())
}
