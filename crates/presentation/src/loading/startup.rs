//! One admission gate over shared CPU inputs and concurrent GPU preparations.
use super::*;
use crate::field_audio::PreparedSound;
use resonance_content::{library::Library, preparation};
use resonance_game::menu::script::Catalog;

pub(crate) struct Common {
    pub files: Arc<Files>,
    menu_scripts: Arc<Catalog>,
    pub data: Arc<resonance_content::session::SessionData>,
    pub text: Arc<resonance_content::session::GameText>,
    pub skits: Arc<resonance_content::skit::SkitCatalog>,
    pub battle: Option<Arc<resonance_game::battle::encounter::Common>>,
    pub battle_ui: resonance_content::battle_ui::Art,
    pub field: Option<resonance_content::field::document::Common>,
    pub cutins: Vec<resonance_content::font::UiTexture>,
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
        diagnostics: resonance_content::diagnostics::Diagnostics,
        stop: Arc<AtomicBool>,
    ) -> Result<(Arc<Self>, crate::field_audio::Cache)> {
        let mut snapshot = library.snapshot();
        let cancelled = || stop.load(Ordering::Relaxed);
        let has_world = diagnostics
            .preload("startup world", &cancelled, || {
                resonance_content::overworld::document::present(&mut snapshot)
            })?
            .unwrap_or(false);
        let capture = snapshot.concurrent();
        std::thread::scope(|scope| -> Result<_> {
            let mut snapshot = capture.view();
            let world_diagnostics = diagnostics.clone();
            let world = scope.spawn(move || -> Result<_> {
                profile_span!("startup world capture");
                if !has_world {
                    return Ok(None);
                }
                world_diagnostics.preload("startup world", &cancelled, || {
                    crate::overworld::Inputs::capture(
                        &mut snapshot,
                        &mut crate::field_audio::Cache::default(),
                        &cancelled,
                        &world_diagnostics,
                    )
                })
            });
            let mut snapshot = capture.view();
            preparation::records(&mut snapshot, &cancelled)?;
            preparation::catalogue_models(&mut snapshot, &diagnostics, &cancelled)?;
            preparation::ui(&mut snapshot, &diagnostics, &cancelled)?;
            let mut battle_view = capture.view();
            let mut field_view = capture.view();
            let battle_diagnostics = diagnostics.clone();
            let battle = scope.spawn(move || -> Result<_> {
                profile_span!("startup battle capture");
                battle_diagnostics.preload("startup battle", &cancelled, || {
                    resonance_game::battle::encounter::Common::capture(
                        &mut battle_view,
                        &battle_diagnostics,
                        &cancelled,
                    )
                    .map(Arc::new)
                })
            });
            let field_diagnostics = diagnostics.clone();
            let field = scope.spawn(move || {
                profile_span!("startup field capture");
                field_diagnostics.preload("startup field", &cancelled, || {
                    resonance_content::field::document::Common::capture(
                        &mut field_view,
                        &field_diagnostics,
                        &cancelled,
                    )
                })
            });
            let ui = Self::capture_ui(capture.view(), &diagnostics, &cancelled);
            let battle = battle
                .join()
                .map_err(|_| anyhow::anyhow!("startup battle preparation panicked"));
            let field = field
                .join()
                .map_err(|_| anyhow::anyhow!("startup field preparation panicked"));
            let (battle, field, (skits, cutins)) = (battle??, field??, ui?);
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
            let mut audio = crate::field_audio::Cache::default();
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
            let world = world
                .join()
                .map_err(|_| anyhow::anyhow!("startup world preparation panicked"))??;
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
                Some(world) => (
                    world
                        .world
                        .resources
                        .session_data
                        .as_ref()
                        .context("startup world data missing")?
                        .clone(),
                    world.world.resources.text.clone(),
                ),
                None => {
                    let data = Arc::new(resonance_content::session::SessionData::load(&files)?);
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
        mut snapshot: resonance_content::library::Snapshot,
        diagnostics: &resonance_content::diagnostics::Diagnostics,
        cancelled: &(impl Fn() -> bool + Sync),
    ) -> Result<(
        Arc<resonance_content::skit::SkitCatalog>,
        Vec<resonance_content::font::UiTexture>,
    )> {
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
    snapshot: &mut resonance_content::library::Snapshot,
    diagnostics: &resonance_content::diagnostics::Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<resonance_content::font::UiTexture>> {
    use resonance_content::battle_scene::document::{Definition, Kind};
    let mut cutins = std::collections::BTreeMap::new();
    for kind in [Kind::Technique, Kind::Skill] {
        let keys = diagnostics.preload(kind.mapping(), cancelled, || {
            Ok(snapshot
                .document::<resonance_content::resources::NativeBindings<Definition>>(
                    kind.mapping(),
                )?
                .iter()
                .map(|(_, key)| key.clone())
                .collect::<std::collections::BTreeSet<_>>())
        })?;
        let Some(keys) = keys else {
            continue;
        };
        for key in keys {
            let images = diagnostics.preload(
                &format!("common battle cut-in {key}"),
                cancelled,
                || -> Result<_> {
                    let scene: Definition = snapshot.capture_resource(&key)?;
                    let Some(mut cutin) = scene.cutin else {
                        return Ok(Vec::new());
                    };
                    anyhow::ensure!(!cutin.images.is_empty(), "empty skill cut-in");
                    for image in &mut cutin.images {
                        [image.width, image.height] = resonance_asset_writer::texture::dimensions(
                            &snapshot.read(&image.path, preparation::ASSET_LIMIT)?,
                        )?;
                        image.validate()?;
                    }
                    Ok(cutin.images)
                },
            )?;
            for image in images.into_iter().flatten() {
                cutins.insert(image.path.clone(), image);
            }
        }
    }
    Ok(cutins.into_values().collect())
}

#[derive(Resource)]
enum Startup {
    Opening(Task<Opening>),
    Cpu(Task<(Arc<Common>, crate::field_audio::Cache)>),
    Gpu(Box<GpuStartup>),
    Ready,
    Failed,
}

struct GpuStartup {
    ui: Option<crate::field_ui::resident::Warm>,
    field: Option<super::field::Warm>,
    battle: Option<crate::battle_view::startup::Warm>,
    worlds: Option<crate::overworld::warm::Warm>,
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
    common: Task<(Arc<Common>, crate::field_audio::Cache)>,
}

pub(crate) fn begin(
    app: &mut App,
    assets: &Path,
    options: &crate::RunOptions,
    interactive: bool,
) -> Result<()> {
    let diagnostics = crate::diagnostics::policy(app.world());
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
        let crate::title_field::Prepared {
            scene,
            events,
            art,
            audio,
            boot,
            files,
            menu_scripts,
        } = self.title;
        let music = Some(audio).filter(|audio| !audio.is_empty());
        let boot = crate::boot::Playback::from_assets(boot)?;
        world.insert_resource(crate::saves::title::Selector::open(
            menu_scripts.clone(),
            world.resource::<crate::Menu>().0,
            default(),
        )?);
        world.insert_resource(crate::session_screen::Title {
            events: Some(events.fresh()?),
            audio: music.clone(),
            files: Some(files.clone()),
            menu_scripts,
        });
        let mut resident = world.resource_mut::<Resident>();
        resident.library = Some(self.library);
        *resident.files.write().unwrap() = Some(files);
        world.insert_resource(crate::Events(events));
        world.insert_resource(crate::TitleActive);
        let loading_save = world.contains_resource::<crate::new_game::Request>();
        world.insert_resource(crate::PendingAudio(if loading_save { None } else { music }));
        world.insert_resource(self.movie);
        world.insert_resource(boot);
        world.insert_resource(crate::Art {
            manifest: art,
            images: Vec::new(),
        });
        world.insert_resource(scene);
        Ok(Startup::Cpu(self.common))
    }
}

pub(crate) fn receive(world: &mut World) {
    let Startup::Opening(task) = world.resource::<Startup>() else {
        return;
    };
    let opening = match task.poll() {
        Ok(None) => return,
        Ok(Some(result)) => result,
        Err(error) => Err(error),
    };
    match opening.and_then(|data| data.publish(world)) {
        Ok(startup) => world.insert_resource(startup),
        Err(error) => {
            world.insert_resource(Startup::Failed);
            crate::diagnostics::fatal(world, "opening game assets", error);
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

fn poll_optional<T>(
    world: &mut World,
    stage: &mut Option<T>,
    scope: &str,
    poll: impl FnOnce(&mut T, &mut World) -> Result<bool>,
    abort: impl FnOnce(&mut World, &mut T),
) -> Result<()> {
    let Some(warm) = stage.as_mut() else {
        return Ok(());
    };
    match poll(warm, world) {
        Ok(false) => return Ok(()),
        Ok(true) => {}
        Err(error) => {
            abort(world, warm);
            crate::diagnostics::policy(world).report(scope, error)?;
        }
    }
    *stage = None;
    Ok(())
}

fn update(world: &mut World) {
    let state = world.remove_resource::<Startup>().unwrap();
    let result = (|| -> Result<Startup> {
        match state {
            Startup::Cpu(task) => match task.poll()? {
                None => Ok(Startup::Cpu(task)),
                Some(result) => {
                    let (common, audio) = result?;
                    world
                        .resource::<Resident>()
                        .cache
                        .lock()
                        .unwrap()
                        .audio
                        .adopt_prepared(audio);
                    world.resource::<Resident>().common.install(common.clone());
                    super::graphics::begin(world, &common)?;
                    let ui = Some(crate::field_ui::resident::Warm::new(world, &common)?);
                    let battle = crate::diagnostics::policy(world)
                        .attempt(
                            "startup battle graphics",
                            crate::battle_view::startup::Warm::new(world),
                        )?
                        .flatten();
                    let field = match super::field::Warm::new(world, &common) {
                        Ok(warm) => warm,
                        Err(error) => {
                            super::field::abort(world);
                            crate::diagnostics::policy(world)
                                .report("startup field graphics", error)?;
                            None
                        }
                    };
                    let worlds = match crate::overworld::warm::Warm::new(world) {
                        Ok(warm) => warm,
                        Err(error) => {
                            crate::diagnostics::policy(world).report("startup world", error)?;
                            None
                        }
                    };
                    Ok(Startup::Gpu(Box::new(GpuStartup {
                        ui,
                        field,
                        battle,
                        worlds,
                    })))
                }
            },
            Startup::Gpu(mut gpu) => {
                let GpuStartup {
                    ui,
                    field,
                    battle,
                    worlds,
                } = gpu.as_mut();
                let graphics_ready = super::graphics::update(world)?;
                poll_optional(
                    world,
                    field,
                    "startup field graphics",
                    super::field::Warm::update,
                    |world, _| super::field::abort(world),
                )?;
                if ui
                    .as_mut()
                    .map(|ui| ui.update(world))
                    .transpose()?
                    .unwrap_or(true)
                {
                    *ui = None;
                }
                poll_optional(
                    world,
                    battle,
                    "startup battle graphics",
                    |battle, world| {
                        let ready = super::graphics::prepare_battle(world, battle)?;
                        if ready {
                            battle.retire(world);
                        }
                        Ok(ready)
                    },
                    |world, battle| battle.abort(world),
                )?;
                poll_optional(
                    world,
                    worlds,
                    "startup world",
                    crate::overworld::warm::Warm::update,
                    |world, _| crate::overworld::warm::abort(world),
                )?;
                if ui.is_none()
                    && field.is_none()
                    && graphics_ready
                    && battle.is_none()
                    && worlds.is_none()
                {
                    info!(
                        "Common UI, field effects, world and GPU residency ready; gameplay admission released"
                    );
                    Ok(Startup::Ready)
                } else {
                    Ok(Startup::Gpu(gpu))
                }
            }
            state => Ok(state),
        }
    })();
    let state = match result {
        Ok(state) => state,
        Err(error) => {
            crate::diagnostics::fatal(world, "startup residency", error);
            Startup::Failed
        }
    };
    world.insert_resource(state);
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
        let names = ["missing", "broken", "healthy"];
        let bindings = names
            .iter()
            .enumerate()
            .map(|(id, name)| (id, format!("battle/scenes/{name}")))
            .collect::<std::collections::BTreeMap<_, _>>();
        std::fs::create_dir(root.path().join("bindings"))?;
        std::fs::write(
            root.path()
                .join(resonance_content::battle_scene::document::TECHNIQUES),
            serde_json::to_vec(&bindings)?,
        )?;
        std::fs::write(
            root.path()
                .join(resonance_content::battle_scene::document::SKILLS),
            b"{}",
        )?;
        for name in names {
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
            resonance_asset_writer::ktx2::encode_levels(1, 1, &[&[255; 4]])?,
        )?;
        let library = Library::open(root.path(), &[])?;
        let diagnostics = Diagnostics::default();
        let cutins = capture_cutins(&mut library.snapshot(), &diagnostics, &|| false)?;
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
