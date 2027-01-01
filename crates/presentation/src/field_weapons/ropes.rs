//! Kendama strings use the same camera-facing segments as battle rendering.
use super::*;
use crate::{
    native::{GeometryStream, StreamMaterial},
    sparse_animation::affine::Helper,
};

pub(crate) fn render(
    mut commands: Commands,
    state: State,
    prediction: Res<super::super::field_view::Prediction>,
    mut roots: Query<(Entity, &mut Instance, &Batch)>,
    helper: Helper,
    mut surfaces: ResMut<Assets<TitleSurface>>,
    mut data: Local<crate::weapon_geometry::Vertices>,
) {
    let world = &state.events.world;
    let Some(camera) = &world.field_camera else {
        return;
    };
    let view = prediction.camera_transform(camera);
    for (entity, mut root, batch) in &mut roots {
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
        let model = &root.playback.model;
        let Some(chain) = model.channels().get(..10) else {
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
                helper.compute_global_transform(model.node(pair[0])),
                helper.compute_global_transform(model.node(pair[1])),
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
        let source = batch
            .slots
            .first()
            .and_then(|slot| surfaces.get(&slot.material))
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
        let actor = root.actor;
        let (stream, material) = root
            .rope
            .get_or_insert_with(|| (GeometryStream::default(), surfaces.add(surface.clone())));
        if let Some(mut current) = surfaces.get_mut(&*material)
            && *current != surface
        {
            *current = surface;
        }
        let mut stream = stream.record();
        if visible && let Some(first) = batch.first_slot() {
            std::mem::swap(stream.vertices(), &mut data);
            stream.draw(first.order, StreamMaterial::Title(material.clone()));
        }
        stream.submit(
            &mut commands,
            GlobalTransform::IDENTITY,
            (crate::field_view::ActorGeometry(actor), ChildOf(entity)),
        );
    }
}
