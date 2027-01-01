//! Enemy gameplay inputs, available independently of body and attachment artwork.
use crate::battle_action::ActionPose;
use serde::Deserialize;

pub mod document;
pub mod rules;

/// Extra effects and releases for an enemy's physical arte. The attack itself
/// owns the enemy's poses, contacts, captions and recovery.
#[symphonia_script::asset(strict)]
pub struct Physical {
    /// Also supplies the default artwork for callback projectiles and presentation.
    pub arte: crate::arte::document::Key,
    #[serde(flatten)]
    pub callbacks: crate::battle_martial::Callbacks,
}

#[symphonia_script::asset(snake_case, Copy, PartialEq, Eq)]
pub enum EntryRow {
    Random,
    Front,
    Middle,
    Back,
}

#[symphonia_script::asset(snake_case, Copy)]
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
#[symphonia_script::asset(sparse(conversation))]
#[serde(bound(
    deserialize = "C: Deserialize<'de>, A: Deserialize<'de>, E: Deserialize<'de>, P: Deserialize<'de>, Q: Deserialize<'de>"
))]
#[derive(symphonia_script::TryMap)]
pub struct Presentation<C = u8, A = crate::battle_voice::Sound, E = u16, P = ActionPose, Q = P> {
    pub opening: Option<Opening<C, A, E, P, Q>>,
    pub defeat: crate::battle_voice::TimedVoice<A>,
    pub conversation: Option<HealthConversation<C, A>>,
}

/// A one-time exchange after crossing a health threshold. The first branch
/// whose required party members are present supplies the speaking order.
#[symphonia_script::asset]
#[serde(bound(deserialize = "C: Deserialize<'de>, A: Deserialize<'de>"))]
#[derive(symphonia_script::TryMap)]
pub struct HealthConversation<C = u8, A = crate::battle_voice::Sound> {
    pub hp_percent: u8,
    #[serde(default)]
    pub timing: ConversationTiming,
    pub branches: Vec<ConversationBranch<C, A>>,
}

#[symphonia_script::asset(snake_case, Copy, Default, PartialEq, Eq)]
pub enum ConversationTiming {
    /// Each line ducks other actors' voices and leaves a thirty-update pause.
    #[default]
    Spaced,
    /// Lines follow mixer completion without an additional pause.
    Continuous,
}

#[symphonia_script::asset]
#[serde(bound(deserialize = "C: Deserialize<'de>, A: Deserialize<'de>"))]
#[derive(symphonia_script::TryMap)]
pub struct ConversationBranch<C = u8, A = crate::battle_voice::Sound> {
    pub party: Vec<C>,
    pub lines: Vec<ConversationLine<C, A>>,
}

#[symphonia_script::asset]
#[serde(bound(deserialize = "C: Deserialize<'de>, A: Deserialize<'de>"))]
#[derive(symphonia_script::TryMap)]
pub struct ConversationLine<C = u8, A = crate::battle_voice::Sound> {
    /// None selects the enemy owning this conversation.
    pub speaker: Option<C>,
    pub voice: crate::battle_voice::TimedVoice<A>,
}

/// An opening either holds for a voice or plays an authored entrance.
#[symphonia_script::asset(snake_case)]
#[serde(bound(
    deserialize = "C: Deserialize<'de>, A: Deserialize<'de>, E: Deserialize<'de>, P: Deserialize<'de>, Q: Deserialize<'de>"
))]
#[derive(symphonia_script::TryMap)]
pub enum Opening<C = u8, A = crate::battle_voice::Sound, E = u16, P = ActionPose, Q = P> {
    Voice(crate::battle_voice::TimedVoice<A>),
    Entrance(Entrance<C, A, E, P, Q>),
}

#[symphonia_script::asset(sparse(reveal_at, hide_combat_indicators, staging))]
#[serde(bound(
    deserialize = "C: Deserialize<'de>, A: Deserialize<'de>, E: Deserialize<'de>, P: Deserialize<'de>, Q: Deserialize<'de>"
))]
#[derive(symphonia_script::TryMap)]
pub struct Entrance<C = u8, A = crate::battle_voice::Sound, E = u16, P = ActionPose, Q = P> {
    pub ticks: u16,
    pub gravity: f32,
    pub flash: Option<EntranceFlash>,
    /// Displayed update when the entering enemy first becomes visible.
    pub reveal_at: Option<u16>,
    /// Vertical impulses applied before movement, indexed by actor age.
    pub launches: Vec<(u16, f32)>,
    /// Presentation cues run after movement, indexed by the displayed update.
    pub cues: Vec<(u16, EntranceCue<A, E, P, Q>)>,
    pub camera: EntranceCamera,
    /// Maximum height of each cinematic bar in a 480-pixel viewport.
    #[serde(default)]
    pub letterbox: u16,
    #[serde(default)]
    pub show_party: bool,
    #[serde(default)]
    pub show_hud: bool,
    /// Keep target markers and the Unison gauge hidden while the rest of the HUD is visible.
    pub hide_combat_indicators: bool,
    /// Optional conversation staging and camera cuts before combat begins.
    pub staging: Option<EntranceStaging<C, A>>,
}

#[symphonia_script::asset(sparse(enemy_heading, fallback))]
#[serde(bound(deserialize = "C: Deserialize<'de>, A: Deserialize<'de>"))]
#[derive(symphonia_script::TryMap)]
pub struct EntranceStaging<C = u8, A = crate::battle_voice::Sound> {
    pub character: C,
    /// The speaker, followed by the remaining party members in formation order.
    pub party_positions: Vec<[f32; 3]>,
    pub enemy_position: [f32; 3],
    /// Override the enemy's combat heading for this dialogue setup.
    pub enemy_heading: Option<f32>,
    pub hide_party_at: Option<u16>,
    /// A short introduction when the conversation's party speaker is absent.
    pub fallback: Option<crate::battle_voice::TimedVoice<A>>,
    pub shots: Vec<(u16, EntranceShot)>,
}

#[symphonia_script::asset(Copy)]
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

#[symphonia_script::asset(Copy)]
pub struct EntranceFlash {
    pub tick: u16,
    pub color: [u8; 3],
    pub step: u8,
    pub hold: u8,
}

#[symphonia_script::asset(omit_none, Copy)]
pub struct EntranceCamera {
    pub radius: f32,
    pub height_radius: f32,
    pub focus_height: f32,
    #[serde(default)]
    pub focus_height_step: f32,
    pub yaw: f32,
    pub yaw_step: f32,
    pub maximum_yaw: Option<f32>,
    pub elevation: f32,
    pub elevation_step: f32,
    pub minimum_elevation: f32,
}

#[symphonia_script::asset(snake_case, Copy)]
#[derive(symphonia_script::TryMap)]
pub enum EntranceCue<A = crate::battle_voice::Sound, E = u16, P = ActionPose, Q = P> {
    Height(f32),
    Vertical(f32),
    AnimationRate(f32),
    Pose(P),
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
    PartyPose(Q),
    Dissolve,
    Sound(A),
    Shake {
        duration: u32,
        amplitude: u32,
    },
}

/// An enemy projectile recipe and its contact response.
#[symphonia_script::asset]
pub struct Projectile {
    pub definition: crate::battle_projectile::Projectile,
    pub recoil: u8,
}
