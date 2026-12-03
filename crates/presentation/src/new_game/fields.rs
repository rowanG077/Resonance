//! Prepared field packages are immutable and shared by transitions and reloads.
use super::super::loading::Cache;
use super::*;
use resonance_content::prepared::Files;
use std::collections::BTreeSet;
mod preparation;
#[cfg(test)]
mod tests;

#[derive(Clone)]
pub(crate) struct FieldPackage {
    pub graphics: crate::field_view::CachedGraphics,
    pub assets: FieldAssets,
    pub data: Arc<resonance_content::session::SessionData>,
    pub program: resonance_game::field::PreparedProgram,
    messages: Arc<[symphonia_script::message::Message]>,
    text: Arc<resonance_content::session::GameText>,
    pub skits: Arc<resonance_content::skit::SkitCatalog>,
    effects: resonance_content::effect::FieldEffects,
    pub audio: Arc<super::super::field_audio::Assets>,
    pub files: Arc<Files>,
    authored: Option<resonance_game::authored::FieldEvent>,
    pub(crate) services: Arc<resonance_game::authored::FieldServices>,
    attachments: resonance_game::field::attachments::Attachments,
    movies: BTreeSet<resonance_content::movie::Key>,
}

pub(crate) struct PreparedScripts {
    pub(crate) assets: Vec<symphonia_script::authored::AssetReference>,
    pub(crate) authored: Option<resonance_game::authored::FieldEvent>,
    pub(crate) services: Arc<resonance_game::authored::FieldServices>,
}
impl FieldPackage {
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
            &[],
            None,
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
        state_assets: &[symphonia_script::authored::AssetReference],
        party: Option<&resonance_events::party::Party>,
    ) -> Result<Self> {
        use resonance_content::{field::document, preparation, skit};
        let common = cache.common.get().cloned();
        let mut snapshot = cache.snapshot(library)?;
        // Adjacent fields share most inputs. The departing field still owns its
        // captured bytes while its successor is prepared; nothing else keeps them.
        // Edited files are therefore only guaranteed to be reread after a restart.
        if let Some(files) = cache.previous.upgrade().filter(|files| {
            files
                .library()
                .is_some_and(|library| snapshot.uses_library(library))
        }) {
            snapshot.reuse(files)?;
        }
        let definition = document::Definition::read(&mut snapshot, field)?;
        let (sources, skits) = match &common {
            Some(common) => (
                definition
                    .entry
                    .as_ref()
                    .map(|_| preparation::scripts(&mut snapshot, &cancelled))
                    .transpose()?,
                common.skits.clone(),
            ),
            None => {
                let sources = preparation::gameplay(&mut snapshot, &diagnostics, &cancelled)?;
                preparation::ui(&mut snapshot, &diagnostics, &cancelled)?;
                (
                    Some(sources),
                    Arc::new(skit::document::capture_metadata(&mut snapshot, &cancelled)?),
                )
            }
        };
        let PreparedScripts {
            authored,
            services,
            assets: script_assets,
        } = Self::prepare_from_sources(
            definition.entry.as_ref(),
            library,
            sources.as_ref(),
            cache,
            common.as_deref(),
            |path| {
                ensure!(!cancelled(), "field script preparation cancelled");
                snapshot.read(path, preparation::ASSET_LIMIT)
            },
        )?;
        let (data, text) = match &common {
            Some(common) => (common.data.clone(), common.text.clone()),
            None => {
                let files = Files::capture_snapshot(&snapshot, &cancelled, diagnostics.clone())?;
                let data = Arc::new(resonance_content::session::SessionData::load(&files)?);
                let text = Arc::new(data.game_text(files.diagnostics())?);
                (data, text)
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
            .chain(&script_assets)
            .filter(|asset| asset.family == "field_model")
        {
            models.insert(document::ModelKey::new(asset.key.clone())?);
        }
        let mut publish = |snapshot: &mut resonance_content::library::Snapshot,
                           assets: &mut FieldAssets| {
            for model in &models {
                let handle =
                    u32::try_from(library.catalogue::<document::Model>()?.resolve(model)?)?;
                if !assets.actors.iter().any(|actor| actor.resource == handle) {
                    let actors = document::Actors::capture_resource(
                        snapshot,
                        assets,
                        &document::ResourceSelection::Model {
                            model: model.clone(),
                            binding: None,
                        },
                        &cancelled,
                    )?;
                    assets.actors.extend(actors);
                }
            }
            captured(snapshot, assets)
        };
        let self::preparation::Captured {
            mut snapshot,
            definition,
            assets,
            mut audio,
            program,
        } = self::preparation::capture(
            snapshot,
            field,
            definition,
            common.as_ref().and_then(|common| common.field.as_ref()),
            &mut cache.audio,
            &diagnostics,
            &cancelled,
            &mut publish,
        )?;

        cache.audio.augment_named(
            &mut audio,
            script_assets
                .iter()
                .chain(state_assets.iter().filter(|asset| asset.family == "sound")),
            &mut snapshot,
            &cancelled,
        )?;
        let mut movies = definition.movies.clone();
        for asset in &script_assets {
            if asset.family == "movie" {
                movies.insert(resonance_content::movie::Key::new(asset.key.clone())?);
            }
        }
        let files = Arc::new(Files::from_snapshot(snapshot, &cancelled, diagnostics)?);
        cache.previous = Arc::downgrade(&files);

        let effects = files
            .document::<resonance_content::field::settings::Settings>(&assets.effects)?
            .effects
            .clone();
        let attachments =
            resonance_game::field::attachments::prepare(&assets, |path| files.read(path))?;

        ensure!(!cancelled(), "field preparation cancelled");
        Ok(Self {
            graphics: Default::default(),
            text,
            program,
            messages: files
                .json_or_default::<Vec<_>>(assets.messages.as_deref())?
                .into(),
            assets,
            data,
            skits,
            effects,
            audio,
            files,
            authored,
            services,
            attachments,
            movies,
        })
    }

    pub(crate) fn prepare_from_sources(
        entry: Option<&resonance_content::field::document::EntryTask>,
        namespace: &resonance_content::library::Library,
        sources: Option<&std::collections::BTreeMap<String, String>>,
        cache: &mut Cache,
        common: Option<&crate::loading::startup::Common>,
        read: impl FnMut(&str) -> Result<Arc<[u8]>>,
    ) -> Result<PreparedScripts> {
        let mut resources = ScriptResources::new(namespace, read);
        let services = match common {
            Some(common) => common.services.clone(),
            None => Arc::new(resonance_game::authored::FieldServices::prepare(
                &mut cache.service_scripts,
                sources.context("field service sources were not captured")?,
                &mut resources,
            )?),
        };
        let authored = entry
            .map(|entry| {
                resonance_game::authored::FieldEvent::prepare(
                    &mut cache.service_scripts,
                    entry,
                    sources.context("field entry sources were not captured")?,
                    &mut resources,
                )
            })
            .transpose()?;
        let mut assets = common.map_or_else(Vec::new, |common| common.script_assets.clone());
        for asset in resources.assets {
            if !assets.contains(&asset) {
                assets.push(asset);
            }
        }
        Ok(PreparedScripts {
            assets,
            authored,
            services,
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
            .entry(&self.assets, self.data.clone(), available_fields)?;
        let kind = entry.kind;
        let mut field = self.enter(entry)?;
        let restored = if kind == resonance_game::field::EntryKind::Restore {
            initialize_checkpoint(&mut field, checkpoint, &self.data)?;
            Some(field.checkpoint()?)
        } else {
            None
        };
        // Record the loaded state before an entry script takes control. New
        // Game Plus starts a new story and has no restored exploration frame.
        self.queue_entry(&mut field, kind);
        Ok((field, restored))
    }

    pub fn transition(&self, previous: &FieldSession) -> Result<FieldSession> {
        let request = previous
            .events
            .world
            .field_transition
            .as_ref()
            .context("field transition is missing")?;
        ensure!(
            self.assets.key == request.map,
            "prepared field differs from the requested destination"
        );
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
        entry.available_movies = self.movies.clone();
        entry.menu_files = self.files.clone();
        let mut field = FieldSession::enter_prepared(
            &self.program,
            self.messages.to_vec(),
            &self.assets,
            entry,
        )?;
        field.set_diagnostics(self.files.diagnostics().clone());
        field.events.world.voice_durations = self.audio.voice_durations();
        field.events.world.voice_key_durations = self.audio.voice_key_durations();
        Ok(field)
    }
}

pub(crate) struct ScriptResources<R> {
    namespace: resonance_content::library::Library,
    pub(super) assets: Vec<symphonia_script::authored::AssetReference>,
    read: R,
    font: Option<resonance_content::font::BitmapFont>,
}
impl<R: FnMut(&str) -> Result<Arc<[u8]>>> ScriptResources<R> {
    pub(crate) fn new(namespace: &resonance_content::library::Library, read: R) -> Self {
        Self {
            namespace: namespace.clone(),
            read,
            font: None,
            assets: Vec::new(),
        }
    }
}
impl<R: FnMut(&str) -> Result<Arc<[u8]>>> resonance_game::authored::Resources
    for ScriptResources<R>
{
    fn asset(&mut self, reference: &resonance_game::authored::AssetReference) -> Result<()> {
        let reference = self
            .namespace
            .asset_reference(&reference.kind, &reference.path)?;
        let path = self
            .namespace
            .resource_entry(&reference.family, &reference.key)?;
        (self.read)(&path)?;
        if !self.assets.contains(&reference) {
            self.assets.push(reference);
        }
        Ok(())
    }
    fn message(&mut self, text: &str) -> Result<()> {
        if self.font.is_none() {
            let (_, font) =
                resonance_content::font::DialogueArt::select(&self.namespace, &mut self.read)?;
            let image = crate::texture::decode(
                &font.texture,
                &Default::default(),
                bevy::image::CompressedImageFormats::all(),
                (self.read)(&font.texture)?.to_vec(),
            )?;
            ensure!(
                image.width() == font.width && image.height() == font.height,
                "message font texture dimensions differ"
            );
            self.font = Some(font.clone());
        }
        let font = self.font.as_ref().unwrap();
        for character in text.chars().filter(|character| *character != '\n') {
            ensure!(
                font.glyphs.contains_key(&character),
                "authored message requires an uncooked glyph {character:?}"
            );
        }
        Ok(())
    }
    fn substitution(&mut self, ty: symphonia_script::authored::Type) -> Result<()> {
        use symphonia_script::authored::{TextReferenceKind, Type};
        if ty == Type::I32 {
            return self.message("0123456789-");
        }
        match ty {
            Type::TextReference {
                kind: TextReferenceKind::Character,
                ..
            } => {
                let names: Vec<_> = self
                    .namespace
                    .catalogue::<resonance_content::characters::Entry>()?
                    .values()
                    .map(|c| c.name.clone())
                    .collect();
                for name in names {
                    self.message(&name)?;
                }
                // Saved names accept printable ASCII. Validate the whole rename
                // alphabet, since an active menu may change a name later.
                self.message(&(' '..='~').collect::<String>())?;
            }
            Type::TextReference {
                kind: TextReferenceKind::Item,
                ..
            } => {
                let names = self
                    .namespace
                    .catalogue::<resonance_content::items::Entry>()?
                    .values()
                    .map(|item| serde_json::from_value::<String>(item.text["name"].clone()))
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                for name in names {
                    self.message(&name)?;
                }
            }
            _ => anyhow::bail!("unsupported message substitution type {ty:?}"),
        }
        Ok(())
    }
}
