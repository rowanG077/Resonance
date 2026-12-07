//! Event-owned scripts and actor bindings, captured before combat is suspended.
use super::*;
use crate::{diagnostics::Diagnostics, library::Snapshot, preparation::ASSET_LIMIT};
use anyhow::{Result, ensure};

pub const MAPPINGS: &str = "bindings/battle-events.jsonc";

#[symphonia_script::asset(omit_none, strict)]
pub struct Definition {
    #[asset_schema(as = "crate::media::links::ScriptFile")]
    pub script: String,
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
}

#[symphonia_script::asset(omit_none, strict)]
pub struct Actor {
    pub character: Option<crate::characters::Key>,
    pub source: ActorSource,
    #[asset_schema(as = "Vec<crate::SceneClip>")]
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::SceneClip::bindings"
    )]
    pub clips: Vec<crate::SceneClip>,
    pub appearance: Option<crate::AppearanceTextures>,
}

#[symphonia_script::asset(kind, strict, omit_none)]
pub enum ActorSource {
    Party {
        path: crate::battle_model::document::PartyKey,
    },
    Model {
        path: crate::model_preview::Key,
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
    let ids = symphonia_script::scenario::calls::audio_selectors(
        &scenario.program,
        &scenario.analysis,
        false,
    )?;
    let bindings = crate::field_audio::document::Bindings::capture(snapshot)?;
    audio.sounds.extend(
        ids.effects
            .into_iter()
            .filter_map(|id| bindings.sounds.find(id).cloned()),
    );
    audio.streams.extend(
        // PlayVoice requires an archive. Inline voices use the entire ID.
        ids.voices
            .into_iter()
            .filter(|voice| voice.is_some_and(|id| id >= 1 << 16))
            .chain(symphonia_script::scenario::calls::message_voices(
                scenario.program.messages(),
            ))
            .flatten()
            .filter_map(|id| bindings.voices.find(id.try_into().ok()?).cloned()),
    );
    audio.music.extend(
        ids.music
            .into_iter()
            .flatten()
            .filter_map(|id| bindings.music.find(id.try_into().ok()?).cloned()),
    );
    let settings =
        snapshot.document::<crate::field::settings::Settings>(crate::field::settings::PATH)?;
    let blink = definition.blink.unwrap_or_else(|| settings.blink.clone());
    blink.validate()?;
    let mut actors = BTreeMap::new();
    let mut party_actors = BTreeMap::new();
    for (resource, path) in definition.actors {
        ensure!(!cancelled(), "battle event preparation cancelled");
        let actor = snapshot.capture_document::<Actor>(&path)?;
        if let Some(character) = &actor.character {
            party_actors.insert(i32::try_from(resource)?, character.clone());
        }
        let mut parts = match &actor.source {
            ActorSource::Party { path } => snapshot.capture_resource(path)?.parts,
            ActorSource::Model { path, body_parts } => {
                let mut parts = snapshot.capture_resource(path)?.parts;
                let count = body_parts.unwrap_or(parts.len());
                requirements!("invalid event body part count in {path}" =>
                    count > 0, count <= parts.len()
                );
                parts.truncate(count);
                parts.into_iter().map(|part| part.scene).collect()
            }
        };
        ensure!(!parts.is_empty(), "invalid event actor in {path}");
        let mut loader =
            crate::battle_model::document::ModelLoader::new(snapshot, diagnostics, cancelled);
        if let Some(appearance) = actor.appearance {
            parts[0].appearance = Some(appearance);
        }
        for part in &mut parts {
            if matches!(actor.source, ActorSource::Party { .. }) {
                part.clips.splice(..0, actor.clips.iter().cloned());
            } else {
                part.clips.extend_from_slice(&actor.clips);
            }
            loader.scene(&path, part)?;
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
