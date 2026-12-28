//! Enemy gameplay inputs, available independently of body and attachment artwork.
use crate::battle_martial::{ContactBurst, Landing, Launch, Seal, Shockwave};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub mod document;
pub mod rules;

/// Extra effects and releases for an enemy's physical arte. The attack itself
/// owns the enemy's poses, contacts, captions and recovery.
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Physical {
    /// Also supplies the default artwork for callback projectiles and presentation.
    pub arte: crate::arte::document::Key,
    /// Blend time already included in callback ages, before applying enemy poses.
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub opening_blend: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<u16>,
    /// Use this arte's skill artwork for the opening effect and melee hits.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skill_effects: bool,
    #[asset_schema(as = "BTreeMap<u8, crate::battle_action::ActionHit>")]
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "crate::battle_martial::read_slots"
    )]
    pub callback_hits: BTreeMap<u8, crate::battle_action::ActionHit>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub launches: Vec<Launch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landing: Option<Landing>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shockwaves: Vec<Shockwave>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_burst: Option<ContactBurst>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seal: Option<Seal>,
}

impl Physical {
    pub(crate) fn sounds(&self) -> impl Iterator<Item = crate::battle_voice::Sound> + '_ {
        self.callback_hits
            .values()
            .chain(self.shockwaves.iter().map(|pulse| &pulse.hit))
            .chain(self.contact_burst.iter().map(|burst| &burst.hit))
            .filter_map(|hit| hit.sound.map(crate::battle_voice::Sound::Cue))
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum EntryRow {
    Random,
    Front,
    Middle,
    Back,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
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
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(bound(deserialize = "C: Deserialize<'de>, A: Deserialize<'de>, E: Deserialize<'de>"))]
#[derive(symphonia_script::TryMap)]
pub struct Presentation<C = u8, A = crate::battle_voice::Sound, E = u16> {
    pub opening: Option<Opening<C, A, E>>,
    pub defeat: crate::battle_voice::TimedVoice<A>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<HealthConversation<C, A>>,
}

/// A one-time exchange after crossing a health threshold. The first branch
/// whose required party members are present supplies the speaking order.
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(bound(deserialize = "C: Deserialize<'de>, A: Deserialize<'de>"))]
#[derive(symphonia_script::TryMap)]
pub struct HealthConversation<C = u8, A = crate::battle_voice::Sound> {
    pub hp_percent: u8,
    #[serde(default)]
    pub timing: ConversationTiming,
    pub branches: Vec<ConversationBranch<C, A>>,
}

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
pub enum ConversationTiming {
    /// Each line ducks other actors' voices and leaves a thirty-update pause.
    #[default]
    Spaced,
    /// Lines follow mixer completion without an additional pause.
    Continuous,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(bound(deserialize = "C: Deserialize<'de>, A: Deserialize<'de>"))]
#[derive(symphonia_script::TryMap)]
pub struct ConversationBranch<C = u8, A = crate::battle_voice::Sound> {
    pub party: Vec<C>,
    pub lines: Vec<ConversationLine<C, A>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(bound(deserialize = "C: Deserialize<'de>, A: Deserialize<'de>"))]
#[derive(symphonia_script::TryMap)]
pub struct ConversationLine<C = u8, A = crate::battle_voice::Sound> {
    /// None selects the enemy owning this conversation.
    pub speaker: Option<C>,
    pub voice: crate::battle_voice::TimedVoice<A>,
}

/// An opening either holds for a voice or plays an authored entrance.
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
#[serde(bound(deserialize = "C: Deserialize<'de>, A: Deserialize<'de>, E: Deserialize<'de>"))]
#[derive(symphonia_script::TryMap)]
pub enum Opening<C = u8, A = crate::battle_voice::Sound, E = u16> {
    Voice(crate::battle_voice::TimedVoice<A>),
    Entrance(Entrance<C, A, E>),
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(bound(deserialize = "C: Deserialize<'de>, A: Deserialize<'de>, E: Deserialize<'de>"))]
#[derive(symphonia_script::TryMap)]
pub struct Entrance<C = u8, A = crate::battle_voice::Sound, E = u16> {
    pub ticks: u16,
    pub gravity: f32,
    pub flash: Option<EntranceFlash>,
    /// Displayed update when the entering enemy first becomes visible.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reveal_at: Option<u16>,
    /// Vertical impulses applied before movement, indexed by actor age.
    pub launches: Vec<(u16, f32)>,
    /// Presentation cues run after movement, indexed by the displayed update.
    pub cues: Vec<(u16, EntranceCue<A, E>)>,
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
    pub staging: Option<EntranceStaging<C, A>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(bound(deserialize = "C: Deserialize<'de>, A: Deserialize<'de>"))]
#[derive(symphonia_script::TryMap)]
pub struct EntranceStaging<C = u8, A = crate::battle_voice::Sound> {
    pub character: C,
    /// The speaker, followed by the remaining party members in formation order.
    pub party_positions: Vec<[f32; 3]>,
    pub enemy_position: [f32; 3],
    /// Override the enemy's combat heading for this dialogue setup.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enemy_heading: Option<f32>,
    pub hide_party_at: Option<u16>,
    /// A short introduction when the conversation's party speaker is absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<crate::battle_voice::TimedVoice<A>>,
    pub shots: Vec<(u16, EntranceShot)>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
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

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct EntranceFlash {
    pub tick: u16,
    pub color: [u8; 3],
    pub step: u8,
    pub hold: u8,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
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

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
#[derive(symphonia_script::TryMap)]
pub enum EntranceCue<A = crate::battle_voice::Sound, E = u16> {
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
    Effect(E),
    Voice(A),
    PartyVoice(A),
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
    Sound(A),
    Shake {
        duration: u32,
        amplitude: u32,
    },
}

/// An enemy projectile recipe and its contact response.
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct Projectile {
    pub definition: crate::battle_projectile::Projectile,
    pub recoil: u8,
}
