//! Cinematics are selected resources. Ordinary travel never captures their media.
use super::{ModelKey, model};
use crate::prelude::*;
use crate::{
    overworld::{Cinematic, CinematicDialogue, CinematicPresentation, Mount, World},
    resources::Key as ResourceKey,
};

pub type Key = ResourceKey<Presentation>;

#[symphonia_script::asset(sparse(dialogue), omit_none, strict, symphonia_script::TryMap)]
pub struct Presentation<C = String, A = ModelKey> {
    pub world: World,
    pub return_state: Option<crate::overworld::TravelState>,
    #[asset_schema(as = "CinematicPresentation<crate::sound::EffectKey>")]
    pub presentation: CinematicPresentation,
    #[asset_schema(as = "crate::media::links::CameraFile")]
    pub camera: C,
    pub actors: BTreeMap<u8, A>,
    #[asset_schema(as = "Vec<CinematicDialogue<crate::sound::RecordedKey>>")]
    pub dialogue: Vec<CinematicDialogue>,
    #[serde(default = "visible_sky")]
    pub sky: bool,
    /// Start of the deterministic cosmetic camera shake, on the scene's 60 Hz clock.
    pub camera_shake: Option<u32>,
    #[serde(default)]
    pub completion: Completion,
}
fn visible_sky() -> bool {
    true
}

#[symphonia_script::asset(sparse, strict, Default)]
pub struct Completion {
    pub effects: Vec<CompletionEffect>,
    pub next: Option<Key>,
}
#[symphonia_script::asset(kind, strict)]
pub enum CompletionEffect {
    SetGlobal { index: u16, value: i32 },
    SetReturnMount { mount: Mount },
}

impl Resource for Presentation {
    resource_paths!("world_cinematic", "world/cinematics", "cinematic.jsonc");

    fn validate(&self) -> Result<()> {
        if let Some(state) = &self.return_state {
            state.validate_shape()?;
            (state.world == self.world)
                .require("cinematic return state belongs to another world")?;
        }
        crate::library::validate_path(&self.camera)?;
        self.presentation.validate_tracks()?;
        (!self.actors.is_empty() && self.actors.keys().all(|id| (1..=9).contains(id)))
            .require("invalid cinematic actor slots")?;
        self.camera_shake
            .is_none_or(|tick| tick <= 36000)
            .require("invalid cinematic shake start")?;
        CinematicDialogue::validate_all(&self.dialogue, 36000.)?;
        for effect in &self.completion.effects {
            if let CompletionEffect::SetGlobal { index, .. } = effect {
                (16..256)
                    .contains(index)
                    .require("cinematic global is outside persistent memory")?;
            }
        }
        Ok(())
    }

    fn validate_links(&self, _owner: &Key, library: &Library) -> Result<()> {
        let cinematics = library.catalogue::<Self>()?;
        let mut seen = BTreeSet::new();
        let mut next = self.completion.next.as_ref();
        while let Some(key) = next {
            seen.insert(key)
                .require_with(|| format!("cyclic cinematic continuation at {key}"))?;
            next = cinematics.get(key)?.completion.next.as_ref();
        }
        Ok(())
    }
}

pub fn capture(snapshot: &mut Snapshot, key: &Key) -> Result<BTreeMap<Key, Cinematic>> {
    let mut scenes = BTreeMap::new();
    let mut next = Some(key.clone());
    while let Some(key) = next {
        snapshot.check()?;
        // Admission checked the entire chain. Only its actual media and
        // the resulting bound tracks still need validation here.
        let definition: Presentation = snapshot.capture_resource(&key)?;
        next = definition.completion.next.clone();
        let camera = snapshot.read(&definition.camera, ASSET_LIMIT)?;
        let scene: Cinematic = definition.try_map(
            |_| crate::camera_motion::CameraMotion::decode(&camera),
            |key| model(snapshot, &key),
        )?;
        scene.validate(|path| snapshot.contains_key(path))?;
        scenes.insert(key, scene);
    }
    Ok(scenes)
}

pub const BINDINGS: &str = "bindings/world-cinematics.jsonc";
