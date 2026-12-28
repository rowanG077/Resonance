//! Event-owned scripts and actor bindings, captured before combat is suspended.
use super::*;
use crate::{diagnostics::Diagnostics, library::Snapshot, preparation::ASSET_LIMIT};
use anyhow::{Result, ensure};

pub const MAPPINGS: &str = "bindings/battle-events.jsonc";

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    #[asset_schema(as = "crate::media::links::ScriptFile")]
    pub script: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blink: Option<crate::effect::BlinkCycle>,
    pub audio: crate::battle_audio::Selection,
    pub actors: BTreeMap<u32, String>,
}

pub type Key = crate::resources::Key<Definition>;

impl crate::resources::Resource for Definition {
    const FAMILY: &'static str = "battle_event";
    const ROOT: &'static str = "battle/events";
    const ENTRY: &'static str = "event.jsonc";

    fn validate(&self) -> Result<()> {
        ensure!(
            self.script.ends_with(".sym"),
            "battle event requires SymphoniaScript source"
        );
        for path in std::iter::once(&self.script).chain(self.actors.values()) {
            crate::library::validate_path(path)?;
        }
        Ok(())
    }

    fn validate_links(&self, owner: &Key, library: &crate::library::Library) -> Result<()> {
        self.audio
            .validate_links(library, &owner.entry_path(), "$[\"audio\"]")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Actor {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub character: Option<crate::characters::Key>,
    pub source: ActorSource,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        with = "crate::scene_clips"
    )]
    pub clips: Vec<crate::SceneClip>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appearance: Option<crate::AppearanceTextures>,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ActorSource {
    Party {
        path: crate::battle_model::document::PartyKey,
    },
    Model {
        path: crate::model_preview::Key,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        body_parts: Option<usize>,
    },
}

pub fn capture(
    snapshot: &mut Snapshot,
    key: &Key,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<Scene> {
    ensure!(!cancelled(), "battle event preparation cancelled");
    let mut definition = snapshot.capture_resource(key)?;
    let scenario = crate::scenario::capture_prepared(snapshot, &definition.script, cancelled)?;
    let audio = &mut definition.audio;
    for asset in scenario.program.assets() {
        match asset.kind.as_str() {
            // A named Sound can be an effect or a recording. The voices set accepts
            // both, while streams requires recorded speech.
            "sound" => {
                audio
                    .voices
                    .insert(crate::sound::Key::new(asset.path.clone())?);
            }
            "music" => {
                audio
                    .music
                    .insert(crate::music::Key::new(asset.path.clone())?);
            }
            _ => {}
        }
    }
    // Keep explicit selections for inputs computed at runtime.
    let ids =
        symphonia_script::scenario::calls::audio_selectors(&scenario.program, &scenario.analysis)?;
    let bindings = crate::field_audio::document::Bindings::capture(snapshot)?;
    audio.sounds.extend(
        ids.effects
            .into_iter()
            .filter_map(|id| bindings.sounds.find(id).cloned()),
    );
    audio.streams.extend(
        ids.voices
            .into_iter()
            .filter_map(|id| bindings.voices.find(id).cloned()),
    );
    audio.music.extend(
        ids.music
            .into_iter()
            .filter_map(|id| bindings.music.find(id).cloned()),
    );
    let settings =
        snapshot.document::<crate::field::settings::Settings>(crate::field::settings::PATH)?;
    let blink = definition.blink.unwrap_or_else(|| settings.blink.clone());
    blink.validate()?;
    let mut actors = BTreeMap::new();
    let mut party_actors = BTreeMap::new();
    for (resource, path) in definition.actors {
        ensure!(!cancelled(), "battle event preparation cancelled");
        let actor = snapshot.document::<Actor>(&path)?.clone();
        if let Some(character) = &actor.character {
            party_actors.insert(i32::try_from(resource)?, character.clone());
        }
        let mut parts = match &actor.source {
            ActorSource::Party { path } => {
                let mut party = snapshot.capture_resource(path)?;
                party.take_model_parts()?
            }
            ActorSource::Model { path, body_parts } => {
                let parts: Vec<_> = snapshot
                    .capture_resource(path)?
                    .parts
                    .into_iter()
                    .map(|part| part.scene)
                    .collect();
                let count = body_parts.unwrap_or(parts.len());
                ensure!(
                    count > 0 && count <= parts.len(),
                    "invalid event body part count in {path}"
                );
                parts.into_iter().take(count).collect()
            }
        };
        ensure!(!parts.is_empty(), "invalid event actor in {path}");
        for (index, part) in parts.iter_mut().enumerate() {
            let original = std::mem::take(&mut part.clips);
            part.clips = match &actor.source {
                ActorSource::Party { .. } => {
                    let mut clips = actor.clips.clone();
                    clips.extend(original);
                    clips
                }
                ActorSource::Model { .. } => {
                    let mut clips = original;
                    clips.extend(actor.clips.clone());
                    clips
                }
            };
            if index == 0
                && let Some(appearance) = &actor.appearance
            {
                part.appearance = Some(appearance.clone());
            }
            crate::battle_model::document::capture_scene(
                snapshot,
                &path,
                part,
                diagnostics,
                cancelled,
            )?;
        }
        let skeleton = Skeleton::from_glb(&snapshot.read(&parts[0].mesh, ASSET_LIMIT)?)?;
        actors.insert(resource, Model { skeleton, parts });
    }
    ensure!(!cancelled(), "battle event preparation cancelled");
    Ok(Scene {
        joint_mappings: snapshot.document_arc(crate::field::document::JOINT_MAPPINGS)?,
        script: definition.script,
        program: std::sync::Arc::new(scenario.program),
        blink: Some(blink),
        audio: definition.audio,
        actors,
        party_actors,
    })
}
