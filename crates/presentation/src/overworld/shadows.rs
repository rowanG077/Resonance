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
    matches!(model, Model::Actor(1..=9) | SHIP) || (model == RHEAIRD && flight == Some(0))
}

pub(super) fn casts(instance: &Instance) -> bool {
    instance.enemy.is_some()
        || matches!(
            instance.model,
            Model::Actor(1..=9 | 204..=212) | RHEAIRD | SHIP | NOISHE | TREASURE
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
            .and_then(|id| scene.landmarks.get(&id).copied())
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
    let mut image = Image::new_target_texture(512, 512, crate::renderer::SCENE_COLOR_FORMAT, None);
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

fn follow(
    owner: State,
    anchors: Query<
        (&Instance, &Transform, &Visibility),
        (With<Anchor>, Without<crate::native::ShadowCamera>),
    >,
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
            Mount::Foot | Mount::Noishe => Model::Actor(scene.leader()),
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
