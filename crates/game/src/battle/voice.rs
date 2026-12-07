//! Resolve actor voice requests before activation, using named actor sounds.
use super::{lifecycle::victory_selection::ColetteState, model::ModelSource, party::Character};
use anyhow::{Context, Result};
use resonance_content::{arte, battle_profile, battle_voice, prepared::Files, sound::Role};
use std::{borrow::Borrow, collections::BTreeMap};

pub use resonance_content::battle_voice::Sound;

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

/// Chants carry their playback time so battle can schedule the start of each line.
#[derive(Default)]
pub struct CastingLines {
    pub chant: Option<(Sound, u16)>,
    pub self_chant: Option<(Sound, u16)>,
    pub fallback: Option<(Sound, u16)>,
    pub release: Option<Sound>,
}

pub struct Resolver<'a> {
    members: &'a [resonance_events::party::Member],
    party: &'a battle_profile::Table,
    enemies: BTreeMap<u8, &'a Profile>,
    sounds: &'a resonance_content::resources::Catalogue<resonance_content::sound::Definition>,
    characters: &'a resonance_content::resources::Catalogue<resonance_content::characters::Entry>,
    colette: ColetteState,
}
impl<'a> Resolver<'a> {
    pub fn new(
        files: &'a Files,
        party: &'a battle_profile::Table,
        enemies: impl IntoIterator<Item = (u8, &'a Profile)>,
    ) -> Result<Self> {
        Ok(Self {
            party,
            members: &[],
            colette: ColetteState::Normal,
            enemies: enemies.into_iter().collect(),
            sounds: files.catalogue()?,
            characters: files.catalogue()?,
        })
    }

    pub fn with_colette_state(mut self, state: ColetteState) -> Self {
        self.colette = state;
        self
    }

    pub(super) fn with_battle_forms(
        mut self,
        members: &'a [resonance_events::party::Member],
    ) -> Self {
        self.members = members;
        self
    }

    /// Transformed speakers use their own authored cues. Fixed character
    /// lines such as an item discovery belong to the original cast.
    pub(super) fn transformed(&self, actor: &ModelSource) -> bool {
        matches!(actor, ModelSource::Party(id) if self.members.iter().any(|m| &m.character == id && m.battle_form().is_some()))
    }

    pub fn party_table(&self) -> &battle_profile::Table {
        self.party
    }
    pub fn profile(&self, actor: impl Borrow<ModelSource>) -> Result<&Profile> {
        match actor.borrow() {
            ModelSource::Party(owner) => Ok(&self.party.member(owner)?.profile),
            ModelSource::Enemy(slot) => self
                .enemies
                .get(slot)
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
        Ok(self.profile(actor)?.voices.as_ref())
    }

    pub fn original_role(&self, actor: &ModelSource) -> Result<Option<super::party::Character>> {
        match actor {
            ModelSource::Party(owner) => Ok(self.characters.get(owner)?.native_role),
            _ => Ok(None),
        }
    }
    pub fn sound(&self, key: &Key, role: Role) -> Result<Sound> {
        self.sounds
            .bind_sound(key, role)
            .with_context(|| format!("sound {key}"))
    }
    /// Original-game algorithms may request native selectors explicitly. An unvoiced
    /// source still suppresses these requests; authored selections use actual keys.
    pub fn absolute(
        &self,
        actor: impl Borrow<ModelSource>,
        line: Option<Sound>,
        mut resolve: impl FnMut(Sound) -> Result<Option<Sound>>,
    ) -> Result<Option<Sound>> {
        if self.available_voices(actor.borrow())?.is_none() {
            return Ok(None);
        }
        line.map(&mut resolve).transpose().map(Option::flatten)
    }
    /// A keyed line is only resolved after admitting the speaker. This keeps
    /// silent profiles from introducing dependencies on unused sound files.
    pub(super) fn line(
        &self,
        key: Option<&Key>,
        mut resolve: impl FnMut(Sound) -> Result<Option<Sound>>,
    ) -> Result<Option<Sound>> {
        match key {
            Some(key) => resolve(self.sound(key, Role::ActionVoice)?),
            None => Ok(None),
        }
    }

    pub fn absolute_keyed(
        &self,
        actor: impl Borrow<ModelSource>,
        line: Option<&Key>,
        resolve: impl FnMut(Sound) -> Result<Option<Sound>>,
    ) -> Result<Option<Sound>> {
        self.line(self.available_voices(actor.borrow())?.and(line), resolve)
    }
    pub fn select(
        &self,
        actor: ModelSource,
        select: impl FnOnce(&battle_voice::Voices<Key>) -> Option<Key>,
        resolve: impl FnMut(Sound) -> Result<Option<Sound>>,
    ) -> Result<Option<Sound>> {
        self.line(
            self.available_voices(&actor)?.and_then(select).as_ref(),
            resolve,
        )
    }

    /// Select one sequence for all casting lines. Enemy actions supply their own voices.
    pub fn casting_lines(
        &self,
        actor: &ModelSource,
        technique: &arte::document::Key,
        rule: &arte::Definition,
        explicit_release: Option<Sound>,
        mut resolve: impl FnMut(Sound) -> Result<Option<Sound>>,
    ) -> Result<CastingLines> {
        let mut lines = CastingLines::default();
        let ModelSource::Party(owner) = actor else {
            return Ok(lines);
        };
        if self.available_voices(actor)?.is_none() {
            return Ok(lines);
        }
        let policy = &self.party.member(owner)?.casting_voices;
        let default = &policy.default;
        let sequence = policy.techniques.get(technique).unwrap_or(default);
        let mut bind = |key| resolve(self.sound(key, Role::ActionVoice)?);
        for (key, ticks) in [
            (&sequence.chant, sequence.chant_ticks),
            (&sequence.fallback, sequence.fallback_ticks),
        ] {
            if let Some(key) = key
                && let Some(sound) = bind(key)?
            {
                lines.chant = Some((sound, ticks));
                break;
            }
        }
        // A self-target line identical to the usual chant keeps its ordinary fallback.
        if rule.capabilities.target == arte::TechniqueTarget::Ally
            && let Some(key) = &sequence.self_chant
            && sequence.chant.as_ref() != Some(key)
        {
            let ticks = if default.chant.as_ref() == Some(key) {
                default.chant_ticks
            } else if sequence.fallback.as_ref() == Some(key) {
                sequence.fallback_ticks
            } else {
                sequence.chant_ticks
            };
            lines.self_chant = bind(key)?.map(|sound| (sound, ticks));
        }
        if rule.casting.fallback_when_idle
            && let Some((_, ticks)) = lines.chant
            && let Some(key) = &sequence.fallback
            && sequence.fallback_ticks < ticks
            && sequence.chant.as_ref() != Some(key)
        {
            lines.fallback = bind(key)?.map(|sound| (sound, sequence.fallback_ticks));
        }
        if explicit_release.is_none()
            && let Some(key) = &sequence.release
        {
            lines.release = bind(key)?;
        }
        Ok(lines)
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
