use super::*;
use crate::loading::Cache;
#[cfg(test)]
use crate::loading::{Resident, WorldPending};
use crate::prelude::*;
use resonance_content::{
    field_audio::Selection as Audio, library::Snapshot, overworld::document, preparation,
    prepared::Files, skit,
};
use resonance_events::{EventRuntime, party::Party};
use resonance_game::menu::Resources;
use symphonia_script::authored::AssetReference;

fn capture_scripts(
    snapshot: &mut Snapshot,
    package: &resonance_content::overworld::Package,
) -> Result<(game::scripts::Programs, Vec<AssetReference>)> {
    let scenario = resonance_game::screen_resources::capture_program(snapshot, &package.script)?;
    let programs = game::scripts::Programs::prepare(
        scenario,
        &package.landmarks,
        &preparation::scripts(snapshot)?,
    )?;
    if programs.iter().any(|program| {
        program
            .authored()
            .is_some_and(|module| !module.templates.is_empty())
    }) {
        snapshot
            .library()
            .validate_message_names(snapshot.diagnostics())?;
    }
    let library = snapshot.library().clone();
    let mut resources = crate::new_game::ScriptResources::new(&library, |path| {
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
    pub audio: Audio,
    models: BTreeSet<ModelKey>,
}

/// A pending model load belongs to one exact capture. A fresh entry can
/// request the same keys from the same namespace with different scripts.
pub(crate) struct ModelRequest {
    world: Arc<game::Prepared>,
    models: BTreeSet<ModelKey>,
}

impl PartialEq for ModelRequest {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.world, &other.world) && self.models == other.models
    }
}
impl Eq for ModelRequest {}

impl Selection {
    pub fn party(library: &Library, party: &Party, assets: Vec<AssetReference>) -> Result<Self> {
        Self::new(
            library,
            Scene::character_models(library, party)?,
            assets,
            Audio::default(),
        )
    }

    fn new(
        library: &Library,
        selected: BTreeMap<Model, ModelKey>,
        assets: Vec<AssetReference>,
        mut audio: Audio,
    ) -> Result<Self> {
        let mut keys = Vec::new();
        for asset in assets {
            if asset.family == "world_model" {
                keys.push(library.resource_key(&asset)?.clone());
            } else {
                audio.script_asset(library, &asset.family, &asset.key)?;
            }
        }
        keys.extend(selected.into_values());
        Ok(Self {
            models: document::model_closure(library, &keys)?,
            cinematic: None,
            audio,
        })
    }

    pub fn active(scene: &Scene, audio: Audio) -> Result<Self> {
        Self::new(
            scene.package.namespace(),
            scene.desired_models()?,
            scene.session.events.persistent_assets()?,
            audio,
        )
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
        let library = prepared.namespace();
        let party = session
            .events
            .world
            .party
            .as_ref()
            .context("world party missing")?;
        let mut request = Self::party(library, party, session.events.persistent_assets()?)?;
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

    pub fn request(&self, scene: &Scene) -> ModelRequest {
        ModelRequest {
            world: scene.package.clone(),
            models: self.models.clone(),
        }
    }

    /// Entry rules and active travel can both select additional artwork.
    /// Neither starts a new visit or reopens the world's scripts.
    pub fn extend(
        self,
        mut package: Package,
        cache: &mut Cache,
        cancelled: impl Fn() -> bool + Sync,
    ) -> Result<Package> {
        let files = &package.world.menu().files;
        let mut snapshot = package
            .world
            .namespace()
            .prepare(files.diagnostics().clone(), &cancelled);
        snapshot.reuse(files.clone())?;
        cache
            .audio
            .augment(&mut package.audio, self.audio, &mut snapshot)?;
        package.world = Arc::new(package.world.with_models(snapshot, &self.models)?);
        Ok(package)
    }

    #[cfg(test)]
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
        cancelled: impl Fn() -> bool + Sync,
        diagnostics: Diagnostics,
    ) -> Result<Package> {
        let (common, snapshot) = cache
            .common
            .snapshot(library.prepare(diagnostics, &cancelled))?;
        self.from_snapshot(snapshot, common.as_deref(), &mut cache.audio)
    }

