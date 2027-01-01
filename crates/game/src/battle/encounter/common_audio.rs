//! Speculative player audio uses the same source owners and codecs as selected battles.
use super::*;
use resonance_content::{
    battle_effect::EffectOperation, battle_voice::Sound, field_audio::Selection,
};

impl Common {
    /// Classify common native and authored sounds once before warming either decoder.
    pub fn audio_selection(&self) -> Result<Selection> {
        let mut selected = self.extra_sounds.clone();
        let mut sounds = crate::battle::audio::common_sounds().collect::<BTreeSet<_>>();
        for bank in self.effect_banks() {
            for event in bank.programs.iter().flatten() {
                if let EffectOperation::Sound { id, .. } = event.operation {
                    sounds.insert(Sound::Cue(id));
                }
            }
        }
        sounds.extend(&self.action_cues);
        for track in self
            .scenes
            .values()
            .flat_map(|scene| scene.choreography.actions.values())
            .filter_map(|action| action.prepared().ok())
        {
            sounds.extend(track.events.iter().flat_map(|(_, event)| event.sounds()));
            sounds.extend(
                track
                    .shockwaves
                    .iter()
                    .filter_map(|pulse| pulse.hit.sound.map(Sound::Cue)),
            );
        }
        sounds.remove(&Sound::Cue(0));
        for sound in sounds {
            self.audio.collect(&mut selected, sound)?;
        }
        Ok(selected)
    }
}
