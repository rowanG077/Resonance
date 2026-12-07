//! Prepared field packages are immutable and shared by transitions and reloads.
use super::super::loading::Cache;
use super::*;
use resonance_content::session::GameText;
use resonance_content::{
    field::document::{Key as FieldKey, ModelKey},
    library::Snapshot,
    prepared::Files,
};
use resonance_game::menu::Resources;
use std::collections::BTreeSet;
mod preparation;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub(crate) struct FieldState<'a> {
    pub assets: &'a [symphonia_script::authored::AssetReference],
    pub party: Option<&'a Party>,
}

#[derive(Clone)]
pub(crate) struct FieldPackage {
    pub graphics: crate::field_view::CachedGraphics,
    pub assets: FieldAssets,
    pub menu: Arc<Resources>,
    pub program: resonance_game::field::PreparedProgram,
    pub(crate) effects: Arc<resonance_content::effect::FieldEffects>,
    pub audio: Arc<super::super::field_audio::Assets>,
    authored: Option<resonance_game::authored::FieldEvent>,
    pub(crate) services: Arc<resonance_game::authored::FieldServices>,
    pub(crate) resources: Arc<resonance_events::ResourceLibrary>,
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
        let menu = Resources::prepared(files, common.data.clone(), Some(menu_scripts));
        self.resources = session.change_language(
            &program,
            scripts.services.clone(),
            menu.clone(),
            common.text.clone(),
            common.skits.clone(),
            notices.clone(),
        )?;

