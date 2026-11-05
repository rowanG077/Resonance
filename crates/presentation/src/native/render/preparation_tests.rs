//! Warm recipes before any draw exists, then check their first real rendering.
use super::*;
use crate::test_support::gpu;
use crate::{
    gpu_prepare,
    materials::{
        GeometryData, GeometryMesh, GeometryVertex, SurfaceRecords, TitleSurface, WorldSurface,
    },
    native::{DistanceFog, MeshMaterial2d, MeshMaterial3d, Prepare},
};
use bevy::{camera::visibility::NoFrustumCulling, mesh::skinning::SkinnedMesh};
use resonance_content::menu_data::AntiAliasing;

#[test]
#[ignore = "requires a GPU; verifies warmup against first real draws and pixels"]
fn prepared_recipes_render_without_first_use_pipeline_creation() -> anyhow::Result<()> {
    let mut app = gpu::app(default());
    let target = gpu::scene(&mut app, 32, 32);
    gpu_prepare::install(&mut app);
    let mesh = gpu::square(&mut app, 1.);
    let skinned = gpu::skinned_quad(&mut app);
    let streamed = app.world().resource::<GeometryMesh>().0.clone();
    let title = TitleSurface {
        constant_color: true,
        tint: Vec4::new(1., 0., 0., 1.),
        ..default()
    };
    let mut sprite = TitleSurface {
        multiply_alpha_only: true,
        ..default()
    };
    let world = WorldSurface::new(
        TitleSurface {
            constant_color: true,
            tint: Vec4::new(0., 1., 0., 1.),
            ..default()
        },
        false,
        false,
    );
    let preparation = gpu_prepare::Shared::new(app.world());
    {
        let mut report = preparation.0.lock().unwrap();
        for view in [gpu_prepare::View::Field, gpu_prepare::View::Battle] {
            for samples in [1, 4] {
                for (mesh, streamed) in [(&mesh, false), (&skinned, false), (&streamed, true)] {
                    let surface = if streamed { &sprite } else { &title };
                    report.prepare(view, mesh.id(), surface, streamed, Some(samples));
                }
                report.prepare(view, mesh.id(), &world, false, Some(samples));
                report.prepare(view, mesh.id(), Prepare::Backdrop, false, Some(samples));
            }
        }
        report.armed = true;
    }
    crate::test_support::finish_app(&mut app)?;
    let warmed = gpu::warm(
        &mut app,
        &preparation,
        "recipes did not warm without draw entities",
    )?;

    // Real material assets are only created after preparation completes. Pipeline
    // readiness must not depend on placeholder asset lifetime or asset events.
    let title = app
        .world_mut()
        .resource_mut::<Assets<TitleSurface>>()
        .add(title);
    // The streamed particle needs the red texel's RGB and the black texel's
    // opacity. UVs beyond either edge must never pick up the green neighbours.
    let sheet = gpu::rgba(
        &mut app,
        2,
        2,
        vec![0, 255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 255, 0, 255, 0, 0],
    );
    sprite.color = Some(sheet.clone());
    sprite.multiply = Some(sheet);
    sprite.uv_regions = [Some([1, 0, 1, 1]), Some([0, 1, 1, 1])];
    let sprite = app
        .world_mut()
        .resource_mut::<Assets<TitleSurface>>()
        .add(sprite);
    let world = app
        .world_mut()
        .resource_scope(|world_mut, mut records: Mut<SurfaceRecords>| {
            records.add_world(world, &mut world_mut.resource_mut::<Assets<WorldSurface>>())
        });
    let captured = gpu::rgba(&mut app, 1, 1, vec![255; 4]);
    let backdrop = app
        .world_mut()
        .resource_mut::<Assets<crate::menu_backdrop::Material>>()
        .add(
            crate::menu_backdrop::Material::visible(captured)
                .with_cover(Vec4::new(1., 0., 0., 0.5)),
        );
    let inverse_bindposes = gpu::identity_bindpose(&mut app);
    let joint = app.world_mut().spawn(Transform::IDENTITY).id();
    let camera = app
        .world_mut()
        .spawn((Camera3d::default(), gpu::unit_view(&target, true)))
        .id();
    let overlay = app
        .world_mut()
        .spawn((
            Camera2d,
            crate::anti_aliasing::SceneMsaa,
            gpu::unit_view(&target, false),
        ))
        .id();
    for mode in [AntiAliasing::Off, AntiAliasing::Msaa4] {
        app.world_mut()
            .resource_mut::<crate::anti_aliasing::AntiAliasingSettings>()
            .0 = mode;
        for fog in [false, true] {
            if fog {
                app.world_mut().entity_mut(camera).insert(DistanceFog {
                    start: 100.,
                    end: 200.,
                    ..default()
                });
            } else {
                app.world_mut().entity_mut(camera).remove::<DistanceFog>();
            }
            for kind in 0..5 {
                app.world_mut().get_mut::<Camera>(camera).unwrap().is_active = kind != 4;
                app.world_mut()
                    .get_mut::<Camera>(overlay)
                    .unwrap()
                    .is_active = kind == 4;
                let mut draw = app
                    .world_mut()
                    .spawn((Transform::IDENTITY, NoFrustumCulling));
                match kind {
                    0 => {
                        draw.insert((Mesh3d(mesh.clone()), MeshMaterial3d(title.clone())));
                    }
                    1 => {
                        draw.insert((
                            Mesh3d(skinned.clone()),
                            MeshMaterial3d(title.clone()),
                            SkinnedMesh {
                                inverse_bindposes: inverse_bindposes.clone(),
                                joints: vec![joint],
                            },
                        ));
                    }
                    2 => {
                        let geometry = GeometryData::default();
                        geometry.replace(
                            [[-0.5, -0.5, 0., 1.], [0.5, -0.5, 0., 1.], [0., 0.5, 0., 1.]]
                                .into_iter()
                                .map(|position| GeometryVertex {
                                    position,
                                    normal: [0., 0., 1., 0.],
                                    uv: [-1., 1., 2., 0.],
                                    color: [1.; 4],
                                }),
                        );
                        draw.insert((
                            Mesh3d(streamed.clone()),
                            MeshMaterial3d(sprite.clone()),
                            geometry,
                        ));
                    }
                    3 => {
                        draw.insert((Mesh3d(mesh.clone()), MeshMaterial3d(world.clone())));
                    }
                    _ => {
                        draw.insert((Mesh2d(mesh.clone()), MeshMaterial2d(backdrop.clone())));
                    }
                }
                let entity = draw.id();
                gpu::wait_for_draws(
                    &mut app,
                    &[entity],
                    Some(&warmed),
                    &format!("{mode:?}, fog={fog}, kind={kind}"),
                )?;
                let pixels = gpu::capture(&mut app, &target)?;
                let expected = match kind {
                    3 => [0, 255, 0, 255],
                    4 => [255, 128, 128, 255],
                    _ => [255, 0, 0, 255],
                };
                assert_eq!(
                    pixels.get_pixel(16, 16).0,
                    expected,
                    "{mode:?}, fog={fog}, kind={kind}"
                );
                assert_eq!(pixels.get_pixel(0, 0).0, [0, 0, 0, 255]);
                app.world_mut().despawn(entity);
            }
        }
    }
    Ok(())
}
