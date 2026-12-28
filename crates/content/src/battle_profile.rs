//! Actor templates. Session statistics and equipment are applied on loading.
use crate::{battle_conditions::ConditionSet, battle_normal::document::Role, battle_voice::Sound};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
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
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(deny_unknown_fields)]
pub struct CompanionTactics {
    /// Prefer a normal opening at or above this HP percentage in melee positions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal_opening_min_hp_percent: Option<u8>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allow_melee_openers: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub overlimit_summons_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub throws: Option<CompanionThrows>,
    /// Preferred continuation after a neutral attack, except on a rising roll.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub neutral_followup: Option<Role>,
    /// Replace a neutral attack's finisher fallback for automatic control only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub neutral_finisher_fallback: Option<Role>,
}

/// Throws used at range and eligible for extra attempts to chain an arte.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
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
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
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
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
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
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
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
#[serde(deny_unknown_fields)]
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
#[derive(
    Debug, Clone, Default, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub replacement_motion_rate: f32,
    /// RGB used by result fades.
    pub fade_color: [u8; 3],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(bound(deserialize = "A:Deserialize<'de>,K:Deserialize<'de>"))]
pub struct VoicePolicy<A = Sound, K: Ord = u16> {
    pub default: VoiceSequence<A>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub techniques: BTreeMap<K, VoiceSequence<A>>,
}

