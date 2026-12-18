//! Speculative player audio uses the same source owners and codecs as selected battles.
use super::*;
use resonance_content::{
    battle_audio::Selection, battle_effect::EffectOperation, battle_martial, battle_voice::Sound,
    sound::Role,
};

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
        for key in elements {
            self.audio.select_key(&mut selected, &key, Role::Effect)?;
        }
        sounds.extend(
            party
                .native_normals
                .values()
                .flat_map(|tracks| tracks.values())
                .flat_map(|attack| &attack.events)
                .flat_map(|(_, event)| event.sounds()),
        );
        let variants: BTreeSet<_> = party
            .martial_attacks
            .bindings
            .values()
            .flat_map(|rows| rows.iter())
            .map(|(_, binding)| (binding.member, binding.variant))
            .collect();
        sounds.extend(
            variants
                .into_iter()
                .filter_map(|(member, variant)| {
                    party
                        .martial_attacks
                        .variant(battle_martial::Binding { member, variant })
                        .ok()
                })
                .flat_map(battle_martial::Attack::sounds),
        );
        sounds.extend(
            self.scenes
                .values()
                .flat_map(|scene| scene.choreography.actions.values())
                .filter_map(|action| action.prepared().ok())
                .flat_map(battle_martial::Attack::sounds),
        );
        sounds.remove(&Sound::Cue(0));
        for sound in sounds {
            self.audio
                .collect(&mut selected, self.files.diagnostics(), sound)?;
        }
        Ok(selected)
    }
}
