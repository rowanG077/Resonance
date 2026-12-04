//! Project the visible flight formation onto the terrain and water below it.
use super::*;
use bevy::{
    camera::{RenderTarget, ScalingMode, visibility::RenderLayers},
    image::ImageSampler,
};

const LAYER: usize = 33;

#[derive(Component)]
pub(super) struct LeadCraft;

pub(super) fn caster_layers() -> RenderLayers {
    RenderLayers::layer(0).with(LAYER)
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
    lead: Query<
        (&Transform, &Visibility),
        (
            With<LeadCraft>,
            With<Instance>,
            Without<crate::native::ShadowCamera>,
        ),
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
    let active = lead
        .single()
        .ok()
        .filter(|(_, visibility)| **visibility != Visibility::Hidden)
        .filter(|_| field.iter().any(|camera| camera.is_active));
    if camera.is_active != active.is_some() {
        camera.is_active = active.is_some();
    }
    if let Some((lead, _)) = active {
        // Keep the projection centered on the craft between simulation ticks.
        transform.set_if_neq(Transform::from_translation(
            lead.translation + Vec3::Z * 512.,
        ));
    }
}
