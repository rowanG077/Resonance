//! Native billboards for the title event's feather and reflection trails.
use super::{Events, FieldCamera, field_effects::Quad, title_field::Scene};
use crate::{
    draw_order::{DrawOrder, Layer},
    native::{Stream, StreamDraw, StreamMaterial},
    weapon_geometry::Vertices,
};
use bevy::prelude::*;

pub(crate) fn stream(texture: Handle<Image>) -> Stream {
    Stream::single(StreamDraw::new(
        DrawOrder(Layer::Overlay, 0, 0),
        StreamMaterial::Glow(texture),
    ))
}

#[derive(Component)]
pub(super) struct GlowMesh([f32; 4]);

pub(super) fn setup(mut commands: Commands, scene: Res<Scene>, server: Res<AssetServer>) {
    commands.spawn((
        GlowMesh(scene.glow.uv),
        stream(server.load(scene.glow.texture.clone())),
        Visibility::Hidden,
    ));
}

/// SymphoniaScript owns emission and lifetime. Keep one stream for all the
/// event's particles, hidden between bursts.
pub(super) fn update(
    events: Option<Res<Events>>,
    prediction: Option<Res<crate::field_view::Prediction>>,
    camera: Single<&Transform, With<FieldCamera>>,
    glow: Single<(&GlowMesh, &Stream, &mut Visibility)>,
    mut vertices: Local<Vertices>,
) {
    let (glow, stream, mut visibility) = glow.into_inner();
    vertices.clear();
    if let Some(events) = events {
        let future = prediction
            .as_ref()
            .and_then(|p| p.title().map(|(_, n)| (&n.world, p.alpha)));
        for quad in sample(&events.0.world, future, camera.rotation, glow.0) {
            quad.write(&mut vertices);
        }
    }
    *visibility = if vertices.is_empty() {
        Visibility::Hidden
    } else {
        stream.draws()[0].update(&mut vertices);
        Visibility::Inherited
    };
}

fn sample(
    world: &resonance_events::GameWorld,
    future: Option<(&resonance_events::GameWorld, f32)>,
    camera: Quat,
    uv: [f32; 4],
) -> Vec<Quad> {
    crate::field_effects::particle_pairs(world, future)
        .map(|pair| {
            pair.sample(uv, |particle, tick, _| {
                let mut color = particle.rgba.map(|v| f32::from(v) / 255.);
                color[3] = particle.alpha(tick).max(0.) / 255.;
                (camera, color)
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestApp;

    #[test]
    fn particle_births_replace_fading_light_without_a_tick_boundary_flash() {
        let mut current = resonance_events::GameWorld::default();
        current.tick = 10;
        let mut fading = resonance_events::effect::BillboardEffect::default();
        fading.born = 10;
        fading.lifetime = 100;
        fading.rgba = [255; 4];
        fading.fade = resonance_events::effect::Fade::Linear(-100.);
        current.effects.billboards.insert(1, fading.clone());
        let mut next = resonance_events::GameWorld::default();
        next.tick = 11;
        next.effects.billboards.insert(1, fading.clone());
        let mut born = fading.clone();
        born.born = 11;
        born.rgba[3] = 100;
        next.effects.billboards.insert(2, born);
        let between = |next: &resonance_events::GameWorld, alpha| {
            sample(
                &current,
                Some((next, alpha)),
                Quat::IDENTITY,
                [0., 0., 1., 1.],
            )
        };
        let intensity = |quads: Vec<Quad>| {
            let mut vertices = Vertices::default();
            for quad in quads {
                quad.write(&mut vertices);
            }
            vertices.iter().step_by(6).map(|v| v.color[3]).sum::<f32>()
        };
        for alpha in [0., 0.25, 0.5, 0.75, 1.] {
            assert!(
                (intensity(between(&next, alpha)) - 1.).abs() < 0.00001,
                "alpha {alpha}"
            );
        }
        // A recycled ID is a death and a birth, not an unrelated pose blend.
        let mut replacement = fading;
        replacement.born = 11;
        replacement.position = [1000., 0., 0.];
        next.effects.billboards.clear();
        next.effects.billboards.insert(1, replacement);
        assert_eq!(between(&next, 0.5).len(), 2);
    }

    #[test]
    fn particle_bursts_never_publish_empty_meshes_or_leave_stale_glows_visible() {
        // An empty event registry followed by a terminating main script.
        let events = crate::test_support::empty_events();
        let mut app = App::new();
        app.insert_resource(Events(events))
            .add_systems(Update, update);
        app.spawn_node((FieldCamera, Transform::default()));
        let entity = app.spawn_node((
            GlowMesh([0., 0., 1., 1.]),
            stream(default()),
            Visibility::Hidden,
        ));
        let mut particle = resonance_events::effect::BillboardEffect::default();
        particle.lifetime = 100;
        particle.size = [16.; 2];
        particle.rgba = [255; 4];
        for count in [0, 1, 0, 2] {
            app.edit_resource::<Events>().0.world.effects.billboards =
                (0..count).map(|id| (id, particle.clone())).collect();
            app.update();
            let expected = if count == 0 {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            };
            assert_eq!(app.world().get::<Visibility>(entity), Some(&expected));
            if count > 0 {
                let mut frame = crate::materials::GeometryFrame::default();
                let draw = &app.component::<Stream>(entity).draws()[0];
                assert_eq!(draw.append_to(&mut frame), 0..count as u32 * 6);
            }
        }

        app.world_mut().remove_resource::<Events>();
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(entity),
            Some(&Visibility::Hidden)
        );
    }
}
