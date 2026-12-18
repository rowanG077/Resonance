//! Project overworld actors onto the terrain and water around the player.
use super::*;
use bevy::{
    camera::{RenderTarget, ScalingMode, visibility::RenderLayers},
    image::ImageSampler,
};
use symphonia_constants::WorldActorId;

const LAYER: usize = 33;
const TREASURE: Model = Model::Actor(WorldActorId::FieldPoint.raw());
const RHEAIRD: Model = Model::Actor(WorldActorId::Rheaird.raw());
const SHIP: Model = Model::Actor(WorldActorId::Ship.raw());
const NOISHE: Model = Model::Actor(WorldActorId::Noishe.raw());

#[derive(Component)]
pub(super) struct Anchor;

pub(super) fn is_anchor(model: Model, flight: Option<usize>) -> bool {
    matches!(model, Model::Character(_, false) | SHIP) || (model == RHEAIRD && flight == Some(0))
}

pub(super) fn casts(instance: &Instance) -> bool {
    instance.enemy.is_some()
        || matches!(
            instance.model,
            Model::Character(..) | RHEAIRD | SHIP | NOISHE | TREASURE
        )
}

pub(super) fn caster_layers() -> RenderLayers {
    RenderLayers::layer(0).with(LAYER)
}

pub(super) fn update_range(
    scene: &Scene,
    instance: &Instance,
    layers: &mut Query<&mut RenderLayers>,
) {
    let position = if instance.model == TREASURE {
        instance
            .landmark
            .as_ref()
            .and_then(|id| scene.landmarks.get(id).copied())
    } else {
        instance
            .enemy
            .and_then(|slot| scene.session.enemies.get(slot))
            .map(|symbol| symbol.position)
    };
    let Some(position) = position else { return };
    let target = if scene.session.travel.within_ground_shadow_range(position) {
        caster_layers()
    } else {
        RenderLayers::layer(0)
    };
    for &(entity, _) in &instance.draws {
        if let Ok(mut current) = layers.get_mut(entity) {
            current.set_if_neq(target.clone());
        }
    }
}

pub(super) fn install(app: &mut App) {
    app.add_systems(Startup, setup).add_systems(
        PostUpdate,
        follow
            .after(pose)
            .after(warm::Draw)
            .before(bevy::transform::TransformSystems::Propagate),
    );
}

fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let mut image =
        Image::new_target_texture(1024, 1024, crate::renderer::SCENE_COLOR_FORMAT, None);
    image.sampler = ImageSampler::linear();
    commands.spawn((
        crate::native::ShadowCamera,
        crate::native::Offscreen,
        RenderTarget::Image(images.add(image).into()),
        RenderLayers::layer(LAYER),
        Camera3d::default(),
        Msaa::Off,
        crate::anti_aliasing::SceneMsaa,
        DistanceFog::default(),
        Camera {
            is_active: false,
            clear_color: ClearColorConfig::Custom(Color::NONE),
            ..default()
        },
        Projection::Orthographic(OrthographicProjection {
            // The projected area stays centered on the leader. At full spread
            // the trailing craft reaches its edge.
            scaling_mode: ScalingMode::Fixed {
                width: 1536.,
                height: 1536.,
            },
            ..OrthographicProjection::default_3d()
        }),
    ));
}

