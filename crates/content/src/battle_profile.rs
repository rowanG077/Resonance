//! Actor templates. Session statistics and equipment are applied on loading.
use crate::{battle_conditions::ConditionSet, battle_normal::document::Role, battle_voice::Sound};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::collections::BTreeMap;

mod casting;
pub use casting::Casting;
mod combat;
pub use combat::{Combat, WeaponAttachment};
mod category;
pub use category::{RecoilWeight, Size, Species};
mod expression;
pub use expression::{Blink, Expression, ExpressionTexture, FacialTexture};
mod shadow;
pub use shadow::Shadow;

/// The canonical character namespace determines ownership, never native party order.
#[derive(Debug, Clone)]
pub struct Table {
    pub members: BTreeMap<crate::characters::Key, crate::battle_rules::Character>,
    pub common: crate::battle_rules::Party,
}
impl std::ops::Deref for Table {
    type Target = crate::battle_rules::Party;
    fn deref(&self) -> &Self::Target {
        &self.common
    }
}
impl Table {
    pub fn validate(&self) -> Result<()> {
        self.common.validate()?;
        for member in self.members.values() {
            crate::resources::Resource::validate(member)?;
        }
        Ok(())
    }
    pub fn member(
        &self,
        owner: &crate::characters::Key,
    ) -> Result<&crate::battle_rules::Character> {
        self.members
            .get(owner)
            .ok_or_else(|| anyhow::anyhow!("character {owner} has no battle profile"))
    }
    pub fn target_strategy(
        &self,
        owner: &crate::characters::Key,
        choice: u8,
    ) -> Result<crate::battle_action::TargetPolicy> {
        let policy = if choice == 0 {
            self.member(owner)?.default_strategy.target
        } else {
            crate::battle_action::TargetPolicy::try_from(choice)?
        };
        self.common
            .target_strategies
            .get(&policy)
            .copied()
            .ok_or_else(|| anyhow::anyhow!("invalid target strategy {choice}"))
    }
}

/// Choices made by an automatic fighter in addition to the player's strategy.
#[symphonia_script::asset(sparse, strict, Copy, Default, PartialEq)]
pub struct CompanionTactics {
    /// Prefer a normal opening at or above this HP percentage in melee positions.
    pub normal_opening_min_hp_percent: Option<u8>,
    pub allow_melee_openers: bool,
    pub overlimit_summons_only: bool,
    pub throws: Option<CompanionThrows>,
    /// Preferred continuation after a neutral attack, except on a rising roll.
    pub neutral_followup: Option<Role>,
    /// Replace a neutral attack's finisher fallback for automatic control only.
    pub neutral_finisher_fallback: Option<Role>,
}

/// Throws used at range and eligible for extra attempts to chain an arte.
#[symphonia_script::asset(strict, Copy, PartialEq)]
pub struct CompanionThrows {
    pub ground: Role,
    pub flying: Role,
    pub melee_gap: f32,
    pub melee_min_hp_percent: u8,
}

impl CompanionTactics {
    pub fn validate(self) -> Result<()> {
        ensure!(
            self.normal_opening_min_hp_percent
                .is_none_or(|hp| hp <= 100)
                && self.neutral_followup.is_none_or(|role| !role.airborne())
                && self
                    .neutral_finisher_fallback
                    .is_none_or(|role| !role.airborne()),
            "invalid companion opening or continuation"
        );
        if let Some(throws) = self.throws {
            ensure!(
                !throws.ground.airborne()
                    && !throws.flying.airborne()
                    && throws.melee_gap.is_finite()
                    && throws.melee_gap > 0.
                    && throws.melee_min_hp_percent <= 100,
                "invalid companion throw selection"
            );
        }
        Ok(())
    }
}

/// Shared target-height limit for normal selection.
#[symphonia_script::asset(strict, Copy, PartialEq)]
pub struct CompanionNormalSelection {
    pub airborne_target_height: f32,
}

impl CompanionNormalSelection {
    pub fn validate(self) -> Result<()> {
        ensure!(
            self.airborne_target_height.is_finite() && self.airborne_target_height > 0.,
            "invalid companion normal selection limits"
        );
        Ok(())
    }
}

/// Shared automatic party movement limits, editable in the party rules document.
#[symphonia_script::asset(strict, Copy, PartialEq)]
pub struct CompanionPositioning {
    pub idle_arrival_distance: f32,
    pub formation_radius: f32,
    pub formation_occupancy_unit: f32,
    pub approach_timeout_ticks: u16,
}

