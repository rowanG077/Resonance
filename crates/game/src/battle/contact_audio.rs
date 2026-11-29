//! Prepare contact sound tables and actor voice choices from the encounter files.
use super::{model::ModelSource, party::Character, voice::Resolver};
use anyhow::Result;
use resonance_battle::Sound;
use symphonia_constants::BattleCue;

#[derive(Debug, Clone, Default)]
pub struct ContactVoices {
    pub hurt: [Option<Sound>; 2],
    pub defeat: Option<Sound>,
    pub alternate_defeat: Option<Sound>,
    pub enemy_defeated: Option<Sound>,
    pub critical: Option<Sound>,
    pub guard: Option<Sound>,
    pub interrupted_cast: Option<Sound>,
    pub stunned: Option<Sound>,
}

#[derive(Debug, Clone)]
pub struct ContactActorAudio {
    pub neutral: Option<Sound>,
    pub voices: ContactVoices,
}

#[derive(Debug, Clone)]
pub struct ContactAudio {
    pub actors: Vec<ContactActorAudio>,
    pub elements: [Option<Sound>; 8],
    pub guard: Option<Sound>,
    pub guard_break: Option<Sound>,
    pub overlimit: Option<Sound>,
}

pub fn prepare(
    resolver: &Resolver<'_>,
    actors: &[ModelSource],
    mut resolve: impl FnMut(Sound) -> Result<Option<Sound>>,
) -> Result<ContactAudio> {
    let source = resolver.party_table();
    let mut prepared = Vec::with_capacity(actors.len());
    for actor in actors.iter().cloned() {
        let neutral = match &actor {
            ModelSource::Party(owner) => resolver.sound(
                &source.member(owner)?.contact_sound,
                resonance_content::sound::Role::Effect,
            )?,
            ModelSource::Enemy(_) => Sound::from(BattleCue::EnemyContact),
            _ => anyhow::bail!("contact audio requires actor profiles"),
        };
        let colette = resolver.original_role(&actor)? == Some(Character::Colette);
        let mut select = |field: fn(
            &resonance_content::battle_voice::Voices<resonance_content::sound::Key>,
        ) -> Option<resonance_content::sound::Key>| {
            resolver.select(actor.clone(), field, &mut resolve)
        };
        let voices = ContactVoices {
            hurt: [
                select(|v| v.hurt[0].clone())?,
                select(|v| v.hurt[1].clone())?,
            ],
            defeat: select(|v| v.defeat.clone())?,
            alternate_defeat: select(|v| v.alternate_defeat.clone())?,
            enemy_defeated: select(|v| v.enemy_defeated.clone())?,
            critical: select(|v| v.critical.clone())?,
            guard: select(|v| v.guard.clone())?,
            interrupted_cast: select(|v| v.interrupted_cast.clone())?,
            stunned: if colette {
                resolver.absolute(
                    actor.clone(),
                    Some(Sound::from(BattleCue::ColetteStunned)),
                    &mut resolve,
                )?
            } else {
                None
            },
        };
        prepared.push(ContactActorAudio {
            neutral: resolve(neutral)?,
            voices,
        });
    }
    let elements: [resonance_content::sound::Key; 8] =
        source.elemental_contact_sounds.clone().into();
    let elements = elements
        .iter()
        .map(|key| resolve(resolver.sound(key, resonance_content::sound::Role::Effect)?))
        .collect::<Result<Vec<_>>>()?
        .try_into()
        .unwrap();
    Ok(ContactAudio {
        actors: prepared,
        elements,
        guard: resolve(Sound::from(BattleCue::Guard))?,
        guard_break: resolve(Sound::from(BattleCue::GuardBreak))?,
        overlimit: resolve(Sound::from(BattleCue::OverLimit))?,
    })
}
