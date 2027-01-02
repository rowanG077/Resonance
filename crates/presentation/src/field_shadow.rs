//! Ordinary textured quads attached to animated joints and the field floor.
use super::{ActorPart, Art, State};
use crate::field_audit::{Applied, Request};
use crate::model_asset::Loader;
use crate::native::MeshMaterial3d;
use crate::sparse_animation::affine::Helper as TransformHelper;
use crate::{draw_order::DrawOrder, materials::TitleSurface};
use bevy::{mesh::VertexAttributeValues, prelude::*};
use resonance_content::field::ContactShadow;
use resonance_events::effect::Blend;
use resonance_game::field::navigation::WalkMesh;
use std::collections::BTreeMap;

pub(super) struct Artwork {
    pub(super) spec: ContactShadow,
    pub(super) texture: Handle<Image>,
    binding: Option<(Handle<Mesh>, Handle<TitleSurface>)>,
    instances: BTreeMap<i32, Entity>,
}

#[derive(Resource)]
pub(crate) struct Shared(Artwork);

impl Shared {
    pub(crate) fn new(
        spec: &ContactShadow,
        server: &AssetServer,
        meshes: &mut Assets<Mesh>,
        surfaces: &mut Assets<TitleSurface>,
    ) -> Self {
        let mut art = Artwork::load(spec, &Loader::new(server, default()));
        art.prepare(meshes, surfaces);
        Self(art)
    }

    pub(crate) fn image(&self) -> &Handle<Image> {
        &self.0.texture
    }
    pub(crate) fn binding(&self) -> (Handle<Mesh>, Handle<TitleSurface>) {
        self.0.binding().unwrap()
    }
}

impl Artwork {
    pub(super) fn reuse(&mut self, shared: &Shared) {
        if self.spec == shared.0.spec {
            self.texture = shared.0.texture.clone();
            self.binding.clone_from(&shared.0.binding);
        }
    }

