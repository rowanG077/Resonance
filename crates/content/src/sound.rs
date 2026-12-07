//! Independently named effects and spoken sources share the existing audio codecs.
use crate::{
    field_audio::speech,
    resources::{Key as ResourceKey, Resource},
};
use anyhow::{Context, Result, ensure};
use symphonia_script::schema::{AssetSchema, Graph, Shape, TypeId};

pub type Key = ResourceKey<Definition>;

pub type Definition = resonance_audio::effect::Definition<speech::Source>;

/// Schema-only checks for concrete keys. A native cue number in the same
/// generic action slot keeps its original scalar schema.
#[derive(serde::Serialize)]
pub(crate) struct EffectKey<T = Key>(std::marker::PhantomData<T>);
#[derive(serde::Serialize)]
pub(crate) struct RecordedKey;

const EFFECT: &str = "game::audio::Sound";
const RECORDED: &str = "game::audio::RecordedVoice";

impl<T: AssetSchema> AssetSchema for EffectKey<T> {
    fn register(graph: &mut Graph) -> TypeId {
        let slot = graph.register::<T>();
        if slot == graph.register::<Key>() {
            graph.declare::<Self>(|graph| Shape::StringReference {
                string: graph.register::<Key>(),
                family: EFFECT.into(),
            })
        } else if slot == graph.register::<Option<Key>>() {
            graph.register::<Option<EffectKey>>()
        } else {
            slot
        }
    }
}

impl AssetSchema for RecordedKey {
    fn register(graph: &mut Graph) -> TypeId {
        graph.declare::<Self>(|graph| Shape::StringReference {
            string: graph.register::<Key>(),
            family: RECORDED.into(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Effect,
    ActionVoice,
    RecordedVoice,
}

impl Role {
    pub fn require(self, sound: &Definition) -> Result<()> {
        let valid = match self {
            Self::Effect => sound.is_effect(),
            Self::ActionVoice => true,
            Self::RecordedVoice => sound.voice().is_some(),
        };
        crate::resources::property(
            "$[\"kind\"]",
            valid
                .then_some(())
                .with_context(|| format!("sound does not support {self:?} playback")),
        )
    }
}

/// Playback roles use the actual tagged definition and its contributing source.
pub fn require_role(library: &crate::library::Library, key: &Key, role: Role) -> Result<()> {
    role.require(library.entry(key)?).with_context(|| {
        let path = key.entry_path();
        match library.provenance(&path, "$[\"kind\"]") {
            Some(writer) => format!("sound {key}, kind supplied by {writer}"),
            None => format!("sound {key}"),
        }
    })
}

impl Resource for Definition {
    resource_paths!("sound", "audio/sounds");

    fn validate(&self) -> Result<()> {
        match self {
            Self::Effect(wave) => crate::media::validate_reference(&wave.audio),
            Self::Synthesized(_) | Self::Silence(_) => Ok(()),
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
    registry.alias_checked::<Definition>(EFFECT, |sound| Role::Effect.require(sound))?;
    registry.alias_checked::<Definition>(RECORDED, |sound| Role::RecordedVoice.require(sound))?;
    registry.alias_checked::<Definition>("game::audio::Voice", |sound| {
        Role::ActionVoice.require(sound)
    })?;
    registry.bindings::<Definition>(
        "sound",
        "sound",
        "Sound",
        document::EFFECTS,
        Selectors::Checked(|sound| Role::Effect.require(sound)),
    )?;
    registry.bindings::<Definition>(
        "voice",
        "voice",
        "Voice",
        document::SPEECH,
        Selectors::Checked(|sound| Role::RecordedVoice.require(sound)),
    )?;
    crate::field_audio::mix::register(registry)?;
    crate::battle_audio::document::register(registry)
}
