//! Named actor speech and explicit audio references.
use serde::{Deserialize, Serialize};

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sound {
    Cue(u16),
    Stream(u16),
    /// Transient index into the canonical Sound catalogue, never authored or saved.
    #[serde(skip)]
    Named(u32),
}

impl From<symphonia_constants::BattleCue> for Sound {
    fn from(id: symphonia_constants::BattleCue) -> Self {
        Self::Cue(id.raw())
    }
}

impl From<symphonia_constants::BattleStream> for Sound {
    fn from(id: symphonia_constants::BattleStream) -> Self {
        Self::Stream(id.raw())
    }
}

/// Authored scene time is independent of the decoded audio clip's length.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
    symphonia_script::TryMap,
)]
pub struct TimedVoice<A = Sound> {
    pub sound: Option<A>,
    pub ticks: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields, bound(deserialize = "A: Deserialize<'de>"))]
#[derive(symphonia_script::TryMap)]
pub struct Voices<A = Sound> {
    pub hurt: [Option<A>; 2],
    pub defeat: Option<A>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternate_defeat: Option<A>,
    /// An enemy's line when the party loses the battle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enemy_victory: Option<A>,
    pub critical: Option<A>,
    pub guard: Option<A>,
    pub ally_defeated: [Option<A>; 2],
    pub unison_start: Option<A>,
    pub technique_command: Option<A>,
    pub item_use: Option<A>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acquisition: Option<A>,
    pub entry: [Option<A>; 3],
    pub major_enemy: Option<A>,
    pub outnumbered: Option<A>,
    pub weaker_enemies: Option<A>,
    pub stronger_enemies: Option<A>,
    pub repeated_encounter: Option<A>,
    /// Two variations for each ordinary celebration pose, in pose order.
    pub victory: Vec<[A; 2]>,
    pub interrupted_cast: Option<A>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enemy_defeated: Option<A>,
    pub escape_request: Option<A>,
    pub escape_success: Option<A>,
    pub escape_cancel: Option<A>,
    pub taunt: Option<A>,
    pub contact_recovery: Option<A>,
}

impl<A> Default for Voices<A> {
    fn default() -> Self {
        Self {
            hurt: [None, None],
            defeat: None,
            alternate_defeat: None,
            enemy_victory: None,
            enemy_defeated: None,
            critical: None,
            guard: None,
            ally_defeated: [None, None],
            unison_start: None,
            technique_command: None,
            item_use: None,
            acquisition: None,
            entry: [None, None, None],
            major_enemy: None,
            outnumbered: None,
            weaker_enemies: None,
            stronger_enemies: None,
            repeated_encounter: None,
            victory: Vec::new(),
            interrupted_cast: None,
            escape_request: None,
            escape_success: None,
            escape_cancel: None,
            taunt: None,
            contact_recovery: None,
        }
    }
}

impl<A> Voices<A> {
    /// All declared choices, before an encounter selects speakers or variations.
    pub fn iter(&self) -> impl Iterator<Item = &A> + '_ {
        let Self {
            hurt,
            defeat,
            alternate_defeat,
            enemy_victory,
            critical,
            guard,
            ally_defeated,
            unison_start,
            technique_command,
            item_use,
            acquisition,
            entry,
            major_enemy,
            outnumbered,
            weaker_enemies,
            stronger_enemies,
            repeated_encounter,
            victory,
            interrupted_cast,
            enemy_defeated,
            escape_request,
            escape_success,
            escape_cancel,
            taunt,
            contact_recovery,
        } = self;
        [
            defeat,
            alternate_defeat,
            enemy_victory,
            critical,
            guard,
            unison_start,
            technique_command,
            item_use,
            acquisition,
            major_enemy,
            outnumbered,
            weaker_enemies,
            stronger_enemies,
            repeated_encounter,
            interrupted_cast,
            enemy_defeated,
            escape_request,
            escape_success,
            escape_cancel,
            taunt,
            contact_recovery,
        ]
        .into_iter()
        .flatten()
        .chain(hurt.iter().chain(ally_defeated).chain(entry).flatten())
        .chain(victory.iter().flatten())
    }

    pub fn sounds(&self) -> impl Iterator<Item = A> + '_
    where
        A: Copy,
    {
        self.iter().copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declared_choices_keep_recorded_and_streamed_audio_distinct() {
        let voices = Voices {
            hurt: [Some(Sound::Cue(1)), Some(Sound::Stream(1))],
            defeat: Some(Sound::Cue(2)),
            entry: [None, Some(Sound::Stream(3)), Some(Sound::Cue(4))],
            victory: vec![[Sound::Cue(5), Sound::Stream(6)]],
            ..Default::default()
        };
        let sounds: std::collections::BTreeSet<_> = voices.sounds().collect();
        assert_eq!(
            sounds,
            [
                Sound::Cue(1),
                Sound::Cue(2),
                Sound::Cue(4),
                Sound::Cue(5),
                Sound::Stream(1),
                Sound::Stream(3),
                Sound::Stream(6)
            ]
            .into_iter()
            .collect()
        );
    }
}
