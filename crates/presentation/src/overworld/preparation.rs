use super::*;
use resonance_content::{
    diagnostics::Diagnostics,
    library::{Library, Snapshot},
    overworld::document,
    preparation,
    prepared::Files,
    skit,
};
#[cfg(test)]
use std::path::Path;
use symphonia_script::authored::AssetReference;

fn capture_scripts(
    snapshot: &mut Snapshot,
    package: &resonance_content::overworld::Package,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<(game::scripts::Programs, Vec<AssetReference>)> {
    let scenario = resonance_game::screen_resources::capture_program(
        snapshot,
        &package.script,
        diagnostics,
        cancelled,
    )?;
    let programs = game::scripts::Programs::prepare(
        scenario,
        &package.landmarks,
        &preparation::scripts(snapshot, cancelled)?,
    )?;
    let text = if programs.iter().any(|program| {
        program
            .authored()
            .is_some_and(|module| !module.templates.is_empty())
    }) {
        Some(resonance_content::session::GameText::load(
            &Files::capture_snapshot(snapshot, cancelled, diagnostics.clone())?,
        )?)
    } else {
        None
    };
    let library = snapshot.library().clone();
    let mut resources = crate::new_game::ScriptResources::new(&library, text.as_ref(), |path| {
        snapshot.read(path, preparation::ASSET_LIMIT)
    });
    for program in programs.iter() {
        resonance_game::authored::prepare_resources(program, &mut resources)?;
    }
    Ok((programs, resources.assets))
}

impl Package {
    /// Entry rules can select models absent from the static world, including
    /// during cinematics. A new capture needs the complete selection.
    pub(crate) fn entry_model_request(
        prepared: &game::Prepared,
        session: &game::Session,
        assets: &[AssetReference],
    ) -> Result<Option<std::collections::BTreeSet<ModelKey>>> {
        let library = prepared
            .files
            .library()
            .context("world namespace missing")?;
        let party = session
            .events
            .world
            .party
            .as_ref()
            .context("world party missing")?;
        let mut models = Self::required_models(library, party, assets)?;
        for (_, appearance) in session.locations.visible(session.travel.state().world) {
            if let Marker::Model(key) = appearance.marker {
                models.insert(key);
            }
        }
        let missing = models
            .iter()
            .any(|key| !prepared.definition.visuals.models.contains_key(key));
        Ok(missing.then_some(models))
    }

    /// Visible party choices and actual retained model values select one world media closure.
    pub(crate) fn required_models(
        library: &Library,
        party: &resonance_events::party::Party,
        assets: &[AssetReference],
    ) -> Result<std::collections::BTreeSet<document::ModelKey>> {
        Self::model_closure(library, Scene::character_models(library, party)?, assets)
    }

    pub(super) fn model_closure(
        library: &Library,
        selected: BTreeMap<Model, ModelKey>,
        assets: &[AssetReference],
    ) -> Result<std::collections::BTreeSet<ModelKey>> {
        let mut keys = assets
            .iter()
            .filter(|asset| asset.family == "world_model")
            .map(|asset| document::ModelKey::new(asset.key.clone()))
            .collect::<Result<Vec<_>>>()?;
        keys.extend(selected.into_values());
        document::model_closure(library, &keys)
    }

    #[cfg(test)]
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
        state_assets: &[AssetReference],
        models: &std::collections::BTreeSet<document::ModelKey>,
        cancelled: impl Fn() -> bool,
        diagnostics: Diagnostics,
    ) -> Result<Self> {
        Self::from_snapshot(
            cache.snapshot(library)?,
            cache,
            cinematic,
            state_assets,
            models,
            cancelled,
            diagnostics,
        )
    }

    pub(crate) fn from_snapshot(
        mut snapshot: Snapshot,
        cache: &mut crate::loading::Cache,
        cinematic: Option<&document::cinematics::Key>,
        state_assets: &[AssetReference],
        models: &std::collections::BTreeSet<document::ModelKey>,
        cancelled: impl Fn() -> bool,
        diagnostics: Diagnostics,
    ) -> Result<Self> {
        if cinematic.is_none()
            && let Some(common) = cache.common.get()
            && let Some(world) = &common.world
            && models
                .iter()
                .all(|key| world.world.definition.visuals.models.contains_key(key))
        {
            anyhow::ensure!(!cancelled(), "world preparation cancelled");
            let (programs, references) = capture_scripts(
                &mut snapshot,
                &world.world.definition,
                &diagnostics,
                &cancelled,
            )?;
            let mut audio = world.audio.clone();
            cache.audio.augment_named(
                &mut audio,
                references.iter().chain(state_assets),
                &mut snapshot,
                &cancelled,
            )?;
            let files = Arc::new(Files::from_snapshot(snapshot, &cancelled, diagnostics)?);
            let menu_scripts =
                crate::loading::startup::Common::menu_scripts(Some(&common), &files)?;
            let world = game::Prepared::with_scripts(
                world.world.definition.clone(),
                files,
                world.world.resources.clone(),
                programs,
                menu_scripts,
            )?;
            return Ok(Self {
                world: Arc::new(world),
                audio,
            });
        }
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
                    let reference = AssetReference {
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
            let library = snapshot.library().clone();
            let mut resources = crate::new_game::ScriptResources::new(&library, None, |path| {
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
        cache
            .audio
            .augment_named(&mut inputs.audio, state_assets, &mut snapshot, &cancelled)?;
        document::capture_models(
            &mut snapshot,
            &mut inputs.package.visuals.models,
            models,
            &cancelled,
        )?;
        let files = Arc::new(Files::from_snapshot(snapshot, &cancelled, diagnostics)?);
        let menu_scripts =
            crate::loading::startup::Common::menu_scripts(cache.common.get().as_deref(), &files)?;
        inputs.prepare(files, skits, menu_scripts, &cancelled)
    }
}

/// World-only inputs can load alongside common gameplay, UI and skit inputs.
/// Assembly consumes their completed snapshot, without capturing common data again.
pub(crate) struct Inputs {
    package: resonance_content::overworld::Package,
    audio: Arc<crate::field_audio::Assets>,
    programs: game::scripts::Programs,
}

impl Inputs {
    pub(crate) fn capture(
        snapshot: &mut resonance_content::library::Snapshot,
        audio: &mut crate::field_audio::Cache,
        cancelled: &impl Fn() -> bool,
        diagnostics: &Diagnostics,
    ) -> Result<Self> {
        let (definition, package) = document::capture(snapshot, cancelled)?;
        let (programs, references) = capture_scripts(snapshot, &package, diagnostics, cancelled)?;
        let choices = definition.audio.resolve(snapshot)?;
        let environment = definition.audio.environment(snapshot)?;
        let mut assets = audio.capture_resolved(
            &environment,
            choices,
            snapshot,
            diagnostics.clone(),
            cancelled,
        )?;
        audio.augment_named(&mut assets, &references, snapshot, cancelled)?;
        anyhow::ensure!(!cancelled(), "world preparation cancelled");
        Ok(Self {
            package,
            audio: assets,
            programs,
        })
    }

    pub(crate) fn prepare(
        self,
        files: Arc<Files>,
        skits: Arc<skit::SkitCatalog>,
        menu_scripts: Arc<resonance_game::menu::script::Catalog>,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Package> {
        anyhow::ensure!(!cancelled(), "world preparation cancelled");
        let fields = files.catalogue()?.clone();
        let world = Arc::new(game::Prepared::from_prepared(
            self.package,
            files,
            skits,
            fields,
            self.programs,
            menu_scripts,
        )?);
        anyhow::ensure!(!cancelled(), "world preparation cancelled");
        Ok(Package {
            world,
            audio: self.audio,
        })
    }
}
