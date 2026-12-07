//! Field preparation ownership and a verified, memory-backed asset reader.
mod field;
pub(crate) mod graphics;
pub(crate) mod party;
mod prefetch;
pub(crate) mod screen;
pub(crate) mod startup;
use anyhow::{Context as ContextExt, Result};
use bevy::{
    asset::io::{
        AssetReader, AssetReaderError, AssetSourceBuilder, AssetSourceId, PathStream, Reader,
        ReaderNotSeekableError, STACK_FUTURE_SIZE, SeekableReader, StackFuture,
    },
    prelude::*,
    tasks::futures_lite::io::{AsyncRead, AsyncSeek, Cursor},
};
pub(super) use prefetch::{FieldPending, FieldPrefetch};
use resonance_content::{
    diagnostics::Diagnostics,
    library::{Library, Snapshot},
    prepared::Files,
    session::SessionData,
};
use std::{
    io,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    task::{Context, Poll},
    thread::JoinHandle,
    time::Instant,
};

/// Tickets follow actual loaders, including after their requesting scene retires.
#[derive(Default)]
struct LoadScope {
    pending: AtomicUsize,
    files: Option<Arc<Files>>,
}
#[derive(Clone, Default)]
pub(super) struct LoadTasks(Arc<LoadScope>);
pub(super) struct LoadTicket(Arc<LoadScope>);
impl LoadTasks {
    pub fn ticket(&self) -> LoadTicket {
        self.0.pending.fetch_add(1, Ordering::Relaxed);
        LoadTicket(self.0.clone())
    }
    pub fn complete(&self) -> bool {
        self.0.pending.load(Ordering::Acquire) == 0
    }
}
impl Drop for LoadTicket {
    fn drop(&mut self) {
        self.0.pending.fetch_sub(1, Ordering::Release);
    }
}

/// Upload geometry and images without cloning or loading animation state.
fn geometry_only(part: &resonance_content::ScenePart) -> resonance_content::ScenePart {
    resonance_content::ScenePart {
        resource: part.resource,
        mesh: part.mesh.clone(),
        textures: part.textures.clone(),
        materials: part.materials.clone(),
        appearance: part.appearance.clone(),
        translation: part.translation,
        clips: Vec::new(),
        autoplay: false,
        reset_pose: part.reset_pose,
        texture_animations: Vec::new(),
        bone_names: part.bone_names.clone(),
        prepared_motions: None,
        prepared_geometry: part.prepared_geometry.clone(),
        material_nodes: part.material_nodes.clone(),
        outline_color: part.outline_color,
        secondary_motion: Default::default(),
    }
}

/// The asset reader and preparation workers share the current language's inputs.
/// Each in-flight read keeps its own immutable snapshot until it finishes.
pub(super) struct Published<T>(RwLock<Option<Arc<T>>>);

impl<T> Default for Published<T> {
    fn default() -> Self {
        Self(RwLock::new(None))
    }
}
impl<T> Published<T> {
    pub fn get(&self) -> Option<Arc<T>> {
        self.0.read().unwrap().clone()
    }

    pub fn install(&self, value: impl Into<Option<Arc<T>>>) {
        *self.0.write().unwrap() = value.into();
    }
}

/// A preparation can hold the installed library, while readers and render
/// systems retain only this shared state across language changes.
#[derive(Resource, Clone, Deref)]
pub(super) struct Resident {
    pub(super) library: Option<Library>,
    pub diagnostics: Diagnostics,
    #[deref]
    shared: Arc<Residency>,
}
#[derive(Default)]
pub(super) struct Residency {
    pub files: Published<Files>,
    scopes: Mutex<Vec<std::sync::Weak<LoadScope>>>,
    pub(crate) cache: Arc<Mutex<Cache>>,
    pub common: Arc<Published<startup::Common>>,
    pub active: AtomicBool,
    pub battle: AtomicBool,
    pub memory_reads: AtomicU64,
    pub unprepared_reads: AtomicU64,
}
impl Default for Resident {
    fn default() -> Self {
        let mut shared = Residency::default();
        shared.common = shared.cache.lock().unwrap().common.clone();
        Self {
            library: None,
            diagnostics: Diagnostics::new(true),
            shared: Arc::new(shared),
        }
    }
}
impl Resident {
    /// Read the currently selected captions even when no field menu is open.
    pub(super) fn menu_labels(&self) -> &std::collections::BTreeMap<String, String> {
        self.library
            .as_ref()
            .and_then(|library| {
                library
                    .document::<resonance_content::menu::MenuArt>("ui/menu.jsonc")
                    .ok()
            })
            .map_or_else(
                || &resonance_content::menu::engine().ui,
                |menu| &menu.labels,
            )
    }