/// Quiet time between an incantation and the end of the cast, in battle ticks.
pub const INCANTATION_TAIL_TICKS: u16 = 20;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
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
#[serde(deny_unknown_fields)]
pub struct ProfileTraits {
    /// One point per damaging or absorbed hit, with resistance to forced flinches from ordinary hits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub one_damage_per_hit: Option<bool>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub initial_weakness_known: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub initial_resistance_known: bool,
    #[serde(default)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hosts_participants: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flying: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hover_bobbing: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub turning_disabled: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inactive_item_target: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub knockdown_immune: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub clear_pending_on_hit: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub show_body_attachments: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto_guard_disabled: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub retain_defeated_body: bool,
    #[serde(default)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub wait_for_defeat_animation: bool,
    #[serde(default)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hit_shake_disabled: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub recover_in_air: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub launch_immune: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub immune_to_unison: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub body_motion_disabled: bool,
    /// Blend a replacement body motion from the pose reached so far when
    /// it interrupts an earlier transition.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub blend_from_current_pose: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub push_immovable: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unrestricted_arena: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub enemy_contact_recovery: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub passes_allied_obstacles: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub passable_for_allies: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suppress_hurt_motion: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suppress_victory_motion: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub push_obstacle_disabled: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub item_target_excluded: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub secondary_body_entry: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fixed_height: bool,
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
pub struct WeaponStyle {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub before_body: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub toon: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub additive: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(untagged)]
pub enum TargetAnchor {
    Reference(TargetOrigin),
    Joint(HeadAnchor),
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct HeadAnchor {
    /// Joint name in the selected model's GLB, resolved for each costume.
    pub bone: String,
    /// Actor-local offset, scaled and turned independently of the head pose.
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub offset: [f32; 3],
}

/// A participant carried on its formation leader until that leader releases it.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(deny_unknown_fields)]
pub struct HostedBody {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub release_on_hurt: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub release_below_half_health: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub release_on_defeat: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub launch_on_release: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields, bound(deserialize = "A:Deserialize<'de>"))]
#[derive(symphonia_script::TryMap)]
pub struct Profile<A = Sound> {
    #[serde(flatten)]
    pub body: ProfileBody,
    /// Named speech; absence denotes an unvoiced actor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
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
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileBody {
    /// Actor-local collision radii for markers whose names encode a different size.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub marker_radii: BTreeMap<String, f32>,
    /// Points on the soles, relative to each named joint. These keep the
    /// drawn body above the arena floor when poses blend between strides.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sole_points: BTreeMap<String, Vec<[f32; 3]>>,
    pub walk_speed: f32,
    pub run_speed: f32,
    pub turn_ticks: u8,
    /// Idle delay; entry uses only the random variation.
    pub idle_ticks: u8,
    #[serde(
        default = "idle_variation_default",
        skip_serializing_if = "idle_variation_is_default"
    )]
    pub idle_variation: u8,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    #[serde(with = "crate::battle_motion::byte")]
    pub initial_motion: u8,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    #[serde(with = "crate::battle_motion::byte")]
    pub initial_motion_override: u8,
    /// Initial primary body alpha, separate from material texture alpha.
    #[serde(
        default = "crate::defaults::opaque",
        skip_serializing_if = "crate::defaults::is_opaque"
    )]
    pub body_alpha: u8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub expressions: Vec<Expression>,
    /// Styles for every attachment slot, including those enabled by equipment.
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub weapon_styles: [WeaponStyle; 8],
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub initial_conditions: ConditionSet,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub intrinsic_conditions: ConditionSet,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub immunities: ConditionSet,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub recoil_weight: RecoilWeight,
    /// Actor species category used by weapon damage bonuses.
    pub species: Species,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub stun_resistance: u8,
    #[serde(
        default = "stagger_threshold_default",
        skip_serializing_if = "stagger_threshold_is_default"
    )]
    pub stagger_threshold: u8,
    #[serde(
        default = "stagger_ticks_default",
        skip_serializing_if = "stagger_ticks_is_default"
    )]
    pub stagger_ticks: u8,
    #[serde(
        default = "guard_reduction_default",
        skip_serializing_if = "guard_reduction_is_default"
    )]
    pub guard_reduction: u8,
    #[serde(
        default = "guard_pressure_limit_default",
        skip_serializing_if = "guard_pressure_limit_is_default"
    )]
    pub guard_pressure_limit: u32,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub traits: ProfileTraits,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hosted_body: Option<HostedBody>,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub armor: u8,
    pub center_offset: [f32; 3],
    /// Omitted targeting follows the head, including its actor-local offset.
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub target_anchor: TargetAnchor,
    pub head_anchor: HeadAnchor,
    #[serde(
        default = "crate::defaults::unit",
        skip_serializing_if = "crate::defaults::is_unit"
    )]
    pub model_scale: f32,
    #[serde(
        default = "shadow::default",
        skip_serializing_if = "shadow::is_default"
    )]
    pub shadow: Option<Shadow>,
    #[serde(
        default = "crate::defaults::unit",
        skip_serializing_if = "crate::defaults::is_unit"
    )]
    pub effect_scale: f32,
    /// Independent recurring effects attached to the actor's root.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub passive_effects: Vec<RecurringEffect>,
    /// Recurring effect while the actor rests between actions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_effect: Option<RecurringEffect>,
    /// Recurring effect while approaching a target or returning to formation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub movement_effect: Option<RecurringEffect>,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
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
    pub overlimit_bone: String,
    #[serde(
        default = "crate::defaults::unit",
        skip_serializing_if = "crate::defaults::is_unit"
    )]
    pub overlimit_scale: f32,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub overlimit_gain: u8,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub initial_overlimit: i16,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub ground_offset: f32,
    /// Casting defaults are shared by the format; each actor only stores overrides.
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub casting: Casting,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct RecurringEffect {
    pub program: u16,
    pub interval: u16,
}

fn idle_variation_default() -> u8 {
    30
}
fn idle_variation_is_default(value: &u8) -> bool {
    *value == 30
}

fn stagger_threshold_default() -> u8 {
    100
}
fn stagger_threshold_is_default(value: &u8) -> bool {
    *value == 100
}

fn stagger_ticks_default() -> u8 {
    60
}
fn stagger_ticks_is_default(value: &u8) -> bool {
    *value == 60
}

fn guard_reduction_default() -> u8 {
    75
}
fn guard_reduction_is_default(value: &u8) -> bool {
    *value == 75
}

fn guard_pressure_limit_default() -> u32 {
    10
}
fn guard_pressure_limit_is_default(value: &u32) -> bool {
    *value == 10
}
