//! Opt-in wall timings around render stages, paired with Bevy GPU diagnostics.
//! These samples are asynchronous relative to main-loop frames.
use bevy::{
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems as Stage,
        mesh::RenderMesh,
        render_asset::ExtractedAssets,
        renderer::{RenderGraph, RenderGraphSystems as Graph},
        texture::GpuImage,
    },
};
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

#[derive(Resource, Clone, Default)]
pub(super) struct Shared(Arc<Mutex<Sample>>);
#[derive(Clone, Default, serde::Serialize)]
pub(super) struct Sample {
    frame: u64,
    total_ms: f64,
    thread_cpu_ms: f64,
    assets_thread_cpu_ms: f64,
    resources_thread_cpu_ms: f64,
    encode_thread_cpu_ms: f64,
    submit_thread_cpu_ms: f64,
    prepare_ms: f64,
    assets_ms: f64,
    geometry_ms: f64,
    views_ms: f64,
    queue_sort_ms: f64,
    resources_ms: f64,
    encode_ms: f64,
    submit_ms: f64,
    present_cleanup_ms: f64,
    title_records_updated: usize,
    title_record_bytes: usize,
    title_record_uploads: usize,
    // Historical schema names: title and world material-record writes only.
    // Native frame tables and Bevy mesh/image uploads are outside these totals.
    scene_upload_copies: usize,
    scene_upload_bytes: usize,
    /// Packed geometry snapshot copies and vertex-buffer uploads, separately.
    geometry_streams: crate::native::render::GeometryStats,
    meshes_extracted: usize,
    images_extracted: usize,
    /// Resolved draw items, including UI/offscreen items and pending pipelines.
    scene_items: usize,
}
impl Shared {
    pub fn snapshot(&self) -> Sample {
        self.0.lock().unwrap().clone()
    }
}
#[derive(Clone, Copy)]
struct Stamp(Instant, Option<u64>);
impl Stamp {
    fn now() -> Self {
        Self(Instant::now(), super::thread_cpu::now())
    }
    fn elapsed(self, end: Self) -> f64 {
        end.0.duration_since(self.0).as_secs_f64() * 1000.
    }
    fn cpu(self, end: Self) -> f64 {
        super::thread_cpu::elapsed_ms(self.1, end.1)
    }
}

#[derive(Resource)]
struct Times {
    boundaries: [Stamp; 6],
    views: [Instant; 2],
    extracted: [usize; 2],
}

// Only the render thread's boundaries carry CPU time. View preparation
// remains free to run on the workers.
fn stamp<const I: usize>(_: bevy::ecs::system::NonSendMarker, mut t: ResMut<Times>) {
    t.boundaries[I] = Stamp::now();
}
fn views<const I: usize>(mut t: ResMut<Times>) {
    t.views[I] = Instant::now();
}

pub(super) fn install(app: &mut App, pass_diagnostics: bool) {
    app.init_resource::<crate::renderer::TransformStats>();
    app.world_mut()
        .resource_mut::<crate::renderer::TransformStats>()
        .enabled = true;
    super::gpu_profile::install(app);
    let shared = Shared::default();
    app.insert_resource(shared.clone());
    if pass_diagnostics {
        app.add_plugins(bevy::render::diagnostic::RenderDiagnosticsPlugin);
    }
    let now = Instant::now();
    app.sub_app_mut(RenderApp)
        .insert_resource(shared)
        .insert_resource(Times {
            boundaries: [Stamp(now, None); 6],
            views: [now; 2],
            extracted: [0; 2],
        })
        .add_systems(
            Render,
            (
                start.before(Stage::ExtractCommands),
                stamp::<1>
                    .after(Stage::PrepareAssets)
                    .before(Stage::PrepareMeshes),
                views::<0>
                    .after(Stage::Specialize)
                    .before(Stage::PrepareViews),
                views::<1>.after(Stage::PrepareViews).before(Stage::Queue),
                stamp::<2>.after(Stage::PhaseSort).before(Stage::Prepare),
                finish.after(Stage::PostCleanup),
            ),
        )
        .add_systems(
            RenderGraph,
            (
                stamp::<3>.before(Graph::Begin),
                stamp::<4>.after(Graph::Render).before(Graph::Submit),
                stamp::<5>.after(Graph::Submit).before(Graph::Finish),
            ),
        );
}

fn start(
    _: bevy::ecs::system::NonSendMarker,
    mut t: ResMut<Times>,
    meshes: Option<Res<ExtractedAssets<RenderMesh>>>,
    images: Option<Res<ExtractedAssets<GpuImage>>>,
) {
    t.boundaries[0] = Stamp::now();
    t.extracted = [
        meshes.map_or(0, |a| a.extracted.len()),
        images.map_or(0, |a| a.extracted.len()),
    ];
}

fn finish(
    _: bevy::ecs::system::NonSendMarker,
    t: Res<Times>,
    shared: Res<Shared>,
    records: Option<Res<crate::materials::SurfaceRecordStats>>,
    uploads: Option<Res<crate::renderer::Uploads>>,
    drawn: Option<Res<crate::native::Drawn>>,
) {
    let mut s = shared.0.lock().unwrap();
    s.frame += 1;
    let [start, assets, sorted, graph, encoded, submitted] = t.boundaries;
    let [view_start, view_end] = t.views.map(|time| Stamp(time, None));
    let end = Stamp::now();
    s.total_ms = start.elapsed(end);
    s.thread_cpu_ms = start.cpu(end);
    s.assets_thread_cpu_ms = start.cpu(assets);
    s.resources_thread_cpu_ms = sorted.cpu(graph);
    s.encode_thread_cpu_ms = graph.cpu(encoded);
    s.submit_thread_cpu_ms = encoded.cpu(submitted);
    s.prepare_ms = start.elapsed(graph);
    s.assets_ms = start.elapsed(assets);
    s.geometry_ms = assets.elapsed(view_start);
    s.views_ms = view_start.elapsed(view_end);
    s.queue_sort_ms = view_end.elapsed(sorted);
    s.resources_ms = sorted.elapsed(graph);
    s.encode_ms = graph.elapsed(encoded);
    s.submit_ms = encoded.elapsed(submitted);
    s.present_cleanup_ms = submitted.elapsed(end);
    s.title_records_updated = records.as_ref().map_or(0, |r| r.updated);
    s.title_record_bytes = records.as_ref().map_or(0, |r| r.bytes);
    s.title_record_uploads = records.as_ref().map_or(0, |r| r.uploads);
    s.scene_upload_copies = uploads.as_ref().map_or(0, |u| u.stats.copies);
    s.scene_upload_bytes = uploads.as_ref().map_or(0, |u| u.stats.bytes);
    s.geometry_streams = drawn
        .as_ref()
        .map_or_else(Default::default, |drawn| drawn.geometry);
    s.meshes_extracted = t.extracted[0];
    s.images_extracted = t.extracted[1];
    s.scene_items = drawn.map_or(0, |drawn| drawn.draws.len());
}
