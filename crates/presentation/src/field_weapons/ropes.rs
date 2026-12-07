//! Kendama strings use the same camera-facing segments as battle rendering.
use super::*;
use crate::{
    materials::{GeometryData, GeometryMesh},
    native::MeshMaterial3d,
};
use crate::{sparse_animation::affine::Helper, weapon_geometry::Vertices};

#[allow(clippy::too_many_arguments)]
pub(crate) fn render(
    mut commands: Commands,
    state: State,
    prediction: Res<super::super::field_view::Prediction>,
    mut roots: Query<(Entity, &mut Instance)>,
    mut transforms: ParamSet<(Helper, ResMut<Locals>)>,
    layout: Res<GeometryMesh>,
    mut data: Local<Vertices>,
    mut surfaces: ResMut<Assets<TitleSurface>>,
    mut orders: Query<&mut DrawOrder>,
    mut visibility: Query<&mut Visibility, Without<Instance>>,
) {
    let world = &state.events.world;
    let Some(camera) = &world.field_camera else {
        return;
    };
    let view = prediction.camera_transform(camera);
    let mut draws = Vec::new();
    {
        let helper = transforms.p0();
        for (entity, mut root) in &mut roots {
            if !root.prepared {
                continue;
            }
            let Some(bones) = root
                .choreography
                .as_ref()
                .and_then(|map| map.string.as_ref())
            else {
                continue;
            };
            let Some(chain) = root.playback.binding.0.get(..10) else {
                continue;
            };
            data.clear();
            let mut visible = false;
            let distance = helper
                .compute_global_transform(entity)
                .map(|m| m.translation().distance(view.translation))
                .unwrap_or_default();
            let width = crate::weapon_geometry::string_width(distance);
            // The authored SP_himo chain starts at the kendama body. The ball
            // is not a separate tenth segment in the original battle renderer.
            for pair in chain.windows(2) {
                if let (Ok(a), Ok(b)) = (
                    helper.compute_global_transform(pair[0].0),
                    helper.compute_global_transform(pair[1].0),
                ) {
                    data.line(
                        a.translation(),
                        b.translation(),
                        view.translation,
                        view.rotation,
                        width,
                        prediction.camera_fov(camera).to_radians(),
                    );
                }
            }
            if let Some(actor) = world.field_model_actor(root.actor) {
                visible = !bones
                    .iter()
                    .any(|bone| actor.appearance.hidden_nodes.contains(bone));
            }
            let source = root
                .materials
                .first()
                .and_then(|h| surfaces.get(h))
                .cloned()
                .unwrap_or_default();
            let surface = TitleSurface {
                color: None,
                sampling: None,
                multiply: None,
                blend: Some(Blend::Alpha),
                depth_equal: true,
                cull: resonance_content::CullFace::None,
                toon_ramp: None,
                vertex_color: true,
                constant_color: false,
                ..source
            };
            let order = root
                .geometry
                .first()
                .and_then(|draw| orders.get(draw.entity).ok())
                .copied();
            let next = crate::field_view::visibility(visible);
            let actor = root.actor;
            let (draw, geometry, material) = root.rope.get_or_insert_with(|| {
                let geometry = GeometryData::default();
                let material = surfaces.add(surface.clone());
                let draw = commands
                    .spawn((
                        Mesh3d(layout.0.clone()),
                        geometry.clone(),
                        crate::field_view::ActorGeometry(actor),
                        MeshMaterial3d(material.clone()),
                        ChildOf(entity),
                        next,
                        bevy::camera::visibility::NoFrustumCulling,
                    ))
                    .id();
                (draw, geometry, material)
            });
            geometry.replace_if_changed(data.iter().copied());
            let draw = *draw;
            if let Some(mut current) = surfaces.get_mut(&*material)
                && *current != surface
            {
                *current = surface;
            }
            if let Some(order) = order {
                if let Ok(mut current) = orders.get_mut(draw) {
                    current.set_if_neq(order);
                } else {
                    commands.entity(draw).insert(order);
                }
            }
            if let Ok(mut current) = visibility.get_mut(draw) {
                current.set_if_neq(next);
            }
            draws.push(draw);
        }
    }
    let mut affine = transforms.p1();
    for draw in draws {
        affine.set_world(draw, GlobalTransform::IDENTITY);
    }
}
