//! Park a scene's draw batches together, leaving joint and attachment
//! transforms in place. The caller supplies all model roots, including props.
use crate::model_asset::Batch;
use bevy::prelude::*;

pub(crate) struct Dormant<M: Asset>(Vec<(Entity, Batch<M>)>);

impl<M: Asset> Default for Dormant<M> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<M: Asset> Dormant<M> {
    pub fn suspend(world: &mut World, roots: impl Iterator<Item = Entity>) -> Self {
        Self(
            roots
                .filter_map(|root| {
                    let model = world.get_entity_mut(root).ok()?.take::<Batch<M>>()?;
                    Some((root, model))
                })
                .collect(),
        )
    }

    pub fn resume(self, world: &mut World) {
        // A scene change may have retired some roots since suspension.
        let _ = world.try_insert_batch(self.0);
    }

    #[cfg(test)]
    pub fn assert_suspended(&self, world: &World) {
        for (root, _) in &self.0 {
            assert!(world.get::<Batch<M>>(*root).is_none());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{materials::WorldSurface, sparse_animation::affine::Locals, test_support::TestApp};
    use resonance_content::observe;

    #[test]
    fn inactive_graph_leaves_render_queries_and_resumes_with_current_pose_and_same_assets() {
        let mut world = World::new();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<WorldSurface>>();
        let mesh = TestApp::add_asset(&mut world, Mesh::from(Rectangle::default()));
        let material = TestApp::add_asset(&mut world, WorldSurface::default());
        let skin = crate::model_asset::identity_skin();
        let make = |world: &mut World| {
            let root = world.spawn_node((Transform::IDENTITY, Visibility::Hidden));
            world.entity_mut(root).insert(Batch::skinned(
                mesh.clone(),
                material.clone(),
                skin.clone(),
            ));
            root
        };
        let root = make(&mut world);
        let active = make(&mut world);
        let mut models = world.query_filtered::<Entity, With<Batch<WorldSurface>>>();
        let park = |world: &mut World| Dormant::<WorldSurface>::suspend(world, [root].into_iter());
        for epoch in 1..=3 {
            let dormant = park(&mut world);
            dormant.assert_suspended(&world);
            assert!(models.iter(&world).eq([active]));
            world.edit_component::<Locals>(root).rows[0].pose =
                Transform::from_xyz(1., epoch as f32, 3.).into();
            dormant.resume(&mut world);
            let batch = world.component::<Batch<WorldSurface>>(root);
            observe! { format_args!("waking epoch {epoch}");
                models.iter(&world).count() => 2;
                world.component::<Locals>(root).rows[0].pose.global().translation().y => epoch as f32;
                world.component::<Visibility>(root) => &Visibility::Hidden;
                std::sync::Arc::ptr_eq(&batch.data,&world.component::<Locals>(root).data);
                batch.data.draws[0].mesh => mesh;
                batch.slots[0].material => material;
                std::sync::Arc::ptr_eq(batch.data.draws[0].skin.as_ref().unwrap(), &skin);
            }
        }
        let dormant = park(&mut world);
        world.despawn(root);
        dormant.resume(&mut world);
        assert!(world.get_entity(root).is_err());
    }
}
