//! Prepared field packages are immutable and shared by transitions and reloads.
use super::super::loading::Cache;
use super::*;
use resonance_content::prepared::Files;
use resonance_content::session::GameText;
use resonance_game::menu::script::Catalog;
mod preparation;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub(crate) struct FieldState<'a> {
    pub assets: &'a [symphonia_script::authored::AssetReference],
    pub party: Option<&'a resonance_events::party::Party>,
}

#[derive(Clone)]
pub(crate) struct FieldPackage {
    pub graphics: crate::field_view::CachedGraphics,
    pub assets: FieldAssets,
    pub data: Arc<resonance_content::session::SessionData>,
    pub program: resonance_game::field::PreparedProgram,
    text: Arc<GameText>,
    pub skits: Arc<resonance_content::skit::SkitCatalog>,
    effects: resonance_content::effect::FieldEffects,
    pub audio: Arc<super::super::field_audio::Assets>,
    pub files: Arc<Files>,
    pub(crate) menu_scripts: Arc<Catalog>,
    authored: Option<resonance_game::authored::FieldEvent>,
    pub(crate) services: Arc<resonance_game::authored::FieldServices>,
    attachments: resonance_game::field::attachments::Attachments,
}

impl FieldPackage {
    /// Keep live model selections, graphics, actor poses and script state.
    pub(crate) fn change_language(
        &mut self,
        session: &mut FieldSession,
        files: Arc<Files>,
        common: &crate::loading::startup::Common,
    ) -> Result<()> {
        use resonance_content::field::{document, settings};
        let definition = files.resource(&self.assets.key)?;
        let program = resonance_game::field::PreparedProgram::for_field(
            Arc::unwrap_or_clone(resonance_content::scenario::program(
                &files,
                &self.assets.script,
            )?),
            definition,
        )?;
        let menu_scripts = crate::loading::startup::Common::menu_scripts(Some(common), &files)?;
        let menu = Arc::new(resonance_game::menu::Resources {
            session: common.data.clone(),
            data: common
                .data
                .rules
                .clone()
                .context("field menu rules missing")?,
            files: files.clone(),
            scripts: Some(menu_scripts.clone()),
        });
        let library = files.library().context("field namespace missing")?;
        let scripts = preparation::compile_scripts(
            &files.script_sources()?,
            definition,
            ScriptResources::new(library, Some(&common.text), |path| files.read(path)),
        )?;
        menu_scripts.check_field(scripts.authored.as_ref(), &scripts.services)?;
        let scene: document::Scene = files.json(&definition.scene)?;
        let notices = files
            .document::<settings::Settings>(&self.assets.effects)?
            .resolve_save_point(scene.save_point, &self.assets.model_bindings)
            .with_context(|| format!("field {}", self.assets.key))?;
        session.change_language(
            &program,
            scripts.services.clone(),
            menu,
            common.text.clone(),
            common.skits.clone(),
            resonance_events::MemoryCircleText {
                tutorial: notices.tutorial.0.clone(),
                unlock: notices.unlock.0.clone(),
                no_gem: notices.no_gem.0.clone(),
            },
        )?;
        self.assets.set_save_point_text(notices);
        self.program = program;
        self.authored = scripts.authored;
        self.services = scripts.services;
        self.text = common.text.clone();
        self.data = common.data.clone();
        self.skits = common.skits.clone();
        self.files = files;
        self.menu_scripts = menu_scripts;
        Ok(())
    }

    pub fn prepare(
        root: &Path,
        field: &resonance_content::field::document::Key,
        cache: &mut Cache,
        cancelled: impl Fn() -> bool + Sync,
    ) -> Result<Self> {
        Self::prepare_with_diagnostics(
            root,
            field,
            cache,
            cancelled,
            resonance_content::diagnostics::Diagnostics::new(true),
        )
    }

    pub fn prepare_with_diagnostics(
        root: &Path,
        field: &resonance_content::field::document::Key,
        cache: &mut Cache,
        cancelled: impl Fn() -> bool + Sync,
        diagnostics: resonance_content::diagnostics::Diagnostics,
    ) -> Result<Self> {
        let library = resonance_content::library::Library::open(root, &[])?;
        Self::capture(&library, field, cache, cancelled, diagnostics)
            .with_context(|| format!("prepare field {field}"))
    }

    /// Follow the effective named documents once. Compilation may discover
    /// additional declared resources; all are captured before installing Files.
    pub fn capture(
        library: &resonance_content::library::Library,
        field: &resonance_content::field::document::Key,
        cache: &mut Cache,
        cancelled: impl Fn() -> bool + Sync,
        diagnostics: resonance_content::diagnostics::Diagnostics,
    ) -> Result<Self> {
        Self::capture_publishing(
            library,
            field,
            cache,
            cancelled,
            diagnostics,
            &mut |_, _| Ok(()),
            FieldState::default(),
        )
    }

