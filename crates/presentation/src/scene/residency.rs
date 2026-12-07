//! Retain render components while a scene's entities stay outside mesh queries.
//! Bones and transforms stay queryable so hidden accessories can animate and
//! wake with their current pose. Whole-world battle suspension has a separate
//! owner because it deliberately stops those updates too.
use crate::native::MeshMaterial3d;
use bevy::{mesh::skinning::SkinnedMesh, prelude::*};
#[cfg(test)]
use resonance_content::observe;

/// Keep separate batches: most descendants need just a visibility bit. A
/// hidden skeleton no longer stores empty mesh, material and skin slots.
#[derive(Component)]
pub(crate) struct Dormant<M: Asset> {
    meshes: Vec<(Entity, Mesh3d)>,
    materials: Vec<(Entity, MeshMaterial3d<M>)>,
    skins: Vec<(Entity, SkinnedMesh)>,
    views: Vec<Entity>,
}

impl<M: Asset> Default for Dormant<M> {
    fn default() -> Self {
        Self {
            meshes: default(),
            materials: default(),
            skins: default(),
            views: default(),
        }
    }
}
impl<M: Asset> Dormant<M> {
    pub fn suspend(world: &mut World, roots: impl Iterator<Item = Entity>) -> Self {
        let mut pending: Vec<_> = roots.collect();
        let mut saved = Self::default();
        while let Some(entity) = pending.pop() {
            let Ok(mut node) = world.get_entity_mut(entity) else {
                continue;
            };
            if let Some(children) = node.get::<Children>() {
                pending.extend(children.iter());
            }
            if let Some(mesh) = node.take::<Mesh3d>() {
                saved.meshes.push((entity, mesh));
            }
            if let Some(material) = node.take::<MeshMaterial3d<M>>() {
                saved.materials.push((entity, material));
            }
            if let Some(skin) = node.take::<SkinnedMesh>() {
                saved.skins.push((entity, skin));
            }
            if node.take::<ViewVisibility>().is_some() {
                saved.views.push(entity);
            }
        }
        saved
    }

    pub fn resume(self, world: &mut World) {
        // Retired entities may have vanished. Bevy restores every surviving
        // entity in a batch and reports only the removed IDs.
        let _ = world.try_insert_batch(self.meshes);
        let _ = world.try_insert_batch(self.materials);
        let _ = world.try_insert_batch(self.skins);
        let _ = world.try_insert_batch(
            self.views
                .into_iter()
                .map(|e| (e, ViewVisibility::default())),
        );
    }

    pub fn mesh_count(&self) -> usize {
        self.meshes.len()
    }

