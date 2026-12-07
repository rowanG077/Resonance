//! Native billboards for the title event's feather and reflection trails.
use super::{Events, FieldCamera, field_effects::Quad, title_field::Scene};
use crate::native::MeshMaterial3d;
use bevy::{camera::visibility::NoFrustumCulling, prelude::*};

pub(super) fn install(app: &mut App) {
    crate::native::init_material::<GlowMaterial>(app);
}

#[derive(Asset, TypePath, Debug, Clone)]
pub(crate) struct GlowMaterial {
    pub(crate) texture: Handle<Image>,
}

#[derive(Component)]
pub(super) struct GlowMesh([f32; 4]);

pub(super) fn setup(
    mut commands: Commands,
    scene: Res<Scene>,
    server: Res<AssetServer>,
    mut materials: ResMut<Assets<GlowMaterial>>,
) {
    let texture = server.load(scene.glow.texture.clone());
    commands.spawn((
        GlowMesh(scene.glow.uv),
        // Draw scene effects after models and lights.
        super::draw_order::DrawOrder(super::draw_order::Layer::Overlay, 0, 0),
        MeshMaterial3d(materials.add(GlowMaterial { texture })),
        Transform::default(),
        Visibility::Hidden,
        NoFrustumCulling,
    ));
}

/// Render the particles emitted by SymphoniaScript. Their lifecycle belongs to
/// resonance-events; this module only builds standard billboard geometry.
pub(super) fn update(
    mut commands: Commands,
    events: Option<Res<Events>>,
    prediction: Option<Res<crate::field_view::Prediction>>,
    camera: Single<&Transform, With<FieldCamera>>,
    glow: Single<(Entity, &GlowMesh, Option<&Mesh3d>, &mut Visibility)>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let (entity, glow, handle, mut visibility) = glow.into_inner();
    let Some(events) = events else {
        // Bevy skips allocating empty meshes but still attempts their upload.
        // Keep the last nonempty buffer and hide it between particle bursts;
        // before the first burst there is no mesh asset to extract at all.
        *visibility = Visibility::Hidden;
        return;
    };
    let future = prediction
        .as_ref()
        .and_then(|p| p.title().map(|(_, n)| (&n.world, p.alpha)));
    let quads = sample(&events.0.world, future, camera.rotation, glow.0);
    if quads.is_empty() {
        *visibility = Visibility::Hidden;
        return;
    }
    let geometry = Quad::mesh(&quads);
    if let Some(handle) = handle {
        *meshes.get_mut(&handle.0).expect("glow mesh exists") = geometry;
    } else {
        commands.entity(entity).insert(Mesh3d(meshes.add(geometry)));
    }
    *visibility = Visibility::Inherited;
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
            let mesh = Quad::mesh(&quads);
            let bevy::mesh::VertexAttributeValues::Float32x4(colors) =
                mesh.attribute(Mesh::ATTRIBUTE_COLOR).unwrap()
            else {
                panic!("colors");
            };
            colors.iter().step_by(4).map(|c| c[3]).sum::<f32>()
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
        app.init_resource::<Assets<Mesh>>()
            .insert_resource(Events(events))
            .add_systems(Update, update);
        app.spawn_node((FieldCamera, Transform::default()));
        let entity = app.spawn_node((
            GlowMesh([0., 0., 1., 1.]),
            Transform::default(),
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
            let meshes = app.read_resource::<Assets<Mesh>>();
            assert!(meshes.iter().all(|(_, mesh)| mesh.count_vertices() > 0));
            if count > 0 {
                let handle = app.component::<Mesh3d>(entity);
                assert_eq!(
                    meshes.get(&handle.0).unwrap().count_vertices(),
                    count as usize * 4
                );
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