    /// `captured` receives the scene's graphics before CPU preparation ends.
    pub(crate) fn capture_publishing(
        library: &resonance_content::library::Library,
        field: &resonance_content::field::document::Key,
        cache: &mut Cache,
        cancelled: impl Fn() -> bool + Sync,
        diagnostics: resonance_content::diagnostics::Diagnostics,
        captured: &mut dyn FnMut(&resonance_content::library::Snapshot, &FieldAssets) -> Result<()>,
        FieldState {
            assets: state_assets,
            party,
        }: FieldState<'_>,
    ) -> Result<Self> {
        use resonance_content::{field::document, preparation, skit};
        let common = cache.common.get();
        let mut snapshot = cache.snapshot(library)?;
        // Adjacent fields can share media. Each preparation reads scripts afresh.
        if let Some(files) = cache.previous.upgrade().filter(|files| {
            files
                .library()
                .is_some_and(|library| snapshot.uses_library(library))
        }) {
            snapshot.reuse(files)?;
        }
        let definition = document::Definition::read(&mut snapshot, field)?;
        let (skits, data, text) = match &common {
            Some(common) => (
                common.skits.clone(),
                common.data.clone(),
                common.text.clone(),
            ),
            None => {
                preparation::records(&mut snapshot, &cancelled)?;
                preparation::catalogue_models(&mut snapshot, &diagnostics, &cancelled)?;
                preparation::ui(&mut snapshot, &diagnostics, &cancelled)?;
                let skits = Arc::new(skit::document::capture_metadata(&mut snapshot, &cancelled)?);
                let files = Files::capture_snapshot(&snapshot, &cancelled, diagnostics.clone())?;
                let data = Arc::new(resonance_content::session::SessionData::load(&files)?);
                let text = Arc::new(data.game_text(files.diagnostics())?);
                (skits, data, text)
            }
        };
        let initial_party;
        let party = match party {
            Some(party) => party,
            None => {
                initial_party = resonance_events::party::Party::new(&data, Default::default())?;
                &initial_party
            }
        };
        let mut models = crate::field_view::party_costume_keys(party, library)?;
        for asset in state_assets
            .iter()
            .filter(|asset| asset.family == "field_model")
        {
            models.insert(document::ModelKey::new(asset.key.clone())?);
        }
        let mut publish = |snapshot: &mut resonance_content::library::Snapshot,
                           assets: &mut FieldAssets| {
            for model in &models {
                document::script::capture_model(snapshot, assets, model, &cancelled)?;
            }
            captured(snapshot, assets)
        };
        let self::preparation::Captured {
            mut snapshot,
            mut assets,
            mut audio,
            program,
            scripts,
        } = self::preparation::capture(
            snapshot,
            (field, definition),
            cache,
            &text,
            &diagnostics,
            &cancelled,
            &mut publish,
        )?;

        let self::preparation::Scripts {
            authored,
            services,
            assets: script_assets,
        } = scripts;
        let references = script_assets.iter().chain(state_assets);
        // Existing members use their current outfit, prepared above.
        let scene_references = references.clone().filter(|asset| {
            asset.family != "character"
                || !party
                    .members
                    .iter()
                    .any(|member| member.character.as_str() == asset.key)
        });
        document::script::capture(&mut snapshot, &mut assets, scene_references, &cancelled)?;
        cache
            .audio
            .augment_named(&mut audio, references, &mut snapshot, &cancelled)?;
        let files = Arc::new(Files::from_snapshot(snapshot, &cancelled, diagnostics)?);
        let menu_scripts =
            crate::loading::startup::Common::menu_scripts(common.as_deref(), &files)?;
        menu_scripts.check_field(authored.as_ref(), &services)?;
        cache.previous = Arc::downgrade(&files);

        let mut effects = files
            .document::<resonance_content::field::settings::Settings>(&assets.effects)?
            .effects
            .clone();
        effects.include_particles(&files)?;
        let attachments = resonance_game::field::attachments::prepare(&assets, &*files)?;

        ensure!(!cancelled(), "field preparation cancelled");
        Ok(Self {
            graphics: Default::default(),
            text,
            program,
            assets,
            data,
            skits,
            effects,
            audio,
            files,
            menu_scripts,
            authored,
            services,
            attachments,
        })
    }

    pub fn queue_entry(&self, field: &mut FieldSession, kind: resonance_game::field::EntryKind) {
        field.queue_authored_entry(
            self.authored
                .as_ref()
                .and_then(|event| event.for_entry(kind)),
        );
    }

    pub fn restore(
        &self,
        checkpoint: &FieldCheckpoint,
        available_fields: resonance_content::field::document::Catalogue,
    ) -> Result<(FieldSession, Option<FieldCheckpoint>)> {
        let entry = checkpoint
            .clone()
            .entry(&self.assets, self.data.clone(), available_fields)
            .context(UnplayablePosition)?;
        let kind = entry.kind;
        let mut field = self.enter(entry)?;
        let restored = if kind == resonance_game::field::EntryKind::Restore {
            initialize_checkpoint(&mut field, checkpoint, &self.data)
                .context(UnplayablePosition)?;
            Some(field.checkpoint()?)
        } else {
            None
        };
        // Record the loaded state before an entry script takes control. New
        // Game Plus starts a new story and has no restored exploration frame.
        self.queue_entry(&mut field, kind);
        Ok((field, restored))
    }

