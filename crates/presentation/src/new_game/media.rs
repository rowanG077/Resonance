//! Selected media extends the current scene's bank while its simulation is paused.
use super::*;
use resonance_content::Required;

impl Session {
    /// Entry rules run once on this private candidate. Its actual choices
    /// select media before any session reaches the renderer or mixer.
    pub(super) fn world_session(
        mut session: resonance_game::overworld::Session,
        mut package: overworld::Package,
        cache: &mut Cache,
        cancelled: impl Fn() -> bool + Sync,
    ) -> Result<Self> {
        if let Some(selection) = overworld::Selection::entry(&package.world, &session)? {
            package = selection.extend(package, cache, &cancelled)?;
            session.install_models(&package.world)?;
        }
        (!cancelled()).require("world entry preparation cancelled")?;
        package
            .audio
            .install_voice_clocks(&mut session.events.world);
        let scene = overworld::Scene::new(session, package.world)?;
        Ok(Self::new(Scene::World(Box::new(scene), package.audio)))
    }
}

pub(crate) struct PreparedSkit {
    pub(crate) prepared: resonance_game::skit::Prepared,
    pub(crate) audio: Arc<Bank>,
    pub(crate) files: Arc<Files>,
}
pub(super) struct SkitMedia {
    base_audio: Arc<Bank>,
    _loads: crate::loading::LoadTasks,
}

impl PreparedSkit {
    /// Supply the session rules, names and mixer settings normally inherited
    /// from a field or the world. The selected skit brings its own media.
    pub(crate) fn preview(
        library: &Library,
        key: &resonance_content::skit::document::Key,
    ) -> Result<(Self, Arc<Files>)> {
        use resonance_content::{
            diagnostics::Diagnostics, field_audio::document, font::DialogueArt, input_prompts,
            preparation, session,
        };
        let mut snapshot = library.prepare(Diagnostics::new(true), &|| false);
        snapshot.check()?;
        library.check_menu()?;
        let spec = snapshot.document_arc::<DialogueArt>(DialogueArt::PATH)?;
        preparation::font(&mut snapshot, &spec.font)?;
        spec.prepare_images(|path| snapshot.read(path, preparation::ASSET_LIMIT))?;
        input_prompts::capture(&mut snapshot)?;
        let environment = document::Definition::default().environment(&mut snapshot)?;
        let mut audio_inputs = document::Resolved::default();
        if library.contains_key(document::EFFECTS) {
            audio_inputs.bindings = document::Bindings::capture(&mut snapshot)?;
        }
        let audio = crate::field_audio::Cache::default().capture_resolved(
            &environment,
            audio_inputs,
            &mut snapshot,
        )?;
        let files = Arc::new(Files::from_snapshot(snapshot)?);
        let data = Arc::new(session::SessionData::load(&files)?);
        library.validate_message_names(files.diagnostics())?;
        let resources = resonance_events::ResourceLibrary {
            content: data.into(),
            ..Default::default()
        };
        let skit = Self::capture(
            files.clone(),
            &resources,
            key.clone(),
            audio,
            Vec::new(),
            || false,
        )?;
        Ok((skit, files))
    }

    /// The live worker and device-free tools use the same selected scene boundary.
    pub(crate) fn capture(
        files: Arc<Files>,
        parent: &resonance_events::ResourceLibrary,
        key: resonance_content::skit::document::Key,
        mut audio: Arc<Bank>,
        mut references: Vec<symphonia_script::authored::AssetReference>,
        cancelled: impl Fn() -> bool + Sync,
    ) -> Result<Self> {
        let library = files
            .library()
            .context("skit requires a content namespace")?
            .clone();
        let diagnostics = files.diagnostics().clone();
        use resonance_content::{preparation, skit::document};
        let mut snapshot = library.prepare(diagnostics, &cancelled);
        snapshot.reuse(files)?;
        let definition: document::Definition = snapshot.capture_resource(&key)?;
        let source = snapshot.read(&definition.script, preparation::JSON_LIMIT)?;
        let source = std::str::from_utf8(&source)?;
        let (mut catalog, program) =
            if resonance_game::authored::script_kind(&definition.script, source)?
                == resonance_game::authored::ScriptKind::Scenario
            {
                document::capture_scenario(&mut snapshot, &key)?
            } else {
                let sources = preparation::scripts(&mut snapshot)?;
                let mut resources = ScriptResources::new(&library, |path| {
                    snapshot.read(path, preparation::ASSET_LIMIT)
                });
                let program = resonance_game::authored::prepare_skit(
                    &definition.script,
                    source,
                    &sources,
                    &mut resources,
                )?;
                references.extend(resources.assets);
                (document::capture_selected(&mut snapshot, &key)?, program)
            };
        document::capture_assets(&mut snapshot, &mut catalog, references.iter())?;
        crate::field_audio::Cache::default().capture_skits(
            &mut audio,
            &catalog,
            references,
            &mut snapshot,
        )?;
        let files = Arc::new(Files::from_snapshot(snapshot)?);
        let prepared = resonance_game::skit::Prepared::load_one(
            Arc::new(catalog),
            &files,
            parent,
            &key,
            program,
        )?;
        Ok(PreparedSkit {
            prepared,
            files,
            audio,
        })
    }
}

