//! One admission gate over shared CPU inputs and concurrent GPU preparations.
use super::*;
use super::{
    field::{self, Warm as Field},
    graphics,
};
use crate::{
    battle_view::startup::Warm as Battle,
    diagnostics::{fatal, policy},
    field_audio::{Cache as AudioCache, PreparedSound},
    field_ui::resident::Warm as Ui,
    overworld::warm::{self as overworld, Warm as Terrain},
};
use resonance_content::{
    diagnostics::Diagnostics,
    font::UiTexture,
    library::Snapshot,
    session::{GameText, SessionData},
    skit::SkitCatalog,
};
type CommonInputs = (Arc<Common>, AudioCache);

use resonance_content::{library::Library, preparation};
use resonance_game::menu::script::Catalog;

pub(crate) struct Common {
    pub files: Arc<Files>,
    menu_scripts: Arc<Catalog>,
    pub data: Arc<SessionData>,
    pub text: Arc<GameText>,
    pub skits: Arc<SkitCatalog>,
    pub battle: Option<Arc<resonance_game::battle::encounter::Common>>,
    pub battle_ui: resonance_content::battle_ui::Art,
    pub field: Option<resonance_content::field::document::Common>,
    pub cutins: Vec<UiTexture>,
    pub world: Option<crate::overworld::Package>,
    _sounds: Vec<PreparedSound>,
    _music: Vec<Arc<crate::audio::Recording>>,
}

impl Common {
    /// A mod can edit any imported library between entries. Only share the
    /// compiled programs when this capture selected the same code and language.
    pub(crate) fn menu_scripts(common: Option<&Self>, files: &Files) -> Result<Arc<Catalog>> {
        if let Some(common) = common
            && common.files.same_script_sources(files)
        {
            return Ok(common.menu_scripts.clone());
        }
        Ok(Arc::new(Catalog::prepare(files)?))
    }

