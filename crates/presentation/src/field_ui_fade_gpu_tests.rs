//! Opaque fades must cover every sample of the aligned overlay viewport.
use super::*;
use crate::anti_aliasing::{AntiAliasingPlugin, AntiAliasingSettings, SceneMsaa};
use crate::native::MeshMaterial2d;
use crate::test_support::TestApp;
use crate::test_support::gpu;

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
    let [white, _] = Resident::default().images(&mut app.edit_resource::<Assets<Image>>());
    let material = app.add_asset(Surface::plain(white));
    let world = resonance_events::GameWorld::default();
    let geometry = batch(&world, default(), None).geometry([1; 2]);
    app.spawn_node((geometry.clone(), MeshMaterial2d(material)));
    let camera = app.spawn_node((
        Camera2d,
        SceneMsaa,
        crate::camera::overlay_alignment(),
        gpu::view(&target, 0, Color::WHITE.into()),
    ));
    for (width, height) in [(640, 480), (1279, 719)] {
        let resolution = crate::Resolution { width, height };
        gpu::resize(
            &mut app,
            &target,
            UVec2::new(width, resolution.scene_height()),
        );
        geometry.replace(batch(&world, resolution, None).vertices([1; 2]));
        app.world_mut()
            .entity_mut(camera)
            .insert(resolution.ui_projection());
        for &mode in &modes {
            app.edit_resource::<AntiAliasingSettings>().0 = mode;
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