    fn prepare(&mut self, meshes: &mut Assets<Mesh>, surfaces: &mut Assets<TitleSurface>) {
        if self.binding.is_some() {
            return;
        }
        let mut mesh = Mesh::from(Rectangle::from_size(Vec2::splat(self.spec.half_size * 2.)));
        if let Some(VertexAttributeValues::Float32x2(uvs)) =
            mesh.attribute_mut(Mesh::ATTRIBUTE_UV_0)
        {
            for uv in uvs {
                *uv = std::array::from_fn(|i| uv[i] * self.spec.uv_size[i]);
            }
        }
        let surface = TitleSurface {
            field_fog: true,
            contact_shadow_uv: Vec2::from_array(self.spec.uv_size),
            tint: Vec4::new(0., 0., 0., f32::from(self.spec.alpha) / 255.),
            blend: Some(Blend::Alpha),
            depth_write: false,
            cull: resonance_content::CullFace::None,
            ..TitleSurface::textured(Some(self.texture.clone()))
        };
        self.binding = Some((meshes.add(mesh), surfaces.add(surface)));
    }
    pub(super) fn binding(&self) -> Option<(Handle<Mesh>, Handle<TitleSurface>)> {
        self.binding.clone()
    }
    pub(super) fn load(spec: &ContactShadow, loader: &Loader) -> Self {
        Self {
            spec: spec.clone(),
            texture: loader.linear(&spec.texture),
            binding: None,
            instances: BTreeMap::new(),
        }
    }
    pub(super) fn despawn(&mut self, world: &mut World) {
        for entity in std::mem::take(&mut self.instances).into_values() {
            world.despawn(entity);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shadow_defaults_share_geometry_and_local_settings_get_private_bindings() {
        let spec = resonance_content::field::settings::test_fixture().contact_shadow;
        let art = || Artwork {
            spec: spec.clone(),
            texture: Handle::default(),
            binding: None,
            instances: BTreeMap::new(),
        };
        let mut meshes = Assets::<Mesh>::default();
        let mut materials = Assets::<TitleSurface>::default();
        let mut shared = Shared(art());
        shared.0.prepare(&mut meshes, &mut materials);
        let mut first = art();
        first.reuse(&shared);
        first.prepare(&mut meshes, &mut materials);
        let mut second = art();
        second.reuse(&shared);
        assert_eq!(first.binding(), second.binding());
        assert_eq!(first.binding(), Some(shared.binding()));
        assert_eq!((meshes.len(), materials.len()), (1, 1));
        let mut local = art();
        local.spec.half_size = 2.;
        local.spec.alpha = 64;
        local.reuse(&shared);
        assert!(local.binding().is_none());
        local.prepare(&mut meshes, &mut materials);
        assert_ne!(local.binding(), Some(shared.binding()));
        assert_eq!((meshes.len(), materials.len()), (2, 2));
        assert_eq!(shared.0.spec.half_size, 1.);
        assert_eq!(shared.0.spec.alpha, 128);
        assert!(shared.0.instances.is_empty());
    }
}
#[derive(Component)]
pub(super) struct Shadow(i32, u64);

pub(crate) fn diagnostic(world: &mut World) -> serde_json::Value {
    let shadows: BTreeMap<_, _> = world
        .query::<(&Shadow, &Transform, &Visibility)>()
        .iter(world)
        .map(|(shadow, transform, visibility)| {
            (
                shadow.0,
                serde_json::json!({
                    "position": transform.translation.to_array(),
                    "rotation": transform.rotation.to_array(),
                    "visible": *visibility != Visibility::Hidden,
                }),
            )
        })
        .collect();
    let Some(session) = world
        .get_resource::<crate::new_game::Session>()
        .filter(|session| session.is_field())
    else {
        return serde_json::Value::Null;
    };
    let collision = session.field().collision();
    serde_json::Value::Array(
        session
            .field()
            .events
            .world
            .actors
            .iter()
            .map(|(&id, actor)| {
                serde_json::json!({
                    "actor": id,
                    "casts_shadow": actor.casts_shadow,
                    "ground": collision.ground_surface(actor.position).map(|s| s.height),
                    "quad": shadows.get(&id),
                })
            })
            .collect(),
    )
}

pub(super) fn sync(
    mut commands: Commands,
    mut art: ResMut<Art>,
    state: State,
    mut meshes: ResMut<Assets<Mesh>>,
    mut surfaces: ResMut<Assets<TitleSurface>>,
) {
    if !art.ready {
        return;
    }
    let shadows = &mut art.shadows;
    shadows.prepare(&mut meshes, &mut surfaces);
    shadows.instances.retain(|id, &mut entity| {
        let present = state.events.world.actors.contains_key(id);
        if !present {
            commands.entity(entity).despawn();
        }
        present
    });
    let (mesh, surface) = shadows.binding.as_ref().unwrap();
    for (&id, actor) in state.events.world.field_model_actors() {
        if !actor.field_model_pose().casts_shadow || shadows.instances.contains_key(&id) {
            continue;
        }
        let material = surfaces.get(surface).unwrap().clone();
        let entity = commands
            .spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(surfaces.add(material)),
                Transform::default(),
                Visibility::Hidden,
                // Contact shadows darken translucent floor effects too.
                DrawOrder(crate::draw_order::Layer::Shadows, 0, 0),
                Shadow(id, actor.instance),
            ))
            .id();
        shadows.instances.insert(id, entity);
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)] // Independent joint, surface and prediction resources.
pub(super) fn pose(
    art: Res<Art>,
    state: State,
    graphics: crate::config::Graphics,
    mut prediction: Option<ResMut<super::Prediction>>,
    actors: Query<(Entity, &ActorPart, &Transform), Without<Shadow>>,
    mut transforms: ParamSet<(
        TransformHelper,
        Query<(
            &mut Shadow,
            &mut Transform,
            &mut Visibility,
            &mut DrawOrder,
            &MeshMaterial3d<TitleSurface>,
        )>,
    )>,
    mut applied: ResMut<Applied>,
    mut materials: ResMut<Assets<TitleSurface>>,
) {
    let enhanced = graphics.enhanced_lighting();
    // Animation has run, but propagation has not. Compute this tick's joint
    // transforms explicitly so moving characters do not leave a delayed shadow.
    let helper = transforms.p0();
    for (_, part, _) in actors
        .iter()
        .filter(|(_, part, _)| part.part == 0 && !part.prepared)
    {
        applied.loading(Request::Shadow(part.actor));
    }
    let anchors: BTreeMap<_, _> = actors
        .iter()
        .filter(|(_, part, _)| part.part == 0)
        .filter_map(|(root, part, transform)| {
            let actor = state.events.world.field_model_actor(part.actor)?;
            let anchor = helper
                .compute_global_transform(part.shadow_anchor?)
                .ok()?
                .translation();
            // Bubble raises the rendered root while the floor query stays at
            // the actor's navigation point. Attached roots need world space.
            let (ground_point, foot_height) = if actor.attachment.is_some() {
                let origin = helper.compute_global_transform(root).ok()?.translation();
                (origin.to_array(), origin.z)
            } else {
                (actor.field_model_pose().position, transform.translation.z)
            };
            Some((part.actor, (anchor, ground_point, foot_height)))
        })
        .collect();
    let collision = state.field().collision();
    // Moving floors belong to the speculative world too. The temporary mesh
    // uses the existing scratch arena and is released before the next consumer.
    let future_collision = prediction
        .as_deref_mut()
        .and_then(|p| p.scratch(|s, _| s.collision()));
    for (mut shadow, mut transform, mut visibility, mut order, material) in &mut transforms.p1() {
        let Some(actor) = state.events.world.field_model_actor(shadow.0) else {
            continue;
        };
        let pose = actor.field_model_pose();
        let future = prediction.as_ref().and_then(|p| {
            let next = p.field()?.events.world.field_model_actor(shadow.0)?;
            (super::prediction::continuous_actor(actor, next)
                && pose.casts_shadow == next.field_model_pose().casts_shadow)
                .then_some((next, p.alpha))
        });
        let mut alpha = f32::from(pose.shadow_alpha) / 255.;
        let mut radius = pose.shadow_radius;
        if let Some((next, fraction)) = future {
            let next = next.field_model_pose();
            alpha += (f32::from(next.shadow_alpha) / 255. - alpha) * fraction;
            radius += (next.shadow_radius - radius) * fraction;
        }
        // Overlapping black-alpha quads still round differently when reordered.
        let actor_order = state
            .events
            .world
            .actor_order()
            .iter()
            .position(|id| *id == shadow.0)
            .expect("shadow actor has a submission order");
        order.set_if_neq(DrawOrder(crate::draw_order::Layer::Shadows, actor_order, 0));
        let anchor = anchors.get(&shadow.0);
        *visibility = Visibility::Hidden;
        if pose.visible()
            && state.events.world.tick >= actor.visible_from
            && pose.casts_shadow
            && let Some(&(anchor, ground_point, foot_height)) = anchor
        {
            let on_floor = place(
                &mut transform,
                anchor,
                support(&collision, ground_point, enhanced),
                art.shadows.spec.height_offset,
                shadow.1 != actor.instance,
            );
            // Attached positions are local to the parent's bone; the predicted
            // pose already moves their animated root.
            if let Some((next, fraction)) = future
                && actor.attachment.is_none()
                && next.attachment.is_none()
                && let Some(collision) = &future_collision
            {
                let (height, rotation) =
                    support(collision, next.field_model_pose().position, enhanced);
                let height = height + art.shadows.spec.height_offset;
                transform.translation.z += (height - transform.translation.z) * fraction;
                if let Some(rotation) = rotation.filter(|_| on_floor) {
                    transform.rotation = transform.rotation.slerp(rotation, fraction);
                }
            }
            let mut scale = radius / resonance_events::Actor::DEFAULT_RADIUS;
            if enhanced {
                // Measure separation from the same moving support used to draw
                // the quad. Neither the hip height nor the depth bias is lift.
                let floor = transform.translation.z - art.shadows.spec.height_offset;
                let strength = crate::lighting::contact_strength(
                    foot_height - floor,
                    art.shadows.spec.half_size * scale,
                );
                // Widen the footprint to compensate for the softer atlas mask.
                scale *= 1.18 + 0.38 * (1. - strength);
                alpha *= strength;
            }
            transform.scale = Vec3::new(scale, scale, 1.);
            shadow.1 = actor.instance;
            *visibility = Visibility::Inherited;
            applied.ack(Request::Shadow(shadow.0));
        }
        if materials
            .get(&material.0)
            .is_some_and(|m| m.tint.w != alpha)
        {
            materials.get_mut(&material.0).unwrap().tint.w = alpha;
        }
    }
}

