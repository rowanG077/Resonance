//! Independently named effects and spoken sources share the existing audio codecs.
use crate::{
    field_audio::speech,
    resources::{Key as ResourceKey, Resource},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

pub type Key = ResourceKey<Definition>;

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Definition {
    Effect {
        #[asset_schema(as = "crate::media::links::Effect")]
        file: String,
    },
    Voice {
        source: speech::Source,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sample_rate: Option<u32>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Effect,
    ActionVoice,
    RecordedVoice,
}

impl Definition {
    pub fn effect_file(&self) -> Option<&str> {
        match self {
            Self::Effect { file } => Some(file),
            Self::Voice { .. } => None,
        }
    }
    pub fn voice(&self) -> Option<(&speech::Source, Option<u32>)> {
        match self {
            Self::Voice {
                source,
                sample_rate,
            } => Some((source, *sample_rate)),
            Self::Effect { .. } => None,
        }
    }
    pub fn require(&self, role: Role) -> Result<()> {
        crate::resources::property(
            "$[\"kind\"]",
            (|| {
                ensure!(
                    match role {
                        Role::Effect => matches!(self, Self::Effect { .. }),
                        Role::ActionVoice => true,
                        Role::RecordedVoice => matches!(self, Self::Voice { .. }),
                    },
                    "sound does not support {role:?} playback"
                );
                Ok(())
            })(),
        )
    }
}

/// Playback roles use the actual tagged definition and its contributing source.
pub fn require_role(library: &crate::library::Library, key: &Key, role: Role) -> Result<()> {
    library
        .catalogue::<Definition>()?
        .get(key)?
        .require(role)
        .with_context(|| {
            let path = key.entry_path();
            match library.provenance(&path, "$[\"kind\"]") {
                Some(writer) => format!("sound {key}, kind supplied by {writer}"),
                None => format!("sound {key}"),
            }
        })
}

/// Attribute semantic roles to the schema's actual consumer occurrences.
pub fn require_role_at(
    library: &crate::library::Library,
    document: &str,
    prefix: &str,
    key: &Key,
    role: Role,
) -> Result<()> {
    let result = require_role(library, key, role);
    if result.is_ok() {
        return result;
    }
    let paths = library.reference_properties(document, key, prefix);
    if let [path] = paths.as_slice() {
        return crate::resources::property(*path, result);
    }
    crate::resources::property(
        prefix,
        result.with_context(|| {
            let writers: Vec<_> = paths
                .iter()
                .map(|path| match library.provenance(document, path) {
                    Some(writer) => format!("{path} supplied by {writer}"),
                    None => (*path).to_owned(),
                })
                .collect();
            format!(
                "{document}: sound {key} referenced at {}",
                writers.join(", ")
            )
        }),
    )
}

impl Resource for Definition {
    const FAMILY: &'static str = "sound";
    const ROOT: &'static str = "audio/sounds";
    const ENTRY: &'static str = "sound.jsonc";

    fn validate(&self) -> Result<()> {
        match self {
            Self::Effect { file } => crate::media::validate_reference(file),
            Self::Voice {
                source,
                sample_rate,
            } => {
                source.validate()?;
                ensure!(
                    sample_rate.is_none_or(|rate| crate::field_audio::VOICE_RATES.contains(&rate)),
                    "invalid voice playback rate"
                );
                Ok(())
            }
        }
    }
}

/// Native effect and voice selectors share one actual Sound family.
pub fn register(registry: &mut crate::resources::Registry) -> Result<()> {
    use crate::{field_audio::document, resources::Selectors};
    registry.register::<Definition>("sounds", "assets::Sound")?;
    registry
        .alias_checked::<Definition>("game::audio::Sound", |sound| sound.require(Role::Effect))?;
    registry.alias_checked::<Definition>("game::audio::Voice", |sound| {
        sound.require(Role::ActionVoice)
    })?;
    registry.bindings::<Definition>(
        "sound",
        "sound",
        "Sound",
        document::EFFECTS,
        Selectors::Checked(|sound| sound.require(Role::Effect)),
    )?;
    registry.bindings::<Definition>(
        "voice",
        "voice",
        "Voice",
        document::SPEECH,
        Selectors::Checked(|sound| sound.require(Role::RecordedVoice)),
    )?;
    crate::field_audio::mix::register(registry)?;
    crate::battle_audio::document::register(registry)
}
