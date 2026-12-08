//! Enemy gameplay inputs, available independently of body and attachment artwork.
use crate::{
    battle_action::{EnemyActions, TargetPolicy},
    battle_profile::Profile,
};
use serde::{Deserialize, Serialize};

pub mod document;
pub mod rules;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryRow {
    Random,
    Front,
    Middle,
    Back,
}

#[derive(Debug, Clone, Serialize)]
pub struct Definition {
    /// Empty visual slots in the authored body motion table.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub null_motions: std::collections::BTreeSet<u16>,
    pub profile: Profile,
    /// Initial visibility overrides, indexed by carried component slot.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub weapon_visibility: std::collections::BTreeMap<u8, WeaponVisibility>,
    pub actions: EnemyActions,
    pub target_strategy: Option<TargetPolicy>,
    pub entry_row: EntryRow,
    pub guard_recovery_bonus: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presentation: Option<Presentation>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WeaponVisibility {
    Hidden,
    /// Hidden on even formation slots, visible on odd slots (starting at zero).
    Alternating,
}

impl WeaponVisibility {
    pub fn visible(self, spawn_index: usize) -> bool {
        match self {
            Self::Hidden => false,
            Self::Alternating => !spawn_index.is_multiple_of(2),
        }
    }
}

/// Optional opening shot and the final enemy's defeat hold.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Presentation {
    pub opening: Option<Opening>,
    pub defeat: crate::battle_voice::TimedVoice,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<HealthConversation>,
}

/// A one-time exchange after crossing a health threshold. The first branch
/// whose required party members are present supplies the speaking order.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthConversation {
    pub hp_percent: u8,
    #[serde(default)]
    pub timing: ConversationTiming,
    pub branches: Vec<ConversationBranch>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConversationTiming {
    /// Each line ducks other actors' voices and leaves a thirty-update pause.
    #[default]
    Spaced,
    /// Lines follow mixer completion without an additional pause.
    Continuous,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationBranch {
    pub party: Vec<u8>,
    pub lines: Vec<ConversationLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationLine {
    /// None selects the enemy owning this conversation.
    pub speaker: Option<u8>,
    pub voice: crate::battle_voice::TimedVoice,
}

/// An opening either holds for a voice or plays an authored entrance.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Opening {
    Voice(crate::battle_voice::TimedVoice),
    Entrance(Entrance),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entrance {
    pub ticks: u16,
    pub gravity: f32,
    pub flash: Option<EntranceFlash>,
    /// Displayed update when the entering enemy first becomes visible.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reveal_at: Option<u16>,
    /// Vertical impulses applied before movement, indexed by actor age.
    pub launches: Vec<(u16, f32)>,
    /// Presentation cues run after movement, indexed by the displayed update.
    pub cues: Vec<(u16, EntranceCue)>,
    pub camera: EntranceCamera,
    /// Maximum height of each cinematic bar in a 480-pixel viewport.
    #[serde(default)]
    pub letterbox: u16,
    #[serde(default)]
    pub show_party: bool,
    #[serde(default)]
    pub show_hud: bool,
    /// Keep target markers and the Unison gauge hidden while the rest of the HUD is visible.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hide_combat_indicators: bool,
    /// Optional conversation staging and camera cuts before combat begins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staging: Option<EntranceStaging>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntranceStaging {
    pub character: u8,
    /// The speaker, followed by the remaining party members in formation order.
    pub party_positions: Vec<[f32; 3]>,
    pub enemy_position: [f32; 3],
    /// Override the enemy's combat heading for this dialogue setup.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enemy_heading: Option<f32>,
    pub hide_party_at: Option<u16>,
    /// A short introduction when the conversation's party speaker is absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<crate::battle_voice::TimedVoice>,
    pub shots: Vec<(u16, EntranceShot)>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct EntranceShot {
    pub party: bool,
    pub camera: EntranceCamera,
    pub lateral: f32,
    pub lateral_step: f32,
    #[serde(default)]
    pub vertical: f32,
    #[serde(default)]
    pub vertical_step: f32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct EntranceFlash {
    pub tick: u16,
    pub color: [u8; 3],
    pub step: u8,
    pub hold: u8,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct EntranceCamera {
    pub radius: f32,
    pub height_radius: f32,
    pub focus_height: f32,
    #[serde(default)]
    pub focus_height_step: f32,
    pub yaw: f32,
    pub yaw_step: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maximum_yaw: Option<f32>,
    pub elevation: f32,
    pub elevation_step: f32,
    pub minimum_elevation: f32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntranceCue {
    Height(f32),
    Vertical(f32),
    AnimationRate(f32),
    Pose {
        #[serde(with = "crate::battle_motion")]
        clip: u16,
        #[serde(
            default = "crate::battle_action::pose_rate",
            skip_serializing_if = "crate::battle_action::ordinary_pose_rate"
        )]
        rate: f32,
        repeat: bool,
        #[serde(
            default = "crate::battle_action::pose_blend",
            skip_serializing_if = "crate::battle_action::ordinary_pose_blend"
        )]
        blend: u8,
    },
    StageTint {
        color: [u8; 3],
        duration: u16,
        step: u8,
    },
    Feedback {
        duration: u16,
        limit: u8,
        alpha: u8,
    },
    Expression(u8),
    ActiveExpression,
    Effect(u16),
    Voice(crate::battle_voice::Sound),
    PartyVoice(crate::battle_voice::Sound),
    PartyActiveExpression,
    PartyPose {
        #[serde(with = "crate::battle_motion")]
        clip: u16,
        #[serde(
            default = "crate::battle_action::pose_rate",
            skip_serializing_if = "crate::battle_action::ordinary_pose_rate"
        )]
        rate: f32,
        repeat: bool,
        #[serde(
            default = "crate::battle_action::pose_blend",
            skip_serializing_if = "crate::battle_action::ordinary_pose_blend"
        )]
        blend: u8,
    },
    Dissolve,
    Sound(crate::battle_voice::Sound),
    Shake {
        duration: u32,
        amplitude: u32,
    },
}

/// An enemy projectile recipe and its contact response.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Projectile {
    pub definition: crate::battle_projectile::Projectile,
    pub recoil: u8,
}
