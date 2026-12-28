//! Cinematics are selected resources. Ordinary travel never captures their media.
use super::{ModelKey, model};
use crate::{
    library::{Library, Snapshot},
    overworld::{Cinematic, CinematicDialogue, CinematicPresentation, Mount, World},
    preparation::ASSET_LIMIT,
    resources::{Key as ResourceKey, Resource},
    sound::{self, Role},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub type Key = ResourceKey<Presentation>;

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Presentation {
    pub world: World,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub return_state: Option<crate::overworld::TravelState>,
    pub presentation: CinematicPresentation,
    #[asset_schema(as = "crate::media::links::CameraFile")]
    pub camera: String,
    pub actors: BTreeMap<u8, ModelKey>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dialogue: Vec<CinematicDialogue>,
    #[serde(default = "visible_sky")]
    pub sky: bool,
    /// Start of the deterministic cosmetic camera shake, on the scene's 60 Hz clock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_shake: Option<u32>,
    #[serde(default)]
    pub completion: Completion,
}
fn visible_sky() -> bool {
    true
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Completion {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<CompletionEffect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<Key>,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CompletionEffect {
    SetGlobal { index: u16, value: i32 },
    SetReturnMount { mount: Mount },
}

impl Resource for Presentation {
    const FAMILY: &'static str = "world_cinematic";
    const ROOT: &'static str = "world/cinematics";
    const ENTRY: &'static str = "cinematic.jsonc";

    fn validate(&self) -> Result<()> {
        if let Some(state) = &self.return_state {
            state.validate_shape()?;
            ensure!(
                state.world == self.world,
                "cinematic return state belongs to another world"
            );
        }
        crate::library::validate_path(&self.camera)?;
        self.presentation.validate_tracks()?;
        ensure!(
            !self.actors.is_empty() && self.actors.keys().all(|id| (1..=9).contains(id)),
            "invalid cinematic actor slots"
        );
        ensure!(
            self.camera_shake.is_none_or(|tick| tick <= 36000),
            "invalid cinematic shake start"
        );
        ensure!(
            self.dialogue.windows(2).all(|p| p[0].tick < p[1].tick),
            "unordered cinematic dialogue"
        );
        for line in &self.dialogue {
            ensure!(
                (1..=36000).contains(&line.tick)
                    && (1..=255).contains(&line.duration)
                    && !line.text.is_empty()
                    && line.text.len() <= 512,
                "invalid cinematic dialogue"
            );
        }
        for effect in &self.completion.effects {
            if let CompletionEffect::SetGlobal { index, .. } = effect {
                ensure!(
                    (16..256).contains(index),
                    "cinematic global is outside persistent memory"
                );
            }
        }
        Ok(())
    }

    fn validate_links(&self, owner: &Key, library: &Library) -> Result<()> {
        let actions = self
            .presentation
            .initial_audio
            .iter()
            .enumerate()
            .map(|(i, a)| {
                (
                    format!("$[\"presentation\"][\"initial_audio\"][{i}][\"sound\"]"),
                    a,
                )
            })
            .chain(self.presentation.audio.iter().enumerate().map(|(i, e)| {
                (
                    format!("$[\"presentation\"][\"audio\"][{i}][\"action\"][\"sound\"]"),
                    &e.action,
                )
            }))
            .chain(
                self.presentation
                    .end_audio
                    .iter()
                    .enumerate()
                    .map(|(i, a)| {
                        (
                            format!("$[\"presentation\"][\"end_audio\"][{i}][\"sound\"]"),
                            a,
                        )
                    }),
            );
        for (path, action) in actions {
            if let Some(key) = action.sound() {
                sound::require_role_at(library, &owner.entry_path(), &path, key, Role::Effect)?;
            }
        }
        for (index, line) in self.dialogue.iter().enumerate() {
            sound::require_role_at(
                library,
                &owner.entry_path(),
                &format!("$[\"dialogue\"][{index}][\"voice\"]"),
                &line.voice,
                Role::RecordedVoice,
            )?;
        }
        let cinematics = library.catalogue::<Self>()?;
        let mut seen = BTreeSet::new();
        let mut next = self.completion.next.as_ref();
        while let Some(key) = next {
            ensure!(seen.insert(key), "cyclic cinematic continuation at {key}");
            next = cinematics.get(key)?.completion.next.as_ref();
        }
        Ok(())
    }
}

pub fn capture(
    snapshot: &mut Snapshot,
    key: &Key,
    cancelled: &impl Fn() -> bool,
) -> Result<BTreeMap<Key, Cinematic>> {
    let mut scenes = BTreeMap::new();
    let mut next = Some(key.clone());
    while let Some(key) = next {
        ensure!(!cancelled(), "cinematic preparation cancelled");
        ensure!(
            !scenes.contains_key(&key),
            "cyclic cinematic continuation at {key}"
        );
        let definition: Presentation = snapshot.capture_resource(&key)?;
        definition.validate()?;
        let actors = definition
            .actors
            .iter()
            .map(|(&id, model_key)| Ok((id, model(snapshot, model_key, cancelled)?)))
            .collect::<Result<_>>()?;
        next = definition.completion.next.clone();
        let scene = Cinematic {
            world: definition.world,
            return_state: definition.return_state,
            sky: definition.sky,
            camera_shake: definition.camera_shake,
            completion: definition.completion,
            presentation: definition.presentation,
            actors,
            camera: crate::camera_motion::CameraMotion::decode(
                &snapshot.read(&definition.camera, ASSET_LIMIT)?,
            )?,
            dialogue: definition.dialogue,
        };
        scene.validate(|path| snapshot.contains_key(path))?;
        scenes.insert(key, scene);
    }
    Ok(scenes)
}

pub const BINDINGS: &str = "bindings/world-cinematics.jsonc";
