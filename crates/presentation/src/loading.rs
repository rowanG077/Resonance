//! Field preparation ownership and a verified, memory-backed asset reader.
mod field;
pub(crate) mod graphics;
pub(crate) mod party;
mod prefetch;
pub(crate) mod screen;
pub(crate) mod startup;
use crate::prelude::*;
use anyhow::{Context as ContextExt, Result};
use bevy::{
    asset::io::{
        AssetReader, AssetReaderError, AssetSourceBuilder, AssetSourceId, PathStream, Reader,
        ReaderNotSeekableError, STACK_FUTURE_SIZE, SeekableReader, StackFuture,
    },
    prelude::*,
    tasks::futures_lite::io::{AsyncRead, AsyncSeek, Cursor},
};
pub(super) use prefetch::{FieldPrefetch, Prefetch};
use resonance_content::{library::Snapshot, prepared::Files, session::SessionData};
use std::{
    io,
    pin::Pin,
    sync::{
        Mutex, RwLock,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    task::{Context, Poll},
    thread::JoinHandle,
};

/// Scene caches retain the completion counter, never the source files.
/// A loader and each of its outstanding tickets retain the selected bytes.
#[derive(Clone, Default)]
pub(super) struct LoadProgress(Arc<AtomicUsize>);
impl LoadProgress {
    pub fn complete(&self) -> bool {
        self.0.load(Ordering::Acquire) == 0
    }
}
struct LoadScope {
    files: Arc<Files>,
    preview: Option<u64>,
}
#[derive(Clone, Default)]
pub(super) struct LoadTasks {
    pub progress: LoadProgress,
    scope: Option<Arc<LoadScope>>,
}
pub(super) struct LoadTicket(LoadTasks);
impl LoadTasks {
    pub fn files(&self) -> Option<&Arc<Files>> {
        self.scope.as_ref().map(|scope| &scope.files)
    }

    pub fn ticket(&self) -> LoadTicket {
        self.progress.0.fetch_add(1, Ordering::Relaxed);
        LoadTicket(self.clone())
    }
}
impl Drop for LoadTicket {
    fn drop(&mut self) {
        self.0.progress.0.fetch_sub(1, Ordering::Release);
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
        geometry: part.geometry.clone(),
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
        self.track(files, None)
    }

    /// Selections can overlap while the old mesh retires. A fresh address
    /// keeps equal names in two snapshots independent in the asset cache.
    pub(super) fn preview(
        &self,
        files: Arc<Files>,
    ) -> (
        LoadTasks,
        impl Fn(&str) -> bevy::asset::AssetPath<'static> + use<>,
    ) {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        (self.track(files, Some(id)), move |path| {
            crate::texture::model_path(&format!("{id}/{path}")).with_source("preview")
        })
    }

    fn track(&self, files: Arc<Files>, preview: Option<u64>) -> LoadTasks {
        let scope = Arc::new(LoadScope { files, preview });
        let mut scopes = self.scopes.lock().unwrap();
        scopes.retain(|scope| scope.strong_count() > 0);
        scopes.push(Arc::downgrade(&scope));
        LoadTasks {
            progress: default(),
            scope: Some(scope),
        }
    }
    fn scoped_bytes(&self, path: &str, preview: Option<u64>) -> Option<Arc<[u8]>> {
        self.scopes
            .lock()
            .unwrap()
            .iter()
            .filter_map(std::sync::Weak::upgrade)
            .filter(|scope| scope.preview == preview)
            .find_map(|scope| scope.files.read_optional(path))
    }
    /// Slot previews and selected saves use the same definitions, including
    /// command-line loads that start before common preparation completes.
    pub(super) fn save_data(&self, root: &Path) -> Result<Arc<SessionData>> {
        self.data_for(|| self.library(root))
    }

    fn data_for(&self, library: impl FnOnce() -> Result<Library>) -> Result<Arc<SessionData>> {
        if let Some(common) = self.common.get() {
            return Ok(common.menu.session.clone());
        }
        let library = library()?;
        library.check_menu()?;
        Ok(Arc::new(SessionData::prepare(&library, &self.diagnostics)?))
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

#[derive(Default)]
pub(super) struct Cache {
    pub common: Arc<Published<startup::Common>>,
    pub audio: super::field_audio::Cache,
    /// The most recently captured field's bytes, while that field is still alive.
    pub previous: std::sync::Weak<Files>,
}
impl Published<startup::Common> {
    /// An admission uses one generation of definitions and their exact source files.
    pub(super) fn snapshot<'job>(
        &self,
        snapshot: Snapshot<'job>,
    ) -> Result<(Option<Arc<startup::Common>>, Snapshot<'job>)> {
        let common = self.get();
        let snapshot = match &common {
            Some(common) => snapshot.with_common(&common.menu.files)?,
            None => snapshot,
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

#[derive(Clone, Deref)]
pub(super) struct SceneReader {
    #[deref]
    resident: Resident,
    preview: bool,
}
impl Resident {
    pub(super) fn reader(&self, source: AssetSourceId) -> SceneReader {
        SceneReader {
            resident: self.clone_without_library(),
            preview: source != AssetSourceId::Default,
        }
    }
}
impl AssetReader for SceneReader {
    async fn read<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        let name = path.to_string_lossy();
        let (preview, key) = if self.preview {
            let (id, name) = name
                .split_once('/')
                .ok_or_else(|| AssetReaderError::NotFound(path.into()))?;
            let id = id
                .parse()
                .map_err(|_| AssetReaderError::NotFound(path.into()))?;
            (Some(id), name)
        } else {
            (None, name.as_ref())
        };
        if key.contains('#') {
            resonance_content::media::validate_name(key)
        } else {
            resonance_content::validate_asset_path(key)
        }
        .map_err(asset_error)?;
        let bytes = if preview.is_some() {
            self.scoped_bytes(key, preview)
        } else {
            self.files
                .get()
                .and_then(|files| files.read_optional(key))
                .or_else(|| self.common.get()?.menu.files.read_optional(key))
                .or_else(|| self.scoped_bytes(key, None))
        };
        if let Some(bytes) = bytes {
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
    let resident = Resident {
        library: library.cloned(),
        diagnostics: crate::diagnostics::policy(app.world()),
        ..Default::default()
    };
    resident_source(app, &resident);
    app.insert_resource(resident);
}

pub(super) fn resident_source(app: &mut App, resident: &Resident) {
    for id in [AssetSourceId::Default, "preview".into()] {
        let reader = resident.reader(id.clone());
        app.register_asset_source(
            id,
            AssetSourceBuilder::new(move || {
                Box::new(super::texture::Textures {
                    reader: Box::new(reader.clone()),
                })
            }),
        );
    }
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
pub(super) use resonance_content::library::Cancelled;

pub(super) type Pending = Task<super::new_game::Session>;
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
    pub fn request(world: &World, checkpoint: Option<Vec<u8>>) -> Result<Self> {
        let resident = world.resource::<Resident>();
        let root = &world.resource::<crate::RunOptions>().assets;
        let calendar_time = crate::saves::calendar_time(world);
        if let Some(bytes) = checkpoint {
            return Self::restore(root, resident, calendar_time, move || Ok(bytes));
        }
        let preferences = world
            .get_resource::<crate::new_game::InitialPreferences>()
            .map(|p| p.0.clone());
        let library = resident.library(root)?;
        Self::cached("New Game", resident, move |cache, diagnostics, stop| {
            crate::new_game::FieldPackage::new_game(
                &library,
                preferences,
                cache,
                diagnostics,
                stop,
                calendar_time,
            )
        })
    }

    /// Read and validate a selected slot on its preparation worker. A stale
    /// preview never supplies the bytes that enter the live session.
    pub fn restore(
        root: &Path,
        resident: &Resident,
        calendar_time: Option<i64>,
        read: impl FnOnce() -> Result<Vec<u8>> + Send + 'static,
    ) -> Result<Self> {
        let library = resident.library(root)?;
        let resident = resident.clone();
        let diagnostics = resident.diagnostics.clone();
        Self::spawn("saved checkpoint", move |cancelled| {
            use super::new_game::{FieldPackage, Session, UnplayablePosition};
            use super::saves::SceneCheckpoint;
            let bytes = read()?;
            let (_, mut saved) =
                resonance_formats::save::decode::<SceneCheckpoint>(&bytes)?.into_parts();
            saved.validate_location()?;
            let mut cache = resident.cache.lock().unwrap();
            // A clear save must run the current setup script and Grade Shop.
            // Only ordinary exploration saves can fall back to the world map.
            if let SceneCheckpoint::Field(field) = &mut saved
                && (field.starts_new_game_plus()
                    || library
                        .catalogue::<resonance_content::field::document::Definition>()?
                        .resolve(&field.field)
                        .is_ok())
            {
                match FieldPackage::capture_saved(
                    &library,
                    field,
                    &mut cache,
                    diagnostics.clone(),
                    cancelled,
                    calendar_time,
                ) {
                    Err(error)
                        if !field.starts_new_game_plus() && error.is::<UnplayablePosition>() =>
                    {
                        warn!("Returning to the world map from {}: {error:#}", field.field);
                    }
                    result => return result,
                }
            } else {
                if let SceneCheckpoint::Field(field) = &saved {
                    warn!(
                        "Saved field {} is unavailable, returning to the world map",
                        field.field
                    );
                }
                // A failed field placement has already recovered its progress.
                // Direct world entry needs the same check before selecting assets.
                saved
                    .progress_mut()
                    .recover(resident.data_for(|| Ok(library.clone()))?.as_ref())?;
            }
            let progress = saved.progress();
            let package = super::overworld::Selection::party(
                &library,
                &progress.party,
                progress.assets()?.cloned().collect(),
            )?
            .capture(&library, &mut cache, cancelled, diagnostics)?;
            Session::load_world_prepared(package, saved, &mut cache, cancelled, calendar_time)
        })
    }
}
pub(super) type WorldPending = Task<super::overworld::Package>;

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
        prepare: impl FnOnce(&mut Snapshot) -> Result<T> + Send + 'static,
    ) -> Result<Self> {
        let library = files.library().context(missing)?.clone();
        Self::spawn(name, move |stop| {
            let mut snapshot = library.prepare(files.diagnostics().clone(), stop);
            snapshot.reuse(files)?;
            prepare(&mut snapshot)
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
    /// The worker publishes one terminal result, including a failed join.
    pub(super) fn result(&self) -> Option<Result<T>> {
        let worker = self
            .worker
            .lock()
            .unwrap()
            .take_if(|job| job.is_finished())?;
        Some(self.join(worker))
    }

    /// CPU preparation runs independently of application and render updates.
    pub fn is_running(&self) -> bool {
        self.worker
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|job| !job.is_finished())
    }

    fn join(&self, worker: JoinHandle<Result<T>>) -> Result<T> {
        worker.join().map_err(|payload| {
            let message = payload
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| payload.downcast_ref::<&str>().copied())
                .unwrap_or("non-string panic payload");
            error!(job = %self.name, "Preparation worker panicked: {message}");
            anyhow::anyhow!(
                "preparation worker for {} stopped after {:.3}s (panicked: {message}; see crash report)",
                self.name, self.started.elapsed().as_secs_f64()
            )
        })?
    }
}
impl<T: Send + 'static> Drop for Task<T> {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.get_mut().unwrap().take() {
            self.cancelled.store(true, Ordering::Release);
            let _ = self.join(worker);
        }
    }
}

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Transitions<'w> {
    startup: Option<Res<'w, startup::Startup>>,
    title: Option<Res<'w, super::timing::Ready>>,
    context: super::TitleContext<'w>,
    request: Option<Res<'w, super::new_game::Request>>,
    language: Option<Res<'w, super::language::Pending>>,
    title_return: Option<Res<'w, super::game_over::Returning>>,
}

impl Transitions<'_> {
    // The title can run while gameplay warms. Ordinary scene changes keep
    // their own fades, retained frames and portal effects.
    pub(super) fn loading_assets(&self) -> bool {
        self.language.is_some()
            || self.title.as_ref().is_some_and(|ready| !ready.0)
            || self.startup.is_some() && (self.request.is_some() || self.title.is_none())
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
        || transitions.request.as_ref().is_some_and(|r| r.hold())
        || transitions.title_return.is_some();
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
    let portal = transitions.startup.is_none()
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
        let progress = loads.progress.clone();
        assert!(!progress.complete());
        drop(loads);
        assert_eq!(
            resident.scoped_bytes("late.bin", None).unwrap().as_ref(),
            b"captured"
        );
        drop(ticket);
        assert!(progress.complete());
        assert!(retired.upgrade().is_none());
        assert!(resident.scoped_bytes("late.bin", None).is_none());
        let next = resident.scope(Arc::new(Files::default()));
        assert_eq!(resident.scopes.lock().unwrap().len(), 1);
        drop(next);
    }

    #[test]
    fn concurrent_previews_do_not_share_same_named_images_or_read_from_the_live_scene() {
        let resident = Resident::default();
        let reader = resident.reader("preview".into());
        let image = "models/test/palette.ktx2";
        let snapshot = |byte| {
            let mut files = Files::default();
            files.insert(image.into(), Arc::from([byte]));
            Arc::new(files)
        };
        resident.files.install(snapshot(1));
        let (old, first) = resident.preview(snapshot(2));
        let ticket = old.ticket();
        drop(old);
        let (_new, second) = resident.preview(snapshot(3));
        let read = |address: bevy::asset::AssetPath| {
            bevy::tasks::block_on(async {
                let mut file = reader.read(address.path()).await.ok()?;
                let mut bytes = Vec::new();
                file.read_to_end(&mut bytes).await.ok()?;
                Some(bytes)
            })
        };
        assert_eq!(read(first(image)), Some(vec![2]));
        assert_eq!(read(second(image)), Some(vec![3]));
        drop(ticket);
        assert!(read(first(image)).is_none());
        assert_eq!(read(second(image)), Some(vec![3]));
    }

    use super::*;
    use resonance_content::diagnostics::Diagnostics;
    use std::fs;

    #[test]
    fn stopped_workers_report_job_identity_and_cause() -> Result<()> {
        for (name, panic, reason) in [
            ("field 332", false, "missing mesh dragon.glb"),
            ("battle formation 77", true, "stopped"),
        ] {
            let task = Task::<()>::spawn(name, move |_| {
                assert!(!panic, "broken battle preparation");
                anyhow::bail!("missing mesh dragon.glb")
            })?;
            let error = crate::test_support::until(5, 1, "worker timeout", || Ok(task.result()))?
                .unwrap_err();
            assert!(!task.is_running() && task.result().is_none());
            let message = format!("{error:#}");
            assert!(
                message.contains(name) && message.contains(reason),
                "{message}"
            );
        }
        Ok(())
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
            }
            .reader(AssetSourceId::Default);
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
            }
            .reader(AssetSourceId::Default);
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
