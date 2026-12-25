//! Resolve actor voice requests before activation, using named actor sounds.
use super::{lifecycle::victory_selection::ColetteState, model::ModelSource, party::Character};
use anyhow::{Context, Result};
use resonance_content::{battle_profile, battle_voice, prepared::Files};
use std::collections::BTreeMap;

pub use resonance_content::battle_voice::Sound;

#[derive(Debug, Clone, Copy)]
pub enum Phase {
    Chant,
    SelfChant,
    Fallback,
    Release,
}

/// Select applicable entry lines once; activation only chooses a live speaker and variation.
pub(crate) fn entry_lines<A>(
    voices: &battle_voice::Voices<A>,
    repeated: bool,
    major_enemy: bool,
    party_count: usize,
    enemy_count: usize,
    level_difference: i32,
) -> &[Option<A>] {
    let line = if repeated {
        &voices.repeated_encounter
    } else if major_enemy {
        &voices.major_enemy
    } else if enemy_count >= (party_count + 2).min(5) {
        &voices.outnumbered
    } else if level_difference <= -3 {
        &voices.stronger_enemies
    } else if level_difference >= 3 {
        &voices.weaker_enemies
    } else {
        return &voices.entry;
    };
    std::slice::from_ref(line)
}

/// Voice requests use the encounter's selected profiles.
type Key = resonance_content::sound::Key;
type Profile = battle_profile::Profile<Key>;
type Sequence = battle_profile::VoiceSequence<Key>;
pub struct Resolver<'a> {
    transformed: std::collections::BTreeSet<resonance_content::characters::Key>,
    party: &'a battle_profile::Table,
    enemies: BTreeMap<u8, &'a Profile>,
    sounds: resonance_content::resources::Catalogue<resonance_content::sound::Definition>,
    characters: resonance_content::resources::Catalogue<resonance_content::characters::Entry>,
    colette: ColetteState,
}
impl<'a> Resolver<'a> {
    pub fn new(
        files: &Files,
        party: &'a battle_profile::Table,
        enemies: impl IntoIterator<Item = (u8, &'a Profile)>,
    ) -> Result<Self> {
        Ok(Self {
            party,
            transformed: Default::default(),
            colette: ColetteState::Normal,
            enemies: enemies.into_iter().collect(),
            sounds: files
                .catalogue::<resonance_content::sound::Definition>()?
                .clone(),
            characters: files
                .catalogue::<resonance_content::characters::Entry>()?
                .clone(),
        })
    }

    pub fn with_colette_state(mut self, state: ColetteState) -> Self {
        self.colette = state;
        self
    }

    pub(super) fn with_battle_forms(mut self, members: &[resonance_events::party::Member]) -> Self {
        self.transformed = members
            .iter()
            .filter(|m| m.battle_form().is_some())
            .map(|m| m.character.clone())
            .collect();
        self
    }

    pub(super) fn transformed(&self, actor: &ModelSource) -> bool {
        matches!(actor, ModelSource::Party(id) if self.transformed.contains(id))
    }

    /// Only the original cast can speak fixed character lines. A form's own
    /// profile and authored attack cues are already bound to the new speaker.
    pub(super) fn select_original(
        &self,
        actor: ModelSource,
        select: impl FnOnce(&battle_voice::Voices<Key>) -> Option<Key>,
        resolve: impl FnMut(Sound) -> Result<Option<Sound>>,
    ) -> Result<Option<Sound>> {
        if self.transformed(&actor) {
            return Ok(None);
        }
        self.select(actor, select, resolve)
    }

    pub fn party_table(&self) -> &battle_profile::Table {
        self.party
    }
    pub fn profile(&self, actor: ModelSource) -> Result<&Profile> {
        match actor {
            ModelSource::Party(owner) => Ok(&self.party.member(&owner)?.profile),
            ModelSource::Enemy(slot) => self
                .enemies
                .get(&slot)
                .copied()
                .context("missing enemy voice profile"),
            _ => anyhow::bail!("voice binding requires actor profile"),
        }
    }
    pub(super) fn available_voices(
        &self,
        actor: &ModelSource,
    ) -> Result<Option<&battle_voice::Voices<Key>>> {
        if self.original_role(actor)? == Some(Character::Colette) && !self.colette.can_speak() {
            return Ok(None);
        }
        Ok(self.profile(actor.clone())?.voices.as_ref())
    }

    pub fn original_role(&self, actor: &ModelSource) -> Result<Option<super::party::Character>> {
        match actor {
            ModelSource::Party(owner) => Ok(self.characters.get(owner)?.native_role),
            _ => Ok(None),
        }
    }
    pub fn sound(&self, key: &Key, role: resonance_content::sound::Role) -> Result<Sound> {
        self.sounds
            .bind_sound(key, role)
            .with_context(|| format!("sound {key}"))
    }
    /// Original-game algorithms may request native selectors explicitly. An unvoiced
    /// source still suppresses these requests; authored selections use actual keys.
    pub fn absolute(
        &self,
        actor: ModelSource,
        line: Option<Sound>,
        mut resolve: impl FnMut(Sound) -> Result<Option<Sound>>,
    ) -> Result<Option<Sound>> {
        if self.available_voices(&actor)?.is_none() {
            return Ok(None);
        }
        line.map(&mut resolve).transpose().map(Option::flatten)
    }
    pub fn choice(
        &self,
        actor: ModelSource,
        mut choice: battle_voice::Choice,
        mut resolve: impl FnMut(Sound) -> Result<Option<Sound>>,
    ) -> Result<battle_voice::Choice> {
        choice.validate()?;
        for sound in &mut choice.sounds {
            *sound = self.absolute(actor.clone(), *sound, &mut resolve)?;
        }
        Ok(choice)
    }

    pub fn absolute_keyed(
        &self,
        actor: ModelSource,
        line: Option<&Key>,
        mut resolve: impl FnMut(Sound) -> Result<Option<Sound>>,
    ) -> Result<Option<Sound>> {
        if self.available_voices(&actor)?.is_none() {
            return Ok(None);
        }
        match line {
            Some(key) => resolve(self.sound(key, resonance_content::sound::Role::ActionVoice)?),
            None => Ok(None),
        }
    }
    pub fn select(
        &self,
        actor: ModelSource,
        select: impl FnOnce(&battle_voice::Voices<Key>) -> Option<Key>,
        mut resolve: impl FnMut(Sound) -> Result<Option<Sound>>,
    ) -> Result<Option<Sound>> {
        match self.available_voices(&actor)?.and_then(select) {
            Some(key) => resolve(self.sound(&key, resonance_content::sound::Role::ActionVoice)?),
            None => Ok(None),
        }
    }
    pub fn technique(
        &self,
        actor: ModelSource,
        technique: &resonance_content::arte::document::Key,
        phase: Phase,
        mut resolve: impl FnMut(Sound) -> Result<Option<Sound>>,
    ) -> Result<Option<Sound>> {
        let Some((sequence, _)) = self.sequence(actor, technique)? else {
            return Ok(None);
        };
        let key = match phase {
            Phase::Chant => &sequence.chant,
            Phase::SelfChant => &sequence.self_chant,
            Phase::Release => &sequence.release,
            Phase::Fallback => &sequence.fallback,
        };
        match key {
            Some(key) => resolve(self.sound(key, resonance_content::sound::Role::ActionVoice)?),
            None => Ok(None),
        }
    }
    pub fn chant(
        &self,
        actor: ModelSource,
        technique: &resonance_content::arte::document::Key,
        mut resolve: impl FnMut(Sound) -> Result<Option<Sound>>,
    ) -> Result<Option<(Sound, u16)>> {
        let Some((sequence, _)) = self.sequence(actor, technique)? else {
            return Ok(None);
        };
        for (key, ticks) in [
            (&sequence.chant, sequence.chant_ticks),
            (&sequence.fallback, sequence.fallback_ticks),
        ] {
            if let Some(key) = key
                && let Some(sound) =
                    resolve(self.sound(key, resonance_content::sound::Role::ActionVoice)?)?
            {
                return Ok(Some((sound, ticks)));
            }
        }
        Ok(None)
    }
    pub(crate) fn self_chant(
        &self,
        actor: ModelSource,
        technique: &resonance_content::arte::document::Key,
        mut resolve: impl FnMut(Sound) -> Result<Option<Sound>>,
    ) -> Result<Option<(Sound, u16)>> {
        let Some((sequence, default)) = self.sequence(actor, technique)? else {
            return Ok(None);
        };
        let Some(key) = &sequence.self_chant else {
            return Ok(None);
        };
        // Colette retains the spell's own chant and its usual fallback.
        if sequence.chant.as_ref() == Some(key) {
            return Ok(None);
        }
        let ticks = if default.chant.as_ref() == Some(key) {
            default.chant_ticks
        } else if sequence.fallback.as_ref() == Some(key) {
            sequence.fallback_ticks
        } else {
            sequence.chant_ticks
        };
        Ok(
            resolve(self.sound(key, resonance_content::sound::Role::ActionVoice)?)?
                .map(|sound| (sound, ticks)),
        )
    }

    pub(crate) fn fallback_chant(
        &self,
        actor: ModelSource,
        technique: &resonance_content::arte::document::Key,
        chant_ticks: u16,
        mut resolve: impl FnMut(Sound) -> Result<Option<Sound>>,
    ) -> Result<Option<(Sound, u16)>> {
        let Some((sequence, _)) = self.sequence(actor, technique)? else {
            return Ok(None);
        };
        let Some(key) = &sequence.fallback else {
            return Ok(None);
        };
        if sequence.fallback_ticks >= chant_ticks || sequence.chant.as_ref() == Some(key) {
            return Ok(None);
        }
        Ok(
            resolve(self.sound(key, resonance_content::sound::Role::ActionVoice)?)?
                .map(|sound| (sound, sequence.fallback_ticks)),
        )
    }

    fn sequence(
        &self,
        actor: ModelSource,
        technique: &resonance_content::arte::document::Key,
    ) -> Result<Option<(&Sequence, &Sequence)>> {
        let ModelSource::Party(owner) = &actor else {
            return Ok(None);
        };
        if self.available_voices(&actor)?.is_none() {
            return Ok(None);
        }
        let policy = &self.party.member(owner)?.casting_voices;
        Ok(Some((
            policy.techniques.get(technique).unwrap_or(&policy.default),
            &policy.default,
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_voices_prioritize_repeated_major_numerous_and_strength() {
        let voices = battle_voice::Voices {
            repeated_encounter: Some(Sound::Cue(1)),
            major_enemy: Some(Sound::Cue(2)),
            outnumbered: Some(Sound::Cue(3)),
            stronger_enemies: Some(Sound::Cue(4)),
            weaker_enemies: Some(Sound::Cue(5)),
            entry: [Some(Sound::Cue(6)); 3],
            ..Default::default()
        };
        for (repeated, major, enemies, difference, expected) in [
            (true, true, 5, -3, &voices.repeated_encounter),
            (false, true, 5, -3, &voices.major_enemy),
            (false, false, 5, -3, &voices.outnumbered),
            (false, false, 1, -100, &voices.stronger_enemies),
            (false, false, 1, 100, &voices.weaker_enemies),
        ] {
            assert_eq!(
                entry_lines(&voices, repeated, major, 3, enemies, difference),
                std::slice::from_ref(expected)
            );
        }
        assert_eq!(entry_lines(&voices, false, false, 3, 1, 0), &voices.entry);
    }
}
