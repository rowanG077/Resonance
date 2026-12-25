//! Victory motion packages and regional group-voice descriptors.
//! Selection and native playback are owned by the game and battle runtimes.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

pub mod document;

pub const GROUP_COUNT: u8 = 54;
pub const LINEUPS: &str = "battle/victory/lineups.jsonc";

/// Ground-plane [x, z] positions in foreground order, followed by spectators.
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Lineups {
    pub two: [[f32; 2]; 4],
    pub three: [[f32; 2]; 4],
    pub four: [[f32; 2]; 4],
}

impl Lineups {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            [&self.two, &self.three, &self.four]
                .into_iter()
                .flatten()
                .flatten()
                .all(|v| v.is_finite()),
            "invalid victory lineup position"
        );
        Ok(())
    }
}

#[derive(Debug, Clone, Default, Serialize, symphonia_script::AssetSchema)]
pub struct Performances {
    #[serde(default)]
    pub ordinary: Vec<Ordinary>,
    #[serde(default)]
    pub groups: Vec<Group>,
}

#[derive(Debug, Clone, Serialize, symphonia_script::AssetSchema)]
pub struct Ordinary {
    pub character: crate::characters::Key,
    /// Named preparation supplies costume identity from the lookup scope.
    /// The editable performance document does not repeat its owner's identity.
    #[serde(skip)]
    pub costume: Option<crate::costumes::Key>,
    pub selector: u8,