        self.assets.save_point = notices;
        self.program = program;
        self.authored = scripts.authored;
        self.services = scripts.services;
        self.menu = menu;
        Ok(())
    }

    pub fn prepare(root: &Path, field: &FieldKey, cache: &mut Cache) -> Result<Self> {
        let diagnostics = Diagnostics::new(true);
        let library = Library::open(root, &[])?;
        Self::capture(&library, field, cache, || false, diagnostics)
            .with_context(|| format!("prepare field {field}"))
    }

    /// Follow the effective named documents once. Compilation may discover
    /// additional declared resources; all are captured before installing Files.
    pub fn capture(
        library: &Library,
        field: &FieldKey,
        cache: &mut Cache,
        cancelled: impl Fn() -> bool + Sync,
        diagnostics: Diagnostics,
    ) -> Result<Self> {
        Self::capture_publishing(
            library,
            field,
            cache,
            cancelled,
            diagnostics,
            |_, _, _| Ok(()),
            FieldState::default(),
        )
    }

    /// `captured` receives the scene's graphics before CPU preparation ends.
    pub(crate) fn capture_publishing(
        library: &Library,
        field: &FieldKey,
        cache: &mut Cache,
        cancelled: impl Fn() -> bool + Sync,
        diagnostics: Diagnostics,
        captured: impl Fn(&Snapshot, &FieldAssets, &BTreeSet<ModelKey>) -> Result<()>,
        FieldState {
            assets: state_assets,
            party,
        }: FieldState<'_>,
    ) -> Result<Self> {
        use resonance_content::{field::document, preparation, skit};
        let (common, mut snapshot) = cache.common.snapshot(library)?;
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
                let skits = Arc::new(skit::document::capture(&mut snapshot, &cancelled)?);
                let files = Files::capture_snapshot(&snapshot, &cancelled, diagnostics.clone())?;
                let data = Arc::new(SessionData::load(&files)?);
                let text = Arc::new(data.game_text(files.diagnostics())?);
                (skits, data, text)
            }
        };
        let initial;
        let party = match party {
            Some(party) => party,
            None => {
                initial = Party::new(&data, default())?;
                &initial
            }
        };
        let costumes = crate::field_view::party_costume_keys(party, library)?;
        let models = state_assets
            .iter()
            .filter(|asset| asset.family == "field_model")
            .map(|asset| ModelKey::new(asset.key.clone()))
            .collect::<Result<BTreeSet<_>>>()?;
        let mut publish = |snapshot: &mut Snapshot, assets: &mut FieldAssets| {
            for model in costumes.union(&models) {
                document::script::capture_model(snapshot, assets, model, &cancelled)?;
            }
            captured(snapshot, assets, &costumes)
        };
        use crate::loading::joined;
        let graphics = common.as_ref().and_then(|common| common.field.as_ref());
        let audio_cache = &mut cache.audio;
        let capture = snapshot.concurrent();
        let mut scene_view = capture.view();
        let (mut assets, mut audio, program, scripts) = std::thread::scope(|scope| -> Result<_> {
            let scripts = scope.spawn(|| {
                self::preparation::prepare_scripts(capture.view(), &definition, &text, &cancelled)
            });
            let audio = scope.spawn(|| {
                audio_cache.capture_named(
                    &definition.audio,
                    &mut capture.view(),
                    diagnostics.clone(),
                    &cancelled,
                )
            });
            let screen = scope.spawn(|| {
                resonance_game::screen_resources::capture_program(
                    &mut capture.view(),
                    &definition.script,
                    &diagnostics,
                    &cancelled,
                )
            });
            let scene = definition.capture_scene(
                &mut scene_view,
                field,
                &cancelled,
                graphics,
                &mut publish,
            );
            // Publish graphics and prepare motion without waiting for either compiler.
            // Join every worker even if another branch failed.
            let scripts = joined(scripts, "field script");
            let screen = joined(screen, "field screen");
            let audio = joined(audio, "field audio");
            let scene = scene?;
            let program = screen?;
            let mut scripts = scripts?;
            for asset in program.assets() {
                scripts.assets.push(
                    scene_view
                        .library()
                        .asset_reference(&asset.kind, &asset.path)?,
                );
            }
            let program = resonance_game::field::PreparedProgram::for_field(program, &definition)?;
            Ok((scene, audio?, program, scripts))
        })?;
        drop(scene_view);
        let mut snapshot = capture.finish()?;
        ensure!(!cancelled(), "field preparation cancelled");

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

        let effects = crate::field_effects::prepare(&assets, &files)?;
        let mut scene = resonance_game::field::prepare_resource(&assets, &files)?;
        scene.rising_light_destination = Some(effects.rising_light_destination);
        let menu = Resources::prepared(files, data, Some(menu_scripts));
        let resources = resonance_game::field::bind_scene(scene, &menu, &services, text, skits)?;

        ensure!(!cancelled(), "field preparation cancelled");
        Ok(Self {
            graphics: Default::default(),
            program,
            assets,
            menu,
            effects,
            audio,
            authored,
            services,
            resources,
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
            .entry(&self.assets, &self.menu.session, available_fields)
            .context(UnplayablePosition)?;
        let kind = entry.kind;
        let mut field = self.enter(entry)?;
        let restored = if kind == resonance_game::field::EntryKind::Restore {
            initialize_checkpoint(&mut field, checkpoint, &self.menu.session)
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
        let mut field = self.enter(FieldEntry {
            allow_incomplete_scripts: previous.allow_incomplete_scripts,
            available_fields: previous.events.resources().fields.clone(),
            ..FieldEntry::from_transition(previous, request)?
        })?;
        field.continue_ambient(previous);
        self.queue_entry(&mut field, resonance_game::field::EntryKind::Arrival);
        Ok(field)
    }

    pub fn enter(&self, mut entry: FieldEntry) -> Result<FieldSession> {
        entry.effect_palette = resonance_events::effect::Palette(self.effects.palette.clone());
        entry.services = Some(self.services.clone());
        entry.prepared = Some(self.resources.clone());
        let mut field =
            FieldSession::enter_prepared(&self.program, &self.assets, self.menu.clone(), entry)?;
        field.set_diagnostics(self.menu.files.diagnostics().clone());
        self.audio.install_voice_clocks(&mut field.events.world);
        Ok(field)
    }
}

pub(crate) struct ScriptResources<'a, R> {
    namespace: &'a Library,
    text: Option<&'a GameText>,
    pub(crate) assets: Vec<symphonia_script::authored::AssetReference>,
    read: R,
    font: Option<&'a resonance_content::font::BitmapFont>,
    checked_substitutions: Vec<symphonia_script::authored::Type>,
}
impl<'a, R: FnMut(&str) -> Result<Arc<[u8]>>> ScriptResources<'a, R> {
    pub(crate) fn new(namespace: &'a Library, text: Option<&'a GameText>, read: R) -> Self {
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
            use TextReferenceKind::{Character, Item};
            match ty {
                Type::TextReference {
                    kind: Character, ..
                } => text
                    .characters
                    .values()
                    .try_for_each(|name| self.message(name))?,
                Type::TextReference { kind: Item, .. } => text
                    .items
                    .values()
                    .try_for_each(|name| self.message(name))?,
                _ => anyhow::bail!("unsupported message substitution type {ty:?}"),
            }
        }
        self.checked_substitutions.push(ty);
        Ok(())
    }
}
