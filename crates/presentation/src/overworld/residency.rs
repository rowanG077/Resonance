//! Keep warmed assets resident without running visibility and skin bounds on
//! inactive worlds. Entity identities, hierarchy and GPU assets remain stable.
use crate::materials::WorldSurface;
use bevy::prelude::*;

pub(super) type Dormant = crate::scene::residency::Dormant<WorldSurface>;

#[derive(Resource, Default, Clone, Copy, serde::Serialize)]
pub(crate) struct Stats {
    pub skipped_publications: usize,
    sleeping_roots: usize,
    sleeping_meshes: usize,
    parks: u64,
    wakes: u64,
}
#[derive(Component)]
pub(super) struct Managed;

type VisibilityChange = (
    With<super::Instance>,
    Or<(Changed<Visibility>, Without<Managed>)>,
);
pub(super) type HiddenState<'s> = (
    &'s mut QueryState<(Entity, &'static Visibility, Has<Dormant>), VisibilityChange>,
    &'s mut QueryState<&'static Dormant, With<super::Instance>>,
    Local<'s, Vec<(Entity, bool, bool)>>,
);

/// Keep invisible variants out of skin/bounds/visibility queries, without
/// discarding their entities, authored hierarchy or resident GPU resources.
pub(super) fn sync_hidden(world: &mut World, state: HiddenState) {
    if !world.contains_resource::<super::warm::Draws>() && world.contains_resource::<super::Art>() {
        sync_hidden_inner(world, state);
    }
}
fn sync_hidden_inner(world: &mut World, (instances, dormant, mut changes): HiddenState) {
    changes.extend(instances.iter(world).map(|(entity, visibility, sleeping)| {
        (entity, *visibility == Visibility::Hidden, sleeping)
    }));
    let mut parks = 0;
    let mut wakes = 0;
    for (root, hidden, sleeping) in changes.drain(..) {
        if hidden && !sleeping {
            let dormant = Dormant::suspend(world, std::iter::once(root));
            world.entity_mut(root).insert(dormant);
            parks += 1;
        } else if !hidden && sleeping {
            world
                .entity_mut(root)
                .take::<Dormant>()
                .unwrap()
                .resume(world);
            wakes += 1;
        }
        world.entity_mut(root).insert(Managed);
    }
    let (roots, meshes) = dormant
        .iter(world)
        .fold((0, 0), |(roots, meshes), sleeping| {
            (roots + 1, meshes + sleeping.mesh_count())
        });
    let mut stats = world.resource_mut::<Stats>();
    stats.sleeping_roots = roots;
    stats.sleeping_meshes = meshes;
    stats.parks += parks;
    stats.wakes += wakes;
}

/// While a battle presents, no overworld system
/// runs and every world root is hidden. The roots' descendants (about 20k
/// entities) are then disabled, which takes them out of every default query:
/// transform and visibility propagation, change scans, extraction and the
/// frame compiler stop walking them. They are re-enabled before anything in
/// the overworld can run again. Roots stay enabled so world queries see them.
#[derive(Resource, Default)]
pub(super) struct Suspension(bool);
#[derive(Component)]
struct Suspended(Vec<Entity>);

fn battle_view_ready(world: &World) -> bool {
    world
        .get_resource::<crate::battle::Owner>()
        .is_some_and(crate::battle::Owner::view_ready)
}

pub(super) fn suspend(world: &mut World) {
    if battle_view_ready(world) {
        suspend_roots(world);
    }
}
fn suspend_roots(world: &mut World) {
    let mut roots = world
        .query_filtered::<(Entity, &Visibility), (With<super::WorldRoot>, Without<Suspended>)>();
    let roots: Vec<Entity> = roots
        .iter(world)
        .filter(|(_, visibility)| **visibility == Visibility::Hidden)
        .map(|(entity, _)| entity)
        .collect();
    if roots.is_empty() {
        return;
    }
    for root in roots {
        let descendants: Vec<_> = world
            .query::<&Children>()
            .query(world)
            .iter_descendants(root)
            .collect();
        world.insert_batch(
            descendants
                .iter()
                .map(|&entity| (entity, bevy::ecs::entity_disabling::Disabled)),
        );
        world.entity_mut(root).insert(Suspended(descendants));
    }
    world.resource_mut::<Suspension>().0 = true;
}

