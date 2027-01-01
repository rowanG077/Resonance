//! Serial hierarchy propagation for our small, frequently animated scenes.
//!
//! Similar transform stalls are tracked in Bevy issue #19411:
//! https://github.com/bevyengine/bevy/issues/19411
use crate::{
    materials::WorldSurface,
    model_asset::Batch,
    sparse_animation::affine::{Helper, Locals},
};
use bevy::{
    app::ValidateParentHasComponentPlugin,
    prelude::*,
    transform::{TransformSystems, systems::StaticTransformOptimizations},
};

pub(crate) struct SerialTransformPlugin;

#[derive(Resource, Default, Clone, Copy, serde::Serialize)]
pub(crate) struct Stats {
    #[serde(skip)]
    pub enabled: bool,
    roots: usize,
    nodes: usize,
    evaluations: usize,
}

impl Plugin for SerialTransformPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(ValidateParentHasComponentPlugin::<GlobalTransform>::default())
            .init_resource::<StaticTransformOptimizations>()
            .init_resource::<Stats>()
            .add_systems(PostStartup, propagate.in_set(TransformSystems::Propagate))
            .add_systems(PostUpdate, propagate.in_set(TransformSystems::Propagate));
    }
}

/// Model joints live in packed palettes. Only a handful of ordinary parent
/// relationships remain, so resolve these directly in the same coordinate
/// system as attachment queries. This avoids Bevy's parallel hierarchy queue.
#[allow(clippy::type_complexity)]
fn propagate(
    helper: Helper,
    mut roots: Query<(
        Entity,
        Ref<Transform>,
        &mut GlobalTransform,
        Has<ChildOf>,
        Option<&Locals>,
    )>,
    mut batches: Query<(
        &Visibility,
        Option<&mut Batch>,
        Option<&mut Batch<WorldSurface>>,
    )>,
    mut orphaned: RemovedComponents<ChildOf>,
    optimizations: Res<StaticTransformOptimizations>,
    mut offsets: Local<Vec<Vec3>>,
    mut stats: ResMut<Stats>,
) {
    let _timer = crate::performance::smoothing_profile::Timer::start(3);
    let enabled = stats.enabled;
    *stats = Stats {
        enabled,
        ..default()
    };
    // A detached child may now be a static root with an unchanged local.
    for entity in orphaned.read() {
        if let Ok((_, local, mut global, false, None)) = roots.get_mut(entity) {
            global.set_if_neq((*local).into());
        }
    }
    for (entity, local, mut global, parent, rig) in &mut roots {
        if enabled {
            stats.nodes += usize::from(parent);
            stats.roots += usize::from(!parent);
        }
        let world = if parent || rig.is_some() {
            let Ok(world) = helper.compute_global_transform(entity) else {
                continue;
            };
            world
        } else if !optimizations.is_enabled() || local.is_changed() || global.is_added() {
            (*local).into()
        } else {
            continue;
        };
        global.set_if_neq(world);
        if enabled {
            stats.evaluations += 1;
        }
        let Some(rig) = rig else { continue };
        let Ok((visibility, title, overworld)) = batches.get_mut(entity) else {
            continue;
        };
        let matrices = match (title, overworld) {
            (Some(batch), _) => &mut batch.into_inner().transforms,
            (_, Some(batch)) if *visibility != Visibility::Hidden => {
                &mut batch.into_inner().transforms
            }
            _ => continue,
        };
        rig.publish(world, matrices, &mut offsets);
        if enabled {
            stats.nodes += matrices.len();
            stats.evaluations += matrices.len();
        }
    }
}

#[cfg(test)]
mod tests;
