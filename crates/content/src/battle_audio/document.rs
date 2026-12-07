//! Metadata-only battle selection uses the same catalogue and playback bank as fields.
use super::{Selection, spatial_controls};
use crate::{
    battle_voice::Sound,
    diagnostics::Diagnostics,
    field_audio::{
        document::{Bindings, Resolved, SpeechRates, validate_rates},
        mix::{Environment, Mix},
    },
    library::Snapshot,
    music,
    resources::Catalogue as Resources,
    sound,
};
use anyhow::{Result, ensure};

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
    pub effect_spatial: [f32; 5],
    pub voice_spatial: [f32; 5],
    pub scene_mix: Option<SceneMix>,
}
pub struct Catalogue {
    pub definition: Definition,
    pub audio: Environment,
    pub sounds: Resources<sound::Definition>,
    pub music: Resources<music::Definition>,
    pub bindings: Bindings,
}
impl Catalogue {
    pub fn capture(snapshot: &mut Snapshot, cancelled: &impl Fn() -> bool) -> Result<Self> {
        ensure!(!cancelled(), "battle audio catalogue cancelled");
        let definition = snapshot.capture_document::<Definition>(PATH)?;
        definition.validate()?;
        let sounds = snapshot.catalogue::<sound::Definition>()?.clone();
        for key in definition.speech_rates.keys() {
            sound::Role::RecordedVoice.require(sounds.get(key)?)?;
        }
        let mix = Mix::read(snapshot)?;
        let reverbs = definition
            .reverbs
            .map(Into::into)
            .unwrap_or(mix.battle_reverbs());
        Ok(Self {
            definition,
            audio: mix.environment(reverbs, true)?,
            sounds,
            music: snapshot.catalogue::<music::Definition>()?.clone(),
            bindings: Bindings::capture(snapshot)?,
        })
    }
    /// A clock belongs to this use, never to the shared resource catalogue.
    pub fn capture_sound(
        &self,
        key: &sound::Key,
        snapshot: &mut Snapshot,
    ) -> Result<sound::Definition> {
        snapshot.capture_sound(key, self.definition.speech_rates.get(key).copied())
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
        self.bindings.clone().resolve(
            snapshot,
            &selected.music,
            &selected.sounds,
            &selected.voices,
            &selected.streams,
            &self.definition.speech_rates,
        )
    }
}
impl Resources<sound::Definition> {
    pub fn bind_sound(&self, key: &sound::Key, role: sound::Role) -> Result<Sound> {
        let index = self.resolve(key)?;
        role.require(&self.entry(index)?.1)?;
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
        role.require(source)?;
        let bank = if source.is_effect() {
            &mut self.sounds
        } else {
            &mut self.streams
        };
        bank.insert(key.clone());
        Ok(())
    }
}
impl Definition {
    pub fn validate(&self) -> Result<()> {
        spatial_controls(self.effect_spatial)?;
        spatial_controls(self.voice_spatial)?;
        if let Some(mix) = self.scene_mix {
            requirements!("battle scene mix percentages must be in 0..=100" =>
                mix.music_percent <= 100, mix.other_voice_percent <= 100
            );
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