fn support(collision: &WalkMesh, point: [f32; 3], enhanced: bool) -> (f32, Option<Quat>) {
    let mut surface = collision.ground_surface(point);
    // A falling actor can be more than a walking step above the floor.
    if enhanced && surface.is_none() {
        surface = collision.surface_below(point);
    }
    surface.map_or((point[2], None), |s| {
        let rotation = Quat::from_rotation_arc(Vec3::Z, Vec3::from_array(s.normal));
        (s.height, Some(rotation))
    })
}

fn place(
    transform: &mut Transform,
    anchor: Vec3,
    (height, rotation): (f32, Option<Quat>),
    height_offset: f32,
    replacement: bool,
) -> bool {
    // A missing floor keeps the actor's height and last floor tilt.
    // A replacement actor starts with a horizontal shadow.
    transform.translation = Vec3::new(anchor.x, anchor.y, height + height_offset);
    if let Some(rotation) = rotation {
        transform.rotation = rotation;
    } else if replacement {
        transform.rotation = Quat::IDENTITY;
    }
    rotation.is_some()
}

#[cfg(test)]
mod placement_tests {
    use super::*;
    use resonance_content::field::CollisionGroup;

    fn floor(origin: [f32; 3], slope: f32) -> CollisionGroup {
        CollisionGroup {
            surface: 0,
            vertices: [[-100., -100.], [100., -100.], [0., 100.]]
                .map(|[x, y]| [origin[0] + x, origin[1] + y, origin[2] + x * slope])
                .into(),
            triangles: vec![[0, 1, 2]],
        }
    }