/// Ordered before every overworld system; does nothing while the battle presents.
pub(super) fn resume(world: &mut World) {
    if world.get_resource::<Suspension>().is_some_and(|s| s.0) && !battle_view_ready(world) {
        resume_roots(world);
    }
}
fn resume_roots(world: &mut World) {
    let mut roots = world.query_filtered::<Entity, With<Suspended>>();
    let roots: Vec<Entity> = roots.iter(world).collect();
    for root in roots {
        let Suspended(descendants) = world.entity_mut(root).take::<Suspended>().unwrap();
        for entity in descendants {
            if let Ok(mut entity) = world.get_entity_mut(entity) {
                entity.remove::<bevy::ecs::entity_disabling::Disabled>();
            }
        }
    }
    world.resource_mut::<Suspension>().0 = false;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::residency::tests::SkinnedDraw;
    use crate::test_support::TestApp;
    use bevy::mesh::skinning::SkinnedMesh;

    #[test]
    fn suspended_world_leaves_queries_until_resumed_with_roots_and_hierarchy_intact() {
        let mut world = World::new();
        world.init_resource::<Suspension>();
        let hidden = world.spawn_node((
            super::super::WorldRoot,
            Transform::IDENTITY,
            Visibility::Hidden,
        ));
        let shown = world.spawn_node((
            super::super::WorldRoot,
            Transform::IDENTITY,
            Visibility::Inherited,
        ));
        let bone = world.spawn_node((Transform::IDENTITY, ChildOf(hidden)));
        let leaf = world.spawn_node((Transform::IDENTITY, ChildOf(bone)));
        let visible_child = world.spawn_node((Transform::IDENTITY, ChildOf(shown)));
        let mut transforms = world.query::<(Entity, &Transform)>();
        assert_eq!(transforms.iter(&world).count(), 5);

        suspend_roots(&mut world);
        assert!(world.resource::<Suspension>().0);
        let live: Vec<Entity> = transforms.iter(&world).map(|(e, _)| e).collect();
        assert_eq!(live.len(), 3);
        assert!(live.contains(&hidden) && live.contains(&shown) && live.contains(&visible_child));
        assert_eq!(world.get::<ChildOf>(leaf).map(ChildOf::parent), Some(bone));
        // A second pass leaves suspended roots alone.
        suspend_roots(&mut world);
        assert_eq!(world.get::<Suspended>(hidden).map(|s| s.0.len()), Some(2));

        resume_roots(&mut world);
        resonance_content::observe!(
            !world.resource::<Suspension>().0,
            transforms.iter(&world).count() => 5,
            world.get::<Suspended>(hidden).is_none(),
            world.get::<bevy::ecs::entity_disabling::Disabled>(leaf).is_none(),
        );
    }

    #[test]
    fn invisible_variant_wakes_with_its_current_pose_and_original_gpu_assets() {
        let mut world = World::new();
        world.init_resource::<Stats>();
        let graph = SkinnedDraw::spawn(
            &mut world,
            Mesh::from(Rectangle::new(1., 1.)),
            Visibility::Inherited,
        );
        let SkinnedDraw {
            root, bone, draw, ..
        } = graph;
        world.entity_mut(root).insert((
            super::super::WorldRoot,
            super::super::Instance {
                role: super::super::Role {
                    model: super::super::Model::Actor(1),
                    placement: super::super::Placement::Single,
                    marker: super::super::MarkerPresentation::Plain,
                    character: None,
                },
                part: 0,
                materials: vec![graph.material.clone()],
                draws: vec![(draw, 0)],
                motion_draws: vec![],
                clip: Some((0, 0)),
                render: super::super::interpolation::Cache {
                    bones: crate::sparse_animation::Binding(vec![(bone, Transform::IDENTITY)])
                        .clip(),
                    ..default()
                },
            },
        ));
        world.run_system_cached(sync_hidden_inner).unwrap();
        assert_eq!(world.resource::<Stats>().sleeping_meshes, 1);
        assert!(world.get::<Dormant>(root).is_some());
        assert!(world.get::<SkinnedMesh>(draw).is_none());
        world.clear_trackers();
        world.run_system_cached(sync_hidden_inner).unwrap();
        assert_eq!(
            world.resource::<Stats>().parks,
            1,
            "unchanged hidden variants must not park repeatedly"
        );
        // A whole-world retirement must not steal the sleeping variant's assets.
        let inactive = Dormant::suspend(&mut world, std::iter::once(root));
        let instance = world
            .entity_mut(root)
            .take::<super::super::Instance>()
            .unwrap();
        inactive.resume(&mut world);
        world.entity_mut(root).insert(instance);
        assert!(world.get::<Mesh3d>(draw).is_none());
        for epoch in 1..=3 {
            world.clear_trackers();
            // The visibility owner publishes current state before waking.
            let transform = Transform::from_xyz(epoch as f32 * 30., 4., 8.);
            *world.edit_component::<Transform>(root) = transform;
            *world.edit_component::<Transform>(bone) = Transform::from_xyz(1., epoch as f32, 3.);
            *world.edit_component::<Visibility>(root) = Visibility::Inherited;
            world.run_system_cached(sync_hidden_inner).unwrap();
            resonance_content::observe! {format_args!("waking epoch {epoch}");
                world.get::<Dormant>(root).is_none();
                *world.component::<Transform>(root) => transform;
                world.component::<Transform>(bone).translation.y => epoch as f32;
            }
            graph.check(&world);
            world.clear_trackers();
            *world.edit_component::<Visibility>(root) = Visibility::Hidden;
            world.run_system_cached(sync_hidden_inner).unwrap();
            assert_eq!(world.resource::<Stats>().sleeping_meshes, 1);
            assert!(world.get::<Mesh3d>(draw).is_none());
        }
        assert_eq!(world.resource::<Stats>().parks, 4);
        assert_eq!(world.resource::<Stats>().wakes, 3);
        world.asset(&graph.mesh);
        world.asset(&graph.material);
        world.asset(&graph.inverse);
    }
}
