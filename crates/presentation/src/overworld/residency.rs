//! Track publication skips for hidden world variants.
use bevy::prelude::*;

#[derive(Resource, Default, Clone, Copy, serde::Serialize)]
pub(crate) struct Stats {
    pub skipped_publications: usize,
    sleeping_roots: usize,
    sleeping_meshes: usize,
    parks: u64,
    wakes: u64,
}
impl Stats {
    pub fn begin(&mut self) {
        self.sleeping_roots = 0;
        self.sleeping_meshes = 0;
        self.skipped_publications = 0;
    }

    /// Hidden batches retain their pose storage but skip both material
    /// publication and extraction. A wake publishes the current endpoints.
    pub fn observe(&mut self, sleeping: &mut bool, hidden: bool, draws: usize) {
        if hidden {
            self.sleeping_roots += 1;
            self.sleeping_meshes += draws;
            self.skipped_publications += 1;
            self.parks += u64::from(!*sleeping);
        } else {
            self.wakes += u64::from(*sleeping);
        }
        *sleeping = hidden;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::prelude::*;
    use crate::{
        materials::WorldSurface,
        model_asset::{Batch, Data},
        sparse_animation::affine::{Locals, Pose},
    };

    #[test]
    fn hidden_world_keeps_its_last_draw_until_it_wakes_with_the_current_pose() {
        let mut app = crate::sparse_animation::affine::transform_app();
        let data = std::sync::Arc::new(Data::fixture([0]));
        let model = app.spawn_node((
            super::super::WorldRoot,
            Batch::<WorldSurface>::fixture(data.clone(), &[default()]),
            Locals::new(data),
        ));
        let read =
            |app: &App| app.component::<Batch<WorldSurface>>(model).transforms[0].translation();
        for (frame, x) in [1., 1., 1., 4.].into_iter().enumerate() {
            *app.edit_component::<Visibility>(model) = if matches!(frame, 1 | 2) {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            };
            app.edit_component::<Locals>(model).rows[0].pose =
                Pose::Trs(Transform::from_xyz(frame as f32 + 1., 0., 0.));
            app.world_mut().run_schedule(PostUpdate);
            assert_eq!(read(&app).x, x);
        }
    }

    #[test]
    fn unchanged_hidden_variants_park_once_and_count_every_draw() {
        let mut stats = Stats::default();
        let mut sleeping = false;
        for hidden in [true, true, false, true, false, true, false, true] {
            stats.begin();
            stats.observe(&mut sleeping, hidden, 3);
            assert_eq!(stats.sleeping_meshes, if hidden { 3 } else { 0 });
            assert_eq!(stats.skipped_publications, usize::from(hidden));
        }
        assert_eq!((stats.parks, stats.wakes), (4, 3));
    }
}