    #[cfg(test)]
    pub fn assert_suspended(&self, world: &World) {
        for entity in self
            .meshes
            .iter()
            .map(|m| m.0)
            .chain(self.materials.iter().map(|m| m.0))
            .chain(self.skins.iter().map(|m| m.0))
            .chain(self.views.iter().copied())
        {
            observe! { format_args!("dormant {entity:?}");
                world.get::<Mesh3d>(entity).is_none();
                world.get::<MeshMaterial3d<M>>(entity).is_none();
                world.get::<SkinnedMesh>(entity).is_none();
                world.get::<ViewVisibility>(entity).is_none();
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{materials::WorldSurface, test_support::TestApp};
    use bevy::{
        camera::visibility::DynamicSkinnedMeshBounds, mesh::skinning::SkinnedMeshInverseBindposes,
    };

    pub struct SkinnedDraw {
        pub root: Entity,
        pub bone: Entity,
        pub draw: Entity,
        pub mesh: Handle<Mesh>,
        pub material: Handle<WorldSurface>,
        pub inverse: Handle<SkinnedMeshInverseBindposes>,
    }

    impl SkinnedDraw {
        pub fn spawn(world: &mut World, mesh: Mesh, visibility: Visibility) -> Self {
            world.init_resource::<Assets<Mesh>>();
            world.init_resource::<Assets<WorldSurface>>();
            world.init_resource::<Assets<SkinnedMeshInverseBindposes>>();
            let mesh = TestApp::add_asset(world, mesh);
            let material = TestApp::add_asset(world, WorldSurface::default());
            let inverse = TestApp::add_asset(
                world,
                SkinnedMeshInverseBindposes::from(vec![Mat4::IDENTITY]),
            );
            let root = world.spawn_node((Transform::IDENTITY, Visibility::Hidden));
            let bone = world.spawn_node((
                Transform::from_xyz(1., 2., 3.),
                Visibility::Inherited,
                ChildOf(root),
            ));
            let draw = world.spawn_node((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                SkinnedMesh {
                    inverse_bindposes: inverse.clone(),
                    joints: vec![bone],
                },
                DynamicSkinnedMeshBounds,
                visibility,
                ChildOf(bone),
            ));
            Self {
                root,
                bone,
                draw,
                mesh,
                material,
                inverse,
            }
        }

        pub fn check(&self, world: &World) {
            let draw = self.draw;
            let skin = world.component::<SkinnedMesh>(draw);
            observe! {format_args!("resumed {draw:?}");
                world.component::<Mesh3d>(draw).0.id() => self.mesh.id();
                world.component::<MeshMaterial3d<WorldSurface>>(draw).0.id() => self.material.id();
                world.component::<ChildOf>(draw).parent() => self.bone;
                world.get::<ViewVisibility>(draw).is_some();
                skin.joints => [self.bone];
                skin.inverse_bindposes.id() => self.inverse.id();
            }
            world.asset(&self.mesh);
            world.asset(&self.material);
            world.asset(&self.inverse);
        }
    }

    #[test]
    fn inactive_graph_leaves_render_queries_and_resumes_with_the_same_assets_and_entities() {
        let mut world = World::new();
        let mesh = Mesh::new(
            bevy::mesh::PrimitiveTopology::TriangleList,
            bevy::asset::RenderAssetUsages::default(),
        );
        let graph = SkinnedDraw::spawn(&mut world, mesh, Visibility::Hidden);
        let SkinnedDraw {
            root, bone, draw, ..
        } = graph;
        let active = world.spawn_node((
            Mesh3d(graph.mesh.clone()),
            DynamicSkinnedMeshBounds,
            Visibility::Inherited,
        ));
        let count_bounds = |world: &mut World| {
            world
                .query_filtered::<Entity, (With<Mesh3d>, With<DynamicSkinnedMeshBounds>)>()
                .iter(world)
                .count()
        };
        assert_eq!(count_bounds(&mut world), 2);
        for _ in 0..3 {
            let dormant = Dormant::<WorldSurface>::suspend(&mut world, std::iter::once(root));
            assert!(world.get::<Mesh3d>(draw).is_none());
            assert_eq!(count_bounds(&mut world), 1);
            assert_eq!(world.query::<&SkinnedMesh>().iter(&world).count(), 0);
            for entity in [root, bone, draw] {
                assert!(world.get::<ViewVisibility>(entity).is_none());
            }
            observe!(
                world.get::<Mesh3d>(active).is_some(),
                world.get::<MeshMaterial3d<WorldSurface>>(draw).is_none(),
                world.get::<ChildOf>(draw).unwrap().parent() => bone,
                world.get::<Transform>(bone).unwrap().translation => Vec3::new(1., 2., 3.),

            );
            world.asset(&graph.mesh);
            world.asset(&graph.material);
            dormant.resume(&mut world);
            observe!(
                *world.get::<Visibility>(draw).unwrap() => Visibility::Hidden,
                count_bounds(&mut world) => 2,
            );
            graph.check(&world);
            for entity in [root, bone, draw] {
                assert!(world.get::<ViewVisibility>(entity).is_some());
            }
        }
        let dormant = Dormant::<WorldSurface>::suspend(&mut world, std::iter::once(root));
        world.despawn(root);
        dormant.resume(&mut world);
        assert!(!world.entities().contains(draw));
    }
}
