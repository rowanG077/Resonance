//! Places select stable resource keys; original selectors are explicit adapters.
use super::mix::{Environment, Mix};
use crate::{library::Snapshot, music, resources::NativeBindings, sound};
use anyhow::{Result, ensure};
use std::collections::{BTreeMap, BTreeSet};

pub const MUSIC: &str = "bindings/music.jsonc";
pub const EFFECTS: &str = "bindings/sounds.jsonc";
pub const SPEECH: &str = "bindings/voices.jsonc";

#[symphonia_script::asset(sparse, strict, Default)]
pub struct Definition {
    pub music: BTreeSet<music::Key>,
    pub effects: BTreeSet<sound::Key>,
    pub speech: Vec<Speech>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::field_audio::reverb::optional"
    )]
    #[asset_schema(
        as = "Option<crate::field_audio::reverb::Buses<crate::field_audio::reverb::Parameters>>"
    )]
    pub reverbs: Option<[[f32; 5]; 2]>,
}

#[symphonia_script::asset(omit_none, strict, PartialEq, Eq)]
pub struct Speech {
    pub ids: BTreeSet<sound::Key>,
    pub sample_rate: Option<u32>,
}
impl Speech {
    pub fn validate(&self) -> Result<()> {
        ensure!(!self.ids.is_empty(), "empty speech selection");
        ensure!(
            self.sample_rate
                .is_none_or(|rate| crate::field_audio::VOICE_RATES.contains(&rate)),
            "invalid speech playback rate"
        );
        Ok(())
    }
}

/// Explicit original selectors shared by every selected bank in one namespace.
#[derive(Clone, Default)]
pub struct Bindings {
    pub music: NativeBindings<music::Definition>,
    pub sounds: NativeBindings<sound::Definition>,
    pub voices: NativeBindings<sound::Definition>,
}
impl Bindings {
    pub fn capture(snapshot: &mut Snapshot) -> Result<Self> {
        Ok(Self {
            music: snapshot.capture_document(MUSIC)?,
            sounds: snapshot.capture_document(EFFECTS)?,
            voices: snapshot.capture_document(SPEECH)?,
        })
    }
    /// Resolve common music first. Each scene still selects its own sound
    /// roles and may override speech clocks independently.
    pub(crate) fn with_music(
        self,
        snapshot: &mut Snapshot,
        music: &BTreeSet<music::Key>,
    ) -> Result<Resolved> {
        let music = music
            .iter()
            .map(|key| Ok((key.clone(), snapshot.capture_resource(key)?)))
            .collect::<Result<_>>()?;
        Ok(Resolved {
            bindings: self,
            music,
            sounds: BTreeMap::new(),
        })
    }
}
#[derive(Clone, Default)]
pub struct Resolved {
    pub music: BTreeMap<music::Key, music::Definition>,
    pub sounds: BTreeMap<sound::Key, sound::Definition>,
    pub bindings: Bindings,
}
impl Definition {
    pub fn is_empty(&self) -> bool {
        self.music.is_empty()
            && self.effects.is_empty()
            && self.speech.is_empty()
            && self.reverbs.is_none()
    }
    pub fn validate_links(&self, library: &crate::library::Library, document: &str) -> Result<()> {
        for key in &self.effects {
            sound::require_role_at(
                library,
                document,
                "$[\"audio\"][\"effects\"]",
                key,
                sound::Role::Effect,
            )?;
        }
        for (index, group) in self.speech.iter().enumerate() {
            let prefix = format!("$[\"audio\"][\"speech\"][{index}]");
            crate::resources::property(&prefix, group.validate())?;
            for key in &group.ids {
                sound::require_role_at(
                    library,
                    document,
                    &prefix,
                    key,
                    if group.sample_rate.is_some() {
                        sound::Role::RecordedVoice
                    } else {
                        sound::Role::ActionVoice
                    },
                )?;
            }
        }
        Ok(())
    }
    pub fn environment(&self, snapshot: &mut Snapshot) -> Result<Environment> {
        let mix = Mix::read(snapshot)?;
        let reverbs = self.reverbs.unwrap_or(mix.field_reverbs());
        mix.environment(reverbs)
    }
    pub fn resolve(&self, snapshot: &mut Snapshot) -> Result<Resolved> {
        let mut resolved = Bindings::capture(snapshot)?.with_music(snapshot, &self.music)?;
        for key in &self.effects {
            let definition: sound::Definition = snapshot.capture_resource(key)?;
            definition.require(sound::Role::Effect)?;
            resolved.sounds.insert(key.clone(), definition);
        }
        for group in &self.speech {
            group.validate()?;
            for key in &group.ids {
                let mut definition: sound::Definition = snapshot.capture_resource(key)?;
                definition.require(if group.sample_rate.is_some() {
                    sound::Role::RecordedVoice
                } else {
                    sound::Role::ActionVoice
                })?;
                if let sound::Definition::Voice { sample_rate, .. } = &mut definition {
                    ensure!(
                        !resolved.sounds.contains_key(key),
                        "duplicate speech binding {key}"
                    );
                    *sample_rate = group.sample_rate.or(*sample_rate);
                }
                resolved.sounds.insert(key.clone(), definition);
            }
        }
        // The battle transition plays this cue directly, outside the scene command queue.
        if let Some(key) = resolved
            .bindings
            .sounds
            .find(super::ServiceCue::BattleEntry as u32)
            && !resolved.sounds.contains_key(key)
        {
            resolved
                .sounds
                .insert(key.clone(), snapshot.capture_resource(key)?);
        }
        Ok(resolved)
    }
}
