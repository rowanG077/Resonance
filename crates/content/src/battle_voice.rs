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

/// Choose one line when its action executes; an absent line is intentional silence.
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
#[serde(deny_unknown_fields)]
pub struct Choice<A = Sound> {
    pub sounds: [Option<A>; 2],
    pub first_chance: u8,
}

impl<A> Choice<A> {
    pub fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(self.first_chance <= 100, "voice probability exceeds 100");
        Ok(())
    }

    /// `roll` is in 0..100.
    pub fn select(&self, roll: u8) -> Option<A>
    where
        A: Copy,
    {
        self.sounds[usize::from(roll >= self.first_chance)]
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arte_guard_break: Option<A>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fifth_hit: Option<A>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub half_hp: Option<A>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attack_nullified: Option<A>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weakness_exploited: Option<A>,
    pub ally_defeated: [Option<A>; 2],
    pub unison_start: Option<A>,
    pub technique_command: Option<A>,
    pub item_use: Option<A>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_for_ally: Option<A>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aid_received: Option<A>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub healing_target_lost: Option<A>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acquisition: Option<A>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charge: Option<A>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charge_failed: Option<A>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stunned: Option<A>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_discovery: Option<A>,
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
    pub alternate_interrupted_cast: Option<A>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enemy_defeated: Option<A>,
    /// Half the time, choose equally between these two takes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternate_enemy_defeated: Option<[A; 2]>,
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
            alternate_enemy_defeated: None,
            critical: None,
            guard: None,
            arte_guard_break: None,
            fifth_hit: None,
            half_hp: None,
            attack_nullified: None,
            weakness_exploited: None,
            ally_defeated: [None, None],
            unison_start: None,
            technique_command: None,
            item_use: None,
            item_for_ally: None,
            aid_received: None,
            healing_target_lost: None,
            acquisition: None,
            charge: None,
            charge_failed: None,
            stunned: None,
            item_discovery: None,
            entry: [None, None, None],
            major_enemy: None,
            outnumbered: None,
            weaker_enemies: None,
            stronger_enemies: None,
            repeated_encounter: None,
            victory: Vec::new(),
            interrupted_cast: None,
            alternate_interrupted_cast: None,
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
            arte_guard_break,
            fifth_hit,
            half_hp,
            attack_nullified,
            weakness_exploited,
            ally_defeated,
            unison_start,
            technique_command,
            item_use,
            item_for_ally,
            aid_received,
            healing_target_lost,
            acquisition,
            charge,
            charge_failed,
            stunned,
            item_discovery,
            entry,
            major_enemy,
            outnumbered,
            weaker_enemies,
            stronger_enemies,
            repeated_encounter,
            victory,
            interrupted_cast,
            alternate_interrupted_cast,
            enemy_defeated,
            alternate_enemy_defeated,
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
            arte_guard_break,
            fifth_hit,
            half_hp,
            attack_nullified,
            weakness_exploited,
            unison_start,
            technique_command,
            item_use,
            item_for_ally,
            aid_received,
            healing_target_lost,
            acquisition,
            charge,
            charge_failed,
            stunned,
            item_discovery,
            major_enemy,
            outnumbered,
            weaker_enemies,
            stronger_enemies,
            repeated_encounter,
            interrupted_cast,
            alternate_interrupted_cast,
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
        .chain(alternate_enemy_defeated.iter().flatten())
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
            charge: Some(Sound::Cue(7)),
            charge_failed: Some(Sound::Stream(8)),
            stunned: Some(Sound::Cue(9)),
            item_discovery: Some(Sound::Stream(10)),
            alternate_enemy_defeated: Some([Sound::Stream(11), Sound::Stream(12)]),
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
                Sound::Cue(7),
                Sound::Cue(9),
                Sound::Stream(1),
                Sound::Stream(3),
                Sound::Stream(6),
                Sound::Stream(8),
                Sound::Stream(10),
                Sound::Stream(11),
                Sound::Stream(12)
            ]
            .into_iter()
            .collect()
        );
    }
}