    /// An offset hip can cross the edge of a floor while the feet remain on it.
    fn sloped_shadow(collision: &WalkMesh, foot: [f32; 3], hip: [f32; 3]) -> Transform {
        let mut quad = Transform::default();
        let floor = support(collision, foot, true);
        assert!(place(&mut quad, hip.into(), floor, 2., true));
        assert_eq!(quad.translation, Vec3::new(hip[0], hip[1], foot[2] + 2.));
        let normal = Vec3::new(-0.1, 0., 1.).normalize();
        assert!((quad.rotation * Vec3::Z).abs_diff_eq(normal, 0.00001));
        quad
    }

    #[test]
    fn attached_shadows_query_world_floor_and_follow_the_boat_without_a_floor() {
        let foot = [1733., 3499., -109.];
        let collision = WalkMesh::new(&[floor([0., -460., 45.], 0.), floor(foot, 0.1)]).unwrap();
        // Boat passengers keep local Z=45. Their hips are 85 above the world feet.
        let mut quad = sloped_shadow(&collision, foot, [1743., 3499., -24.]);
        // Leaving the floor retains the tilt until a new actor takes the slot.
        for (replacement, expected) in [(false, quad.rotation), (true, Quat::IDENTITY)] {
            let hip = Vec3::new(2000., 4000., -21.);
            let feet = [2000., 4000., -106.];
            let floor = support(&collision, feet, true);
            assert!(!place(&mut quad, hip, floor, 2., replacement));
            assert_eq!(quad.translation, Vec3::new(2000., 4000., -104.));
            assert_eq!(quad.rotation, expected);
        }
    }

    #[test]
    fn ordinary_shadows_keep_the_actor_floor_query_and_animated_horizontal_anchor() {
        let foot = [0., 0., 10.];
        let collision = WalkMesh::new(&[floor(foot, 0.1)]).unwrap();
        let quad = sloped_shadow(&collision, foot, [150., 0., 100.]);
        let airborne = [0., 0., 110.];
        assert_eq!(
            support(&collision, airborne, true),
            (foot[2], Some(quad.rotation))
        );
        assert_eq!(support(&collision, airborne, false), (airborne[2], None));
    }
}