    /// The reader and renderer outlive language changes. They use the shared
    /// preparations and flags, never the library that was open at startup.
    pub(super) fn clone_without_library(&self) -> Self {
        Self {
            library: None,
            diagnostics: self.diagnostics.clone(),
            shared: self.shared.clone(),
        }
    }

    pub(super) fn scope(&self, files: Arc<Files>) -> LoadTasks {
        let scope = Arc::new(LoadScope {
            pending: AtomicUsize::new(0),
            files: Some(files),
        });
        let mut scopes = self.scopes.lock().unwrap();
        scopes.retain(|scope| scope.strong_count() > 0);
        scopes.push(Arc::downgrade(&scope));
        LoadTasks(scope)
    }
    fn scoped_bytes(&self, path: &str) -> Option<Arc<[u8]>> {
        self.scopes
            .lock()
            .unwrap()
            .iter()
            .filter_map(std::sync::Weak::upgrade)
            .find_map(|scope| scope.files.as_ref()?.read_optional(path))
    }
    /// Slot previews and selected saves use the same definitions, including
    /// command-line loads that start before common preparation completes.
    pub(super) fn save_data(&self, root: &Path) -> Result<Arc<SessionData>> {
        if let Some(common) = self.common.get() {
            return Ok(common.data.clone());
        }
        let files = records(&self.library(root)?, self.diagnostics.clone())?;
        Ok(Arc::new(SessionData::load(&files)?))
    }

    pub fn change_language(
        &mut self,
        library: Library,
        common: Arc<startup::Common>,
        audio: crate::field_audio::Cache,
        files: Arc<Files>,
    ) {
        self.library = Some(library);
        self.common.install(common);
        let mut cache = self.cache.lock().unwrap();
        cache.previous = Arc::downgrade(&files);
        cache.audio.adopt_prepared(audio);
        self.files.install(files);
    }

    pub fn library(&self, root: &Path) -> Result<Library> {
        self.library
            .clone()
            .or_else(|| self.files.get()?.library().cloned())
            .map_or_else(|| Library::open(root, &[]), Ok)
    }
}

/// The minimum snapshot used by save slots before common preparation finishes.
pub(super) fn records(library: &Library, diagnostics: Diagnostics) -> Result<Files> {
    let mut snapshot = library.snapshot();
    resonance_content::preparation::records(&mut snapshot, &|| false)?;
    Files::from_snapshot(snapshot, || false, diagnostics)
}

#[derive(Default)]
pub(super) struct Cache {
    pub common: Arc<Published<startup::Common>>,
    pub audio: super::field_audio::Cache,
    /// The most recently captured field's bytes, while that field is still alive.
    pub previous: std::sync::Weak<Files>,
}
impl Published<startup::Common> {
    /// An admission uses one generation of definitions and their exact source files.
    pub(super) fn snapshot(
        &self,
        library: &Library,
    ) -> Result<(Option<Arc<startup::Common>>, Snapshot)> {
        let common = self.get();
        let snapshot = match &common {
            Some(common) => library.snapshot_with(&common.files)?,
            None => library.snapshot(),
        };
        Ok((common, snapshot))
    }
}

struct SharedReader(Cursor<Arc<[u8]>>);
impl AsyncRead for SharedReader {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut [u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.0).poll_read(cx, buffer)
    }
}
impl AsyncSeek for SharedReader {
    fn poll_seek(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        position: io::SeekFrom,
    ) -> Poll<io::Result<u64>> {
        Pin::new(&mut self.0).poll_seek(cx, position)
    }
}
impl Reader for SharedReader {
    fn read_to_end<'a>(
        &'a mut self,
        buffer: &'a mut Vec<u8>,
    ) -> StackFuture<'a, io::Result<usize>, STACK_FUTURE_SIZE> {
        StackFuture::from(async move {
            let position = self.0.position();
            let bytes = self.0.get_ref();
            let start = position.min(bytes.len() as u64) as usize;
            let count = bytes.len() - start;
            buffer.extend_from_slice(&bytes[start..]);
            self.0.set_position(position + count as u64);
            Ok(count)
        })
    }

    fn seekable(&mut self) -> Result<&mut dyn SeekableReader, ReaderNotSeekableError> {
        Ok(self)
    }
}