    #[cfg(test)]
    pub(crate) fn audio_owners(&self) -> Vec<std::sync::Weak<dyn std::any::Any + Send + Sync>> {
        self._sounds
            .iter()
            .map(PreparedSound::owner)
            .chain(self._music.iter().map(crate::field_audio::observe_source))
            .chain(
                self.world
                    .iter()
                    .flat_map(|world| world.audio.owners().into_iter().map(|(_, owner)| owner)),
            )
            .collect()
    }
    pub(crate) fn capture(
        library: Library,
        diagnostics: Diagnostics,
        stop: Arc<AtomicBool>,
    ) -> Result<(Arc<Self>, AudioCache)> {
        let mut snapshot = library.snapshot();
        let cancelled = || stop.load(Ordering::Relaxed);
        let has_world = diagnostics
            .preload("startup world", &cancelled, || {
                resonance_content::overworld::document::present(&mut snapshot)
            })?
            .unwrap_or(false);
        let capture = snapshot.concurrent();
        std::thread::scope(|scope| -> Result<_> {
            // Each worker owns a view of the same capture. Join all of the
            // model workers before propagating their errors in priority order.
            macro_rules! preload {
                ($name:literal, $enabled:expr, |$view:ident,$policy:ident| $job:expr) => {{
                    let mut view = capture.view();
                    let diagnostics = diagnostics.clone();
                    scope.spawn(move || {
                        profile_span!(concat!("startup ", $name, " capture"));
                        if !$enabled {
                            return Ok(None);
                        }
                        let ($view, $policy) = (&mut view, &diagnostics);
                        diagnostics.preload(concat!("startup ", $name), &cancelled, || $job)
                    })
                }};
            }
            let world = preload!("world", has_world, |view, policy| {
                crate::overworld::Inputs::capture(
                    view,
                    &mut AudioCache::default(),
                    &cancelled,
                    policy,
                )
            });
            let mut snapshot = capture.view();
            preparation::records(&mut snapshot, &cancelled)?;
            preparation::catalogue_models(&mut snapshot, &diagnostics, &cancelled)?;
            preparation::ui(&mut snapshot, &diagnostics, &cancelled)?;
            let battle = preload!("battle", true, |view, policy| {
                resonance_game::battle::encounter::Common::capture(view, policy, &cancelled)
                    .map(Arc::new)
            });
            let field = preload!("field", true, |view, policy| {
                resonance_content::field::document::Common::capture(view, policy, &cancelled)
            });
            let ui = Self::capture_ui(capture.view(), &diagnostics, &cancelled);
            let battle = joined(battle, "startup battle");
            let field = joined(field, "startup field");
            let (battle, field) = (battle?, field?);
            let (skits, cutins) = ui?;
            // Shared HUD artwork is required independently of speculative
            // battle rules/models. A failed preload stays a cold encounter.
            let battle_ui = match &battle {
                Some(battle) => battle.ui.clone(),
                None => resonance_content::battle_ui::document::capture(
                    &mut snapshot,
                    &diagnostics,
                    &cancelled,
                )?,
            };
            profile_span!(startup_profile = "startup audio warm");
            let mut audio = AudioCache::default();
            let (sounds, music) = if let Some(battle) = &battle {
                let selected = battle.audio_selection()?;
                let sounds = audio.warm_sounds(
                    selected.sounds.iter().chain(&selected.streams),
                    battle,
                    &mut snapshot,
                    &cancelled,
                )?;
                (sounds, audio.warm_music(battle, &mut snapshot, &cancelled)?)
            } else {
                Default::default()
            };
            profile_span!(end startup_profile);
            profile_span!(startup_profile = "startup session and skit programs");
            let world = joined(world, "startup world")?;
            // World capture normally selects the script tree. A library with
            // only fields, or a skipped speculative world, still needs menus.
            if world.is_none()
                && !library
                    .catalogue::<resonance_content::menu_screen::Screen>()?
                    .is_empty()
            {
                preparation::scripts(&mut snapshot, &cancelled)?;
            }
            anyhow::ensure!(!cancelled(), "startup preparation cancelled");
            drop(snapshot);
            let files = Arc::new(Files::from_snapshot(
                capture.finish()?,
                cancelled,
                diagnostics.clone(),
            )?);
            let menu_scripts = Arc::new(Catalog::prepare(&files)?);
            let world = match world {
                Some(inputs) => diagnostics.preload("startup world", &cancelled, || {
                    inputs.prepare(
                        files.clone(),
                        skits.clone(),
                        menu_scripts.clone(),
                        &cancelled,
                    )
                })?,
                None => None,
            };
            // Share the assembled session resources with fields too.
            let (data, text) = match &world {
                Some(world) => {
                    let resources = &world.world.resources;
                    let data = resources
                        .session_data
                        .clone()
                        .context("startup world data missing")?;
                    (data, resources.text.clone())
                }
                None => {
                    let data = Arc::new(SessionData::load(&files)?);
                    let text = Arc::new(data.game_text(files.diagnostics())?);
                    (data, text)
                }
            };
            let common = Self {
                files,
                menu_scripts,
                data,
                text,
                skits,
                battle,
                battle_ui,
                field,
                cutins,
                world,
                _sounds: sounds,
                _music: music,
            };
            profile_span!(end startup_profile);
            Ok((Arc::new(common), audio))
        })
    }
    fn capture_ui(
        mut snapshot: Snapshot,
        diagnostics: &Diagnostics,
        cancelled: &(impl Fn() -> bool + Sync),
    ) -> Result<(Arc<SkitCatalog>, Vec<UiTexture>)> {
        profile_span!("startup skit and cutin capture");
        let skits = Arc::new(resonance_content::skit::document::capture_metadata(
            &mut snapshot,
            cancelled,
        )?);
        let cutins = capture_cutins(&mut snapshot, diagnostics, cancelled)?;
        Ok((skits, cutins))
    }
}

