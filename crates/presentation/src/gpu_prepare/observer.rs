use crate::prelude::*;
use bevy::{
    ecs::system::SystemParam,
    prelude::*,
    render::{
        extract_resource::ExtractResource,
        mesh::RenderMesh,
        render_asset::RenderAssets,
        render_resource::{CachedPipelineState, CachedRenderPipelineId, PipelineCache, PollType},
        renderer::{RenderDevice, RenderQueue},
        sync_world::MainEntity,
        texture::GpuImage,
    },
};
use std::{
    collections::HashSet,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

type Policy<'a> = Option<(&'a resonance_content::diagnostics::Diagnostics, &'a str)>;

/// Only terminal shader failures are errors. Retryable imports and queued
/// pipelines count as pending for both visible draws and direct preparation.
pub(crate) fn pipeline(
    cache: &PipelineCache,
    id: CachedRenderPipelineId,
) -> Result<bool, &bevy::shader::ShaderCacheError> {
    match cache.get_render_pipeline_state(id) {
        CachedPipelineState::Ok(_) => Ok(true),
        CachedPipelineState::Err(error) if !shader_pending(error) => Err(error),
        _ => Ok(false),
    }
}

/// Bevy retries these states when the shader or one of its imports arrives.
pub(crate) fn shader_pending(error: &bevy::shader::ShaderCacheError) -> bool {
    use bevy::shader::ShaderCacheError;
    matches!(
        error,
        ShaderCacheError::ShaderNotLoaded(_) | ShaderCacheError::ShaderImportNotYetAvailable
    )
}

#[derive(Resource, Clone, Default)]
pub(crate) struct Shared(pub Arc<Mutex<Report>>);

impl Shared {
    /// Register an independently owned preparation with the render observer.
    pub(crate) fn new(world: &World) -> Self {
        Self(super::track(world, super::draws))
    }
}

/// A fresh token is extracted with the pose whose render submission must finish.
#[derive(Resource, Clone, Default, ExtractResource)]
#[extract_app(bevy::render::RenderApp)]
pub(crate) struct Capture(pub Option<Arc<AtomicBool>>);

pub(crate) fn capture_submitted(
    capture: Res<Capture>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let Some(completed) = &capture.0 else { return };
    let _ = device.poll(PollType::Poll);
    if !completed.load(Ordering::Acquire) {
        let completed = completed.clone();
        queue.on_submitted_work_done(move || completed.store(true, Ordering::Release));
    }
}
/// One preparation report covers uploads, real draw pipelines and submission.
/// It owns no scene or asset handles; the requesting owner retains those.
#[derive(Default)]
pub(crate) struct Report {
    pub armed: bool,
    pub direct: bool,
    pub requests: Vec<crate::gpu_prepare::Request>,
    pub requested: HashSet<crate::gpu_prepare::Request>,
    pub expected: HashSet<MainEntity>,
    pub pending: HashSet<MainEntity>,
    pub pipelines: HashSet<CachedRenderPipelineId>,
    pub meshes: HashSet<AssetId<Mesh>>,
    pub images: HashSet<AssetId<Image>>,
    pub completed: Arc<AtomicBool>,
    pub submitted: bool,
    pub error: Option<String>,
    pub seen: usize,
}

impl Report {
    pub(crate) fn ready(&self, scope: &str) -> anyhow::Result<bool> {
        if let Some(error) = &self.error {
            anyhow::bail!("{scope}: {error}");
        }
        Ok(self.completed.load(Ordering::Acquire))
    }

    /// Shared startup batches can be polled while sibling stages are still
    /// working. Completed batches remain valid past the admission deadline.
    pub(crate) fn waiting(
        &self,
        since: std::time::Instant,
        scope: &str,
    ) -> anyhow::Result<Option<bool>> {
        if self.ready(scope)? {
            return Ok(Some(true));
        }
        (since.elapsed().as_secs() < 120).require_with(|| format!("{scope} timed out"))?;
        Ok(self.armed.then_some(false))
    }
    /// Keep prepared assets and pipelines, but wait for a fresh submission.
    /// Earlier GPU callbacks retain their old completion token.
    pub(crate) fn restart_submission(&mut self, armed: bool) {
        self.armed = armed;
        self.submitted = false;
        self.completed = Arc::new(AtomicBool::new(false));
    }

    pub(crate) fn failure(&mut self, error: String, policy: Policy<'_>) -> bool {
        if let Some((diagnostics, scope)) = policy
            && diagnostics
                .report(scope, anyhow::anyhow!(error.clone()))
                .is_ok()
        {
            true
        } else {
            self.error = Some(error);
            false
        }
    }
    fn failed_draw(&mut self, entity: MainEntity, error: String, policy: Policy<'_>) -> bool {
        let tolerated = self.failure(error, policy);
        if tolerated {
            self.expected.remove(&entity);
        }
        tolerated
    }
}

#[derive(SystemParam)]
pub(crate) struct Observer<'w> {
    pub cache: Res<'w, PipelineCache>,
    pub samples: Option<Res<'w, crate::native::render::SamplePipelines>>,
    pub resident: Option<Res<'w, crate::loading::Resident>>,
    device: Res<'w, RenderDevice>,
    queue: Res<'w, RenderQueue>,
    pub meshes: Res<'w, RenderAssets<RenderMesh>>,
    images: Res<'w, RenderAssets<GpuImage>>,
    /// Draws of the native frame renderer.
    native: Option<Res<'w, crate::native::Drawn>>,
}

