//! Projectile motion and contact settings. Encounters supply actor and resource bindings.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const PATH: &str = "battle/projectiles.jsonc";
pub const VERSION: u32 = 2;

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Table {
    pub version: u32,
    pub records: Vec<Projectile>,
    pub resident_spells: BTreeMap<u16, ResidentSpell>,
    pub support_spells: BTreeMap<u16, SupportSpell>,
}

impl Table {
    pub fn resident(&self, id: symphonia_constants::ResidentProjectile) -> Result<&Projectile> {
        self.member(id.raw())
    }

    pub fn member(&self, member: u16) -> Result<&Projectile> {
        self.records
            .get(usize::from(member))
            .ok_or_else(|| anyhow::anyhow!("missing resident projectile {member}"))
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct FireBall {
    pub effect: u16,
    pub launches: [u16; 3],
    pub velocities: [[f32; 3]; 3],
    pub center_height_scale: f32,
    pub height_offset: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct ResidentSpell {
    /// Occupied spell-slot ticks, including release.
    pub duration: u16,
    pub release: ResidentRelease,
    pub hit: crate::battle_action::ActionHit,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub followup_hit: Option<crate::battle_action::ActionHit>,
}

/// Callback parameters in release ticks, including the first projectile visit.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ResidentRelease {
    AquaEdge {
        blades: u8,
        lifetime: u16,
    },
    FireBall(FireBall),
    WindBlade {
        effect: u16,
        startup_at: u16,
        launches: [u16; 3],
        size: f32,
    },
    StoneBlast {
        effect: u16,
        launches: [u16; 3],
        radius: f32,
        height: f32,
    },
    Lightning {
        at: u16,
    },
    Icicle {
        effect: u16,
        launches: [u16; 2],
        radius: f32,
        height: f32,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct SupportSpell {
    /// Occupied spell-slot ticks, including release.
    pub duration: u16,
    pub effect: u16,
    pub at: u16,
    pub benefit: SupportBenefit,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub placement: crate::battle_scene::RecoveryEffectPlacement,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flash: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub aid_response: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SupportBenefit {
    Inspect {
        scan_effect: u16,
    },
    Cure {
        magical: bool,
    },
    Stat {
        condition: crate::battle_conditions::Condition,
        percent: u8,
        /// Omit for a boost that lasts until removed or battle ends.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration: Option<u16>,
    },
    Charge {
        amount: u16,
        apex: f32,
        speed: f32,
    },
    Resurrect {
        percent: u8,
    },
    Enchant {
        duration: crate::battle_conditions::Duration,
    },
    Hp {
        percent: u8,
    },
    HpByDistance {
        percent: u8,
        distance_step: u16,
        penalty_per_step: u8,
        maximum_penalty: u8,
    },
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
pub struct Effect {
    pub bank: u8,
    /// Zero disables the effect; the stored bank is still retained.
    pub member: u8,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DamageKind {
    Slash,
    Thrust,
    Magic,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HitShape {
    Box,
    Cylinder,
    GroundCircle,
    Ring { width: f32 },
    Sphere,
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
pub enum RecoilDirection {
    Travel,
    #[default]
    AwayFromOwner,
    AwayFromContact,
    TowardContact,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct ProjectileSteering {
    pub blend: f32,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub start: u32,
    /// Exclusive; None leaves steering active indefinitely.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub planar: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct ProjectileResponse {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bounce: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ricochet: bool,
    /// Rebound on guarded or guard-broken contacts and attack clashes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ricochet_on_deflect: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ground_ricochet: bool,
    pub restitution: f32,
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
pub enum ProjectileOrigin {
    #[default]
    Actor,
    ActorFloor,
    TargetFloor,
    /// A martial follow-up at the last melee victim's feet. A miss cancels the launch.
    ContactFloor,
    Bone(u8),
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
pub struct ProjectileBoneDirection {
    pub from: u8,
    pub to: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct ProjectileVelocityReset {
    pub age: u32,
    pub acceleration_scale: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct ProjectileDeparture {
    pub return_speed: f32,
    pub jump_speed: f32,
    pub ground_speed: f32,
    /// X/Z reference point for the tangent followed at ground departure.
    pub ground_reference: [f32; 2],
}

#[derive(
    Debug, Clone, Default, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
pub struct ProjectileMotion {
    #[serde(default)]
    pub origin: ProjectileOrigin,
    /// Sample a body-bone direction once, independently of the emission origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bone_direction: Option<ProjectileBoneDirection>,
    /// Hop toward the owner after contact, then depart along the ground.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub departure: Option<ProjectileDeparture>,
    /// Replace velocity after this age's movement; acceleration remains active.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub velocity_reset: Option<ProjectileVelocityReset>,
    /// Use the supplied world direction without rotating it by the owner's heading.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub world_direction: bool,
    /// Update heading from a positive X or Z motion component.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub face_velocity: bool,
    /// Choose a fixed world direction toward the captured aim point at launch.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub aim_at_target: bool,
    /// Keep the projectile at its first floor contact until its lifetime ends.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stop_on_ground: bool,
    /// Animated contact points in projectile-local space, indexed by age; hold the final sample.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contact_path: Vec<Vec<[f32; 3]>>,
    /// This flight may travel beyond the ordinary arena retirement radius.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unlimited_range: bool,
    /// Three-phase water-blade motion, prepared by the Aqua Edge binding.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub aqua_edge: bool,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub velocity_jitter: [f32; 3],
    /// Direction-times-speed integration; None uses ballistic velocity.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steering: Option<ProjectileSteering>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response: Option<ProjectileResponse>,
}

impl ProjectileMotion {
    pub fn validate_velocity_jitter(&self) -> Result<()> {
        ensure!(
            self.velocity_jitter
                .iter()
                .all(|amplitude| amplitude.is_finite()),
            "invalid projectile velocity jitter"
        );
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct ProjectileShadow {
    pub color: [u8; 4],
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub additive: bool,
    pub radius: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct Contact {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bypass_guard: bool,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub repeat_limit: u8,
    pub shape: HitShape,
    pub recoil_direction: RecoilDirection,
    pub radius: f32,
    pub height: f32,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub growth: [f32; 2],
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub offset: [f32; 3],
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub survives_contact: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub clashes: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Projectile<B = NativeBindings> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lifetime: Option<u32>,
    pub velocity: [f32; 3],
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub acceleration: [f32; 3],
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub clamp_ground: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active: Option<[u32; 2]>,
    pub motion: ProjectileMotion,
    pub contact: Contact,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadow: Option<ProjectileShadow>,
    #[serde(flatten)]
    pub bindings: B,
}

/// Native rows select encounter banks by number. Authored projectiles bind resource keys.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct NativeBindings {
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub spawn_offset: [f32; 3],
    pub birth_effect: Effect,
    pub ground_effect: Effect,
    pub trail_effect: Effect,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trail_interval: Option<u32>,
    /// Unsupported templates stay available for diagnostics without blocking import.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unsupported_reason: Option<String>,
}
