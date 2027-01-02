//! Exercise the production material system with the Salvation wing bindings.
use super::*;
use crate::native::MeshMaterial3d;
use crate::test_support::TestApp;
use bevy::ecs::change_detection::Tick;
use resonance_events::{Actor, SavePoint, WingStyle, effect::CharacterLight};

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; no window or audio device"]
fn material_endpoints_follow_lights_wings_and_save_glow_without_advancing_the_scene() -> Result<()>
{
    use symphonia_constants::{FieldId, FieldModelId};
    let install = crate::test_support::Install::new()?;
    let mut package = install.field(FieldId::TowerOfSalvation0535.into())?;
    let manifest = &mut package.assets;
    manifest.parts.clear();
    manifest.doors.clear();
    manifest.ground = vec![resonance_content::field::CollisionGroup {
        surface: 0,
        vertices: vec![
            [-1000., -1000., -100.],
            [1000., -1000., -100.],
            [0., 1000., -100.],
        ],
        triangles: vec![[0, 1, 2]],
    }];
    let entry = crate::field_test::model_entry(&package)?;
    let mut field = crate::field_test::unscripted(&package, entry)?;
    field.events.world = Default::default();
    // Predict the empty scene first; explicit endpoints isolate rendering from
    // gameplay scripts, physics and the wing particle emitter.
    let mut storage = resonance_game::field::PredictionBuffer::new()?;
    let mut next = storage.predict(&field, Default::default())?.unwrap();
    let next_world = &mut next.events.world;
    *next_world = Default::default();
    let manifest = &package.assets;
    let wing = |id: FieldModelId| {
        manifest
            .actors
            .iter()
            .find(|actor| actor.native_resource == Some(id.raw()))
            .map(|actor| actor.resource)
            .context("missing wing model")
    };
    let colette = wing(FieldModelId::ColetteWingsId131428)?;
    let blue = wing(FieldModelId::BlueSparkleWings)?;
    // The mirrored caster and the circle share a model but have different culling.
    for (id, resource) in [(1, colette), (2, blue), (3, colette), (5, colette)] {
        let mut actor = Actor::new(resource, [0.; 3]);
        if id == 5 {
            actor.casts_shadow = false;
        } else if id != 3 {
            actor.set_wings(WingStyle::Layered);
        }
        actor.light = Some(CharacterLight {
            position: LightPosition::Relative([10., 20., 30.]),
            shade: [40; 3],
            bright: [64; 3],
            ..Default::default()
        });
        field.events.world.insert_actor(id, actor);
        let mut actor = field.events.world.actors[&id].clone();
        actor.position = [8., 0., 0.];
        if id == 3 {
            actor.shadow_alpha = 128;
            actor.radius = 14.;
            actor.scale_percent[0] = -100;
        }
        actor.light.as_mut().unwrap().shade = [48; 3];
        next_world.insert_actor(id, actor);
        next_world.actors.get_mut(&id).unwrap().instance = field.events.world.actors[&id].instance;
    }
    // The caster stays at the same height while its supporting platform rises.
    // This catches accidentally querying the committed collision mesh twice.
    let mut platform = Actor::new(colette, [0.; 3]);
    platform.casts_shadow = false;
    platform.model_collision = Some(std::sync::Arc::new(
        resonance_content::field::ModelCollision {
            floors: vec![resonance_content::field::CollisionGroup {
                surface: 0,
                vertices: vec![[-100., -100., 0.], [100., -100., 0.], [0., 100., 0.]],
                triangles: vec![[0, 1, 2]],
            }],
            ..Default::default()
        },
    ));
    field.events.world.insert_actor(4, platform.clone());
    platform.position[2] = 10.;
    next_world.insert_actor(4, platform);
    field.events.world.effect_tick = 127;
    next_world.effect_tick = 128;
    field.events.world.tick = 127;
    next_world.tick = 128;
    let point = SavePoint {
        actor: 5,
        position: [0.; 3],
        resource: colette,
        born: 0,
        active: true,
        unlock_flag: None,
        glow_scale: 0.2,
    };
    field.events.world.save_points.push(point.clone());
    next_world.save_points.push(SavePoint {
        glow_scale: 0.4,
        ..point
    });
    let mut prediction = Prediction::default();
    prediction.reserve()?;
    prediction.predict(
        prediction::Key::Field(Tick::new(1), Default::default()),
        |_| Ok(prediction::Endpoint::Field(next)),
    );

    let mut app = crate::field_test::pose_app(&install.root, &package)?;
    let server = app.read_resource::<AssetServer>();
    // This fixture exercises material publication without spawning geometry,
    // but each prepared actor still needs its model layout.
    let mut art = prepared_test_art(manifest, server);
    for resource in [colette, blue] {
        let mut spec = manifest
            .actors
            .iter()
            .find(|a| a.resource == resource)
            .unwrap()
            .parts[0]
            .clone();
        spec.appearance = None;
        spec.materials[0].cull = resonance_content::CullFace::Back;
        // Steam's wings have a single texture. Supply the synthetic circle's
        // glow stage explicitly so both editions exercise the same interpolation.
        if resource == colette && spec.materials[0].multiply.is_none() {
            let mut glow = spec.materials[0]
                .color
                .clone()
                .context("missing wing texture")?;
            glow.texture = 1;
            spec.materials[0].multiply = Some(glow);
        }
        art.models.insert(
            resource,
            vec![Part {
                plan: Some(default()),
                ..Part::fixture(spec)
            }],
        );
    }
    let blue_material = &art.models[&blue][0].spec.materials[0];
    let blue_scroll = if blue_material.color.as_ref().is_some_and(|b| b.texture == 0) {
        Vec4::X
    } else {
        assert_eq!(blue_material.multiply.as_ref().map(|b| b.texture), Some(0));
        Vec4::Z
    };
    let mut bindings = Vec::new();
    for (&id, actor) in &field.events.world.actors {
        if id == 4 {
            continue;
        }
        let spec = &art.models[&actor.model_resource().unwrap()][0].spec;
        let mut surfaces = app.edit_resource::<Assets<TitleSurface>>();
        let handles: Vec<_> = spec
            .materials
            .iter()
            .map(|_| surfaces.add(TitleSurface::default()))
            .collect();
        bindings.push((id, handles.clone()));
        let pass = if id == 5 { 1 } else { 2 };
        let mut part = ActorPart::new(id, actor, 0, pass);
        part.prepared = true;
        let batch = Batch::fixture(Default::default(), &handles);
        let entity = app.spawn_node((part, batch, Transform::IDENTITY, Visibility::Inherited));
        app.edit_component::<ActorPart>(entity).shadow_anchor = Some(entity.into());
    }
    app.insert_resource(art)
        .insert_resource(Session::from_field(field, package.into()))
        .insert_resource(prediction);
    app.run_once(shadows::sync);
    let mut draw = Schedule::default();
    draw.add_systems(
        (
            pose,
            crate::field_animation::prepare_prediction,
            crate::field_animation::present,
            crate::field_pose::finish_models,
            shadows::pose,
        )
            .chain(),
    );
    app.insert_resource(crate::test_support::run_options(&install.root))
        .init_resource::<crate::config::Preferences>();
    let fractions = [0., 0.25, 0.5, 0.75, 1., 0.5, 0.];
    // Both a preference edit and a launch override affect a held scene.
    for (enabled, force_classic, alpha) in [(true, false), (false, false), (true, true)]
        .into_iter()
        .flat_map(|(enabled, force)| fractions.map(|alpha| (enabled, force, alpha)))
    {
        app.edit_resource::<crate::config::Preferences>()
            .settings
            .enhanced_lighting = enabled;
        app.edit_resource::<crate::RunOptions>().classic_lighting = force_classic;
        let classic = force_classic || !enabled;
        app.edit_resource::<Prediction>().alpha = alpha;
        draw.run(app.world_mut());
        let mut shadows = app
            .world_mut()
            .query::<(&Transform, &MeshMaterial3d<TitleSurface>)>();
        let (shadow, material) = shadows.single(app.world())?;
        // The rising platform keeps this shadow at full contact. Only the
        // extra width for the softened edge should change between modes.
        let spread = if classic { 1. } else { 1.18 };
        let scale = spread * (42. * (1. - alpha) + 14. * alpha) / 42.;
        assert!(
            shadow
                .scale
                .abs_diff_eq(Vec3::new(scale, scale, 1.), 0.00001)
        );
        let current = app.read_resource::<Session>().field();
        let predicted = app.read_resource::<Prediction>().field().unwrap();
        let height_offset = app.read_resource::<Art>().shadows.spec.height_offset;
        assert!(
            (shadow.translation.z - (height_offset + 10. * alpha)).abs() < 0.00001,
            "fraction {alpha}: shadow={shadow:?}; current floor={:?}; predicted floor={:?}",
            current.collision().ground_surface([0.; 3]),
            predicted.collision().ground_surface([8., 0., 0.])
        );
        let surfaces = app.read_resource::<Assets<TitleSurface>>();
        let opacity = surfaces.get(&material.0).unwrap().tint.w;
        assert!((opacity - (64. + 64. * alpha) / 255.).abs() < 0.00001);
        use resonance_content::CullFace;
        let cull = if alpha > 0.5 {
            CullFace::Front
        } else {
            CullFace::Back
        };
        assert_eq!(surfaces.get(&bindings[2].1[0]).unwrap().cull, cull);
        for (id, handles) in &bindings {
            for handle in handles {
                let surface = surfaces.get(handle).unwrap();
                assert_eq!(surface.field_light.x, 10. + 8. * alpha);
                assert!((surface.shade_colors[0].x - (41. + 8. * alpha) / 255.).abs() < 0.00001);
                match id {
                    1 => assert_eq!(surface.uv_offsets.x, (127. + alpha) / 128.),
                    2 => assert_eq!(surface.uv_offsets, blue_scroll * ((127. + alpha) / 128.)),
                    3 => assert_eq!(surface.uv_scales, Vec4::ONE),
                    5 => {
                        assert_eq!(surface.cull, CullFace::None);
                        assert!((surface.uv_scales.w - (0.2 + 0.2 * alpha)).abs() < 0.00001);
                    }
                    _ => unreachable!(),
                }
            }
        }
        let world = &current.events.world;
        assert_eq!(world.effect_tick, 127);
        assert_eq!(world.actors[&1].position, [0.; 3]);
        assert_eq!(world.save_points[0].glow_scale, 0.2);
    }
    // Replacing an actor must not smear its old material toward the new one.
    let field = app.edit_resource::<Session>().into_inner().field_mut();
    field.events.world.actors.get_mut(&1).unwrap().instance += 100;
    app.edit_resource::<Prediction>().alpha = 0.5;
    app.run_once(pose);
    let surfaces = app.read_resource::<Assets<TitleSurface>>();
    let first = surfaces.get(&bindings[0].1[0]).unwrap();
    assert_eq!(first.field_light.x, 10.);
    Ok(())
}
