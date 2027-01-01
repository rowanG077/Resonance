//! Metadata-only battle selection uses the same catalogue and playback bank as fields.
use super::SpatialControls;
use crate::prelude::*;
use crate::{
    battle_voice::Sound,
    field_audio::{
        Selection,
        document::{Bindings, Resolved, SpeechRates, validate_rates},
        mix::{Environment, Mix},
    },
    music,
    resources::Catalogue as Resources,
    sound,
};

pub const PATH: &str = "battle/audio.jsonc";

#[symphonia_script::asset(strict, Copy)]
pub struct SceneMix {
    pub music_percent: u8,
    pub fade_ms: u16,
    pub other_voice_percent: u8,
}

#[symphonia_script::asset(sparse(speech_rates), omit_none, strict)]
pub struct Definition {
    #[asset_schema(as = "std::collections::BTreeMap<sound::RecordedKey, u32>")]
    pub speech_rates: SpeechRates,
    pub reverbs: Option<crate::field_audio::reverb::Presets>,
    pub effect_spatial: SpatialControls,
    pub voice_spatial: SpatialControls,
    pub scene_mix: Option<SceneMix>,
}
pub struct Catalogue {
    pub definition: Definition,
    pub audio: Environment,
    pub sounds: Resources<sound::Definition>,
    pub music: Resources<music::Definition>,
    pub bindings: Bindings,
}
impl Bindings {
    /// Resolve native selectors before publishing an action or binding a playback slot.
    pub fn battle_sound(&self, sound: Sound) -> Result<(&sound::Key, sound::Role)> {
        Ok(match sound {
            Sound::Cue(id) => (self.sounds.target(id.into())?, sound::Role::Effect),
            Sound::Stream(id) => (self.voices.target(id.into())?, sound::Role::RecordedVoice),
            Sound::Named(_) => anyhow::bail!("prepared sound in native battle input"),
        })
    }
}
impl Catalogue {
    pub fn capture(snapshot: &mut Snapshot) -> Result<Self> {
        let definition = snapshot.capture_document::<Definition>(PATH)?;
        let mix = Mix::read(snapshot)?;
        let reverbs = definition
            .reverbs
            .map(Into::into)
            .unwrap_or(mix.battle_reverbs());
        Ok(Self {
            definition,
            audio: mix.environment(reverbs, true)?,
            sounds: snapshot.catalogue::<sound::Definition>()?.clone(),
            music: snapshot.catalogue::<music::Definition>()?.clone(),
            bindings: Bindings::capture(snapshot)?,
        })
    }
    pub fn bind(&self, key: &sound::Key, role: sound::Role) -> Result<Sound> {
        self.sounds.bind_sound(key, role)
    }
    pub fn collect(&self, selected: &mut Selection, sound: Sound) -> Result<Option<Sound>> {
        let (index, role) = match sound {
            Sound::Named(index) => (index as usize, sound::Role::ActionVoice),
            native => {
                let (key, role) = self.bindings.battle_sound(native)?;
                (self.sounds.resolve(key)?, role)
            }
        };
        let (key, source) = self.sounds.entry(index)?;
        let bound = Sound::Named(u32::try_from(index)?);
        selected.include(key, source, role)?;
        Ok(Some(bound))
    }
    pub fn select(&self, selected: &Selection, snapshot: &mut Snapshot) -> Result<Resolved> {
        selected.resolve(
            snapshot,
            self.bindings.clone(),
            &self.definition.speech_rates,
        )
    }
}
impl Resources<sound::Definition> {
    pub fn bind_sound(&self, key: &sound::Key, role: sound::Role) -> Result<Sound> {
        let (index, source) = self.lookup(key)?;
        role.require(source)?;
        Ok(Sound::Named(u32::try_from(index)?))
    }
}
impl Selection {
    /// Include named lines from one namespace. Concrete effect references have
    /// already passed schema admission. An action voice can use either codec.
    pub fn include_named<'a>(
        &mut self,
        library: &crate::library::Library,
        keys: impl IntoIterator<Item = &'a sound::Key>,
    ) -> Result<()> {
        for key in keys {
            self.include(key, library.entry(key)?, sound::Role::ActionVoice)?;
        }
        Ok(())
    }

    fn include(
        &mut self,
        key: &sound::Key,
        source: &sound::Definition,
        role: sound::Role,
    ) -> Result<()> {
        role.require(source)?;
        use sound::Role::*;
        self.add(
            key.clone(),
            if source.is_effect() {
                Effect
            } else {
                RecordedVoice
            },
        );
        Ok(())
    }
}
impl Definition {
    pub fn validate(&self) -> Result<()> {
        self.effect_spatial.validate().context("effect_spatial")?;
        self.voice_spatial.validate().context("voice_spatial")?;
        if let Some(mix) = self.scene_mix {
            (mix.music_percent <= 100 && mix.other_voice_percent <= 100)
                .require("battle scene mix percentages must be in 0..=100")?;
        }
        validate_rates(&self.speech_rates, "$")
    }
}
pub fn register(registry: &mut crate::resources::Registry) -> Result<()> {
    registry
        .document("battle_audio", PATH, "assets::BattleAudio")?
        .validate(Definition::validate);
    Ok(())
}