impl AssetReader for Resident {
    async fn read<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        let key = path.to_string_lossy();
        if key.contains('#') {
            resonance_content::media::validate_name(&key)
        } else {
            resonance_content::validate_asset_path(&key)
        }
        .map_err(asset_error)?;
        let bytes = self.files.get().and_then(|files| files.read_optional(&key));
        if let Some(bytes) = bytes
            .or_else(|| self.common.get()?.files.read_optional(&key))
            .or_else(|| self.scoped_bytes(&key))
        {
            self.memory_reads.fetch_add(1, Ordering::Relaxed);
            return Ok(SharedReader(Cursor::new(bytes)));
        }
        self.unprepared_reads.fetch_add(1, Ordering::Relaxed);
        self.diagnostics
            .report(
                "asset reader",
                anyhow::anyhow!("unprepared scene asset {}", path.display()),
            )
            .map_err(asset_error)?;
        Err(AssetReaderError::NotFound(path.to_owned()))
    }

    async fn read_meta<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        Err::<SharedReader, _>(AssetReaderError::NotFound(path.to_owned()))
    }
    async fn read_directory<'a>(
        &'a self,
        path: &'a Path,
    ) -> Result<Box<PathStream>, AssetReaderError> {
        Err(AssetReaderError::NotFound(path.to_owned()))
    }
    async fn is_directory<'a>(&'a self, _: &'a Path) -> Result<bool, AssetReaderError> {
        Ok(false)
    }
}

fn asset_error(error: anyhow::Error) -> AssetReaderError {
    AssetReaderError::Io(std::io::Error::other(format!("{error:#}")).into())
}

pub(super) fn install(app: &mut App, library: Option<&Library>) {
    prefetch::install(app);
    super::model_preview::register(app);
    let resident = Resident {
        library: library.cloned(),
        diagnostics: crate::diagnostics::policy(app.world()),
        ..Default::default()
    };
    resident_source(app, &resident);
    app.insert_resource(resident);
}

pub(super) fn resident_source(app: &mut App, resident: &Resident) {
    let reader = resident.clone_without_library();
    app.register_asset_source(
        AssetSourceId::Default,
        AssetSourceBuilder::new(move || {
            Box::new(super::texture::Textures {
                reader: Box::new(reader.clone()),
            })
        }),
    );
}

/// Return the worker error as data. Each caller joins all its parallel
/// branches before checking the results in dependency order.
pub(super) fn joined<T>(
    task: std::thread::ScopedJoinHandle<'_, Result<T>>,
    branch: &str,
) -> Result<T> {
    task.join()
        .map_err(|_| anyhow::anyhow!("{branch} preparation panicked"))?
}

/// Workers can check cancellation without owning or modifying the stop flag.
pub(super) type Cancelled<'a> = &'a (dyn Fn() -> bool + Sync);

pub(super) type Pending = Task<super::new_game::Session>;
pub(super) type BattlePending = Task<super::battle::Package>;
#[derive(Resource)]
pub(super) struct Task<T: Send + 'static> {
    cancelled: Arc<AtomicBool>,
    // Joining publishes the only result. No second completion channel can
    // race the worker's retirement. A panic still goes to the crash log.
    worker: Mutex<Option<JoinHandle<Result<T>>>>,
    pub started: Instant,
    name: String,
}
impl Pending {
    pub fn request(
        world: &World,
        checkpoint: Option<Vec<u8>>,
        preferences: Option<resonance_content::menu_data::CustomizeSettings>,
    ) -> Result<Self> {
        Self::start(
            world.resource::<crate::RunOptions>().assets.clone(),
            checkpoint,
            preferences,
            world.resource::<Resident>(),
        )
    }

