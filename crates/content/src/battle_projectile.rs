//! Projectile motion and contact settings. Encounters supply actor and resource bindings.
use crate::prelude::*;

pub const PATH: &str = "battle/projectiles.jsonc";

#[symphonia_script::asset(strict)]
pub struct Table {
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
#[symphonia_script::asset(sparse(heading_offset, effects), omit_none, strict, PartialEq)]
pub struct ResidentSpell {
    /// Occupied spell-slot ticks, including release.
    pub duration: u16,
    pub origin: crate::battle_scene::PatternOrigin,
    pub heading_offset: f32,
    pub startup: Option<ResidentStartup>,
    /// Effect cue played once per launch.
    pub sound: Option<crate::battle_voice::Sound>,
    pub effects: Vec<crate::battle_scene::PatternEffect>,
    /// Projectile numbers select shared table records. Omitted hit variants use hits[0].
    pub contacts: Vec<crate::battle_scene::PatternContact>,
    pub hits: Vec<crate::battle_action::ActionHit>,
    /// Optional per-spell overrides leave the shared projectile templates unchanged.
    pub volume: Option<ResidentVolume>,
    pub lifetime: Option<u32>,
    pub turn: Option<ProjectileTurn>,
}

impl ResidentSpell {
    pub fn validate(&self) -> Result<()> {
        matches!(self.sound, None | Some(crate::battle_voice::Sound::Cue(_)))
            .require("resident spell launch sound must be an effect cue")?;
        let first = self.origin.first_tick(0);
        let ready = |tick| tick <= self.duration && u32::from(tick) >= first;
        (self.duration > 0
            && (!self.contacts.is_empty() || self.startup.is_some() || !self.effects.is_empty())
            && self.startup.is_none_or(|event| ready(event.tick))
            && self
                .effects
                .iter()
                .all(|effect| effect.tick.is_some_and(ready))
            && self
                .contacts
                .windows(2)
                .all(|pair| pair[0].tick <= pair[1].tick))
        .require("invalid resident spell timeline")?;
        for contact in &self.contacts {
            contact.validate_aim()?;
            // Contact artwork plays at the callback, then the projectile visits one tick later.
            (contact.tick < self.duration
                && (contact.effect_members.is_empty() || ready(contact.tick)))
            .require_with(|| format!("invalid resident spell contact tick {}", contact.tick))?;
            let hit = contact.hit_variant.unwrap_or(0);
            (usize::from(hit) < self.hits.len())
                .require_with(|| format!("missing resident spell hit {hit}"))?;
        }
        self.turn
            .is_none_or(|turn| turn.ticks > 0)
            .require("invalid resident spell turn")
    }
}

#[symphonia_script::asset(strict, Copy, PartialEq)]
pub struct ResidentStartup {
    pub tick: u16,
    pub member: u16,
    pub deferred: bool,
}

#[symphonia_script::asset(omit_none, strict, Copy, PartialEq)]
pub struct ResidentVolume {
    pub shape: Option<HitShape>,
    pub radius: f32,
    pub height: f32,
    pub recoil_direction: RecoilDirection,
}

#[symphonia_script::asset(sparse(placement, aid_response), omit_none, strict, Copy, PartialEq)]
pub struct SupportSpell {
    /// Occupied spell-slot ticks, including release.
    pub duration: u16,
    pub effect: crate::battle_scene::RecipientEffect,
    pub at: u16,
    pub benefit: SupportBenefit,
    pub placement: crate::battle_scene::RecoveryEffectPlacement,
    pub flash: Option<[u8; 3]>,
    pub aid_response: bool,
}

#[symphonia_script::asset(kind, strict, Copy, PartialEq)]
pub enum SupportBenefit {
    Inspect {
        scan_effect: u16,
    },
    Charge {
        amount: u16,
        apex: f32,
        speed: f32,
    },
    Enchant {
        duration: crate::battle_conditions::Duration,
    },
    #[serde(untagged)]
    Recovery(crate::battle_scene::RecoveryBenefit),
}

#[symphonia_script::asset(Copy, PartialEq, Eq)]
pub struct Effect {
    pub bank: u8,
    /// Zero disables the effect; the stored bank is still retained.
    pub member: u8,
}

#[symphonia_script::asset(snake_case, Default, Copy, PartialEq, Eq)]
pub enum DamageKind {
    #[default]
    Slash,
    Thrust,
    Magic,
}

#[symphonia_script::asset(kind, Default, Copy, PartialEq)]
pub enum HitShape {
    Box,
    Cylinder,
    GroundCircle,
    Ring {
        width: f32,
    },
    #[default]
    Sphere,
}

#[symphonia_script::asset(snake_case, Copy, Default, PartialEq, Eq)]
pub enum RecoilDirection {
    Travel,
    #[default]
    AwayFromOwner,
    AwayFromContact,
    TowardContact,
    None,
}

#[symphonia_script::asset(sparse(rotate_spread), strict, Copy, PartialEq)]
pub struct ProjectileTurn {
    /// Brake during the outward leg, then turn once toward the live target on the ground plane.
    pub ticks: u32,
    pub braking: f32,
    pub acceleration: f32,
    /// Apply the launch heading twice to a local spread, as in Aqua Edge.
    pub rotate_spread: bool,
}

#[symphonia_script::asset(sparse(start, planar), Copy, PartialEq)]
pub struct ProjectileSteering {
    pub blend: f32,
    pub start: u32,
    /// Exclusive; None leaves steering active indefinitely.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<u32>,
    pub planar: bool,
}

#[symphonia_script::asset(sparse, Copy, PartialEq)]
pub struct ProjectileResponse {
    pub bounce: bool,
    pub ricochet: bool,
    /// Rebound on guarded or guard-broken contacts and attack clashes.
    pub ricochet_on_deflect: bool,
    pub ground_ricochet: bool,
    #[required]
    pub restitution: f32,
}

#[symphonia_script::asset(snake_case, Copy, Default, PartialEq, Eq)]
pub enum ProjectileOrigin {
    #[default]
    Actor,
    ActorFloor,
    TargetFloor,
    /// A martial follow-up at the last melee victim's feet. A miss cancels the launch.
    ContactFloor,
    Bone(u8),
}

#[symphonia_script::asset(Copy, PartialEq, Eq)]
pub struct ProjectileBoneDirection {
    pub from: u8,
    pub to: u8,
}

#[symphonia_script::asset(Copy, PartialEq)]
pub struct ProjectileVelocityReset {
    pub age: u32,
    pub acceleration_scale: f32,
}

#[symphonia_script::asset(Copy, PartialEq)]
pub struct ProjectileDeparture {
    pub return_speed: f32,
    pub jump_speed: f32,
    pub ground_speed: f32,
    /// X/Z reference point for the tangent followed at ground departure.
    pub ground_reference: [f32; 2],
}

#[symphonia_script::asset(sparse, Default, PartialEq)]
pub struct ProjectileMotion {
    #[serde(default)]
    pub origin: ProjectileOrigin,
    /// Sample a body-bone direction once, independently of the emission origin.
    pub bone_direction: Option<ProjectileBoneDirection>,
    /// Hop toward the owner after contact, then depart along the ground.
    pub departure: Option<ProjectileDeparture>,
    /// Replace velocity after this age's movement; acceleration remains active.
    pub velocity_reset: Option<ProjectileVelocityReset>,
    /// Use the supplied world direction without rotating it by the owner's heading.
    pub world_direction: bool,
    /// Update heading from a positive X or Z motion component.
    pub face_velocity: bool,
    /// Choose a fixed world direction toward the captured aim point at launch.
    pub aim_at_target: bool,
    /// Keep the projectile at its first floor contact until its lifetime ends.
    pub stop_on_ground: bool,
    /// Animated contact points in projectile-local space, indexed by age; hold the final sample.
    pub contact_path: Vec<Vec<[f32; 3]>>,
    /// This flight may travel beyond the ordinary arena retirement radius.
    pub unlimited_range: bool,
    /// Brake, turn and accelerate toward the target.
    pub turn: Option<ProjectileTurn>,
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
        self.velocity_jitter
            .iter()
            .all(|amplitude| amplitude.is_finite())
            .require("invalid projectile velocity jitter")
    }
}