// Warmup failures follow the same policy as optional encounter artwork. Keep
// cancellation outside recovery so it cannot publish a partially warmed set.
fn capture_cutins(
    snapshot: &mut Snapshot,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<UiTexture>> {
    use resonance_content::battle_scene::document::Definition;
    let Some(scenes) = diagnostics.preload("common battle cut-ins", cancelled, || {
        snapshot.catalogue::<Definition>().cloned()
    })?
    else {
        return Ok(Vec::new());
    };
    let mut cutins = std::collections::BTreeMap::new();
    for (key, scene) in scenes.iter() {
        let Some(cutin) = &scene.cutin else {
            continue;
        };
        let images = diagnostics.preload(
            &format!("common battle cut-in {key}"),
            cancelled,
            || -> Result<_> {
                snapshot.read(&key.entry_path(), preparation::JSON_LIMIT)?;
                anyhow::ensure!(!cutin.images.is_empty(), "empty scene cut-in");
                let mut images = cutin.images.clone();
                for image in &mut images {
                    [image.width, image.height] = resonance_formats::texture::dimensions(
                        &snapshot.read(&image.path, preparation::ASSET_LIMIT)?,
                    )?;
                    image.validate()?;
                }
                Ok(images)
            },
        )?;
        for image in images.into_iter().flatten() {
            cutins.insert(image.path.clone(), image);
        }
    }
    Ok(cutins.into_values().collect())
}

#[derive(Resource)]
enum Startup {
    Opening(Task<Opening>),
    Cpu(Task<CommonInputs>),
    Gpu(Box<GpuStartup>),
    Ready,
    Failed,
}

struct GpuStartup {
    ui: Option<Ui>,
    field: Option<Field>,
    battle: Option<Battle>,
    worlds: Option<Terrain>,
}

impl Startup {
    fn ready(&self) -> bool {
        matches!(self, Self::Ready)
    }
}

#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct Status<'w> {
    startup: Option<Res<'w, Startup>>,
}
impl Status<'_> {
    pub(crate) fn ready(&self) -> bool {
        self.startup.as_ref().is_none_or(|state| state.ready())
    }
}

/// The desktop can render before the content library exists. Captures and
/// replays need their title and movie metadata before the first app update.
struct Opening {
    library: Library,
    title: crate::title_field::Prepared,
    movie: crate::movie::Playback,
    common: Task<CommonInputs>,
}

pub(crate) fn begin(
    app: &mut App,
    assets: &Path,
    options: &crate::RunOptions,
    interactive: bool,
) -> Result<()> {
    let diagnostics = policy(app.world());
    let settings = &app
        .world()
        .resource::<crate::config::Preferences>()
        .settings;
    let text = settings.text_language.clone();
    let audio = settings.audio_language.clone();
    let assets = assets.to_owned();
    let options = options.clone();
    let open = move |stop: Arc<AtomicBool>| {
        info!(
            "Opening content library: {}; mods={:?}; text={text}; audio={audio}",
            assets.display(),
            options.mods,
        );
        let library = Library::open_paths_with_languages(&assets, &options.mods, &text, &audio)
            .with_context(|| format!("opening content library {}", assets.display()))?;
        anyhow::ensure!(!stop.load(Ordering::Relaxed), "startup cancelled");
        let common = {
            let library = library.clone();
            let diagnostics = diagnostics.clone();
            Task::spawn("common startup resources", move |stop| {
                Common::capture(library, diagnostics, stop)
            })?
        };
        info!("Preparing title and startup media");
        let title = crate::title_field::prepare(
            &library,
            !options.skip_intro
                && !matches!(options.capture_at, Some(crate::CaptureAt::MovieFrame(_))),
            diagnostics,
        )
        .context("preparing title, scripts, audio and startup media")?;
        let movie = crate::movie::Playback::load(&library, &options)?;
        Ok(Opening {
            library,
            title,
            movie,
            common,
        })
    };
    let startup = if interactive {
        Startup::Opening(Task::spawn("opening game assets", open)?)
    } else {
        open(default())?.publish(app.world_mut())?
    };
    app.insert_resource(startup);
    Ok(())
}

