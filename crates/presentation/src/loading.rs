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
    },
    prelude::*,
};
pub(super) use prefetch::{FieldPending, FieldPrefetch};
use resonance_content::prepared::Files;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc,
    },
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
#[derive(Default, Clone)]
pub(super) struct SharedCommon(Arc<RwLock<Option<Arc<startup::Common>>>>);

impl SharedCommon {
    pub fn get(&self) -> Option<Arc<startup::Common>> {
        self.0.read().unwrap().clone()
    }

    pub fn install(&self, common: Arc<startup::Common>) {
        *self.0.write().unwrap() = Some(common);
    }
}

#[derive(Resource, Clone)]
pub(super) struct Resident {
    /// Keep startup resolution alive independently of the current scene's bytes.
    pub(super) library: Option<resonance_content::library::Library>,
    pub diagnostics: resonance_content::diagnostics::Diagnostics,
    pub files: Arc<RwLock<Option<Arc<Files>>>>,
    scopes: Arc<Mutex<Vec<std::sync::Weak<LoadScope>>>>,
    pub(crate) cache: Arc<Mutex<Cache>>,
    pub common: SharedCommon,
    pub active: Arc<AtomicBool>,
    pub battle: Arc<AtomicBool>,
    pub memory_reads: Arc<AtomicU64>,
    pub unprepared_reads: Arc<AtomicU64>,
}
impl Default for Resident {
    fn default() -> Self {
        let common = SharedCommon::default();
        Self {
            library: None,
            diagnostics: resonance_content::diagnostics::Diagnostics::new(true),
            files: Default::default(),
            scopes: Default::default(),
            cache: Arc::new(Mutex::new(Cache {
                common: common.clone(),
                ..Default::default()
            })),
            common,
            active: Default::default(),
            battle: Default::default(),
            memory_reads: Default::default(),
            unprepared_reads: Default::default(),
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
            ..self.clone()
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
    pub(super) fn save_data(
        &self,
        root: &Path,
    ) -> Result<Arc<resonance_content::session::SessionData>> {
        if let Some(common) = self.common.get() {
            return Ok(common.data.clone());
        }
        let library = self.library(root)?;
        let mut snapshot = library.snapshot();
        resonance_content::preparation::records(&mut snapshot, &|| false)?;
        let files = Files::from_snapshot(snapshot, || false, self.diagnostics.clone())?;
        Ok(Arc::new(resonance_content::session::SessionData::load(
            &files,
        )?))
    }

    pub fn change_language(
        &mut self,
        library: resonance_content::library::Library,
        common: Arc<startup::Common>,
        audio: crate::field_audio::Cache,
        files: Arc<Files>,
    ) {
        self.library = Some(library);
        self.common.install(common);
        let mut cache = self.cache.lock().unwrap();
        cache.previous = Arc::downgrade(&files);
        cache.audio.adopt_prepared(audio);
        *self.files.write().unwrap() = Some(files);
    }

    pub fn library(&self, root: &Path) -> Result<resonance_content::library::Library> {
        if let Some(library) = &self.library {
            return Ok(library.clone());
        }
        match self
            .files
            .read()
            .unwrap()
            .as_ref()
            .and_then(|files| files.library())
        {
            Some(library) => Ok(library.clone()),
            None => resonance_content::library::Library::open(root, &[]),
        }
    }
}
#[derive(Default)]
pub(super) struct Cache {
    pub common: SharedCommon,
    pub audio: super::field_audio::Cache,
    /// The most recently captured field's bytes, while that field is still alive.
    pub previous: std::sync::Weak<Files>,
}
impl Cache {
    pub(super) fn snapshot(
        &self,
        library: &resonance_content::library::Library,
    ) -> Result<resonance_content::library::Snapshot> {
        match self.common.get() {
            Some(common) => library.snapshot_with(&common.files),
            None => Ok(library.snapshot()),
        }
    }
}
struct SharedReader(bevy::tasks::futures_lite::io::Cursor<Arc<[u8]>>);
impl SharedReader {
    fn new(bytes: Arc<[u8]>) -> Self {
        Self(bevy::tasks::futures_lite::io::Cursor::new(bytes))
    }
}
impl bevy::tasks::futures_lite::io::AsyncRead for SharedReader {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
        buffer: &mut [u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        std::pin::Pin::new(&mut self.0).poll_read(context, buffer)
    }
}
impl bevy::tasks::futures_lite::io::AsyncSeek for SharedReader {
    fn poll_seek(
        mut self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
        position: std::io::SeekFrom,
    ) -> std::task::Poll<std::io::Result<u64>> {
        std::pin::Pin::new(&mut self.0).poll_seek(context, position)
    }
}
impl Reader for SharedReader {
    fn read_to_end<'a>(
        &'a mut self,
        buffer: &'a mut Vec<u8>,
    ) -> bevy::asset::io::StackFuture<
        'a,
        std::io::Result<usize>,
        { bevy::asset::io::STACK_FUTURE_SIZE },
    > {
        bevy::asset::io::StackFuture::from(async move {
            let position = self.0.position();
            let bytes = self.0.get_ref();
            let start = position.min(bytes.len() as u64) as usize;
            let count = bytes.len() - start;
            buffer.extend_from_slice(&bytes[start..]);
            self.0.set_position(position + count as u64);
            Ok(count)
        })
    }

    fn seekable(
        &mut self,
    ) -> Result<&mut dyn bevy::asset::io::SeekableReader, bevy::asset::io::ReaderNotSeekableError>
    {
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
        let bytes = self
            .files
            .read()
            .unwrap()
            .as_ref()
            .and_then(|files| files.read_optional(&key));
        if let Some(bytes) = bytes
            .or_else(|| {
                self.common
                    .get()
                    .and_then(|common| common.files.read_optional(&key))
            })
            .or_else(|| self.scoped_bytes(&key))
        {
            self.memory_reads.fetch_add(1, Ordering::Relaxed);
            return Ok(SharedReader::new(bytes));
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

pub(super) fn install(app: &mut App, library: Option<&resonance_content::library::Library>) {
    prefetch::install(app);
    super::model_preview::register(app);
    let resident = Resident {
        library: library.cloned(),
        diagnostics: app
            .world()
            .get_resource::<super::diagnostics::Diagnostics>()
            .map(|policy| policy.0.clone())
            .unwrap_or_else(|| resonance_content::diagnostics::Diagnostics::new(true)),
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

pub(super) type Pending = Task<super::new_game::Session>;
pub(super) type BattlePending = Task<super::battle::Package>;
#[derive(Resource)]
pub(super) struct Task<T: Send + 'static> {
    receiver: Mutex<mpsc::Receiver<Result<T>>>,
    cancelled: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    pub started: Instant,
    name: String,
}
impl Pending {
    pub fn start(
        root: PathBuf,
        checkpoint: Option<Vec<u8>>,
        initial_preferences: Option<resonance_content::menu_data::CustomizeSettings>,
        resident: &Resident,
    ) -> Result<Self> {
        let library = resident.library(&root)?;
        let resident = resident.clone();
        let diagnostics = resident.diagnostics.clone();
        Self::spawn("session start / saved checkpoint", move |stop| {
            use super::new_game::{Session, UnplayablePosition};
            use super::saves::SceneCheckpoint;
            let cancelled = || stop.load(Ordering::Relaxed);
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
                        Some(field.clone()),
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
            let assets = saved.progress().assets()?.cloned().collect::<Vec<_>>();
            let models = super::overworld::Package::required_models(
                &library,
                &saved.progress().party,
                &assets,
            )?;
            let package = Arc::new(super::overworld::Package::capture_for(
                &library,
                &mut cache,
                None,
                &assets,
                &models,
                cancelled,
                diagnostics,
            )?);
            Session::load_world_prepared(package, saved, &mut cache, cancelled)
        })
    }
}
pub(super) type WorldPending = Task<super::overworld::Package>;
impl WorldPending {
    pub fn overworld(
        library: resonance_content::library::Library,
        resident: &Resident,
        cinematic: Option<resonance_content::overworld::document::cinematics::Key>,
        assets: Vec<symphonia_script::authored::AssetReference>,
        models: std::collections::BTreeSet<resonance_content::overworld::document::ModelKey>,
    ) -> Result<Self> {
        let cache = resident.cache.clone();
        let diagnostics = resident.diagnostics.clone();
        Self::spawn("overworld", move |stop| {
            let mut cache = cache.lock().unwrap();
            super::overworld::Package::capture_for(
                &library,
                &mut cache,
                cinematic.as_ref(),
                &assets,
                &models,
                || stop.load(Ordering::Relaxed),
                diagnostics,
            )
        })
    }
}
impl BattlePending {
    pub fn battle(entry: super::battle::Entry, resident: &Resident) -> Result<Self> {
        let cache = resident.cache.clone();
        let diagnostics = resident.diagnostics.clone();
        Self::spawn(
            format!(
                "battle {:?}; field {:?}; seed {}",
                entry.setup, entry.options.field, entry.options.random_seed
            ),
            move |stop| {
                let super::battle::Entry {
                    mut snapshot,
                    party,
                    setup,
                    options,
                    data,
                    menus,
                    gameplay_random,
                } = entry;
                let mut cache = cache.lock().unwrap();
                let entry_seed = options.random_seed;
                let cancelled = || stop.load(Ordering::Relaxed);
                let common = cache.common.get().and_then(|common| common.battle.clone());
                let catalogue = match &common {
                    Some(common) => common.audio.clone(),
                    None => Arc::new(
                        resonance_content::battle_audio::document::Catalogue::capture(
                            &mut snapshot,
                            &cancelled,
                        )?,
                    ),
                };
                let inputs = match &common {
                    Some(common) => resonance_game::battle::encounter::Assets::capture_with_common(
                        &mut snapshot,
                        &menus,
                        &data,
                        &party,
                        setup,
                        diagnostics.clone(),
                        &cancelled,
                        common,
                    )?,
                    None => resonance_game::battle::encounter::Assets::capture(
                        &mut snapshot,
                        &menus,
                        &data,
                        &party,
                        setup,
                        diagnostics.clone(),
                        &cancelled,
                    )?,
                };
                let (mut assets, mut prepared, selected) =
                    inputs.prepare_named(&menus, options, &catalogue)?;
                let audio = super::battle_audio::Assets::capture_named(
                    &catalogue,
                    &selected,
                    &mut snapshot,
                    diagnostics.clone(),
                    &mut cache.audio,
                    &cancelled,
                )?;
                audio.install_defeat_voice_clocks(&mut prepared);
                super::battle::capture_view_files(&mut snapshot)?;
                assets.files = Files::from_snapshot(snapshot, cancelled, diagnostics)?;
                let catalogue = assets.catalogue.clone();
                // View retains its diagnostic and skip policy for an invalid stage.
                let scenery_models = if assets.stage.validate().is_ok() {
                    resonance_game::battle::stage::Model::load(&assets.files, &assets.stage)?
                } else {
                    Default::default()
                };
                Ok(super::battle::Package {
                    assets: Arc::new(assets),
                    scenery_models,
                    prepared,
                    audio,
                    party,
                    menus,
                    data,
                    catalogue,
                    gameplay_random,
                    entry_seed,
                })
            },
        )
    }
}

impl<T: Send + 'static> Task<T> {
    pub(super) fn spawn(
        name: impl Into<String>,
        job: impl FnOnce(Arc<AtomicBool>) -> Result<T> + Send + 'static,
    ) -> Result<Self> {
        let name = name.into();
        let worker_name = name.clone();
        info!(job = %name, "Starting background preparation");
        let (send, receive) = mpsc::sync_channel(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = cancelled.clone();
        let worker = std::thread::Builder::new()
            .name("scene-preparation".into())
            .spawn(move || {
                let _span = info_span!("scene_preparation", job = %worker_name).entered();
                let started = Instant::now();
                let result = job(stop.clone()).with_context(|| format!("preparing {worker_name}"));
                match &result {
                    Ok(_) => info!(
                        elapsed_ms = started.elapsed().as_millis(),
                        "Preparation completed"
                    ),
                    Err(error) if stop.load(Ordering::Relaxed) => {
                        debug!("Preparation cancelled: {error:#}")
                    }
                    Err(error) => error!(
                        elapsed_ms = started.elapsed().as_millis(),
                        "Preparation failed: {error:#}"
                    ),
                }
                let _ = send.send(result);
            })?;
        Ok(Self {
            receiver: Mutex::new(receive),
            cancelled,
            worker: Some(worker),
            started: Instant::now(),
            name,
        })
    }
    pub fn poll(&self) -> Result<Option<Result<T>>> {
        match self.receiver.lock().unwrap().try_recv() {
            Ok(value) => Ok(Some(value)),
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            Err(error) => Err(error).with_context(|| format!("preparation worker for {} stopped after {:.3}s (possibly panicked; see crash report)", self.name, self.started.elapsed().as_secs_f64())),
        }
    }

    /// CPU preparation runs independently of application and render updates.
    pub fn is_running(&self) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|worker| !worker.is_finished())
    }
}
impl<T: Send + 'static> Drop for Task<T> {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take()
            && let Err(payload) = worker.join()
        {
            let message = payload
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| payload.downcast_ref::<&str>().copied())
                .unwrap_or("non-string panic payload");
            error!(job = %self.name, "Preparation worker panicked: {message}");
        }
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

    #[test]
    fn failed_preparation_keeps_job_identity_and_cause() {
        let task = Task::<()>::spawn("field 332", |_| {
            Err(anyhow::anyhow!("missing mesh dragon.glb"))
        })
        .unwrap();
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if let Some(result) = task.poll().unwrap() {
                let error = format!("{:#}", result.unwrap_err());
                assert!(error.contains("field 332"), "{error}");
                assert!(error.contains("missing mesh dragon.glb"), "{error}");
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
    }

    #[test]
    fn panicked_preparation_identifies_the_failed_job() {
        let task = Task::<()>::spawn("battle formation 77", |_| {
            panic!("broken battle preparation")
        })
        .unwrap();
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if let Err(error) = task.poll() {
                let error = format!("{error:#}");
                assert!(error.contains("battle formation 77"), "{error}");
                assert!(error.contains("stopped"), "{error}");
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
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
            *reader.files.write().unwrap() = Some(Arc::new(files));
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