    pub(super) fn destination<'a>(
        &self,
        events: &'a resonance_events::EventRuntime,
    ) -> Result<&'a resonance_events::FieldTransition> {
        let request = events
            .world
            .field_transition
            .as_ref()
            .context("field transition is missing")?;
        ensure!(
            self.assets.key == request.map,
            "prepared field differs from the requested destination"
        );
        Ok(request)
    }

    pub fn transition(&self, previous: &FieldSession) -> Result<FieldSession> {
        let request = self.destination(&previous.events)?;
        let resources = previous.events.resources();
        let mut field = self.enter(FieldEntry {
            allow_incomplete_scripts: previous.allow_incomplete_scripts,
            play_time: previous.play_time,
            persistent: previous.events.persistent_state()?,
            available_fields: resources.fields.clone(),
            position: request.position,
            heading: request.heading,
            camera: request
                .camera
                .clone()
                .map(resonance_game::field::CameraEntry::Entrance),
            ..Default::default()
        })?;
        field.continue_ambient(previous);
        self.queue_entry(&mut field, resonance_game::field::EntryKind::Arrival);
        Ok(field)
    }

    pub fn enter(&self, mut entry: FieldEntry) -> Result<FieldSession> {
        entry.effect_palette = resonance_events::effect::Palette(self.effects.palette.clone());
        entry.rising_light_destination = Some(self.effects.rising_light_destination);
        entry.text = self.text.clone();
        entry.skits = Some(self.skits.clone());
        entry.data = Some(self.data.clone());
        entry.menu_data = self.data.rules.clone();
        entry.services = Some(self.services.clone());
        entry.attachments = self.attachments.clone();
        entry.menu_files = self.files.clone();
        entry.menu_scripts = Some(self.menu_scripts.clone());
        let mut field = FieldSession::enter_prepared(&self.program, &self.assets, entry)?;
        field.set_diagnostics(self.files.diagnostics().clone());
        self.audio.install_voice_clocks(&mut field.events.world);
        Ok(field)
    }
}

pub(crate) struct ScriptResources<'a, R> {
    namespace: &'a resonance_content::library::Library,
    text: Option<&'a GameText>,
    pub(crate) assets: Vec<symphonia_script::authored::AssetReference>,
    read: R,
    font: Option<&'a resonance_content::font::BitmapFont>,
    checked_substitutions: Vec<symphonia_script::authored::Type>,
}
impl<'a, R: FnMut(&str) -> Result<Arc<[u8]>>> ScriptResources<'a, R> {
    pub(crate) fn new(
        namespace: &'a resonance_content::library::Library,
        text: Option<&'a GameText>,
        read: R,
    ) -> Self {
        Self {
            namespace,
            text,
            read,
            font: None,
            checked_substitutions: Vec::new(),
            assets: Vec::new(),
        }
    }
}
impl<R: FnMut(&str) -> Result<Arc<[u8]>>> resonance_game::authored::Resources
    for ScriptResources<'_, R>
{
    fn asset(
        &mut self,
        kind: &str,
        path: &str,
    ) -> Result<symphonia_script::authored::AssetReference> {
        let reference = self.namespace.asset_reference(kind, path)?;
        if !self.assets.contains(&reference) {
            let entry = self
                .namespace
                .resource_entry(&reference.family, &reference.key)?;
            (self.read)(&entry)?;
            self.assets.push(reference.clone());
        }
        Ok(reference)
    }
    fn message(&mut self, text: &str) -> Result<()> {
        let font = if let Some(font) = self.font {
            font
        } else {
            let (_, font) =
                resonance_content::font::DialogueArt::select(self.namespace, &mut self.read)?;
            // The font grid uses logical coordinates even for a higher-resolution atlas.
            crate::texture::decode(
                &font.texture,
                &Default::default(),
                bevy::image::CompressedImageFormats::all(),
                (self.read)(&font.texture)?.to_vec(),
            )?;
            self.font = Some(font);
            font
        };
        font.validate_message(text, resonance_content::font::Spacing::Font)
    }
    fn substitution(&mut self, ty: symphonia_script::authored::Type) -> Result<()> {
        use symphonia_script::authored::{TextReferenceKind, Type};
        // The text and font are immutable throughout a capture. Validate every
        // possible label once per type, even when many scripts reference it.
        if self.checked_substitutions.contains(&ty) {
            return Ok(());
        }
        if ty == Type::I32 {
            self.message("0123456789-")?;
        } else {
            let text = self
                .text
                .context("message substitution requires game text")?;
            // ResourceLibrary::names resolves saved overrides at runtime.
            match ty {
                Type::TextReference {
                    kind: TextReferenceKind::Character,
                    ..
                } => {
                    for name in text.characters.values() {
                        self.message(name)?;
                    }
                }
                Type::TextReference {
                    kind: TextReferenceKind::Item,
                    ..
                } => {
                    for name in text.items.values() {
                        self.message(name)?;
                    }
                }
                _ => anyhow::bail!("unsupported message substitution type {ty:?}"),
            }
        }
        self.checked_substitutions.push(ty);
        Ok(())
    }
}
