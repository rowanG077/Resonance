//! Places select stable resource keys; original selectors are explicit adapters.
use super::mix::{Environment, Mix};
use crate::prelude::*;
use crate::{music, resources::NativeBindings, sound};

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

/// One bank request for battle, field, skit and world playback. A script
/// can name either kind of sound. Native effects and recordings have narrower
/// requirements, even when the same key has already been requested by a script.
#[symphonia_script::asset(strict, Default)]
pub struct Selection {
    #[asset_schema(as = "BTreeSet<sound::EffectKey>")]
    pub sounds: BTreeSet<sound::Key>,
    #[asset_schema(as = "BTreeSet<sound::RecordedKey>")]
    pub streams: BTreeSet<sound::Key>,
    #[serde(default)]
    pub voices: BTreeSet<sound::Key>,
    pub music: BTreeSet<music::Key>,
}

impl Selection {
    pub fn is_empty(&self) -> bool {
        self.music.is_empty()
            && self.sounds.is_empty()
            && self.voices.is_empty()
            && self.streams.is_empty()
    }

    pub fn extend(&mut self, other: &Self) {
        self.sounds.extend(other.sounds.iter().cloned());
        self.streams.extend(other.streams.iter().cloned());
        self.voices.extend(other.voices.iter().cloned());
        self.music.extend(other.music.iter().cloned());
    }

    pub fn script_asset(
        &mut self,
        library: &crate::library::Library,
        family: &str,
        key: &str,
    ) -> Result<()> {
        match family {
            "sound" => self.voices.insert(library.catalogue()?.named(key)?.clone()),
            "music" => self.music.insert(library.catalogue()?.named(key)?.clone()),
            _ => return Ok(()),
        };
        Ok(())
    }

    pub fn add(&mut self, key: sound::Key, role: sound::Role) {
        match role {
            sound::Role::Effect => &mut self.sounds,
            sound::Role::RecordedVoice => &mut self.streams,
            sound::Role::ActionVoice => &mut self.voices,
        }
        .insert(key);
    }

    pub fn resolve(
        &self,
        snapshot: &mut Snapshot,
        bindings: Bindings,
        rates: &SpeechRates,
    ) -> Result<Resolved> {
        bindings.select(
            snapshot,
            &self.music,
            &self.sounds,
            &self.voices,
            &self.streams,
            rates,
        )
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
    /// Keep a view of admitted resources. Capturing the owners up front
    /// prevents a later overlay from changing a playing scene's selection.
    fn select<'a>(
        self,
        snapshot: &mut Snapshot,
        music: &BTreeSet<music::Key>,
        effects: &BTreeSet<sound::Key>,
        voices: impl IntoIterator<Item = &'a sound::Key>,
        streams: impl IntoIterator<Item = &'a sound::Key>,
        rates: &SpeechRates,
    ) -> Result<Resolved> {
        let library = snapshot.library().clone();
        let music = library.catalogue()?.select(music.iter().cloned())?;
        for (key, _) in music.iter() {
            snapshot.resource(key)?;
        }
        let mut keys = Vec::new();
        let mut speech_rates = SpeechRates::new();
        use sound::Role::*;
        for (key, role) in effects
            .iter()
            .map(|key| (key, Effect))
            .chain(voices.into_iter().map(|key| (key, ActionVoice)))
            .chain(streams.into_iter().map(|key| (key, RecordedVoice)))
        {
            snapshot.read(&key.entry_path(), crate::preparation::JSON_LIMIT)?;
            sound::require_role(&library, key, role)?;
            if let Some(rate) = rates.get(key) {
                speech_rates.insert(key.clone(), *rate);
            }
            keys.push(key.clone());
        }
        Ok(Resolved {
            bindings: self,
            music,
            sounds: library.catalogue()?.select(keys)?,
            speech_rates,
        })
    }
}

/// A playback clock belongs to this selection, never to the shared source.
#[derive(Clone, Default)]
pub struct Resolved {
    pub music: Catalogue<music::Definition>,
    pub sounds: Catalogue<sound::Definition>,
    pub speech_rates: SpeechRates,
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
            (!self.speech.contains(key))
                .require_with(|| format!("duplicate speech binding {key}"))?;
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
        let bindings = Bindings::capture(snapshot)?;
        // The battle transition plays this cue directly. Older fields can map
        // it to either kind of sound, so retain the ordinary action-voice policy.
        let battle = bindings
            .sounds
            .find(super::ServiceCue::BattleEntry as u32)
            .cloned();
        let voices = self.speech.iter().chain(&battle);
        bindings.select(
            snapshot,
            &self.music,
            &self.effects,
            voices,
            self.speech_rates.keys(),
            &self.speech_rates,
        )
    }
}
