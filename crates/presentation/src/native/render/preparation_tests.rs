//! Warm recipes before any draw exists, then check their first real rendering.
use super::*;
use crate::test_support::TestApp;
use crate::test_support::gpu;
use crate::{
    gpu_prepare,
    materials::{GeometryVertex, SurfaceRecords, TitleSurface, WorldSurface},
    native::{
        DistanceFog, MeshMaterial2d, MeshMaterial3d, Prepare, Stream, StreamDraw, StreamMaterial,
    },
};
use bevy::camera::visibility::NoFrustumCulling;
use resonance_content::menu_data::AntiAliasing;

#[test]
#[ignore = "requires a GPU; verifies warmup against first real draws and pixels"]
fn prepared_recipes_render_without_first_use_pipeline_creation() -> anyhow::Result<()> {
    let mut app = gpu::app(default());
    let target = gpu::scene(&mut app, 32, 32);
    gpu_prepare::install(&mut app);
    let mesh = gpu::square(&mut app, 1.);
    let skinned = gpu::skinned_quad(&mut app);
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
    let mut field = crate::model_asset::Data::fixture([0]);
    field.draws[0].mesh = mesh.clone();
    let preparation = gpu::requests(&app, |report| {
        report.field_model(&field.draws[0], (&title).into(), 1);
        for fog in [true, false] {
            for samples in [1, 4] {
                for (layout, surface) in [
                    (Some(mesh.id()), &title),
                    (Some(skinned.id()), &title),
                    (None, &sprite),
                ] {
                    report.prepare(DrawRecipe::new(layout, surface, fog), Some(samples));
                }
                report.prepare(DrawRecipe::new(mesh.id(), &world, fog), Some(samples));
                report.prepare(
                    DrawRecipe::new(mesh.id(), Prepare::Backdrop, fog),
                    Some(samples),
                );
            }
        }
    });
    crate::test_support::finish_app(&mut app)?;
    let warmed = gpu::warm(
        &mut app,
        &preparation,
        "recipes did not warm without draw entities",
    )?;

    // Real material assets are only created after preparation completes. Pipeline
    // readiness must not depend on placeholder asset lifetime or asset events.
    // A later script may mirror an originally back-culled actor.
    let mirrored = app.add_asset(TitleSurface {
        cull: resonance_content::CullFace::Front,
        ..title.clone()
    });
    let title = app.add_asset(title);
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
    let sprite = app.add_asset(sprite);
    let world = app
        .world_mut()
        .resource_scope(|world_mut, mut records: Mut<SurfaceRecords>| {
            records.add_world(world, &mut world_mut.resource_mut::<Assets<WorldSurface>>())
        });
    let captured = gpu::white(&mut app);
    let backdrop = app.add_asset(
        crate::menu_backdrop::Material::visible(captured).with_cover(Vec4::new(1., 0., 0., 0.5)),
    );
    let skin = crate::model_asset::identity_skin();
    let camera = app.spawn_node((Camera3d::default(), gpu::unit_view(&target, true)));
    let overlay = app.spawn_node((
        Camera2d,
        crate::anti_aliasing::SceneMsaa,
        gpu::unit_view(&target, false),
    ));
    for mode in [AntiAliasing::Off, AntiAliasing::Msaa4] {
        app.edit_resource::<crate::anti_aliasing::AntiAliasingSettings>()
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
            let field_pass = fog && mode == AntiAliasing::Off;
            for kind in 0..(5 + u32::from(field_pass)) {
                app.edit_component::<Camera>(camera).is_active = kind != 4;
                app.edit_component::<Camera>(overlay).is_active = kind == 4;
                let mut draw = app
                    .world_mut()
                    .spawn((Transform::IDENTITY, NoFrustumCulling));
                match kind {
                    0 => {
                        draw.insert((Mesh3d(mesh.clone()), MeshMaterial3d(title.clone())));
                    }
                    1 => {
                        draw.insert((
                            Visibility::Inherited,
                            crate::model_asset::Batch::skinned(
                                skinned.clone(),
                                title.clone(),
                                skin.clone(),
                            ),
                        ));
                    }
                    2 => {
                        let mut geometry = StreamDraw::new(
                            crate::draw_order::DrawOrder(crate::draw_order::Layer::Effects, 0, 0),
                            StreamMaterial::Title(sprite.clone()),
                        );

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
                        draw.insert(Stream::single(geometry));
                    }
                    3 => {
                        // A static world tile combines the root and authored
                        // offsets without a live hierarchy.
                        use crate::model_asset::Data;
                        let mut data = Data::fixture([0]);
                        data.draws[0].mesh = mesh.clone();
                        data.nodes[0].global = Mat4::from_translation(Vec3::NEG_X * 2.);
                        let tile = data.instance(draw.id());
                        draw.insert((
                            Transform::from_xyz(2., 0., 0.),
                            tile.batch(vec![crate::model_asset::Slot::new(world.clone())]),
                        ));
                    }
                    4 => {
                        draw.insert((Mesh2d(mesh.clone()), MeshMaterial2d(backdrop.clone())));
                    }
                    _ => {
                        draw.insert((
                            Transform::from_scale(Vec3::new(-1., 1., 1.)),
                            Mesh3d(mesh.clone()),
                            MeshMaterial3d(mirrored.clone()),
                        ));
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
