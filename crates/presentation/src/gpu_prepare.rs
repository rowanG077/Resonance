//! Prepare the native renderer's pipelines before their draws are visible.
mod observer;
use crate::native::{
    Prepare,
    render::{DrawRecipe, Preparer},
};
use bevy::{
    prelude::*,
    render::{Render, RenderApp, RenderSystems},
};
pub(crate) use observer::{Capture, Observer, Report, Shared, capture_submitted, pipeline};
use std::sync::{Arc, Mutex};

/// New scene owners register from the main world. The render schedule drains
/// that inbox before preparing requests, then observes the whole frame.
#[derive(Resource, Clone, Default)]
pub(crate) struct Registry(Arc<Mutex<Vec<Job>>>);
type Job = Box<dyn Fn(&mut Option<Preparer>, &Observer) -> bool + Send + Sync>;

/// Omit the sample count when the current scene pass determines it.
pub(crate) type Request = (DrawRecipe, Option<u32>);

impl Report {
    pub fn field(
        &mut self,
        mesh: AssetId<Mesh>,
        material: impl Into<Prepare>,
        samples: impl Into<Option<u32>>,
    ) {
        self.prepare(DrawRecipe::new(mesh, material, false, true), samples.into());
    }

    pub fn battle(&mut self, mesh: AssetId<Mesh>, material: impl Into<Prepare>, streamed: bool) {
        self.prepare(DrawRecipe::new(mesh, material, streamed, false), None);
    }

    pub fn ui(&mut self, surface: &crate::field_ui::Surface, samples: u32) {
        self.prepare(DrawRecipe::new(None, surface, true, true), Some(samples));
    }

    /// The sampled depth texture has single- and multisampled layouts.
    pub fn capture_mesh(&mut self, mesh: AssetId<Mesh>) {
        for samples in [1, 2] {
            self.field(
                mesh,
                Prepare::SceneSample {
                    masked: false,
                    depth_test: true,
                },
                samples,
            );
        }
    }

    pub fn prepare(&mut self, recipe: DrawRecipe, samples: Option<u32>) {
        self.direct = true;
        self.meshes.extend(recipe.mesh);
        let request = (recipe, samples);
        // Early uploads and final scene admission share this report. Keep the
        // identity after preparation too, so later stages cannot requeue it.
        if self.requested.insert(request) {
            self.requests.push(request);
        }
    }
}
/// Registration and lifetime go together. Dropping the last main-world owner
/// retires preparation without a separate unregister or retaining asset handles.
pub(crate) fn track(world: &World, observe: fn(&mut Report, &Observer)) -> Arc<Mutex<Report>> {
    owner(world, |report| report, observe)
}

pub(crate) fn draws(report: &mut Report, observer: &Observer) {
    observer.render(report, None);
}

pub(crate) fn owner<T: Default + Send + Sync + 'static>(
    world: &World,
    project: fn(&mut T) -> &mut Report,
    observe: fn(&mut T, &Observer),
) -> Arc<Mutex<T>> {
    let owner = Arc::new(Mutex::new(T::default()));
    let source = Arc::downgrade(&owner);
    let job = move |pipelines: &mut Option<Preparer>, observer: &Observer| {
        let Some(source) = source.upgrade() else {
            return false;
        };
        let mut state = source.lock().unwrap();
        let report = project(&mut state);
        if !report.submitted && !report.requests.is_empty() {
            // Upload-only owners can use the observer without the native renderer.
            let pipelines = pipelines.as_mut().expect("native pipeline preparation");
            report.requests.retain(|request| {
                let Some(id) = pipelines.prepare(request, observer) else {
                    return true;
                };
                report.pipelines.insert(id);
                false
            });
        }
        observe(&mut state, observer);
        true
    };
    world
        .resource::<Registry>()
        .0
        .lock()
        .unwrap()
        .push(Box::new(job));
    owner
}

pub(crate) fn install(app: &mut App) {
    if app.get_sub_app(RenderApp).is_none() || app.world().contains_resource::<Registry>() {
        return;
    }
    let registry = Registry::default();
    app.insert_resource(registry.clone())
        .sub_app_mut(RenderApp)
        .insert_resource(registry)
        .add_systems(
            Render,
            prepare
                .after(RenderSystems::Render)
                .before(RenderSystems::Cleanup),
        );
}

fn prepare(
    registry: Res<Registry>,
    mut jobs: Local<Vec<Job>>,
    mut pipelines: Option<Preparer>,
    observer: Observer,
) {
    profile_span!("pipeline registry");
    jobs.append(&mut registry.0.lock().unwrap());
    jobs.retain(|job| job(&mut pipelines, &observer));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_unique_across_stages_and_keep_distinct_draw_inputs() {
        let mesh = AssetId::<Mesh>::default();
        let material = crate::native::Prepare::from(&crate::materials::TitleSurface::default());
        let mut report = Report::default();
        report.field(mesh, material, 1);
        report.field(mesh, material, 1);
        assert_eq!(report.requests.len(), 1);
        // Preparation drains the pending queue. A final admission fence still
        // needs the existing pipeline, without repeating its preparation.
        report.requests.clear();
        report.restart_submission(false);
        report.field(mesh, material, 1);
        assert!(report.requests.is_empty());
        let mut meshes = Assets::<Mesh>::default();
        let other_mesh = meshes.add(Mesh::from(Rectangle::default())).id();
        let other_material = crate::native::Prepare::from(&crate::materials::TitleSurface {
            depth_write: false,
            ..default()
        });
        let sample = crate::native::Prepare::SceneSample {
            masked: false,
            depth_test: true,
        };

        for (fog, mesh, material, streamed, samples) in [
            (true, mesh, material, true, 1),
            (false, mesh, material, false, 1),
            (true, mesh, material, false, 4),
            (true, other_mesh, material, false, 1),
            (true, mesh, other_material, false, 1),
            (true, mesh, sample, false, 1),
        ] {
            report.prepare(
                DrawRecipe::new(mesh, material, streamed, fog),
                Some(samples),
            );
        }
        resonance_content::observe!(report.requests.len() => 6, report.requested.len() => 7);
    }
}