#[symphonia_script::asset(sparse(additive), Copy, PartialEq)]
pub struct ProjectileShadow {
    pub color: [u8; 4],
    pub additive: bool,
    pub radius: f32,
}

/// Source and prepared contacts share a volume, growth and repeat policy.
/// Binding replaces the declared recoil direction with a complete hit rule.
#[symphonia_script::asset(sparse, Copy, Default, PartialEq, symphonia_script::TryMap)]
pub struct Contact<H = RecoilDirection> {
    pub bypass_guard: bool,
    /// Maximum successful hits per target. Zero allows unlimited repeats.
    pub repeat_limit: u8,
    #[required]
    pub shape: HitShape,
    #[required]
    #[serde(rename = "recoil_direction")]
    pub hit: H,
    #[required]
    pub radius: f32,
    #[required]
    pub height: f32,
    /// Radius and height growth apply after submission, before contact resolution.
    pub growth: [f32; 2],
    pub offset: [f32; 3],
    pub survives_contact: bool,
    /// Colliding with an opposing attack disarms this projectile.
    pub clashes: bool,
}

#[symphonia_script::asset(sparse(acceleration, clamp_ground), strict, PartialEq)]
#[derive(symphonia_script::TryMap)]
pub struct Projectile<B = NativeBindings> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lifetime: Option<u32>,
    pub velocity: [f32; 3],
    pub acceleration: [f32; 3],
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
#[symphonia_script::asset(sparse(spawn_offset), PartialEq)]
pub struct NativeBindings {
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

impl Projectile {
    pub(crate) fn uses_skill_effect(&self) -> bool {
        let row = &self.bindings;
        [row.birth_effect, row.trail_effect, row.ground_effect]
            .iter()
            .any(|effect| effect.bank == 2 && effect.member != 0)
    }
}
