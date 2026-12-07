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
    #[asset_schema(as = "BTreeSet<sound::EffectKey>")]
    pub effects: BTreeSet<sound::Key>,
    pub speech: BTreeSet<sound::Key>,
    /// Recorded lines played at a different rate in this scene.
    #[asset_schema(as = "BTreeMap<sound::RecordedKey, u32>")]
    pub speech_rates: SpeechRates,
    pub reverbs: Option<crate::field_audio::reverb::Presets>,
}

pub type SpeechRates = BTreeMap<sound::Key, u32>;

pub(crate) fn validate_rates(rates: &SpeechRates, path: &str) -> Result<()> {
    for (key, rate) in rates {
        if !super::VOICE_RATES.contains(rate) {
            return crate::resources::property(
                format!(r#"{path}["speech_rates"]["{key}"]"#),
                Err(anyhow::anyhow!(
                    "invalid speech playback rate {rate} for {key}"
                )),
            );
        }
    }
    Ok(())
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
    /// Both field and battle selectors resolve through the same captured
    /// bindings. Overrides select a clock for this bank only.
    pub(crate) fn resolve<'a>(
        self,
        snapshot: &mut Snapshot,
        music: &BTreeSet<music::Key>,
        effects: &'a BTreeSet<sound::Key>,
        voices: &'a BTreeSet<sound::Key>,
        recorded: impl IntoIterator<Item = &'a sound::Key>,
        rates: &SpeechRates,
    ) -> Result<Resolved> {
        use sound::Role::*;
        let music = music
            .iter()
            .map(|key| Ok((key.clone(), snapshot.capture_resource(key)?)))
            .collect::<Result<_>>()?;
        let mut sounds = BTreeMap::new();
        for (key, role) in effects
            .iter()
            .map(|key| (key, Effect))
            .chain(voices.iter().map(|key| (key, ActionVoice)))
            .chain(recorded.into_iter().map(|key| (key, RecordedVoice)))
        {
            let sound = snapshot.capture_sound(key, rates.get(key).copied())?;
            role.require(&sound)?;
            sounds.insert(key.clone(), sound);
        }
        Ok(Resolved {
            bindings: self,
            music,
            sounds,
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
            && self.speech_rates.is_empty()
            && self.reverbs.is_none()
    }
    pub(crate) fn validate_speech(&self) -> Result<()> {
        validate_rates(&self.speech_rates, r#"$["audio"]"#)?;
        for key in self.speech_rates.keys() {
            ensure!(!self.speech.contains(key), "duplicate speech binding {key}");
        }
        Ok(())
    }

    pub fn environment(&self, snapshot: &mut Snapshot) -> Result<Environment> {
        let mix = Mix::read(snapshot)?;
        let reverbs = self.reverbs.map(Into::into).unwrap_or(mix.field_reverbs());
        mix.environment(reverbs, false)
    }
    pub fn resolve(&self, snapshot: &mut Snapshot) -> Result<Resolved> {
        self.validate_speech()?;
        let mut resolved = Bindings::capture(snapshot)?.resolve(
            snapshot,
            &self.music,
            &self.effects,
            &self.speech,
            self.speech_rates.keys(),
            &self.speech_rates,
        )?;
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

impl Snapshot {
    /// A playback clock belongs to the field or battle, never the source catalogue.
    pub(crate) fn capture_sound(
        &mut self,
        key: &sound::Key,
        rate: Option<u32>,
    ) -> Result<sound::Definition> {
        let mut source = self.capture_resource(key)?;
        if let sound::Definition::Voice { sample_rate, .. } = &mut source {
            *sample_rate = rate.or(*sample_rate);
        }
        Ok(source)
    }
}
