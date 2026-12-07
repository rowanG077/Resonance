use super::*;
use crate::loading::{Cache, Resident, WorldPending};
use resonance_content::{
    diagnostics::Diagnostics,
    library::{Library, Snapshot},
    overworld::document,
    preparation,
    prepared::Files,
    skit,
};
use resonance_events::{EventRuntime, party::Party};
use std::collections::BTreeSet;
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

/// One dependency set travels from the simulation to the worker. Save restoration,
/// transitions and language changes all include retained script references.
#[derive(Default)]
pub(crate) struct Selection {
    pub cinematic: Option<document::cinematics::Key>,
    pub assets: Vec<AssetReference>,
    models: BTreeSet<ModelKey>,
}

impl Selection {
    pub fn party(library: &Library, party: &Party, assets: Vec<AssetReference>) -> Result<Self> {
        Self::new(library, Scene::character_models(library, party)?, assets)
    }

    fn new(
        library: &Library,
        selected: BTreeMap<Model, ModelKey>,
        assets: Vec<AssetReference>,
    ) -> Result<Self> {
        let mut keys = assets
            .iter()
            .filter(|asset| asset.family == "world_model")
            .map(|asset| ModelKey::new(asset.key.clone()))
            .collect::<Result<Vec<_>>>()?;
        keys.extend(selected.into_values());
        Ok(Self {
            models: document::model_closure(library, &keys)?,
            cinematic: None,
            assets,
        })
    }

    pub fn active(scene: &Scene, extra: impl IntoIterator<Item = AssetReference>) -> Result<Self> {
        let library = scene.package.resource_library()?;
        let mut assets = scene.session.events.persistent_assets()?;
        assets.extend(extra);
        Self::new(library, scene.desired_models()?, assets)
    }

    pub fn transition(library: &Library, events: &EventRuntime) -> Result<Self> {
        let party = events
            .world
            .party
            .as_ref()
            .context("world transition party missing")?;
        let mut request = Self::party(library, party, events.persistent_assets()?)?;
        if let Some(resonance_events::WorldTarget::Cinematic { key, .. }) = events
            .world
            .world_transition
            .as_ref()
            .map(|request| &request.target)
        {
            request.cinematic = Some(key.clone());
        }
        Ok(request)
    }

    /// Entry rules may select new visible markers, including during cinematics.
    pub fn entry(prepared: &game::Prepared, session: &game::Session) -> Result<Option<Self>> {
        let library = prepared.namespace()?;
        let party = session
            .events
            .world
            .party
            .as_ref()
            .context("world party missing")?;
        let mut request = Self::party(library, party, session.events.persistent_assets()?)?;
        request.cinematic = session
            .cinematic
            .as_ref()
            .map(|playback| playback.key.clone());
        for (_, appearance) in session.locations.visible(session.travel.state().world) {
            if let Marker::Model(key) = appearance.marker {
                request.models.insert(key);
            }
        }
        Ok((!request.ready(prepared)).then_some(request))
    }

    pub fn ready(&self, prepared: &game::Prepared) -> bool {
        self.models
            .iter()
            .all(|key| prepared.definition.visuals.models.contains_key(key))
    }

    pub fn pending(self, library: &Library, resident: &Resident) -> Result<WorldPending> {
        let library = library.clone();
        WorldPending::cached("overworld", resident, move |cache, diagnostics, stop| {
            self.capture(&library, cache, stop, diagnostics)
        })
    }

    pub fn capture(
        self,
        library: &Library,
        cache: &mut Cache,
        cancelled: impl Fn() -> bool,
        diagnostics: Diagnostics,
    ) -> Result<Package> {
        let (common, snapshot) = cache.common.snapshot(library)?;
        self.from_snapshot(
            snapshot,
            common.as_deref(),
            &mut cache.audio,
            cancelled,
            diagnostics,
        )
    }

    pub fn from_snapshot(
        self,
        mut snapshot: Snapshot,
        common: Option<&crate::loading::startup::Common>,
        audio_cache: &mut crate::field_audio::Cache,
        cancelled: impl Fn() -> bool,
        diagnostics: Diagnostics,
    ) -> Result<Package> {
        let Self {
            cinematic,
            assets: state_assets,
            models,
        } = &self;
        if cinematic.is_none()
            && let Some(common) = common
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
            audio_cache.augment_named(
                &mut audio,
                references.iter().chain(state_assets),
                &mut snapshot,
                &cancelled,
            )?;
            let files = Arc::new(Files::from_snapshot(snapshot, &cancelled, diagnostics)?);
            let menu_scripts = crate::loading::startup::Common::menu_scripts(Some(common), &files)?;
            let world = game::Prepared::with_scripts(
                world.world.definition.clone(),
                files,
                world.world.resources.clone(),
                programs,
                menu_scripts,
            )?;
            return Ok(Package {
                world: Arc::new(world),
                audio,
            });
        }
        let mut inputs = Inputs::capture(&mut snapshot, audio_cache, &cancelled, &diagnostics)?;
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
            audio_cache.augment_named(&mut inputs.audio, &references, &mut snapshot, &cancelled)?;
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
        let skits = Arc::new(skit::document::capture(&mut snapshot, &cancelled)?);
        audio_cache.augment_named(&mut inputs.audio, state_assets, &mut snapshot, &cancelled)?;
        document::capture_models(
            &mut snapshot,
            &mut inputs.package.visuals.models,
            models,
            &cancelled,
        )?;
        let files = Arc::new(Files::from_snapshot(snapshot, &cancelled, diagnostics)?);
        let menu_scripts = crate::loading::startup::Common::menu_scripts(common, &files)?;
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
        let world = Arc::new(game::Prepared::from_prepared(
            self.package,
            files,
            skits,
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