impl Opening {
    fn publish(self, world: &mut World) -> Result<Startup> {
        let mut preferences = world.resource_mut::<crate::config::Preferences>();
        crate::language::restore_choices(&mut preferences.settings, &self.library);
        preferences.use_library_defaults(&self.library)?;
        let title = self.title;
        let music = Some(title.audio).filter(|audio| !audio.is_empty());
        let boot = crate::boot::Playback::from_assets(title.boot)?;
        world.insert_resource(crate::saves::title::Selector::open(
            title.menu_scripts.clone(),
            world.resource::<crate::Menu>().0,
            default(),
        )?);
        world.insert_resource(crate::session_screen::Title {
            events: Some(title.events.fresh()?),
            audio: music.clone(),
            files: Some(title.files.clone()),
            menu_scripts: title.menu_scripts,
        });
        let mut resident = world.resource_mut::<Resident>();
        resident.library = Some(self.library);
        *resident.files.write().unwrap() = Some(title.files);
        world.insert_resource(crate::Events(title.events));
        world.insert_resource(crate::TitleActive);
        let loading_save = world.contains_resource::<crate::new_game::Request>();
        world.insert_resource(crate::PendingAudio(if loading_save { None } else { music }));
        world.insert_resource(self.movie);
        world.insert_resource(boot);
        world.insert_resource(crate::Art {
            manifest: title.art,
            images: Vec::new(),
        });
        world.insert_resource(title.scene);
        Ok(Startup::Cpu(self.common))
    }
}

pub(crate) fn receive(world: &mut World) {
    let Startup::Opening(task) = world.resource::<Startup>() else {
        return;
    };
    let Some(opening) = task.result() else { return };
    match opening.and_then(|data| data.publish(world)) {
        Ok(startup) => world.insert_resource(startup),
        Err(error) => {
            world.insert_resource(Startup::Failed);
            fatal(world, "opening game assets", error);
        }
    }
}

pub(crate) fn install(app: &mut App) {
    super::party::install(app);
    crate::battle_view::startup::install(app);
    app.add_systems(
        Update,
        update
            .before(crate::new_game::enter)
            .before(crate::timing::prepare),
    );
}

pub(crate) fn ready(world: &World) -> bool {
    world.get_resource::<Startup>().is_none_or(Startup::ready)
}

#[cfg(all(test, feature = "preparation-trace"))]
pub(crate) fn pipelines_building(world: &World) -> bool {
    matches!(world.get_resource::<Startup>(), Some(Startup::Gpu(gpu)) if gpu.battle.as_ref().is_some_and(|battle| battle.pipelines_building()))
}

const BATTLE: &str = "startup battle graphics";
const FIELD: &str = "startup field graphics";
const WORLD: &str = "startup world";

impl GpuStartup {
    fn begin(world: &mut World, (common, audio): CommonInputs) -> Result<Self> {
        let resident = world.resource::<Resident>();
        resident.cache.lock().unwrap().audio.adopt_prepared(audio);
        resident.common.install(common.clone());
        graphics::begin(world, &common)?;
        let ui = Some(Ui::new(world, &common)?);
        let policy = policy(world);
        let battle = policy.attempt(BATTLE, Battle::new(world))?.flatten();
        let field = Field::new(world, &common).inspect_err(|_| field::abort(world));
        let field = policy.attempt(FIELD, field)?.flatten();
        let worlds = policy.attempt(WORLD, Terrain::new(world))?.flatten();
        Ok(Self {
            ui,
            field,
            battle,
            worlds,
        })
    }

    fn poll(&mut self, world: &mut World) -> Result<bool> {
        // Poll every stage, even when a sibling is pending. A rejected
        // optional upload must clean up before the diagnostic policy runs.
        fn optional<T>(
            stage: &mut Option<T>,
            scope: &str,
            world: &mut World,
            poll: impl FnOnce(&mut T, &mut World) -> Result<bool>,
            abort: impl FnOnce(&mut T, &mut World),
        ) -> Result<bool> {
            let Some(warm) = stage.as_mut() else {
                return Ok(true);
            };
            match poll(warm, world) {
                Ok(false) => return Ok(false),
                Ok(true) => {}
                Err(error) => {
                    abort(warm, world);
                    policy(world).report(scope, error)?;
                }
            }
            *stage = None;
            Ok(true)
        }
        let mut ready = graphics::update(world)?;
        ready &= optional(&mut self.field, FIELD, world, Field::update, |_, w| {
            field::abort(w)
        })?;
        if let Some(ui) = &mut self.ui
            && ui.update(world)?
        {
            self.ui = None;
        }
        ready &= optional(
            &mut self.battle,
            BATTLE,
            world,
            |battle, world| {
                let done = graphics::prepare_battle(world, battle)?;
                if done {
                    battle.retire(world);
                }
                Ok(done)
            },
            Battle::abort,
        )?;
        ready &= optional(&mut self.worlds, WORLD, world, Terrain::update, |_, w| {
            overworld::abort(w)
        })?;
        Ok(ready && self.ui.is_none())
    }
}

