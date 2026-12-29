//! Speculative player audio uses the same source owners and codecs as selected battles.
use super::*;
use resonance_content::{
    action::TechniqueTrack, battle_audio::Selection, battle_effect::EffectOperation,
    battle_voice::Sound, sound::Role,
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
        sounds.extend(
            self.banks
                .values()
                .flat_map(|bank| bank.programs.iter().flatten())
                .filter_map(|event| match event.operation {
                    EffectOperation::Sound { id, .. } => Some(Sound::Cue(id)),
                    _ => None,
                }),
        );

        let party = &self.rules.party;
        for member in party.members.values() {
            self.audio
                .select_key(&mut selected, &member.contact_sound, Role::Effect)?;
            if let Some(guard) = &member.special_guard {
                self.audio
                    .select_key(&mut selected, &guard.sound, Role::Effect)?;
                if let Some(line) = &guard.voice {
                    self.audio
                        .select_key(&mut selected, line, Role::ActionVoice)?;
                }
            }
            for key in member
                .profile
                .voices
                .iter()
                .flat_map(|voices| voices.iter())
                .chain(member.overlimit_voice.iter())
            {
                self.audio
                    .select_key(&mut selected, key, Role::ActionVoice)?;
            }
            for sequence in std::iter::once(&member.casting_voices.default)
                .chain(member.casting_voices.techniques.values())
            {
                for key in [
                    &sequence.chant,
                    &sequence.self_chant,
                    &sequence.release,
                    &sequence.fallback,
                ]
                .into_iter()
                .flatten()
                {
                    self.audio
                        .select_key(&mut selected, key, Role::ActionVoice)?;
                }
            }
        }
        let elements: [resonance_content::sound::Key; 8] =
            party.elemental_contact_sounds.clone().into();
        for key in elements.iter().chain(party.weapon_contact_sounds.values()) {
            self.audio.select_key(&mut selected, key, Role::Effect)?;
        }
        let actions = self
            .files
            .catalogue::<resonance_content::action::Definition>()?;
        for key in &self.actions {
            use resonance_content::action::Execution;
            match &actions.get(key)?.execution {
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
                    if let resonance_content::action::Release::Resident { spell } = release.as_ref()
                    {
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