    pub fn start(
        root: PathBuf,
        checkpoint: Option<Vec<u8>>,
        initial_preferences: Option<resonance_content::menu_data::CustomizeSettings>,
        resident: &Resident,
    ) -> Result<Self> {
        let library = resident.library(&root)?;
        let resident = resident.clone();
        let diagnostics = resident.diagnostics.clone();
        Self::spawn("session start / saved checkpoint", move |cancelled| {
            use super::new_game::{Session, UnplayablePosition};
            use super::saves::SceneCheckpoint;
            let Some(bytes) = checkpoint else {
                return Session::capture_start(
                    &library,
                    None,
                    initial_preferences,
                    &mut resident.cache.lock().unwrap(),
                    diagnostics,
                    cancelled,
                );
            };
            let (_, mut saved) =
                resonance_formats::save::decode::<SceneCheckpoint>(&bytes)?.into_parts();
            // Resolve saved keys before either scene gathers models or script dependencies.
            saved.validate_location()?;
            saved
                .progress_mut()
                .recover(resident.save_data(&root)?.as_ref())?;
            let mut cache = resident.cache.lock().unwrap();
            if let SceneCheckpoint::Field(field) = &saved {
                let fields =
                    library.catalogue::<resonance_content::field::document::Definition>()?;
                if fields.resolve(&field.field).is_ok() {
                    match Session::capture_start(
                        &library,
                        Some(field),
                        None,
                        &mut cache,
                        diagnostics.clone(),
                        cancelled,
                    ) {
                        Err(error)
                            if !field.starts_new_game_plus()
                                && error.is::<UnplayablePosition>() =>
                        {
                            warn!("Returning to the world map from {}: {error:#}", field.field);
                        }
                        result => return result,
                    }
                } else {
                    warn!(
                        "Saved field {} is unavailable, returning to the world map",
                        field.field
                    );
                }
            }
            let progress = saved.progress();
            let package = super::overworld::Selection::party(
                &library,
                &progress.party,
                progress.assets()?.cloned().collect(),
            )?
            .capture(&library, &mut cache, cancelled, diagnostics)?;
            Session::load_world_prepared(package, saved, &mut cache, cancelled)
        })
    }
}
pub(super) type WorldPending = Task<super::overworld::Package>;

impl BattlePending {
    pub fn battle(entry: super::battle::Entry, resident: &Resident) -> Result<Self> {
        Self::cached(
            format!(
                "battle {:?}; field {:?}; seed {}",
                entry.setup, entry.options.field, entry.options.random_seed
            ),
            resident,
            move |cache, diagnostics, stop| entry.prepare(cache, diagnostics, &stop),
        )
    }
}

