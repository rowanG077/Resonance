//! Speculative player audio uses the same source owners and codecs as selected battles.
use super::*;
use resonance_content::{
    action::{Execution, Release, TechniqueTrack},
    battle_audio::Selection,
    battle_effect::EffectOperation,
    battle_voice::Sound,
    sound::Role,
};

fn event_sounds(
    events: &[(u16, resonance_content::battle_normal::Event)],
) -> impl Iterator<Item = Sound> + '_ {
    events.iter().flat_map(|(_, event)| event.sounds())
}

impl Common {
    /// Classify common native and authored sounds once before warming either decoder.
    pub fn audio_selection(&self) -> Result<Selection> {
        let mut selected = self.extra_sounds.clone();
        let mut sounds = crate::battle::audio::common_sounds().collect::<BTreeSet<_>>();
        for bank in self.banks.values() {
            for event in bank.programs.iter().flatten() {
                if let EffectOperation::Sound { id, .. } = event.operation {
                    sounds.insert(Sound::Cue(id));
                }
            }
        }
        let mut bind = |key: &resonance_content::sound::Key, role| {
            self.audio.select_key(&mut selected, key, role)
        };
        let party = &self.rules.party;
        for member in party.members.values() {
            bind(&member.contact_sound, Role::Effect)?;
            if let Some(guard) = &member.special_guard {
                bind(&guard.sound, Role::Effect)?;
                if let Some(key) = &guard.voice {
                    bind(key, Role::ActionVoice)?;
                }
            }
            for key in member
                .profile
                .voices
                .iter()
                .flat_map(|voices| voices.iter())
                .chain(member.overlimit_voice.iter())
            {
                bind(key, Role::ActionVoice)?;
            }
            let casting = &member.casting_voices;
            for line in std::iter::once(&casting.default).chain(casting.techniques.values()) {
                for key in [&line.chant, &line.self_chant, &line.release, &line.fallback]
                    .into_iter()
                    .flatten()
                {
                    bind(key, Role::ActionVoice)?;
                }
            }
        }
        let elements: [resonance_content::sound::Key; 8] =
            party.elemental_contact_sounds.clone().into();
        for key in elements.iter().chain(party.weapon_contact_sounds.values()) {
            bind(key, Role::Effect)?;
        }
        for action in self.actions.values() {
            match &action.execution {
                Execution::Normal { track } => sounds.extend(event_sounds(&track.events)),
                Execution::Opener { track } => sounds.extend(event_sounds(&track.events)),
                Execution::Technique {
                    track,
                    variants,
                    alternates,
                    ..
                } => {
                    sounds.extend(
                        std::iter::once(track.as_ref())
                            .chain(variants.values())
                            .chain(alternates.values())
                            .flat_map(TechniqueTrack::sounds),
                    );
                }
                Execution::Cast { release } => {
                    if let Release::Resident { spell } = release.as_ref() {
                        sounds.extend(spell.sound);
                        sounds.extend(
                            spell
                                .hits
                                .iter()
                                .filter_map(|hit| hit.sound.map(Sound::Cue)),
                        );
                    }
                }
                _ => {}
            }
        }
        for track in self
            .scenes
            .values()
            .flat_map(|scene| scene.choreography.actions.values())
            .filter_map(|action| action.prepared().ok())
        {
            sounds.extend(event_sounds(&track.events));
            sounds.extend(
                track
                    .shockwaves
                    .iter()
                    .filter_map(|pulse| pulse.hit.sound.map(Sound::Cue)),
            );
        }
        sounds.remove(&Sound::Cue(0));
        for sound in sounds {
            self.audio
                .collect(&mut selected, self.files.diagnostics(), sound)?;
        }
        Ok(selected)
    }
}