impl Startup {
    fn advance(self, world: &mut World) -> Result<Self> {
        match self {
            Self::Cpu(task) => match task.result() {
                None => Ok(Self::Cpu(task)),
                Some(result) => Ok(Self::Gpu(Box::new(GpuStartup::begin(world, result?)?))),
            },
            Self::Gpu(mut gpu) => {
                if !gpu.poll(world)? {
                    return Ok(Self::Gpu(gpu));
                }
                info!(
                    "Common UI, field effects, world and GPU residency ready; gameplay admission released"
                );
                Ok(Self::Ready)
            }
            state => Ok(state),
        }
    }
}

fn update(world: &mut World) {
    let current = world.remove_resource::<Startup>().unwrap();
    let next = current.advance(world).unwrap_or_else(|error| {
        fatal(world, "startup residency", error);
        Startup::Failed
    });
    world.insert_resource(next);
}

#[cfg(test)]
pub(crate) fn check_audio_reuse(world: &World) -> Result<()> {
    let resident = world.resource::<Resident>();
    let common = resident
        .common
        .get()
        .context("startup common inputs missing")?;
    anyhow::ensure!(
        common
            ._sounds
            .iter()
            .any(|source| matches!(source, PreparedSound::Score(_)))
            && common
                ._sounds
                .iter()
                .any(|source| matches!(source, PreparedSound::Stream(_))),
        "startup player audio is empty"
    );
    let (models, programs, validations) = common
        .battle
        .as_ref()
        .context("startup battle inputs missing")?
        .factory_reuse();
    anyhow::ensure!(
        models > 0 && programs > 0 && validations > 0,
        "battle did not reuse prepared common model/program validation"
    );
    let cache = resident.cache.lock().unwrap();
    anyhow::ensure!(
        cache.audio.effect_cache_hits() > 0 && cache.audio.voice_cache_hits() > 0,
        "battle did not reuse startup audio"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::{diagnostics::Diagnostics, library};
    use serde_json::json;

    #[test]
    fn interactive_title_can_start_while_gameplay_loads() -> Result<()> {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_resource::<Resident>()
            .init_resource::<Assets<crate::materials::TitleOutput>>()
            .init_resource::<crate::timing::Ready>()
            .init_resource::<crate::RenderReady>()
            .init_resource::<crate::FieldAssets>()
            .init_resource::<crate::boot::Playback>()
            .insert_resource(crate::Art {
                manifest: Vec::new(),
                images: Vec::new(),
            })
            .add_systems(
                Update,
                (crate::timing::prepare, super::super::black_hold).chain(),
            );
        app.world_mut().resource_mut::<crate::FieldAssets>().ready = true;
        app.world()
            .resource::<crate::RenderReady>()
            .0
            .store(true, Ordering::Release);
        let output = app
            .world_mut()
            .resource_mut::<Assets<crate::materials::TitleOutput>>()
            .add(crate::materials::TitleOutput {
                overlay: None,
                source: Handle::default(),
                brightness: Vec4::new(1., 1., 0., 0.),
            });
        for state in [
            Startup::Cpu(Task::spawn("startup hold test", |_| {
                anyhow::bail!("unused result")
            })?),
            Startup::Gpu(Box::new(GpuStartup {
                ui: None,
                field: None,
                battle: None,
                worlds: None,
            })),
            Startup::Failed,
            Startup::Ready,
        ] {
            let ready = state.ready();
            app.insert_resource(state);
            app.update();
            assert_eq!(app.world().resource::<crate::timing::Ready>().0, ready);
            assert_eq!(
                app.world()
                    .resource::<Assets<crate::materials::TitleOutput>>()
                    .get(&output)
                    .unwrap()
                    .brightness
                    .z,
                f32::from(!ready)
            );
        }
        // A live title can appear as soon as its own assets are ready.
        // Confirming New Game still covers it until gameplay can take over.
        app.init_resource::<crate::display::InteractiveDisplay>();
        app.insert_resource(Startup::Gpu(Box::new(GpuStartup {
            ui: None,
            field: None,
            battle: None,
            worlds: None,
        })));
        app.world_mut().resource_mut::<crate::timing::Ready>().0 = false;
        app.world_mut().resource_mut::<crate::FieldAssets>().ready = false;
        let covered = |app: &App| {
            app.world()
                .resource::<Assets<crate::materials::TitleOutput>>()
                .get(&output)
                .unwrap()
                .brightness
                .z
                != 0.
        };
        app.update();
        assert!(covered(&app));
        app.world_mut().resource_mut::<crate::FieldAssets>().ready = true;
        app.update();
        assert!(app.world().resource::<crate::timing::Ready>().0);
        assert!(!covered(&app));
        app.insert_resource(crate::new_game::Request(None));
        app.update();
        assert!(covered(&app));
        Ok(())
    }

    // One broken, unused startup input per shared package. The package is
    // omitted, healthy fields still load, and strict diagnostics still fail.
    #[test]
    #[ignore = "requires RESONANCE_TEST_ASSETS; no window or audio device"]
    fn unused_broken_preloads_keep_healthy_fields() -> Result<()> {
        use resonance_content::{battle_effect::TINTS_PATH, field::document::ANIMATION_BINDINGS};

        let root = std::env::var_os("RESONANCE_TEST_ASSETS").context("assets required")?;
        for (slot, path, scope) in [
            ("world_movement", "world/movement.jsonc", "startup world"),
            ("animation_targets", ANIMATION_BINDINGS, "startup field"),
            ("battle_tints", TINTS_PATH, "startup battle"),
        ] {
            let overlay = tempfile::tempdir()?;
            library::init_mod(overlay.path())?;
            std::fs::write(
                overlay.path().join("overlay.sym"),
                format!(
                    "script assets; use assets::Library;
                     pub fn patch(original: Library) -> Library {{
                         let mut library = original;
                         library.{slot} = None;
                         return library;
                     }}"
                ),
            )?;
            let library = Library::open_paths(Path::new(&root), &[overlay.path().to_owned()])?;
            let diagnostics = Diagnostics::default();
            let (common, _) = Common::capture(
                library.clone(),
                diagnostics.clone(),
                Arc::new(AtomicBool::new(false)),
            )?;
            let entries = diagnostics.entries();
            assert!(
                entries
                    .iter()
                    .any(|entry| entry.scope == scope && entry.message.contains(path)),
                "{scope}: expected {path} in {entries:?}"
            );
            let field_bindings = path == ANIMATION_BINDINGS;
            assert_eq!(
                (
                    common.world.is_none(),
                    common.field.is_none(),
                    common.battle.is_none()
                ),
                (
                    scope == "startup world",
                    field_bindings,
                    scope == "startup battle"
                )
            );
            let mut cache = Cache::default();
            cache.common.install(common);
            let healthy = library.native_key::<resonance_content::field::document::Definition>(
                if field_bindings { 5 } else { 332 },
            )?;
            let field = crate::new_game::FieldPackage::capture(
                &library,
                &healthy,
                &mut cache,
                || false,
                diagnostics,
            )?;
            assert_eq!(field.assets.key, healthy);
            let error = Common::capture(
                library,
                Diagnostics::new(true),
                Arc::new(AtomicBool::new(false)),
            )
            .err()
            .context("strict startup accepted a missing preload")?;
            assert!(format!("{error:#}").contains(path), "{error:#}");
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires RESONANCE_TEST_ASSETS; no window or audio device"]
    fn battle_audio_preloads_preserve_the_diagnostic_policy() -> Result<()> {
        use resonance_game::battle::encounter::Common as BattleCommon;
        let root = std::env::var_os("RESONANCE_TEST_ASSETS").context("assets required")?;
        let library = Library::open(Path::new(&root), &[])?;
        let common =
            BattleCommon::capture(&mut library.snapshot(), &Diagnostics::new(true), &|| false)?;
        let selected = common.audio_selection()?;
        let recipe_path = selected
            .sounds
            .iter()
            .filter_map(|key| common.audio.sounds.get(key).ok()?.effect_file())
            .find(|path| path.ends_with(".jsonc"))
            .context("common battle effect recipe missing")?;
        let resonance_audio::effect::Definition::Wave(recipe) = library.document(recipe_path)?
        else {
            anyhow::bail!("expected a recorded battle sound at {recipe_path}");
        };
        let voice = selected
            .streams
            .iter()
            .filter_map(|key| common.audio.sounds.get(key).ok()?.voice())
            .find_map(|(source, _)| source.path())
            .context("common battle speech missing")?;
        let overlay = tempfile::tempdir()?;
        library::init_mod(overlay.path())?;
        for path in [recipe_path, &recipe.audio, voice] {
            let path = if path.contains('#') {
                overlay
                    .path()
                    .join(resonance_content::media::loose_path(path, "flac")?)
            } else {
                overlay.path().join(path)
            };
            std::fs::create_dir_all(path.parent().unwrap())?;
            std::fs::write(path, b"invalid audio preload")?;
        }
        let error = Library::open_paths(Path::new(&root), &[overlay.path().to_owned()])
            .err()
            .context("invalid effect recipe was accepted")?;
        assert!(format!("{error:#}").contains(recipe_path));
        std::fs::remove_file(overlay.path().join(recipe_path))?;
        let library = Library::open_paths(Path::new(&root), &[overlay.path().to_owned()])?;
        for paranoid in [false, true] {
            let diagnostics = Diagnostics::new(paranoid);
            let mut snapshot = library.snapshot();
            let common = BattleCommon::capture(&mut snapshot, &diagnostics, &|| false)?;
            let mut audio = crate::field_audio::Cache::default();
            let selected = common.audio_selection()?;
            assert_eq!(
                audio
                    .warm_sounds(&selected.sounds, &common, &mut snapshot, &|| false)
                    .is_err(),
                paranoid
            );
            assert_eq!(
                audio
                    .warm_sounds(&selected.streams, &common, &mut snapshot, &|| false)
                    .is_err(),
                paranoid
            );
            for scope in ["common battle sound ", "common battle speech "] {
                assert!(
                    diagnostics
                        .entries()
                        .iter()
                        .any(|entry| entry.scope.starts_with(scope)),
                    "missing preload diagnostic: {scope}"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn cutin_warmup_skips_bad_images_unless_strict() -> Result<()> {
        let root = tempfile::tempdir()?;
        std::fs::write(
            root.path().join(library::DESCRIPTOR),
            serde_json::to_vec(&json!({"version": library::VERSION, "game": library::GAME}))?,
        )?;
        let scenes = root.path().join("battle/scenes");
        std::fs::create_dir_all(&scenes)?;
        std::fs::create_dir(scenes.join("unrelated"))?;
        std::fs::write(
            scenes.join("unrelated/scene.jsonc"),
            serde_json::to_vec(&json!({"duration":1}))?,
        )?;
        for name in ["missing", "broken", "healthy"] {
            std::fs::create_dir(scenes.join(name))?;
            std::fs::write(
                scenes.join(name).join("scene.jsonc"),
                serde_json::to_vec(&json!({
                    "effects": "unused.json", "duration": 1,
                    "cutin": {"images": [{"image":format!("{name}.ktx2"),"size":[1,1]}]}
                }))?,
            )?;
        }
        std::fs::write(root.path().join("broken.ktx2"), b"invalid image")?;
        std::fs::write(
            root.path().join("healthy.ktx2"),
            resonance_formats::ktx2::encode_levels(1, 1, &[&[255; 4]])?,
        )?;
        let library = Library::open(root.path(), &[])?;
        let diagnostics = Diagnostics::default();
        let mut snapshot = library.snapshot();
        let cutins = capture_cutins(&mut snapshot, &diagnostics, &|| false)?;
        assert!(snapshot.contains_key("battle/scenes/healthy/scene.jsonc"));
        assert!(!snapshot.contains_key("battle/scenes/unrelated/scene.jsonc"));
        assert!(!snapshot.contains_key("unused.json"));
        assert_eq!(cutins.len(), 1);
        assert_eq!(
            (&*cutins[0].path, cutins[0].width, cutins[0].height),
            ("healthy.ktx2", 1, 1)
        );
        assert_eq!(diagnostics.entries().len(), 2);
        assert!(
            capture_cutins(&mut library.snapshot(), &Diagnostics::new(true), &|| false).is_err()
        );
        Ok(())
    }
}