impl<T: Send + 'static> Task<T> {
    pub(super) fn cached(
        name: impl Into<String>,
        resident: &Resident,
        prepare: impl FnOnce(&mut Cache, Diagnostics, Cancelled<'_>) -> Result<T> + Send + 'static,
    ) -> Result<Self> {
        let cache = resident.cache.clone();
        let diagnostics = resident.diagnostics.clone();
        Self::spawn(name, move |stop| {
            prepare(&mut cache.lock().unwrap(), diagnostics, stop)
        })
    }
    /// Extend the active snapshot on a worker, retaining the exact scene bytes.
    pub(super) fn media(
        name: impl Into<String>,
        files: Arc<Files>,
        missing: &'static str,
        prepare: impl FnOnce(&mut Snapshot, &dyn Fn() -> bool) -> Result<T> + Send + 'static,
    ) -> Result<Self> {
        let library = files.library().context(missing)?.clone();
        Self::spawn(name, move |stop| {
            let mut snapshot = library.snapshot();
            snapshot.reuse(files)?;
            prepare(&mut snapshot, stop)
        })
    }

    pub(super) fn spawn(
        name: impl Into<String>,
        job: impl FnOnce(Cancelled<'_>) -> Result<T> + Send + 'static,
    ) -> Result<Self> {
        let name = name.into();
        let worker_name = name.clone();
        info!(job = %name, "Starting background preparation");
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = cancelled.clone();
        let worker = std::thread::Builder::new()
            .name("scene-preparation".into())
            .spawn(move || {
                let _span = info_span!("scene_preparation", job = %worker_name).entered();
                let started = Instant::now();
                let cancelled = || stop.load(Ordering::Acquire);
                let result = job(&cancelled).with_context(|| format!("preparing {worker_name}"));
                let elapsed_ms = started.elapsed().as_millis();
                match &result {
                    Ok(_) => info!(elapsed_ms, "Preparation completed"),
                    Err(error) if cancelled() => {
                        debug!("Preparation cancelled: {error:#}")
                    }
                    Err(error) => error!(elapsed_ms, "Preparation failed: {error:#}"),
                }
                result
            })?;
        Ok(Self {
            cancelled,
            worker: Mutex::new(Some(worker)),
            started: Instant::now(),
            name,
        })
    }
    pub fn poll(&self) -> Result<Option<Result<T>>> {
        if self.is_running() {
            return Ok(None);
        }
        self.join().map(Some).with_context(|| format!(
            "preparation worker for {} stopped after {:.3}s (possibly panicked; see crash report)",
            self.name, self.started.elapsed().as_secs_f64()
        ))
    }

    /// A completed job and a stopped worker both produce terminal results.
    pub(super) fn result(&self) -> Option<Result<T>> {
        self.poll().transpose().map(Result::flatten)
    }

    /// CPU preparation runs independently of application and render updates.
    pub fn is_running(&self) -> bool {
        self.worker
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|job| !job.is_finished())
    }

    fn join(&self) -> Option<Result<T>> {
        let worker = self.worker.lock().unwrap().take()?;
        worker
            .join()
            .inspect_err(|payload| {
                let message = payload
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| payload.downcast_ref::<&str>().copied())
                    .unwrap_or("non-string panic payload");
                error!(job = %self.name, "Preparation worker panicked: {message}");
            })
            .ok()
    }
}
impl<T: Send + 'static> Drop for Task<T> {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
        let _ = self.join();
    }
}

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Transitions<'w> {
    startup: startup::Status<'w>,
    title: Option<Res<'w, super::timing::Ready>>,
    context: super::TitleContext<'w>,
    request: Option<Res<'w, super::new_game::Request>>,
    language: Option<Res<'w, super::language::Pending>>,
    pending: Option<Res<'w, Pending>>,
    field: Option<Res<'w, FieldPending>>,
    title_return: Option<Res<'w, super::game_over::Returning>>,
}

impl Transitions<'_> {
    // The title can run while gameplay warms. Ordinary scene changes keep
    // their own fades, retained frames and portal effects.
    pub(super) fn loading_assets(&self) -> bool {
        self.language.is_some()
            || self.title.as_ref().is_some_and(|ready| !ready.0)
            || !self.startup.ready() && (self.request.is_some() || self.title.is_none())
            || self.context.waiting_for_language()
    }
}