type ShadowAnchors<'w, 's> = Query<
    'w,
    's,
    (&'static Instance, &'static Transform, &'static Visibility),
    (With<Anchor>, Without<crate::native::ShadowCamera>),
>;

fn follow(
    owner: State,
    anchors: ShadowAnchors<'_, '_>,
    field: Query<
        &Camera,
        (
            With<crate::FieldCamera>,
            Without<crate::native::ShadowCamera>,
        ),
    >,
    mut shadows: Query<(&mut Camera, &mut Transform), With<crate::native::ShadowCamera>>,
) {
    let Ok((mut camera, mut transform)) = shadows.single_mut() else {
        return;
    };
    let anchor = owner.get().and_then(|scene| {
        let model = match scene.session.travel.displayed_mount() {
            Mount::Foot | Mount::Noishe => Model::Character(scene.leader().clone(), false),
            Mount::Rheairds => RHEAIRD,
            Mount::Ship => SHIP,
        };
        anchors
            .iter()
            .find_map(|(instance, transform, visibility)| {
                (instance.model == model && *visibility != Visibility::Hidden).then_some(transform)
            })
    });
    let active = anchor.is_some() && field.iter().any(|camera| camera.is_active);
    if camera.is_active != active {
        camera.is_active = active;
    }
    if let Some(anchor) = anchor {
        transform.set_if_neq(Transform::from_translation(
            anchor.translation + Vec3::Z * 512.,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{native::Drawn, test_support};
    use bevy::render::RenderApp;

    #[test]
    #[ignore = "requires a GPU; reads the shadow projected onto a world surface"]
    fn terrain_shadow_follows_the_caster_and_clears_when_disabled() -> Result<()> {
        let mut app = App::new();
        app.add_plugins(test_support::render_plugins());
        let target = Image::new_target_texture(64, 64, crate::renderer::SCENE_COLOR_FORMAT, None);
        let scene = app.world_mut().resource_mut::<Assets<Image>>().add(target);
        test_support::native_scene(&mut app, scene.clone());
        app.add_systems(Startup, setup);
        test_support::finish_app(&mut app)?;
        app.update();
        let world = app.world_mut();
        let mesh = world.resource_mut::<Assets<Mesh>>().add(
            Mesh::from(Rectangle::new(1., 1.))
                .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.75, 1., 0.25, 1.]; 4]),
        );
        let [terrain, opaque, translucent] =
            world.resource_scope(|world, mut records: Mut<WorldRecords>| {
                let mut surfaces = world.resource_mut::<Assets<WorldSurface>>();
                let caster = |opacity| WorldSurface {
                    constant_color: true,
                    tint: Vec4::new(1., 1., 1., opacity),
                    blend: Some(Blend::Alpha),
                    ..default()
                };
                [
                    WorldSurface {
                        receives_shadow: true,
                        ..default()
                    },
                    caster(1.),
                    caster(0.5),
                ]
                .map(|surface| records.add(surface, &mut surfaces))
            });
        let terrain = world
            .spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(terrain),
                Transform::from_scale(Vec3::splat(1024.)),
            ))
            .id();
        // Check shallow ground contact without drawing the caster in the scene camera.
        let caster = world
            .spawn((
                Mesh3d(mesh),
                MeshMaterial3d(opaque),
                RenderLayers::layer(LAYER),
                Transform::from_xyz(256., 128., -0.5).with_scale(Vec3::splat(128.)),
            ))
            .id();
        world.spawn((
            Camera3d::default(),
            RenderTarget::Image(scene.clone().into()),
            Transform::from_xyz(0., 0., 100.),
            Projection::Orthographic(OrthographicProjection {
                scaling_mode: ScalingMode::Fixed {
                    width: 1024.,
                    height: 1024.,
                },
                ..OrthographicProjection::default_3d()
            }),
        ));
        let mask = world
            .query_filtered::<Entity, With<crate::native::ShadowCamera>>()
            .single(world)?;
        world.get_mut::<Camera>(mask).unwrap().is_active = true;
        world
            .entity_mut(mask)
            .insert(Transform::from_xyz(96., -128., 512.));
        test_support::render_until(
            &mut app,
            "shadow and terrain draws did not become ready",
            |app| {
                let drawn = app.sub_app(RenderApp).world().resource::<Drawn>();
                drawn.pending == 0
                    && [terrain, caster]
                        .iter()
                        .all(|entity| drawn.draws.iter().any(|(draw, _)| draw.id() == *entity))
            },
        )?;
        let sample = |app: &mut App| -> Result<[[u8; 4]; 2]> {
            let pixels = test_support::capture_image(app, scene.clone())?
                .try_into_dynamic()?
                .to_rgba8();
            // Screen positions directly beneath the caster before and after it moves.
            Ok([pixels.get_pixel(48, 24).0, pixels.get_pixel(48, 40).0])
        };
        let [above_caster, lit] = sample(&mut app)?;
        assert_eq!(
            above_caster, lit,
            "the caster darkened the terrain above it"
        );
        app.world_mut()
            .get_mut::<Transform>(caster)
            .unwrap()
            .translation
            .z = 0.5;
        let [contact, beside] = sample(&mut app)?;
        assert_eq!(beside, lit);
        app.world_mut().entity_mut(caster).insert((
            MeshMaterial3d(translucent),
            Transform::from_xyz(256., 128., 32.).with_scale(Vec3::splat(128.)),
        ));
        let [shadowed, beside] = sample(&mut app)?;
        assert_eq!(beside, lit);
        // Full coverage removes up to half intensity. Blending a half-opacity
        // caster into the clear mask leaves a quarter of that coverage.
        for (pixel, drops) in [(contact, [128, 128, 64]), (shadowed, [32, 32, 16])] {
            for (channel, expected) in drops.into_iter().enumerate() {
                let drop = i16::from(lit[channel]) - i16::from(pixel[channel]);
                assert!(
                    drop.abs_diff(expected) <= 1,
                    "{lit:?} -> {pixel:?}, expected RGB drops {drops:?}"
                );
            }
            assert_eq!(pixel[3], lit[3]);
        }
        app.world_mut()
            .get_mut::<Transform>(caster)
            .unwrap()
            .translation
            .y = -128.;
        assert_eq!(sample(&mut app)?, [lit, shadowed]);
        app.world_mut().get_mut::<Camera>(mask).unwrap().is_active = false;
        assert_eq!(sample(&mut app)?, [lit, lit]);
        Ok(())
    }
}