impl CompanionPositioning {
    pub fn validate(self) -> Result<()> {
        ensure!(
            self.idle_arrival_distance.is_finite()
                && self.idle_arrival_distance > 0.
                && self.formation_radius.is_finite()
                && self.formation_radius > self.idle_arrival_distance
                && self.formation_occupancy_unit.is_finite()
                && self.formation_occupancy_unit > 0.
                && self.approach_timeout_ticks > 0,
            "invalid companion positioning limits"
        );
        Ok(())
    }
}

/// MO markers participate in spacing and damage. DM markers receive damage only.
/// The digit prefix after the marker type gives its radius in ten-unit steps.
pub fn marker_units(name: &str, prefixes: &[&[u8; 2]]) -> Result<Option<u8>> {
    let bytes = name.as_bytes();
    if bytes.len() < 3
        || !prefixes
            .iter()
            .any(|prefix| bytes[..2].eq_ignore_ascii_case(*prefix))
    {
        return Ok(None);
    }
    let digits = bytes[2..].iter().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 {
        return Ok(None);
    }
    let units: u8 = name[2..2 + digits]
        .parse()
        .with_context(|| format!("invalid body marker {name}"))?;
    ensure!((1..=15).contains(&units), "unsupported body marker {name}");
    Ok(Some(units))
}

/// Fixed actor-local body envelope; posed reception markers remain authoritative for hits.
#[symphonia_script::asset(strict, Copy, PartialEq)]
pub struct StandingCollider {
    pub radius: f32,
    pub height: f32,
}

impl StandingCollider {
    pub fn validate(self) -> Result<()> {
        ensure!(
            self.radius.is_finite()
                && self.radius > 0.
                && self.height.is_finite()
                && self.height / 2. >= self.radius,
            "invalid standing body collider"
        );
        Ok(())
    }
}

#[test]
fn standing_colliders_reject_non_finite_or_inverted_capsules() -> Result<()> {
    StandingCollider {
        radius: 24.,
        height: 110.,
    }
    .validate()?;
    StandingCollider {
        radius: 30.,
        height: 60.,
    }
    .validate()?;
    for (radius, height) in [
        (0., 100.),
        (-1., 100.),
        (30., 59.),
        (f32::NAN, 100.),
        (30., f32::INFINITY),
    ] {
        assert!(StandingCollider { radius, height }.validate().is_err());
    }
    Ok(())
}

#[symphonia_script::asset(strict, Copy, Default, PartialEq, Eq)]
pub struct CompanionLimits {
    pub tp_reserve_percent: u8,
    pub healing_threshold_percent: u8,
    /// Maximum party-minus-enemy average level difference for buffs, fixed at entry.
    pub buff_max_level_advantage: i8,
    /// Above this reserve, ranged companions may wait instead of using normals.
    pub idle_tp_reserve_percent: u8,
}

impl CompanionLimits {
    pub fn validate(self) -> Result<()> {
        ensure!(
            self.tp_reserve_percent <= 100
                && self.healing_threshold_percent <= 100
                && self.idle_tp_reserve_percent <= 100,
            "invalid companion strategy percentage"
        );
        Ok(())
    }
}

/// Artwork settings for battle entry; gameplay owns the introduction duration.
#[symphonia_script::asset(strict, Default, PartialEq)]
pub struct Entry {
    pub replacement_motion_rate: f32,
    /// RGB used by result fades.
    pub fade_color: [u8; 3],
}

#[symphonia_script::asset(sparse(techniques), PartialEq, Eq)]
#[serde(bound(deserialize = "A:Deserialize<'de>,K:Deserialize<'de>"))]
pub struct VoicePolicy<A = Sound, K: Ord = u16> {
    pub default: VoiceSequence<A>,
    pub techniques: BTreeMap<K, VoiceSequence<A>>,
}

/// Quiet time between an incantation and the end of the cast, in battle ticks.
pub const INCANTATION_TAIL_TICKS: u16 = 20;

#[symphonia_script::asset(Copy, PartialEq, Eq)]
#[serde(bound(deserialize = "A:Deserialize<'de>"))]
#[derive(symphonia_script::TryMap)]
pub struct VoiceSequence<A = Sound> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chant: Option<A>,
    pub chant_ticks: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub self_chant: Option<A>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release: Option<A>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback: Option<A>,
    pub fallback_ticks: u16,
}