impl Session {
    /// Resolve queued commands against the same bank the mixer will receive.
    pub(crate) fn select_audio(&mut self, bank: Arc<Bank>) {
        self.audio_bank = bank.clone();
        self.audio = Some(bank);
    }

    pub(crate) fn media_preparing(&self) -> bool {
        self.audio.is_some() || self.media_capturing()
    }
    /// Prepared audio may await the mixer without blocking its ready graphics.
    pub(crate) fn media_capturing(&self) -> bool {
        self.pending_audio.is_some() || self.pending_skit.is_some() || self.pending_models.is_some()
    }

    /// World model selection runs on simulation steps. Between steps only
    /// outstanding loads and newly queued commands need preparation.
    pub(crate) fn needs_media_poll(&self) -> bool {
        self.media_capturing()
            || !self.events.world.audio_commands.is_empty()
            || self.pending_skit().is_some()
    }

    /// Only the active scene can consume this handoff or report its failure.
    pub(crate) fn media_ready_for_update(
        &mut self,
        resident: &Resident,
        mixer: Option<&crate::field_audio::Control>,
        report: impl FnOnce(&str, anyhow::Error),
    ) -> bool {
        let (playing, preparing) = if self.is_field() {
            ("field audio", "selected field audio")
        } else {
            ("world audio", "selected world audio")
        };
        let result = mixer
            .map_or(Ok(()), |mixer| mixer.check())
            .map_err(|error| (playing, error))
            .and_then(|()| {
                self.media_ready(resident)
                    .map_err(|error| (preparing, error))
            });
        match result {
            Ok(ready) => ready && self.audio.is_none(),
            Err((scope, error)) => {
                self.events.cancel();
                report(scope, error);
                false
            }
        }
    }

    /// A command remains queued until its actual resource closure is prepared.
    /// Called before every simulation update, including fixed-update catch-up.
    pub(crate) fn media_ready(&mut self, resident: &Resident) -> Result<bool> {
        if !self.prepare_world_models(resident)? || !self.prepare_skit(resident)? {
            return Ok(false);
        }
        if let Some(pending) = &self.pending_audio {
            let Some(result) = pending.result() else {
                return Ok(false);
            };
            self.pending_audio = None;
            let bank = result?;
            bank.install_voice_clocks(&mut self.events.world);
            self.select_audio(bank);
        }
        let missing = self
            .audio_bank
            .missing_commands(&self.events.world.audio_commands);
        if missing.is_empty() {
            return Ok(true);
        }
        let mut bank = self.audio_bank.clone();
        self.pending_audio = Some(Task::media(
            "selected audio",
            self.files(),
            "selected audio requires a content namespace",
            move |snapshot| {
                crate::field_audio::Cache::default().augment(&mut bank, missing, snapshot)?;
                Ok(bank)
            },
        )?);
        Ok(false)
    }
    fn prepare_world_models(&mut self, resident: &Resident) -> Result<bool> {
        let Some(scene) = self.overworld() else {
            self.pending_models = None;
            return Ok(true);
        };
        if scene.session.cinematic.is_some()
            || scene.session.events.world.field_transition.is_some()
            || scene.session.events.world.world_transition.is_some()
        {
            self.pending_models = None;
            return Ok(true);
        }
        let selection = overworld::Selection::active(scene, Default::default())?;
        if selection.ready(&scene.package) {
            self.pending_models = None;
            return Ok(true);
        }
        let request = selection.request(scene);
        let Some(next) = self.select(
            |s| &mut s.pending_models,
            request,
            |s| {
                let package = s.world_package().context("missing world for artwork")?;
                crate::loading::WorldPending::cached(
                    "world artwork",
                    resident,
                    move |cache, _, stop| selection.extend(package, cache, stop),
                )
            },
        )?
        else {
            return Ok(false);
        };
        let Scene::World(scene, audio) = &mut self.scene else {
            unreachable!()
        };
        scene.install_prepared(next.world)?;
        resident.files.install(scene.package.menu().files.clone());
        *audio = next.audio;
        Ok(true)
    }

    fn prepare_skit(&mut self, resident: &Resident) -> Result<bool> {
        let Some(request) = self.pending_skit() else {
            self.pending_skit = None;
            return Ok(true);
        };
        let key = request.key.clone();
        let id = (key.clone(), request.operation.id());
        let selected = self.select(
            |s| &mut s.pending_skit,
            id,
            |s| {
                let files = s.files();
                let parent = s.events.resources().clone();
                let references = s.events.skit_assets()?;
                let audio = s.audio_bank.clone();
                Task::spawn(format!("skit {key}"), move |stop| {
                    PreparedSkit::capture(files, &parent, key, audio, references, stop)
                })
            },
        )?;
        let Some(selected) = selected else {
            return Ok(false);
        };
        // Frozen selected bytes are visible to the existing GPU loaders before activation.
        let scope = SkitMedia {
            base_audio: self.audio_bank.clone(),
            _loads: resident.scope(selected.files),
        };
        self.activate_skit(selected.prepared)?;
        self.skit_media = Some(scope);
        self.select_audio(selected.audio);
        Ok(true)
    }

    /// Outgoing commands are already in the mixer FIFO; source players retain their own bytes.
    pub(crate) fn retire_skit_media(&mut self) {
        if !self.skit_active()
            && self.events.world.audio_commands.is_empty()
            && let Some(scope) = self.skit_media.take()
        {
            self.select_audio(scope.base_audio);
        }
    }
}