impl Observer<'_> {
    pub fn assets_ready(&self, report: &Report) -> bool {
        report
            .meshes
            .iter()
            .all(|id| self.meshes.get(*id).is_some())
            && report
                .images
                .iter()
                .all(|id| self.images.get(*id).is_some())
    }

    pub fn failed(&self, report: &Report) -> Option<String> {
        report
            .pipelines
            .iter()
            .find_map(|&id| pipeline(&self.cache, id).err())
            .map(ToString::to_string)
    }

    /// Pipeline failures follow the requesting scene's existing diagnostic policy.
    pub fn render(&self, report: &mut Report, policy: Policy<'_>) {
        if !report.armed
            || report.completed.load(Ordering::Acquire)
            || !report.requests.is_empty()
            || (policy.is_none() && report.expected.is_empty() && !report.direct)
        {
            return;
        }
        let _ = self.device.poll(PollType::Poll);
        if report.submitted {
            return;
        }
        if report.direct {
            let mut ready = true;
            let failed: Vec<_> = report
                .pipelines
                .iter()
                .filter_map(|&id| match pipeline(&self.cache, id) {
                    Ok(done) => {
                        ready &= done;
                        None
                    }
                    Err(error) => Some((id, error.to_string())),
                })
                .collect();
            for (id, error) in failed {
                if report.failure(error, policy) {
                    report.pipelines.remove(&id);
                } else {
                    return;
                }
            }
            if !ready {
                return;
            }
        }
        self.observe(report, policy, true);
        if report.error.is_none()
            && report.pending.is_empty()
            && self.assets_ready(report)
            && self
                .native
                .as_ref()
                .is_none_or(|native| native.pending == 0)
        {
            self.submit(report);
        }
    }

    /// Active battles still observe shader replacement failures after admission.
    pub fn watch(&self, report: &mut Report, policy: Policy<'_>) {
        self.observe(report, policy, false);
    }

    fn observe(&self, report: &mut Report, policy: Policy<'_>, collect_ready: bool) {
        // Resolve directly against the expected set. Multiple views can use
        // the same entity and only one of them needs a completed pipeline.
        let mut pending = collect_ready.then(|| report.expected.clone());
        let native = self
            .native
            .iter()
            .flat_map(|native| native.draws.iter().copied());
        for (entity, id) in native {
            if !report.expected.contains(&entity) {
                continue;
            }
            report.pipelines.insert(id);
            match pipeline(&self.cache, id) {
                Ok(false) => continue,
                Ok(true) => (),
                Err(error) => {
                    if !report.failed_draw(entity, error.to_string(), policy) {
                        return;
                    }
                    report.pipelines.remove(&id);
                }
            }
            if let Some(pending) = &mut pending {
                pending.remove(&entity);
            }
        }
        if let Some(pending) = pending {
            report.seen = report.expected.len() - pending.len();
            report.pending = pending;
        }
    }

    /// Upload batches do not need draw entities, but still wait for the GPU.
    pub fn uploaded(&self, report: &mut Report) {
        if !report.armed || report.completed.load(Ordering::Acquire) {
            return;
        }
        let _ = self.device.poll(PollType::Poll);
        if !report.submitted && self.assets_ready(report) {
            self.submit(report);
        }
    }

    fn submit(&self, report: &mut Report) {
        report.submitted = true;
        let completed = report.completed.clone();
        self.queue
            .on_submitted_work_done(move || completed.store(true, Ordering::Release));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::diagnostics::Diagnostics;

    #[test]
    fn failed_draw_policy_preserves_healthy_work_and_never_acknowledges_the_gpu() {
        let mut world = World::new();
        let failed: MainEntity = world.spawn_empty().id().into();
        let healthy: MainEntity = world.spawn_empty().id().into();
        for paranoid in [false, true] {
            let diagnostics = Diagnostics::new(paranoid);
            let mut report = Report {
                armed: true,
                expected: [failed, healthy].into(),
                ..default()
            };
            assert_eq!(
                report.failed_draw(failed, "bad shader".into(), Some((&diagnostics, "draw"))),
                !paranoid
            );
            assert!(report.expected.contains(&healthy));
            assert_eq!(report.expected.contains(&failed), paranoid);
            assert_eq!(report.error.is_some(), paranoid);
            assert_eq!(diagnostics.entries().len(), 1);
            if !paranoid {
                assert!(report.failed_draw(
                    healthy,
                    "also failed".into(),
                    Some((&diagnostics, "draw"))
                ));
                assert!(report.expected.is_empty());
            }
            assert!(!report.submitted);
            assert!(!report.completed.load(Ordering::Acquire));
        }
        let mut strict = Report::default();
        assert!(!strict.failed_draw(failed, "required pipeline".into(), None));
        assert_eq!(strict.error.as_deref(), Some("required pipeline"));
    }
}
