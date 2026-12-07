use super::*;
use resonance_content::{
    diagnostics::Diagnostics, library::Library, overworld::document, preparation, prepared::Files,
    skit,
};
use std::path::Path;

impl Package {
    /// Visible party choices and actual retained model values select one world media closure.
    pub(crate) fn required_models(
        library: &Library,
        party: &resonance_events::party::Party,
        assets: &[symphonia_script::authored::AssetReference],
    ) -> Result<std::collections::BTreeSet<document::ModelKey>> {
        Self::model_closure(library, Scene::character_models(library, party)?, assets)
    }

    pub(super) fn model_closure(
        library: &Library,
        selected: BTreeMap<Model, ModelKey>,
        assets: &[symphonia_script::authored::AssetReference],
    ) -> Result<std::collections::BTreeSet<ModelKey>> {
        let mut keys = assets
            .iter()
            .filter(|asset| asset.family == "world_model")
            .map(|asset| document::ModelKey::new(asset.key.clone()))
            .collect::<Result<Vec<_>>>()?;
        keys.extend(selected.into_values());
        document::model_closure(library, &keys)
    }

    pub(crate) fn prepare(
        root: &Path,
        cache: &mut crate::loading::Cache,
        cancelled: impl Fn() -> bool,
        diagnostics: Diagnostics,
    ) -> Result<Self> {
        let library = Library::open(root, &[])?;
        Self::capture(&library, cache, cancelled, diagnostics).context("prepare named world")
    }

    pub(crate) fn capture(
        library: &Library,
        cache: &mut crate::loading::Cache,
        cancelled: impl Fn() -> bool,
        diagnostics: Diagnostics,
    ) -> Result<Self> {
        Self::capture_for(
            library,
            cache,
            None,
            &[],
            &Default::default(),
            cancelled,
            diagnostics,
        )
    }
    pub(crate) fn capture_for(
        library: &Library,
        cache: &mut crate::loading::Cache,
        cinematic: Option<&document::cinematics::Key>,
        state_assets: &[symphonia_script::authored::AssetReference],
        models: &std::collections::BTreeSet<document::ModelKey>,
        cancelled: impl Fn() -> bool,
        diagnostics: Diagnostics,
    ) -> Result<Self> {
        if cinematic.is_none()
            && let Some(world) = cache.common.get().and_then(|common| common.world.as_ref())
            && models
                .iter()
                .all(|key| world.world.definition.visuals.models.contains_key(key))
        {
            anyhow::ensure!(!cancelled(), "world preparation cancelled");
            let mut world = world.clone();
            cache.audio.augment_named(
                &mut world.audio,
                state_assets.iter().filter(|asset| asset.family == "sound"),
                &mut library.snapshot(),
                &cancelled,
            )?;
            return Ok(world);
        }
        let mut snapshot = cache.snapshot(library)?;
        let mut inputs =
            Inputs::capture(&mut snapshot, &mut cache.audio, &cancelled, &diagnostics)?;
        if let Some(key) = cinematic {
            inputs.package.visuals.cinematics =
                document::cinematics::capture(&mut snapshot, key, &cancelled)?;
            let mut references = Vec::new();
            for scene in inputs.package.visuals.cinematics.values() {
                for key in scene
                    .presentation
                    .actions()
                    .filter_map(|a| a.sound())
                    .chain(scene.dialogue.iter().map(|line| &line.voice))
                {
                    let reference = symphonia_script::authored::AssetReference {
                        family: "sound".into(),
                        key: key.as_str().into(),
                    };
                    if !references.contains(&reference) {
                        references.push(reference);
                    }
                }
            }
            cache
                .audio
                .augment_named(&mut inputs.audio, &references, &mut snapshot, &cancelled)?;
            let mut resources = crate::new_game::ScriptResources::new(library, |path| {
                snapshot.read(path, preparation::ASSET_LIMIT)
            });
            for line in inputs
                .package
                .visuals
                .cinematics
                .values()
                .flat_map(|scene| &scene.dialogue)
            {
                resonance_game::authored::Resources::message(&mut resources, &line.text)?;
            }
        }
        preparation::gameplay(&mut snapshot, &diagnostics, &cancelled)?;
        preparation::ui(&mut snapshot, &diagnostics, &cancelled)?;
        let skits = Arc::new(skit::document::capture_metadata(&mut snapshot, &cancelled)?);
        cache.audio.augment_named(
            &mut inputs.audio,
            state_assets.iter().filter(|asset| asset.family == "sound"),
            &mut snapshot,
            &cancelled,
        )?;
        document::capture_models(
            &mut snapshot,
            &mut inputs.package.visuals.models,
            models,
            &cancelled,
        )?;
        let files = Arc::new(Files::from_snapshot(snapshot, &cancelled, diagnostics)?);
        inputs.prepare(files, skits, &cancelled)
    }
}

/// World-only inputs can load alongside common gameplay, UI and skit inputs.
/// Assembly consumes their completed snapshot, without capturing common data again.
pub(crate) struct Inputs {
    package: resonance_content::overworld::Package,
    audio: Arc<crate::field_audio::Assets>,
    programs: resonance_game::screen_resources::Programs,
}

impl Inputs {
    pub(crate) fn capture(
        snapshot: &mut resonance_content::library::Snapshot,
        audio: &mut crate::field_audio::Cache,
        cancelled: &impl Fn() -> bool,
        diagnostics: &Diagnostics,
    ) -> Result<Self> {
        let (definition, package) = document::capture(snapshot, cancelled)?;
        let programs = resonance_game::screen_resources::capture(
            snapshot,
            std::iter::once(package.script.as_str()),
            diagnostics,
            cancelled,
        )?;
        let choices = definition.audio.resolve(snapshot)?;
        let environment = definition.audio.environment(snapshot)?;
        let audio = audio.capture_resolved(
            &environment,
            choices,
            snapshot,
            diagnostics.clone(),
            cancelled,
        )?;
        anyhow::ensure!(!cancelled(), "world preparation cancelled");
        Ok(Self {
            package,
            audio,
            programs,
        })
    }

    pub(crate) fn prepare(
        self,
        files: Arc<Files>,
        skits: Arc<skit::SkitCatalog>,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Package> {
        anyhow::ensure!(!cancelled(), "world preparation cancelled");
        let programs = self.programs;
        let fields = files.catalogue()?.clone();
        let world = Arc::new(game::Prepared::from_prepared(
            self.package,
            files,
            skits,
            fields,
            &programs,
        )?);
        anyhow::ensure!(!cancelled(), "world preparation cancelled");
        Ok(Package {
            world,
            audio: self.audio,
        })
    }
}