impl<A, K: Ord> Default for VoicePolicy<A, K> {
    fn default() -> Self {
        Self {
            default: VoiceSequence::default(),
            techniques: BTreeMap::new(),
        }
    }
}
impl<A> Default for VoiceSequence<A> {
    fn default() -> Self {
        Self {
            chant: None,
            chant_ticks: 0,
            self_chant: None,
            release: None,
            fallback: None,
            fallback_ticks: 0,
        }
    }
}

impl VoicePolicy {
    /// Expand native magic groups through the admitted arte namespace once.
    pub fn map_native<B: Clone, K: Clone + Ord + std::fmt::Display>(
        self,
        owner: u32,
        audio: &mut impl FnMut(Sound) -> Result<B>,
        techniques: &mut impl FnMut(u16) -> Result<Vec<K>>,
    ) -> Result<VoicePolicy<B, K>> {
        let mut overrides = BTreeMap::new();
        for (magic, voice) in self.techniques {
            let keys = techniques(magic)?;
            ensure!(
                !keys.is_empty(),
                "native casting policy {owner}/{magic} has no declared arte"
            );
            let voice = voice.try_map(&mut *audio)?;
            for key in keys {
                ensure!(
                    overrides.insert(key.clone(), voice.clone()).is_none(),
                    "duplicate casting policy for {key}"
                );
            }
        }
        Ok(VoicePolicy {
            default: self.default.try_map(&mut *audio)?,
            techniques: overrides,
        })
    }
}

/// Actor capabilities resolved during asset import. False leaves ordinary behavior enabled.
#[symphonia_script::asset(sparse, strict, Copy, Default, PartialEq, Eq)]
pub struct ProfileTraits {
    /// One point per damaging or absorbed hit, with resistance to forced flinches from ordinary hits.
    pub one_damage_per_hit: Option<bool>,
    pub initial_weakness_known: bool,
    pub initial_resistance_known: bool,
    pub hosts_participants: bool,
    pub flying: bool,
    pub hover_bobbing: bool,
    pub turning_disabled: bool,
    pub inactive_item_target: bool,
    pub knockdown_immune: bool,
    pub clear_pending_on_hit: bool,
    pub show_body_attachments: bool,
    pub auto_guard_disabled: bool,
    pub retain_defeated_body: bool,
    pub wait_for_defeat_animation: bool,
    pub hit_shake_disabled: bool,
    pub recover_in_air: bool,
    pub launch_immune: bool,
    pub immune_to_unison: bool,
    pub body_motion_disabled: bool,
    /// Blend a replacement body motion from the pose reached so far when
    /// it interrupts an earlier transition.
    pub blend_from_current_pose: bool,
    pub push_immovable: bool,
    pub unrestricted_arena: bool,
    pub enemy_contact_recovery: bool,
    pub passes_allied_obstacles: bool,
    pub passable_for_allies: bool,
    pub suppress_hurt_motion: bool,
    pub suppress_victory_motion: bool,
    pub push_obstacle_disabled: bool,
    pub item_target_excluded: bool,
    pub secondary_body_entry: bool,
    pub fixed_height: bool,
}

#[symphonia_script::asset(sparse, Copy, Default, PartialEq, Eq)]
pub struct WeaponStyle {
    pub before_body: bool,
    pub toon: bool,
    pub additive: bool,
}

#[symphonia_script::asset(PartialEq)]
#[serde(untagged)]
pub enum TargetAnchor {
    Reference(TargetOrigin),
    Joint(HeadAnchor),
}

#[symphonia_script::asset(snake_case, Copy, PartialEq, Eq)]
pub enum TargetOrigin {
    Head,
    Center,
}

impl Default for TargetAnchor {
    fn default() -> Self {
        Self::Reference(TargetOrigin::Head)
    }
}

impl TargetAnchor {
    /// Center targeting uses the actor's body center; it has no joint offset.
    pub fn joint<'a>(&'a self, head: &'a HeadAnchor) -> Option<&'a HeadAnchor> {
        match self {
            Self::Reference(TargetOrigin::Head) => Some(head),
            Self::Reference(TargetOrigin::Center) => None,
            Self::Joint(anchor) => Some(anchor),
        }
    }
}

#[symphonia_script::asset(sparse(offset), strict, PartialEq)]
pub struct HeadAnchor {
    /// Joint name in the selected model's GLB, resolved for each costume.
    pub bone: String,
    /// Actor-local offset, scaled and turned independently of the head pose.
    pub offset: [f32; 3],
}

