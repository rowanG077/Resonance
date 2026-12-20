//! Prepared field packages are immutable and shared by transitions and reloads.
use super::super::loading::Cache;
use super::*;
use crate::prelude::*;
use resonance_content::{
    field::document::{Key as FieldKey, ModelKey},
    library::Snapshot,
    prepared::Files,
};
use resonance_game::menu::Resources;
mod preparation;
#[cfg(test)]
mod tests;

/// A worker receives the whole selection, including the script globals which
/// reference models and sounds. It cannot accidentally prepare a default party
/// and later enter with a different one.
pub(crate) struct FieldArrival {
    pub map: FieldKey,
    pub source: resonance_events::Operation,
    entry: FieldEntry,
    assets: Vec<symphonia_script::authored::AssetReference>,
}

enum Selection<'a> {
    Initial(&'a FieldKey),
    Saved(&'a mut FieldCheckpoint),
    Travel(&'a FieldArrival),
}

impl FieldArrival {
    fn new(
        previous: &resonance_game::Live,
        world: Option<&overworld::Scene>,
        incomplete: bool,
    ) -> Result<Self> {
        let request = previous
            .events
            .world
            .field_transition
            .as_ref()
            .context("field transition is missing")?;
        let mut entry = match world {
            Some(scene) => scene.session.field_entry()?,
            None => FieldEntry::from_transition(previous, request)?,
        };
        entry.allow_incomplete_scripts = incomplete;
        Ok(Self {
            map: request.map.clone(),
            source: request.operation.clone(),
            entry,
            assets: previous.events.persistent_assets()?,
        })
    }

    pub(super) fn stage(session: &Session) -> Result<Self> {
        Self::new(
            session,
            session.overworld(),
            session.allow_incomplete_scripts,
        )
    }

    pub(crate) fn prepare(
        self,
        library: &Library,
        cache: &mut Cache,
        diagnostics: Diagnostics,
        stop: crate::loading::Cancelled<'_>,
        publish: impl Fn(&Snapshot, &FieldAssets, &BTreeSet<ModelKey>) -> Result<()>,
    ) -> Result<(FieldPackage, FieldSession)> {
        let package = FieldPackage::load(
            library,
            Selection::Travel(&self),
            cache,
            stop,
            diagnostics,
            publish,
        )?;
        let field = package.visit(self.entry)?;
        Ok((package, field))
    }

    #[cfg(test)]
    pub(crate) fn follow(
        previous: &FieldSession,
        cache: &mut Cache,
    ) -> Result<(FieldPackage, FieldSession)> {
        let arrival = Self::new(&previous.live, None, previous.allow_incomplete_scripts)?;
        let library = previous
            .events
            .resources()
            .namespace()
            .map_err(anyhow::Error::msg)?;
        let (package, mut field) = arrival.prepare(
            library,
            cache,
            Diagnostics::new(true),
            &|| false,
            |_, _, _| Ok(()),
        )?;
        field.continue_ambient(previous);
        Ok((package, field))
    }
}

#[derive(Clone)]
pub(crate) struct FieldPackage {
    pub graphics: crate::field_view::CachedGraphics,
    pub game: resonance_game::field::Prepared,
    pub(crate) effects: Arc<resonance_content::effect::FieldEffects>,
    pub audio: Arc<super::super::field_audio::Assets>,
}
impl std::ops::Deref for FieldPackage {
    type Target = resonance_game::field::Prepared;
    fn deref(&self) -> &Self::Target {
        &self.game
    }
}
impl std::ops::DerefMut for FieldPackage {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.game
    }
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
        let menu = common.menu.recapture(files.clone())?;

        let library = &menu.session.namespace;
        let scripts = preparation::compile_scripts(
            &files.script_sources()?,
            definition,
            ScriptResources::new(library, |path| files.read(path)),
        )?;
        let scene: document::Scene = files.json(&definition.scene)?;
        let notices = files
            .document::<settings::Settings>(&self.assets.effects)?
            .resolve_save_point(scene.save_point, &self.assets.model_bindings)
            .with_context(|| format!("field {}", self.assets.key))?;
        self.game.change_language(
            session,
            program,
            menu,
            scripts.services,
            common.skits.clone(),
            notices,
        )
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
        Self::load(
            library,
            Selection::Initial(field),
            cache,
            cancelled,
            diagnostics,
            |_, _, _| Ok(()),
        )
    }

    /// `captured` receives the scene's graphics before CPU preparation ends.
    fn load(
        library: &Library,
        selection: Selection<'_>,
        cache: &mut Cache,
        cancelled: impl Fn() -> bool + Sync,
        diagnostics: Diagnostics,
        captured: impl Fn(&Snapshot, &FieldAssets, &BTreeSet<ModelKey>) -> Result<()>,
    ) -> Result<Self> {
        use resonance_content::{field::document, preparation, skit};
        let (common, mut snapshot) = cache
            .common
            .snapshot(library.prepare(diagnostics, &cancelled))?;
        // Adjacent fields can share media. Each preparation reads scripts afresh.
        if let Some(files) = cache.previous.upgrade().filter(|files| {
            files
                .library()
                .is_some_and(|library| snapshot.uses_library(library))
        }) {
            snapshot.reuse(files)?;
        }
        let (skits, menu) = match &common {
            Some(common) => (common.skits.clone(), common.menu.clone()),
            None => {
                snapshot.check()?;
                library.check_menu()?;
                preparation::ui(&mut snapshot)?;
                let skits = Arc::new(skit::document::capture(&mut snapshot)?);
                let menu = Resources::load(Files::capture_snapshot(&snapshot)?)?;
                library.validate_message_names(menu.files.diagnostics())?;
                (skits, menu)
            }
        };
        let saved_assets;
        let (field, party, state_assets): (_, _, &[_]) = match selection {
            Selection::Initial(field) => (field, None, &[]),
            Selection::Saved(checkpoint) => {
                // Both slot loads and fixture preparation must select dependencies
                // from the same recovered progress that enters the field.
                checkpoint.progress.recover(&menu.session)?;
                if checkpoint.starts_new_game_plus() {
                    let setup = &menu.session.initial.new_game_plus_field;
                    library
                        .catalogue::<document::Definition>()?
                        .resolve(setup)
                        .with_context(|| {
                            format!("New Game Plus setup field {setup} is unavailable")
                        })?;
                    checkpoint.field.clone_from(setup);
                }
                saved_assets = checkpoint.progress.assets()?.cloned().collect::<Vec<_>>();
                (
                    &checkpoint.field,
                    Some(&checkpoint.progress.party),
                    &saved_assets,
                )
            }
            Selection::Travel(arrival) => (
                &arrival.map,
                arrival.entry.persistent.party.as_ref(),
                &arrival.assets,
            ),
        };
        let definition = document::Definition::read(&mut snapshot, field)?;
        let has_party = party.is_some();
        let initial;
        let party = match party {
            Some(party) => party,
            None => {
                initial = Party::new(&menu.session, default())?;
                &initial
            }
        };
        let costumes = crate::field_view::party_costume_keys(party, library)?;
        let models = state_assets
            .iter()
            .filter(|asset| asset.family == "field_model")
            .map(|asset| library.resource_key(asset).cloned())
            .collect::<Result<BTreeSet<_>>>()?;
        let mut publish = |snapshot: &mut Snapshot, assets: &mut FieldAssets| {
            for model in costumes.union(&models) {
                document::script::capture_model(snapshot, assets, model)?;
            }
            // The default party supplies cold dependencies. A preview of
            // an empty party must not publish those costumes as active.
            if has_party {
                captured(snapshot, assets, &costumes)
            } else {
                captured(snapshot, assets, &BTreeSet::new())
            }
        };
        use crate::loading::joined;
        let graphics = common.as_ref().and_then(|common| common.field.as_ref());
        let audio_cache = &mut cache.audio;
        let capture = snapshot.concurrent();
        let mut scene_view = capture.view();
        let (mut assets, mut audio, program, scripts) = std::thread::scope(|scope| -> Result<_> {
            let scripts =
                scope.spawn(|| self::preparation::prepare_scripts(capture.view(), &definition));
            let audio =
                scope.spawn(|| audio_cache.capture_named(&definition.audio, &mut capture.view()));
            let screen = scope.spawn(|| {
                resonance_game::screen_resources::capture_program(
                    &mut capture.view(),
                    &definition.script,
                )
            });
            let scene = definition.capture_scene(&mut scene_view, field, graphics, &mut publish);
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
        (!cancelled()).require("field preparation cancelled")?;

        let self::preparation::Scripts {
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
        document::script::capture(&mut snapshot, &mut assets, scene_references)?;
        cache
            .audio
            .augment_named(&mut audio, references, &mut snapshot)?;
        let menu = menu.recapture(Files::from_snapshot(snapshot)?.into())?;
        cache.previous = Arc::downgrade(&menu.files);
        let effects = crate::field_effects::prepare(&assets, &menu.files)?;
        let mut game = resonance_game::field::Prepared::new(assets, menu, program)?;
        game.install(services, skits, &effects)?;
        (!cancelled()).require("field preparation cancelled")?;
        Ok(Self {
            graphics: Default::default(),
            game,
            effects,
            audio,
        })
    }

    pub(crate) fn new_game(
        library: &Library,
        preferences: Option<CustomizeSettings>,
        cache: &mut Cache,
        diagnostics: Diagnostics,
        cancelled: crate::loading::Cancelled<'_>,
        calendar_time: Option<i64>,
    ) -> Result<Session> {
        use resonance_content::session::{PARTY_RULES, PartyRules};
        let key = &library
            .document::<PartyRules>(PARTY_RULES)?
            .initial
            .start_field;
        Arc::new(Self::capture(library, key, cache, cancelled, diagnostics)?)
            .fresh(preferences, calendar_time)
    }

    pub(crate) fn fresh(
        self: Arc<Self>,
        preferences: Option<CustomizeSettings>,
        calendar_time: Option<i64>,
    ) -> Result<Session> {
        if let Some(settings) = &preferences {
            settings.validate()?;
        }
        let data = &self.menu().session;
        let start = &data.initial;
        (self.assets.key == start.start_field)
            .require("prepared field differs from session start")?;
        let mut persistent = initial_progress(data, preferences)?;
        persistent.calendar_time = calendar_time;
        let entry = FieldEntry {
            persistent,
            available_fields: self.resources().fields.clone(),
            position: start.start_position,
            heading: start.start_heading,
            idle_animation: start.start_idle.clone(),
            ..Default::default()
        };
        let mut session = self.arrive(entry)?;
        session.opening_sequence = true;
        Ok(session)
    }

    pub(crate) fn capture_saved(
        library: &Library,
        checkpoint: &mut FieldCheckpoint,
        cache: &mut Cache,
        diagnostics: Diagnostics,
        cancelled: crate::loading::Cancelled<'_>,
        calendar_time: Option<i64>,
    ) -> Result<Session> {
        let package = Self::load(
            library,
            Selection::Saved(checkpoint),
            cache,
            cancelled,
            diagnostics,
            |_, _, _| Ok(()),
        )?;
        Arc::new(package).resume_at(checkpoint, calendar_time)
    }

    #[cfg(test)]
    pub(crate) fn resume(self: Arc<Self>, saved: &FieldCheckpoint) -> Result<Session> {
        self.resume_at(saved, None)
    }

    fn resume_at(
        self: Arc<Self>,
        saved: &FieldCheckpoint,
        calendar_time: Option<i64>,
    ) -> Result<Session> {
        let (field, restored) =
            self.restore_at(saved, self.resources().fields.clone(), calendar_time)?;
        let mut session = Session::from_field(field, self);
        session.restored_checkpoint = restored.map(Arc::new);
        Ok(session)
    }

    pub fn restore(
        &self,
        checkpoint: &FieldCheckpoint,
        available_fields: resonance_content::field::document::Catalogue,
    ) -> Result<(FieldSession, Option<FieldCheckpoint>)> {
        self.restore_at(checkpoint, available_fields, None)
    }

    fn restore_at(
        &self,
        checkpoint: &FieldCheckpoint,
        available_fields: resonance_content::field::document::Catalogue,
        calendar_time: Option<i64>,
    ) -> Result<(FieldSession, Option<FieldCheckpoint>)> {
        let mut entry = checkpoint
            .clone()
            .entry(self, available_fields)
            .context(UnplayablePosition)?;
        entry.persistent.calendar_time = calendar_time;
        let kind = entry.kind;
        let mut field = self.enter(entry)?;
        let restored = if kind == resonance_game::field::EntryKind::Restore {
            checkpoint.settle(&mut field).context(UnplayablePosition)?;
            Some(field.checkpoint()?)
        } else {
            None
        };
        // Record the loaded state before an entry script takes control. New
        // Game Plus starts a new story and has no restored exploration frame.
        self.queue_entry(&mut field, kind);
        Ok((field, restored))
    }

    pub(crate) fn arrive(self: Arc<Self>, entry: FieldEntry) -> Result<Session> {
        Ok(Session::from_field(self.visit(entry)?, self))
    }
    pub(crate) fn visit(&self, entry: FieldEntry) -> Result<FieldSession> {
        let kind = entry.kind;
        let mut field = self.enter(entry)?;
        self.queue_entry(&mut field, kind);
        Ok(field)
    }

    pub fn enter(&self, entry: FieldEntry) -> Result<FieldSession> {
        let mut field = self.game.enter(entry)?;
        self.audio.install_voice_clocks(&mut field.events.world);
        Ok(field)
    }
}

pub(crate) struct ScriptResources<'a, R> {
    namespace: &'a Library,
    pub(crate) assets: Vec<symphonia_script::authored::AssetReference>,
    read: R,
    font: Option<&'a resonance_content::font::BitmapFont>,
    checked_substitutions: Vec<symphonia_script::authored::Type>,
}
impl<'a, R: FnMut(&str) -> Result<Arc<[u8]>>> ScriptResources<'a, R> {
    pub(crate) fn new(namespace: &'a Library, read: R) -> Self {
        Self {
            namespace,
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
        // The text and font are immutable throughout a capture. Validate every
        // possible label once per type, even when many scripts reference it.
        if self.checked_substitutions.contains(&ty) {
            return Ok(());
        }
        resonance_game::authored::check_substitution(self.namespace, ty, |text| {
            self.message(text)
        })?;
        self.checked_substitutions.push(ty);
        Ok(())
    }
}
