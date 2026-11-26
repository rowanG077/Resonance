//! Metadata-only battle selection uses the same catalogue and playback bank as fields.
use super::{Selection, spatial_controls};
use crate::{
    battle_voice::Sound,
    diagnostics::Diagnostics,
    field_audio::{
        document::{Bindings, Resolved, Speech},
        mix::{Environment, Mix},
    },
    library::Snapshot,
    music,
    resources::Catalogue as Resources,
    sound,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const PATH: &str = "battle/audio.jsonc";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct SceneMix {
    pub music_percent: u8,
    pub fade_ms: u16,
    pub other_voice_percent: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub speech_rates: Vec<Speech>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::field_audio::reverb::optional"
    )]
    #[asset_schema(
        as = "Option<crate::field_audio::reverb::Buses<crate::field_audio::reverb::Parameters>>"
    )]
    pub reverbs: Option<[[f32; 5]; 2]>,
    pub effect_spatial: [f32; 5],
    pub voice_spatial: [f32; 5],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene_mix: Option<SceneMix>,
}
pub struct Catalogue {
    pub definition: Definition,
    pub audio: Environment,
    pub sounds: Resources<sound::Definition>,
    pub music: Resources<music::Definition>,
    pub bindings: Bindings,
    speech_rates: BTreeMap<sound::Key, u32>,
}
impl Catalogue {
    pub fn capture(snapshot: &mut Snapshot, cancelled: &impl Fn() -> bool) -> Result<Self> {
        ensure!(!cancelled(), "battle audio catalogue cancelled");
        let definition = snapshot.document::<Definition>(PATH)?.clone();
        definition.validate()?;
        let sounds = snapshot.catalogue::<sound::Definition>()?.clone();
        let mut speech_rates = BTreeMap::new();
        for group in &definition.speech_rates {
            for key in &group.ids {
                sounds.get(key)?.require(sound::Role::RecordedVoice)?;
                if let Some(rate) = group.sample_rate {
                    speech_rates.insert(key.clone(), rate);
                }
            }
        }
        let mix = Mix::read(snapshot)?;
        let reverbs = definition.reverbs.unwrap_or(mix.battle_reverbs());
        Ok(Self {
            definition,
            audio: mix.battle_environment(reverbs)?,
            sounds,
            music: snapshot.catalogue::<music::Definition>()?.clone(),
            bindings: Bindings::capture(snapshot)?,
            speech_rates,
        })
    }
    /// A clock belongs to this use, never to the shared resource catalogue.
    pub fn capture_sound(
        &self,
        key: &sound::Key,
        snapshot: &mut Snapshot,
    ) -> Result<sound::Definition> {
        let mut source = snapshot.capture_resource(key)?;
        if let sound::Definition::Voice { sample_rate, .. } = &mut source
            && let Some(rate) = self.speech_rates.get(key)
        {
            *sample_rate = Some(*rate);
        }
        Ok(source)
    }
    pub fn bind(&self, key: &sound::Key, role: sound::Role) -> Result<Sound> {
        self.sounds.bind_sound(key, role)
    }
    pub fn select_key(
        &self,
        selected: &mut Selection,
        key: &sound::Key,
        role: sound::Role,
    ) -> Result<()> {
        selected.include(key, self.sounds.get(key)?, role)
    }
    pub fn collect(
        &self,
        selected: &mut Selection,
        _diagnostics: &Diagnostics,
        sound: Sound,
    ) -> Result<Option<Sound>> {
        let (index, role) = match sound {
            Sound::Cue(id) => (
                self.sounds
                    .resolve(self.bindings.sounds.target(id.into())?)?,
                sound::Role::Effect,
            ),
            Sound::Stream(id) => (
                self.sounds
                    .resolve(self.bindings.voices.target(id.into())?)?,
                sound::Role::RecordedVoice,
            ),
            Sound::Named(index) => (index as usize, sound::Role::ActionVoice),
        };
        let (key, source) = self.sounds.entry(index)?;
        let bound = Sound::Named(u32::try_from(index)?);
        selected.include(key, source, role)?;
        Ok(Some(bound))
    }
    pub fn select(&self, selected: &Selection, snapshot: &mut Snapshot) -> Result<Resolved> {
        let mut result = Resolved {
            bindings: self.bindings.clone(),
            ..Default::default()
        };
        for key in &selected.music {
            result
                .music
                .insert(key.clone(), snapshot.capture_resource(key)?);
        }
        for (keys, role) in [
            (&selected.sounds, sound::Role::Effect),
            (&selected.streams, sound::Role::RecordedVoice),
            (&selected.voices, sound::Role::ActionVoice),
        ] {
            for key in keys {
                let source = self.capture_sound(key, snapshot)?;
                source.require(role)?;
                result.sounds.insert(key.clone(), source);
            }
        }
        Ok(result)
    }
}
impl Resources<sound::Definition> {
    pub fn bind_sound(&self, key: &sound::Key, role: sound::Role) -> Result<Sound> {
        let index = self.resolve(key)?;
        self.entry(index)?.1.require(role)?;
        Ok(Sound::Named(u32::try_from(index)?))
    }
}
impl Selection {
    fn include(
        &mut self,
        key: &sound::Key,
        source: &sound::Definition,
        role: sound::Role,
    ) -> Result<()> {
        source.require(role)?;
        match source {
            sound::Definition::Effect { .. } => &mut self.sounds,
            sound::Definition::Voice { .. } => &mut self.streams,
        }
        .insert(key.clone());
        Ok(())
    }
}
impl Definition {
    pub fn validate(&self) -> Result<()> {
        spatial_controls(self.effect_spatial)?;
        spatial_controls(self.voice_spatial)?;
        if let Some(mix) = self.scene_mix {
            ensure!(
                mix.music_percent <= 100 && mix.other_voice_percent <= 100,
                "battle scene mix percentages must be in 0..=100"
            );
        }
        let mut overridden = BTreeSet::new();
        for group in &self.speech_rates {
            group.validate()?;
            for key in &group.ids {
                ensure!(overridden.insert(key), "duplicate speech clock {key}");
            }
        }
        Ok(())
    }
}
pub fn register(registry: &mut crate::resources::Registry) -> Result<()> {
    registry
        .document("battle_audio", PATH, "assets::BattleAudio")?
        .validate(Definition::validate)
        .validate_links(|definition, path, library| {
            for (index, group) in definition.speech_rates.iter().enumerate() {
                for key in &group.ids {
                    sound::require_role_at(
                        library,
                        path,
                        &format!("$[\"speech_rates\"][{index}][\"ids\"]"),
                        key,
                        sound::Role::RecordedVoice,
                    )?;
                }
            }
            Ok(())
        });
    Ok(())
}