/// A participant carried on its formation leader until that leader releases it.
#[symphonia_script::asset(sparse, strict, Copy, PartialEq, Eq)]
pub struct HostedBody {
    pub release_on_hurt: bool,
    pub release_below_half_health: bool,
    pub release_on_defeat: bool,
    pub launch_on_release: bool,
}

#[symphonia_script::asset(omit_none)]
#[serde(deny_unknown_fields, bound(deserialize = "A:Deserialize<'de>"))]
#[derive(symphonia_script::TryMap)]
pub struct Profile<A = Sound> {
    #[serde(flatten)]
    pub body: ProfileBody,
    /// Named speech; absence denotes an unvoiced actor.
    pub voices: Option<crate::battle_voice::Voices<A>>,
}

impl<A> std::ops::Deref for Profile<A> {
    type Target = ProfileBody;
    fn deref(&self) -> &Self::Target {
        &self.body
    }
}
impl<A> std::ops::DerefMut for Profile<A> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.body
    }
}
#[symphonia_script::asset(sparse, strict)]
pub struct ProfileBody {
    /// Actor-local collision radii for markers whose names encode a different size.
    pub marker_radii: BTreeMap<String, f32>,
    /// Points on the soles, relative to each named joint. These keep the
    /// drawn body above the arena floor when poses blend between strides.
    pub sole_points: BTreeMap<String, Vec<[f32; 3]>>,
    #[required]
    pub walk_speed: f32,
    #[required]
    pub run_speed: f32,
    #[required]
    pub turn_ticks: u8,
    /// Idle delay; entry uses only the random variation.
    #[required]
    pub idle_ticks: u8,
    #[initial(30)]
    pub idle_variation: u8,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    #[serde(with = "crate::battle_motion::byte")]
    pub initial_motion: u8,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    #[serde(with = "crate::battle_motion::byte")]
    pub initial_motion_override: u8,
    /// Initial primary body alpha, separate from material texture alpha.
    #[initial(255)]
    pub body_alpha: u8,
    pub expressions: Vec<Expression>,
    /// Styles for every attachment slot, including those enabled by equipment.
    pub weapon_styles: [WeaponStyle; 8],
    pub initial_conditions: ConditionSet,
    pub intrinsic_conditions: ConditionSet,
    pub immunities: ConditionSet,
    pub recoil_weight: RecoilWeight,
    /// Actor species category used by weapon damage bonuses.
    #[required]
    pub species: Species,
    pub stun_resistance: u8,
    #[initial(100)]
    pub stagger_threshold: u8,
    #[initial(60)]
    pub stagger_ticks: u8,
    #[initial(75)]
    pub guard_reduction: u8,
    #[initial(10)]
    pub guard_pressure_limit: u32,
    pub traits: ProfileTraits,
    pub hosted_body: Option<HostedBody>,
    pub armor: u8,
    #[required]
    pub center_offset: [f32; 3],
    /// Omitted targeting follows the head, including its actor-local offset.
    pub target_anchor: TargetAnchor,
    #[required]
    pub head_anchor: HeadAnchor,
    #[initial(1.0)]
    pub model_scale: f32,
    #[initial(Some(Shadow::default()))]
    pub shadow: Option<Shadow>,
    #[initial(1.0)]
    pub effect_scale: f32,
    /// Independent recurring effects attached to the actor's root.
    pub passive_effects: Vec<RecurringEffect>,
    /// Recurring effect while the actor rests between actions.
    pub idle_effect: Option<RecurringEffect>,
    /// Recurring effect while approaching a target or returning to formation.
    pub movement_effect: Option<RecurringEffect>,
    pub size: Size,
    /// Air guard normally shares the alternate hurt slot. A model can
    /// select another motion, including its standing guard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(with = "crate::battle_motion::optional")]
    pub aerial_guard_motion: Option<u16>,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    #[serde(with = "crate::battle_motion::byte")]
    pub death_motion: u8,
    /// Bone sampled once for the activation burst.
    #[required]
    pub overlimit_bone: String,
    #[initial(1.0)]
    pub overlimit_scale: f32,
    pub overlimit_gain: u8,
    pub initial_overlimit: i16,
    pub ground_offset: f32,
    /// Casting defaults are shared by the format; each actor only stores overrides.
    pub casting: Casting,
}

#[symphonia_script::asset(Copy)]
pub struct RecurringEffect {
    pub program: u16,
    pub interval: u16,
}
