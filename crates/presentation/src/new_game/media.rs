//! Selected media extends the current scene's bank while its simulation is paused.
use super::*;

pub(super) struct WorldEntry {
    pub(super) session: resonance_game::overworld::Session,
    pub(super) package: Arc<crate::overworld::Package>,
    pub(super) source: Option<resonance_events::Operation>,
}
impl WorldEntry {
    /// Rules run once on this private candidate; its actual choices select media.
    pub(super) fn capture(
        mut self,
        cache: &mut crate::loading::Cache,
        cancelled: impl Fn() -> bool,
    ) -> Result<Self> {
        let assets = self.session.events.persistent_assets()?;
        let world = &self.package.world;
        if let Some(models) =
            crate::overworld::Package::entry_model_request(world, &self.session, &assets)?
        {
            self.package = Arc::new(crate::overworld::Package::capture_for(
                world.files.library().context("world namespace missing")?,
                cache,
                self.session
                    .cinematic
                    .as_ref()
                    .map(|playback| &playback.key),
                &assets,
                &models,
                &cancelled,
                world.files.diagnostics().clone(),
            )?);
            self.session.install_prepared_sources(&self.package.world)?;
        }
        ensure!(
            !cancelled()
                && self
                    .source
                    .as_ref()
                    .is_none_or(|operation| operation.is_pending()),
            "world entry preparation cancelled"
        );
        self.package
            .audio
            .install_voice_clocks(&mut self.session.events.world);
        Ok(self)
    }
}

pub(crate) struct PreparedSkit {
    pub(crate) prepared: resonance_game::skit::Prepared,
    pub(crate) audio: Arc<crate::field_audio::Assets>,
    pub(crate) files: Arc<Files>,
}
pub(super) struct SkitMedia {
    base_audio: Arc<crate::field_audio::Assets>,
    _loads: crate::loading::LoadTasks,
}

impl PreparedSkit {
    /// Supply the session rules, names and mixer settings normally inherited
    /// from a field or the world. The selected skit brings its own media.
    pub(crate) fn preview(
        library: &resonance_content::library::Library,
        key: &resonance_content::skit::document::Key,
    ) -> Result<(Self, Arc<Files>)> {
        use resonance_content::{
            diagnostics::Diagnostics, field_audio::document, font::DialogueArt, input_prompts,
            preparation, session,
        };
        let mut snapshot = library.snapshot();
        let diagnostics = Diagnostics::new(true);
        preparation::records(&mut snapshot, &|| false)?;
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
            diagnostics.clone(),
            &|| false,
        )?;
        let files = Arc::new(Files::from_snapshot(snapshot, || false, diagnostics)?);
        let data = Arc::new(session::SessionData::load(&files)?);
        let resources = resonance_events::ResourceLibrary {
            library: Some(library.clone()),
            text: Arc::new(data.game_text(files.diagnostics())?),
            menu_data: data.rules.clone(),
            session_data: Some(data),
            ..Default::default()
        };
        let skit = Self::capture(
            files.clone(),
            resources,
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
        parent: resonance_events::ResourceLibrary,
        key: resonance_content::skit::document::Key,
        mut audio: Arc<crate::field_audio::Assets>,
        mut references: Vec<symphonia_script::authored::AssetReference>,
        cancelled: impl Fn() -> bool,
    ) -> Result<Self> {
        let library = files
            .library()
            .context("skit requires a content namespace")?
            .clone();
        let diagnostics = files.diagnostics().clone();
        use resonance_content::{preparation, skit::document};
        let mut snapshot = library.snapshot();
        snapshot.reuse(files)?;
        let definition: document::Definition = snapshot.capture_resource(&key)?;
        let source = snapshot.read(&definition.script, preparation::JSON_LIMIT)?;
        let source = std::str::from_utf8(&source)?;
        let (mut catalog, program) =
            if resonance_game::authored::script_kind(&definition.script, source)?
                == resonance_game::authored::ScriptKind::Scenario
            {
                document::capture_scenario(&mut snapshot, &key, &cancelled)?
            } else {
                let mut sources = preparation::scripts(&mut snapshot, &cancelled)?;
                // Identifier escaping is injective; each owner's persistent namespace stays distinct.
                let mut module = String::from("scene");
                for byte in definition.script.bytes() {
                    use std::fmt::Write;
                    write!(module, "_{byte:02x}")?;
                }
                sources.insert(module.clone(), source.to_owned());
                let mut resources = ScriptResources::new(&library, Some(&parent.text), |path| {
                    snapshot.read(path, preparation::ASSET_LIMIT)
                });
                let program =
                    resonance_game::authored::prepare_program(&module, &sources, &mut resources)?;
                references.extend(resources.assets);
                (
                    document::capture_selected(&mut snapshot, &key, &cancelled)?,
                    program,
                )
            };
        document::capture_assets(&mut snapshot, &mut catalog, references.iter(), &cancelled)?;
        crate::field_audio::Cache::default().capture_skits(
            &mut audio,
            &catalog,
            references,
            &mut snapshot,
            &cancelled,
        )?;
        let files = Arc::new(Files::from_snapshot(snapshot, &cancelled, diagnostics)?);
        let prepared = resonance_game::skit::Prepared::load_one(
            Arc::new(catalog),
            &files,
            &parent,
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
    pub(crate) fn select_audio(&mut self, bank: Arc<crate::field_audio::Assets>) {
        self.audio_bank = bank.clone();
        self.audio = Some(bank);
    }

    pub(crate) fn media_preparing(&self) -> bool {
        self.audio.is_some() || self.media_capturing()
    }
    /// Prepared audio may await the mixer without blocking its ready graphics.
    pub(crate) fn media_capturing(&self) -> bool {
        self.pending_audio.is_some()
            || self.pending_skit.is_some()
            || self.pending_models.is_some()
            || self.pending_world.is_some()
    }

    /// World model selection runs on simulation steps. Between steps only
    /// outstanding loads and newly queued commands need preparation.
    pub(crate) fn needs_media_poll(&self) -> bool {
        self.media_capturing()
            || !self.events().world.audio_commands.is_empty()
            || self.pending_skit().is_some()
    }

    /// Only the active scene can consume this handoff or report its failure.
    pub(crate) fn media_ready_for_update(
        &mut self,
        resident: &crate::loading::Resident,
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
                self.events_mut().cancel();
                report(scope, error);
                false
            }
        }
    }

