//! Prepare contact sound tables and actor voice choices from the encounter files.
use super::{model::ModelSource, voice::Resolver};
use anyhow::Result;
use resonance_battle::{BattleFrame, ContactSource, Cue, Side, Sound};
use resonance_content::{items, sound::Role};
use std::collections::BTreeMap;
use symphonia_constants::BattleCue;

#[derive(Debug, Clone, Default)]
pub struct ContactVoices {
    pub hurt: [Option<Sound>; 2],
    pub defeat: Option<Sound>,
    pub alternate_defeat: Option<Sound>,
    pub enemy_defeated: Option<Sound>,
    pub alternate_enemy_defeated: Option<[Sound; 2]>,
    pub critical: Option<Sound>,
    pub guard: Option<Sound>,
    pub arte_guard_break: Option<Sound>,
    pub fifth_hit: Option<Sound>,
    pub half_hp: Option<Sound>,
    pub attack_nullified: Option<Sound>,
    pub weakness_exploited: Option<Sound>,
    pub interrupted_cast: Option<Sound>,
    pub alternate_interrupted_cast: Option<Sound>,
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
    pub weapons: BTreeMap<items::Key, Sound>,
    pub guard: Option<Sound>,
    pub guard_break: Option<Sound>,
    pub overlimit: Option<Sound>,
}

impl ContactAudio {
    /// Ordinary impacts only. The live scene handles guards and Over Limit.
    pub fn impact_sound(&self, frame: &BattleFrame, cue: &Cue) -> Option<Cue> {
        let Cue::Hit {
            source,
            owner,
            actor,
            position,
            element,
            contact_sound,
            ..
        } = *cue
        else {
            return None;
        };
        let attacker = &frame.actors[owner.index()];
        let sound = if let Some(sound) = contact_sound {
            sound
        } else if let Some(element) = element {
            self.elements[element as usize]?
        } else if attacker.side == Side::Party
            && !matches!(source, ContactSource::Projectile(_))
            && let Some(weapon) = &attacker.equipment.weapon
            && let Some(&sound) = self.weapons.get(weapon)
        {
            sound
        } else {
            self.actors.get(owner.index())?.neutral?
        };
        Some(Cue::Sound {
            actor,
            sound,
            position,
            priority: 1,
        })
    }
}

pub fn prepare(
    resolver: &Resolver<'_>,
    actors: &[ModelSource],
    mut resolve: impl FnMut(Sound) -> Result<Option<Sound>>,
) -> Result<ContactAudio> {
    let source = resolver.party_table();
    let mut prepared = Vec::with_capacity(actors.len());
    for actor in actors {
        let neutral = match actor {
            ModelSource::Party(owner) => {
                resolver.sound(&source.member(owner)?.contact_sound, Role::Effect)?
            }
            ModelSource::Enemy(_) => Sound::from(BattleCue::EnemyContact),
            _ => anyhow::bail!("contact audio requires actor profiles"),
        };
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
            alternate_enemy_defeated: select(|v| {
                Some(v.alternate_enemy_defeated.as_ref()?[0].clone())
            })?
            .zip(select(|v| {
                Some(v.alternate_enemy_defeated.as_ref()?[1].clone())
            })?)
            .map(|(a, b)| [a, b]),
            critical: select(|v| v.critical.clone())?,
            guard: select(|v| v.guard.clone())?,
            arte_guard_break: select(|v| v.arte_guard_break.clone())?,
            fifth_hit: select(|v| v.fifth_hit.clone())?,
            half_hp: select(|v| v.half_hp.clone())?,
            attack_nullified: select(|v| v.attack_nullified.clone())?,
            weakness_exploited: select(|v| v.weakness_exploited.clone())?,
            interrupted_cast: select(|v| v.interrupted_cast.clone())?,
            alternate_interrupted_cast: select(|v| v.alternate_interrupted_cast.clone())?,
            stunned: resolver.select_original(
                actor.clone(),
                |v| v.stunned.clone(),
                &mut resolve,
            )?,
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
        .map(|key| resolve(resolver.sound(key, Role::Effect)?))
        .collect::<Result<Vec<_>>>()?
        .try_into()
        .unwrap();
    let mut weapons = BTreeMap::new();
    for (weapon, key) in &source.weapon_contact_sounds {
        if let Some(sound) = resolve(resolver.sound(key, Role::Effect)?)? {
            weapons.insert(weapon.clone(), sound);
        }
    }
    Ok(ContactAudio {
        actors: prepared,
        elements,
        weapons,
        guard: resolve(Sound::from(BattleCue::Guard))?,
        guard_break: resolve(Sound::from(BattleCue::GuardBreak))?,
        overlimit: resolve(Sound::from(BattleCue::OverLimit))?,
    })
}