pub(super) fn black_hold(
    transitions: Transitions,
    session: Option<Res<super::new_game::Session>>,
    resident: Res<Resident>,
    mut outputs: ResMut<Assets<super::materials::TitleOutput>>,
    battle: Option<Res<super::battle::Owner>>,
    art: Option<Res<super::field_view::Art>>,
    mut overlays: Query<&mut Camera, With<super::FieldOverlayCamera>>,
) {
    let transition = transitions.loading_assets()
        || transitions.request.is_some()
        || transitions.title_return.is_some()
        || transitions.pending.is_some()
        || transitions.field.is_some();
    let field_loading =
        !resident.active.load(Ordering::Acquire) && session.is_some() && battle.is_none();
    // The overlay camera writes the composited field into the output material’s
    // source image. Skip only that write while the replacement draws warm up.
    let retain = !transition
        && field_loading
        && art.is_some_and(|art| {
            art.retaining_output && session.as_ref().is_some_and(|s| art.belongs_to(s))
        });
    for mut camera in &mut overlays {
        if matches!(camera.output_mode, bevy::camera::CameraOutputMode::Skip) != retain {
            camera.output_mode = if retain {
                bevy::camera::CameraOutputMode::Skip
            } else {
                default()
            };
        }
    }
    let held = transition || field_loading && !retain;
    let portal = transitions.startup.ready()
        && transitions.title_return.is_none()
        && session
            .as_ref()
            .and_then(|s| s.overworld())
            .is_some_and(|scene| scene.session.portal().is_some());
    super::materials::TitleOutput::update(&mut outputs, |b| {
        b.z = f32::from(held && !portal);
        if held && portal {
            // Keep the portal's whiteout while the destination artwork loads.
            b.x = 0.;
            b.y = 1.;
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn loader_tickets_keep_inputs_after_owner_cancellation_without_scene_history() {
        let resident = Resident::default();
        let mut files = Files::default();
        files.insert("late.bin".into(), Arc::from(&b"captured"[..]));
        let files = Arc::new(files);
        let retired = Arc::downgrade(&files);
        let loads = resident.scope(files);
        let ticket = loads.ticket();
        assert!(!loads.complete());
        drop(loads);
        assert_eq!(
            resident.scoped_bytes("late.bin").unwrap().as_ref(),
            b"captured"
        );
        drop(ticket);
        assert!(retired.upgrade().is_none());
        assert!(resident.scoped_bytes("late.bin").is_none());
        let next = resident.scope(Arc::new(Files::default()));
        assert_eq!(resident.scopes.lock().unwrap().len(), 1);
        drop(next);
    }

    use super::*;
    use resonance_content::diagnostics::Diagnostics;
    use std::fs;

    fn worker_error(
        name: &str,
        job: impl FnOnce(Cancelled<'_>) -> Result<()> + Send + 'static,
        panic: bool,
        reason: &str,
    ) {
        let task = Task::spawn(name, job).unwrap();
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        let error = loop {
            match task.poll() {
                Ok(None) => {}
                Ok(Some(result)) if !panic => break result.unwrap_err(),
                Err(error) if panic => break error,
                other => panic!("unexpected worker status: {other:?}"),
            }
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        };
        let message = format!("{error:#}");
        assert!(message.contains(name), "{message}");
        assert!(message.contains(reason), "{message}");
    }
    #[test]
    fn failed_preparation_keeps_job_identity_and_cause() {
        worker_error(
            "field 332",
            |_| anyhow::bail!("missing mesh dragon.glb"),
            false,
            "missing mesh dragon.glb",
        );
    }
    #[test]
    fn panicked_preparation_identifies_the_failed_job() {
        worker_error(
            "battle formation 77",
            |_| panic!("broken battle preparation"),
            true,
            "stopped",
        );
    }

    #[test]
    fn installed_snapshot_serves_memory_after_activation_and_blocks_disk_fallback() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("extra.bin"), b"disk").unwrap();
        for paranoid in [false, true] {
            let diagnostics = Diagnostics::new(paranoid);
            let reader = Resident {
                diagnostics: diagnostics.clone(),
                ..Default::default()
            };
            assert!(
                bevy::tasks::block_on(AssetReader::read(&reader, Path::new("extra.bin"))).is_err()
            );
            assert!(diagnostics.has_errors());
            assert_eq!(reader.unprepared_reads.load(Ordering::Relaxed), 1);
            // Each preparation owns its diagnostics and captured input generation.
            let diagnostics = Diagnostics::new(paranoid);
            let reader = Resident {
                diagnostics: diagnostics.clone(),
                ..Default::default()
            };
            let mut files = Files::default();
            files.insert("prepared.bin".into(), Arc::from(b"verified".as_slice()));
            reader.files.install(Arc::new(files));
            reader.active.store(true, Ordering::Release);
            let mut memory =
                bevy::tasks::block_on(AssetReader::read(&reader, Path::new("prepared.bin")))
                    .unwrap();
            let mut bytes = Vec::new();
            bevy::tasks::block_on(memory.read_to_end(&mut bytes)).unwrap();
            assert_eq!(bytes, b"verified");
            assert!(!diagnostics.has_errors());
            assert!(
                bevy::tasks::block_on(AssetReader::read(&reader, Path::new("extra.bin"))).is_err()
            );
            assert_eq!(reader.memory_reads.load(Ordering::Relaxed), 1);
            assert_eq!(reader.unprepared_reads.load(Ordering::Relaxed), 1);
            assert_eq!(diagnostics.entries().len(), 1);
            assert!(
                bevy::tasks::block_on(AssetReader::read(&reader, Path::new("../extra.bin")))
                    .is_err()
            );
        }
    }
}