    /// A command remains queued until its actual resource closure is prepared.
    /// Called before every simulation update, including fixed-update catch-up.
    pub(crate) fn media_ready(&mut self, resident: &crate::loading::Resident) -> Result<bool> {
        if !self.prepare_world_models(resident)? || !self.prepare_skit(resident)? {
            return Ok(false);
        }
        if let Some(pending) = &self.pending_audio {
            let Some(result) = pending.poll()? else {
                return Ok(false);
            };
            self.pending_audio = None;
            let bank = result?;
            bank.install_voice_clocks(&mut self.events_mut().world);
            self.select_audio(bank);
        }
        let missing = self
            .audio_bank
            .missing_commands(&self.events().world.audio_commands);
        if missing.is_empty() {
            return Ok(true);
        }
        let files = self.files();
        let library = files
            .library()
            .context("selected audio requires a content namespace")?
            .clone();
        let mut bank = self.audio_bank.clone();
        self.pending_audio = Some(crate::loading::Task::spawn(
            "selected audio",
            move |stop| {
                let mut snapshot = library.snapshot();
                snapshot.reuse(files)?;
                crate::field_audio::Cache::default().augment(
                    &mut bank,
                    missing,
                    &mut snapshot,
                    &|| stop.load(std::sync::atomic::Ordering::Relaxed),
                )?;
                Ok(bank)
            },
        )?);
        Ok(false)
    }
    fn prepare_world_models(&mut self, resident: &crate::loading::Resident) -> Result<bool> {
        let Scene::World(scene, package) = &mut self.scene else {
            self.pending_models = None;
            return Ok(true);
        };
        if scene.session.cinematic.is_some()
            || scene.session.events.world.field_transition.is_some()
            || scene.session.events.world.world_transition.is_some()
        {
            return Ok(true);
        }
        if let Some(task) = &self.pending_models {
            let Some(result) = task.poll()? else {
                return Ok(false);
            };
            self.pending_models = None;
            let next = Arc::new(result?);
            scene.install_prepared(next.world.clone())?;
            *resident.files.write().unwrap() = Some(next.world.files.clone());
            *package = next;
            return Ok(true);
        }
        let files = &scene.package.files;
        let library = files.library().context("world model namespace missing")?;
        let assets = scene.session.events.persistent_assets()?;
        let models = scene.required_models(&assets)?;
        if models
            .iter()
            .all(|key| scene.package.definition.visuals.models.contains_key(key))
        {
            return Ok(true);
        }
        self.pending_models = Some(crate::loading::WorldPending::overworld(
            library.clone(),
            resident,
            None,
            assets,
            models,
        )?);
        Ok(false)
    }

    fn pending_skit(&self) -> Option<&resonance_events::skit::Request> {
        match &self.scene {
            Scene::Field(field) => field.session.pending_skit(),
            Scene::World(world, _) => world.session.pending_skit(),
        }
    }

    fn prepare_skit(&mut self, resident: &crate::loading::Resident) -> Result<bool> {
        let Some(request) = self.pending_skit().cloned() else {
            self.pending_skit = None;
            return Ok(true);
        };
        if self
            .pending_skit
            .as_ref()
            .is_some_and(|(key, id, _)| key != &request.key || *id != request.operation.id())
        {
            self.pending_skit = None;
        }
        if let Some((_, _, pending)) = &self.pending_skit {
            let Some(result) = pending.poll()? else {
                return Ok(false);
            };
            self.pending_skit = None;
            let selected = result?;
            // Frozen selected bytes are visible to the existing GPU loaders before activation.
            let scope = SkitMedia {
                base_audio: self.audio_bank.clone(),
                _loads: resident.scope(selected.files),
            };
            match &mut self.scene {
                Scene::Field(field) => field.session.activate_skit(selected.prepared)?,
                Scene::World(world, _) => world.session.activate_skit(selected.prepared)?,
            }
            self.skit_media = Some(scope);
            self.select_audio(selected.audio);
            return Ok(true);
        }
        let files = self.files();
        let parent = self.events().resources().clone();
        let references = self.events().skit_assets()?;
        let key = request.key.clone();
        let audio = self.audio_bank.clone();
        self.pending_skit = Some((
            key.clone(),
            request.operation.id(),
            crate::loading::Task::spawn(format!("skit {key}"), move |stop| {
                PreparedSkit::capture(files, parent, key, audio, references, || {
                    stop.load(std::sync::atomic::Ordering::Relaxed)
                })
            })?,
        ));
        Ok(false)
    }

    /// Outgoing commands are already in the mixer FIFO; source players retain their own bytes.
    pub(crate) fn retire_skit_media(&mut self) {
        let active = match &self.scene {
            Scene::Field(field) => field.session.active_skit.is_some(),
            Scene::World(world, _) => world.session.active_skit.is_some(),
        };
        if !active
            && self.events().world.audio_commands.is_empty()
            && let Some(scope) = self.skit_media.take()
        {
            self.select_audio(scope.base_audio);
        }
    }
}
