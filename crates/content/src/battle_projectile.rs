//! Projectile motion and contact settings. Encounters supply actor and resource bindings.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

pub const PATH: &str = "battle/projectiles.jsonc";
pub const VERSION: u32 = 3;

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Table {
    pub version: u32,
    pub records: Vec<Projectile>,
}

impl Table {
    pub fn member(&self, member: u16) -> Result<&Projectile> {
        self.records
            .get(usize::from(member))
            .ok_or_else(|| anyhow::anyhow!("missing resident projectile {member}"))
    }
}

/// A short spell uses release ticks directly, without a stored scene's opening transition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct ResidentSpell {
    /// Occupied spell-slot ticks, including release.
    pub duration: u16,
    pub origin: crate::battle_scene::PatternOrigin,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub heading_offset: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub startup: Option<ResidentStartup>,
    /// Effect cue played once per launch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<crate::battle_voice::Sound>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<crate::battle_scene::PatternEffect>,
    /// Projectile numbers select shared table records. Omitted hit variants use hits[0].
    pub contacts: Vec<crate::battle_scene::PatternContact>,
    pub hits: Vec<crate::battle_action::ActionHit>,
    /// Optional per-spell overrides leave the shared projectile templates unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<ResidentVolume>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lifetime: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<ProjectileTurn>,
}

impl ResidentSpell {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            matches!(self.sound, None | Some(crate::battle_voice::Sound::Cue(_))),
            "resident spell launch sound must be an effect cue"
        );
        let delayed_origin = self.origin.waits_for_scene() || self.origin.waits_for_target();
        let ready = |tick| tick <= self.duration && (tick > 0 || !delayed_origin);
        ensure!(
            self.duration > 0
                && (!self.contacts.is_empty()
                    || self.startup.is_some()
                    || !self.effects.is_empty())
                && self.startup.is_none_or(|event| ready(event.tick))
                && self
                    .effects
                    .iter()
                    .all(|effect| effect.tick.is_some_and(ready))
                && self
                    .contacts
                    .windows(2)
                    .all(|pair| pair[0].tick <= pair[1].tick),
            "invalid resident spell timeline"
        );
        for contact in &self.contacts {
            // Contact artwork plays at the callback, then the projectile visits one tick later.
            ensure!(
                contact.tick < self.duration
                    && (contact.effect_members.is_empty() || ready(contact.tick)),
                "invalid resident spell contact tick {}",
                contact.tick
            );
            let hit = contact.hit_variant.unwrap_or(0);
            ensure!(
                usize::from(hit) < self.hits.len(),
                "missing resident spell hit {hit}"
            );
        }
        ensure!(
            self.turn.is_none_or(|turn| turn.ticks > 0),
            "invalid resident spell turn"
        );
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct ResidentStartup {
    pub tick: u16,
    pub member: u16,
    pub deferred: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct ResidentVolume {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<HitShape>,
    pub radius: f32,
    pub height: f32,
    pub recoil_direction: RecoilDirection,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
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

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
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
#[serde(deny_unknown_fields)]
pub struct ProjectileTurn {
    /// Brake during the outward leg, then turn once toward the live target on the ground plane.
    pub ticks: u32,
    pub braking: f32,
    pub acceleration: f32,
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
    /// Apply the launch heading again, then brake, turn and accelerate toward the target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<ProjectileTurn>,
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