    pub fn from_snapshot(
        self,
        mut snapshot: Snapshot,
        common: Option<&crate::loading::startup::Common>,
        audio_cache: &mut crate::field_audio::Cache,
    ) -> Result<Package> {
        let warm = common.and_then(|c| c.world.as_ref());
        if let Some(world) = warm.filter(|w| self.cinematic.is_none() && self.ready(&w.world)) {
            let mut audio = self.audio;
            snapshot.check()?;
            let (programs, references) = capture_scripts(&mut snapshot, &world.world.definition)?;
            for asset in references {
                audio.script_asset(snapshot.library(), &asset.family, &asset.key)?;
            }
            let mut bank = world.audio.clone();
            audio_cache.augment(&mut bank, audio, &mut snapshot)?;
            let files = Arc::new(Files::from_snapshot(snapshot)?);
            let world = world.world.with_scripts(files, programs)?;
            return Ok(Package {
                world: Arc::new(world),
                audio: bank,
            });
        }
        let Self {
            cinematic,
            mut audio,
            models,
        } = self;
        let mut inputs = Inputs::capture(&mut snapshot, audio_cache, warm)?;
        if let Some(key) = &cinematic {
            let scenes = document::cinematics::capture(&mut snapshot, key)?;
            let library = snapshot.library().clone();
            let mut resources = crate::new_game::ScriptResources::new(&library, |path| {
                snapshot.read(path, preparation::ASSET_LIMIT)
            });
            for scene in scenes.values() {
                audio.voices.extend(
                    scene
                        .presentation
                        .actions()
                        .filter_map(|a| a.sound().cloned()),
                );
                for line in &scene.dialogue {
                    audio.voices.insert(line.voice.clone());
                    resonance_game::authored::Resources::message(&mut resources, &line.text)?;
                }
            }
            inputs.package.visuals.cinematics = scenes;
        }
        preparation::gameplay(&mut snapshot)?;
        preparation::ui(&mut snapshot)?;
        let skits = Arc::new(skit::document::capture(&mut snapshot)?);
        audio_cache.augment(&mut inputs.audio, audio, &mut snapshot)?;
        document::capture_models(&mut snapshot, &mut inputs.package.visuals.models, &models)?;
        let cancelled = snapshot.cancelled();
        let files = Arc::new(Files::from_snapshot(snapshot)?);
        let menu = match common {
            Some(common) => common.menu.recapture(files)?,
            None => Resources::prepare(files)?,
        };
        inputs.prepare(menu, skits, &cancelled)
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
        warm: Option<&Package>,
    ) -> Result<Self> {
        // Only share geometry already pinned by Snapshot::with_common. Recapture
        // scripts and audio in the same order as a cold entry.
        let (definition, package) = if let Some(warm) = warm {
            snapshot
                .uses_library(warm.world.namespace())
                .require("world sources changed namespace")?;
            (
                document::capture_root(snapshot)?,
                (*warm.world.definition).clone(),
            )
        } else {
            document::capture(snapshot)?
        };
        let (programs, references) = capture_scripts(snapshot, &package)?;
        let mut assets = audio.capture_named(&definition.audio, snapshot)?;
        audio.augment_named(&mut assets, &references, snapshot)?;
        snapshot.check()?;
        Ok(Self {
            package,
            audio: assets,
            programs,
        })
    }

    pub(crate) fn prepare(
        self,
        menu: Resources,
        skits: Arc<skit::SkitCatalog>,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Package> {
        (!cancelled()).require("world preparation cancelled")?;
        let world = Arc::new(game::Prepared::from_prepared(
            self.package,
            menu,
            skits,
            self.programs,
        )?);
        (!cancelled()).require("world preparation cancelled")?;
        Ok(Package {
            world,
            audio: self.audio,
        })
    }
}