    /// Sparse motion clip for this performance.
    pub motion: String,
    /// Authored result updates, independent of the skeletal clip's frame rate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline: Option<Vec<(u16, Event)>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsupported_reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
#[derive(symphonia_script::TryMap)]
pub enum Event<Voice = crate::battle_voice::Sound, Effect = crate::battle_voice::Sound> {
    Pose {
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        start: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        end: Option<f32>,
        rate: f32,
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        blend: u8,
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        repeat: bool,
    },
    Expression([u8; 4]),
    /// Apply these layers only for the matching take of a solo line.
    VoiceExpression {
        voice: Voice,
        layers: [u8; 4],
    },
    /// Request the selected solo line here instead of on the opening tick.
    Voice,
    /// Play a positional effect without replacing the solo line.
    Sound(Effect),
    /// Resume the actor's ordinary idle after a completed celebration.
    Idle {
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        blend: u8,
    },
}

impl Event {
    pub fn sound(&self) -> Option<crate::battle_voice::Sound> {
        match *self {
            Self::Sound(sound) => Some(sound),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct Group {
    pub id: u8,
    /// Playback anchor for the group's recording, which can include several speakers.
    pub character: crate::characters::Key,
    pub voice: Option<crate::sound::Key>,
    pub participants: Vec<crate::characters::Key>,
    /// Restrict selection to this battle leader, independently of the speaker.
    pub required_leader: Option<crate::characters::Key>,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub requirements: Requirements,
    pub selection: SelectionRule,
}

/// A condition can require a fallen companion independently of the roster check.
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    AllActive,
    #[default]
    SurvivorsActive,
    Present,
}

/// Eligibility and timing of ordinary dialogue exchanges.
#[derive(
    Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Requirements {
    /// All of these tests must pass before the exchange can be drawn.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<Condition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seen: Vec<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_story: Option<u32>,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub availability: Availability,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub draw_before_speech: bool,
    /// Use the order produced by exchange sort instead of resolving ties by ID.
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub exchange_sort: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SelectionRule {
    Encounter {
        priority: u8,
        formations: Vec<crate::battle_rules::FormationKey>,
    },
    Ordinary {
        priority: u8,
        gate: RandomGate,
    },
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
pub struct RandomGate {
    pub mask: u16,
    pub accepted: u16,
}

impl RandomGate {
    pub fn accepts(self, sample: u16) -> bool {
        sample & self.mask == self.accepted
    }
}

impl SelectionRule {
    pub fn priority(&self) -> u8 {
        match self {
            Self::Encounter { priority, .. } | Self::Ordinary { priority, .. } => *priority,
        }
    }

    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Encounter { formations, .. } => ensure!(
                !formations.is_empty()
                    && formations
                        .iter()
                        .enumerate()
                        .all(|(index, id)| !formations[..index].contains(id)),
                "invalid victory encounter restrictions"
            ),
            Self::Ordinary { gate, .. } => ensure!(
                gate.mask != 0 && gate.accepted & !gate.mask == 0,
                "invalid victory random gate"
            ),
        }
        Ok(())
    }

    /// Equal priorities are ambiguous only when both rules can be considered together.
    pub fn conflicts_with(&self, other: &Self) -> bool {
        self.priority() == other.priority()
            && match (self, other) {
                (Self::Ordinary { .. }, Self::Ordinary { .. }) => true,
                (Self::Encounter { formations: a, .. }, Self::Encounter { formations: b, .. }) => {
                    a.iter().any(|formation| b.contains(formation))
                }
                _ => false,
            }
    }
}

#[cfg(test)]
mod selection_tests {
    use super::*;
    fn formation(id: u16) -> crate::battle_rules::FormationKey {
        crate::battle_rules::FormationKey::new(format!("battle/formations/test-{id}")).unwrap()
    }

    #[test]
    fn gate_masks_and_overlapping_priorities_are_validated() -> Result<()> {
        let ordinary = SelectionRule::Ordinary {
            priority: 0,
            gate: RandomGate {
                mask: 4,
                accepted: 4,
            },
        };
        ordinary.validate()?;
        assert_eq!(
            (0..8)
                .filter(|&sample| RandomGate {
                    mask: 4,
                    accepted: 4
                }
                .accepts(sample))
                .count(),
            4
        );
        for gate in [
            RandomGate {
                mask: 0,
                accepted: 0,
            },
            RandomGate {
                mask: 3,
                accepted: 4,
            },
        ] {
            assert!(
                SelectionRule::Ordinary { priority: 0, gate }
                    .validate()
                    .is_err()
            );
        }
        for formations in [vec![], vec![formation(31), formation(31)]] {
            assert!(
                SelectionRule::Encounter {
                    priority: 0,
                    formations
                }
                .validate()
                .is_err()
            );
        }
        let encounter = SelectionRule::Encounter {
            priority: 0,
            formations: vec![formation(31)],
        };
        encounter.validate()?;
        assert!(ordinary.conflicts_with(&ordinary));
        assert!(encounter.conflicts_with(&encounter));
        assert!(!encounter.conflicts_with(&ordinary));
        assert!(!encounter.conflicts_with(&SelectionRule::Encounter {
            priority: 0,
            formations: vec![formation(900)]
        }));
        Ok(())
    }
}

/// Independent victory checks. Affection ranks are zero-based, with Lloyd's
/// closest companion at rank zero.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Condition {
    Flawless,
    EnemyScanned,
    NoKills(crate::characters::Key),
    MinimumLevelDifference(i8),
    MinimumEnemies(u8),
    RankBelow {
        character: crate::characters::Key,
        rank: u8,
    },
    RankAtLeast {
        character: crate::characters::Key,
        rank: u8,
    },
    ParticipationAtLeast {
        character: crate::characters::Key,
        battles: u16,
    },
    HpAtMost {
        character: crate::characters::Key,
        percent: u8,
    },
    Poisoned(crate::characters::Key),
    Fallen(crate::characters::Key),
    Active(crate::characters::Key),
    Manual(crate::characters::Key),
    Automatic(crate::characters::Key),
    PreseaRecovered(bool),
    RegalRecovered(bool),
}

impl Group {
    pub fn validate(&self) -> Result<()> {
        self.selection.validate()?;
        ensure!(
            self.requirements.seen.iter().all(|id| (1..64).contains(id)),
            "invalid victory history group"
        );
        ensure!(
            (1..64).contains(&self.id) && (1..=4).contains(&self.participants.len()),
            "invalid victory group identity or participant count"
        );
        ensure!(
            self.participants
                .iter()
                .enumerate()
                .all(|(index, id)| { !self.participants[..index].contains(id) })
                && self.participants.contains(&self.character),
            "invalid victory group participants"
        );
        ensure!(
            self.required_leader
                .as_ref()
                .is_none_or(|id| self.participants.contains(id)),
            "victory selection leader is not a participant"
        );
        Ok(())
    }
}
