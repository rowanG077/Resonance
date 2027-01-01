//! Prepare the native renderer's pipelines before their draws are visible.
mod observer;
use crate::native::{
    Prepare,
    render::{DrawRecipe, Preparer},
};
use bevy::{
    camera::visibility::RenderLayers,
    prelude::*,
    render::{Render, RenderApp, RenderSystems, sync_world::MainEntity},
};
pub(crate) use observer::{Capture, Observer, Report, Shared, capture_submitted, pipeline};
use std::sync::{Arc, Mutex};

/// New scene owners register from the main world. The render schedule drains
/// that inbox before preparing requests, then observes the whole frame.
#[derive(Resource, Clone, Default)]
pub(crate) struct Registry(Arc<Mutex<Vec<Job>>>);
type Job = Box<dyn Fn(&mut Option<Preparer>, &Observer) -> bool + Send + Sync>;

/// Keep script-controlled variants grouped until the uploaded layout is known.
/// An omitted sample count follows the current scene pass.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Request {
    Exact(DrawRecipe, Option<u32>),
    FieldModel(DrawRecipe, u32),
}

/// A field holds its opening pose, a battle follows the visible scene, and a
/// preview also needs the quad that composites its offscreen camera.
pub(crate) enum Admission {
    Opening(RenderLayers),
    Live(RenderLayers),
    Composite(Entity, Entity),
}

impl Report {
    pub fn capture_scene(&mut self, compiled: &crate::native::Compiled, admission: Admission) {
        use Admission::*;
        if self.submitted || matches!(admission, Composite(..)) && !self.armed {
            return;
        }
        let views = compiled.views.iter().filter(|(id, view)| match &admission {
            Opening(layers) | Live(layers) => view.layers.intersects(layers),
            Composite(camera, _) => *id == camera,
        });
        self.expected.clear();
        let mut scene = false;
        for (_, view) in views {
            scene |= view.three_d;
            if matches!(admission, Opening(_)) {
                self.meshes.extend(view.meshes.iter().copied());
            }
            self.expected
                .extend(view.scene.iter().copied().map(MainEntity::from));
        }
        match admission {
            Opening(_) => self.armed = scene,
            Live(_) => self.armed = scene && !self.expected.is_empty(),
            Composite(_, quad) => {
                if scene {
                    self.expected.insert(quad.into());
                }
            }
        }
    }

    /// Keep pipeline dependencies even if an entry script hides a captured
    /// model before the scene can open.
    pub fn retain_visible(&mut self, world: &World) {
        if !self.completed.load(std::sync::atomic::Ordering::Acquire) {
            self.expected
                .retain(|e| crate::native::still_visible(world, e.id()));
        }
    }

    pub fn field(
        &mut self,
        mesh: impl Into<Option<AssetId<Mesh>>>,
        material: impl Into<Prepare>,
        samples: impl Into<Option<u32>>,
    ) {
        self.prepare(DrawRecipe::new(mesh, material, true), samples.into());
    }

    pub fn battle(&mut self, mesh: impl Into<Option<AssetId<Mesh>>>, material: impl Into<Prepare>) {
        self.prepare(DrawRecipe::new(mesh, material, false), None);
    }

    pub fn ui(&mut self, surface: &crate::field_ui::Surface, samples: u32) {
        self.prepare(DrawRecipe::new(None, surface, true), Some(samples));
    }

    pub fn field_model(
        &mut self,
        draw: &crate::model_asset::Draw,
        base: crate::materials::SurfaceKey,
        samples: u32,
    ) {
        self.enqueue(Request::FieldModel(
            DrawRecipe::model(draw, Prepare::Surface(base), true),
            samples,
        ));
    }

    pub fn battle_model(
        &mut self,
        draw: &crate::model_asset::Draw,
        surface: impl Into<crate::materials::SurfaceKey>,
    ) {
        self.prepare(
            DrawRecipe::model(draw, Prepare::Surface(surface.into()), false),
            None,
        );
    }

    /// The sampled depth texture has single- and multisampled layouts.
    pub fn capture_mesh(&mut self, mesh: AssetId<Mesh>, sample: &crate::native::SceneSample) {
        for samples in [1, 2] {
            self.field(mesh, sample.pipeline(), samples);
        }
    }

    pub fn prepare(&mut self, recipe: DrawRecipe, samples: Option<u32>) {
        self.enqueue(Request::Exact(recipe, samples));
    }

    fn enqueue(&mut self, request: Request) {
        self.direct = true;
        let (Request::Exact(recipe, _) | Request::FieldModel(recipe, _)) = request;
        self.meshes.extend(recipe.mesh);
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
            pipelines.prepare(report, observer);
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
                DrawRecipe::new((!streamed).then_some(mesh), material, fog),
                Some(samples),
            );
        }
        resonance_content::observe!(report.requests.len() => 6, report.requested.len() => 7);
    }
}
