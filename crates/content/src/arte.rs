//! Battle technique and learning rules.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use symphonia_constants::CommonEffect;

pub mod document;
pub mod elemental;

pub const MAX_USES: u16 = 999;

#[derive(
    Debug, Clone, Default, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(default, deny_unknown_fields)]
pub struct Definition {
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub tp_cost: u8,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub element: Option<crate::menu_data::Element>,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub learning: LearningRules<document::Key>,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub capabilities: TechniqueCapabilities,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub admission_flash: Option<AdmissionFlash>,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub learn_on_level_up: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub casting: Casting,
    /// Maximum target distance in world units.
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub action_range: f32,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub cast_time_adjustment: i16,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub recovery_ticks: i16,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub required_level: u16,
}

/// Requirements evaluated when a technique is used. Every prerequisite group must
/// contain a currently learned technique with the requested usage count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(
    default,
    deny_unknown_fields,
    bound(serialize = "I: Serialize", deserialize = "I: Deserialize<'de>")
)]
pub struct LearningRules<I = u16> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route: Option<LearningRoute>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<I>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub technical_successor: Option<I>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strike_successor: Option<I>,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub parent_uses: u16,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub prerequisites: Vec<LearningPrerequisite<I>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub excludes: Vec<I>,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub minimum_angel_progress: u32,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum LearningRoute {
    Technical,
    Strike,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct LearningPrerequisite<I = u16> {
    pub any_of: Vec<I>,
    pub minimum_uses: u16,
}

impl<I> Default for LearningRules<I> {
    fn default() -> Self {
        Self {
            route: None,
            parent: None,
            technical_successor: None,
            strike_successor: None,
            parent_uses: 0,
            prerequisites: vec![],
            excludes: vec![],
            minimum_angel_progress: 0,
        }
    }
}
impl Definition {
    /// The original menu sprites and effect palettes reserve index zero for no element.
    pub fn element_index(&self) -> u8 {
        self.element.map_or(0, |element| element as u8 + 1)
    }
}
impl LearningRules<document::Key> {
    fn validate(&self, entries: &crate::resources::Catalogue<document::Entry>) -> Result<()> {
        let known = |key: &document::Key| entries.resolve(key).is_ok();
        ensure!(
            self.parent
                .iter()
                .chain(&self.technical_successor)
                .chain(&self.strike_successor)
                .chain(&self.excludes)
                .all(known)
                && self
                    .prerequisites
                    .iter()
                    .all(|group| !group.any_of.is_empty() && group.any_of.iter().all(known)),
            "invalid technique learning rule"
        );
        Ok(())
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ArteFamily {
    Basic,
    Advanced,
    Arcane,
    Finisher,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RegalArteFamily {
    Ground,
    AntiAir,
    Aerial,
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
pub enum TechniqueTarget {
    Unavailable,
    #[default]
    Enemy,
    Ally,
    SelfTarget,
}

/// Autonomous admission scope, independent of a spell's eventual effect area.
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
pub enum AiTargetScope {
    #[default]
    Single,
    Group,
    Either,
}

impl AiTargetScope {
    pub fn single(self) -> bool {
        self != Self::Group
    }
    pub fn group(self) -> bool {
        self != Self::Single
    }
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
#[serde(default, deny_unknown_fields)]
pub struct TechniqueCapabilities {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub family: Option<ArteFamily>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub regal_family: Option<RegalArteFamily>,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub spell: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub aerial: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub uses_weapon_reach: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub chains_without_contact: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub target: TechniqueTarget,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub ai_target_scope: AiTargetScope,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub summon: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub offensive: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub revives: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub healing: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub requires_overlimit: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hp_below_percent: Option<u8>,
}

impl TechniqueCapabilities {
    /// Unison ends Over Limit and bypasses ordinary activation checks.
    pub fn unison_eligible(self) -> bool {
        self.target == TechniqueTarget::Enemy
            && self.offensive
            && !self.summon
            && !self.has_activation_gate()
    }

    fn has_activation_gate(self) -> bool {
        self.requires_overlimit || self.hp_below_percent.is_some()
    }

    /// Admission uses the base's target and posture. A variant may change the
    /// combo family on execution. Only martial actions count both uses.
    pub fn validate_elemental_variant(self, base: Self) -> Result<()> {
        ensure!(
            !self.spell && !base.spell && !self.summon && !base.summon,
            "elemental substitution requires two martial artes without summons"
        );
        ensure!(
            !self.has_activation_gate() && !base.has_activation_gate(),
            "elemental substitution cannot require Over Limit or low HP"
        );
        ensure!(
            self.target == base.target
                && self.revives == base.revives
                && self.offensive == base.offensive,
            "elemental substitution requires matching targets, revival and offensive flags"
        );
        ensure!(
            self.regal_family == base.regal_family && self.aerial == base.aerial,
            "elemental substitution requires matching Regal and aerial availability"
        );
        Ok(())
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum AdmissionFlash {
    Basic,
    Advanced,
    Arcane,
}

#[derive(
    Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(default, deny_unknown_fields)]
pub struct Casting {
    /// Preserve the authored cast duration despite equipment or Over Limit.
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub fixed_timing: bool,
    /// Allow a shorter chant at its own lead time if the caster is silent.
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub fallback_when_idle: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub support_target: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub effects: CastingEffects,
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
pub enum CastingEffects {
    #[default]
    Standard,
    Angel,
    Offensive,
    Healing,
}

impl CastingEffects {
    pub fn opening_member(self) -> CommonEffect {
        match self {
            Self::Angel => CommonEffect::AngelOpening,
            _ => CommonEffect::SpellOpening,
        }
    }

    /// Pulse and release members in the common effect bank.
    pub fn members(self) -> [CommonEffect; 2] {
        match self {
            Self::Standard | Self::Angel => {
                [CommonEffect::StandardChant, CommonEffect::SpellRelease]
            }
            Self::Offensive => [CommonEffect::OffensiveChant, CommonEffect::SpellRelease],
            Self::Healing => [CommonEffect::HealingChant, CommonEffect::HealingRelease],
        }
    }
}

#[derive(Debug, Clone)]
pub struct Catalogue {
    pub(crate) entries: crate::resources::Catalogue<document::Entry>,
    pub(crate) learning: BTreeMap<crate::characters::Key, Vec<document::Key>>,
    native_priority: BTreeMap<document::Key, u32>,
}
impl Catalogue {
    pub fn load(files: &crate::prepared::Files) -> Result<Self> {
        Self::from_library(
            files
                .library()
                .context("arte metadata namespace is unavailable")?,
        )
    }
    pub fn definition(&self, key: &document::Key) -> Result<&Definition> {
        Ok(&self
            .entries
            .get(key)
            .with_context(|| format!("missing arte {key}"))?
            .rules)
    }
    /// Override a single combatant's repertoire in an encounter-local catalogue.
    pub fn set_repertoire(
        &mut self,
        owner: crate::characters::Key,
        keys: &[document::Key],
    ) -> Result<()> {
        ensure!(
            keys.iter().collect::<BTreeSet<_>>().len() == keys.len()
                && keys.iter().all(|key| self.entries.resolve(key).is_ok()),
            "invalid battle form repertoire for {owner}"
        );
        self.learning.insert(owner, keys.to_vec());
        Ok(())
    }

    pub fn learned_by(&self, owner: &crate::characters::Key) -> Result<&[document::Key]> {
        self.learning
            .get(owner)
            .map(Vec::as_slice)
            .with_context(|| format!("missing learning list for {owner}"))
    }
    /// AI selections scan by original arte number.
    /// Additional artes follow in the order declared on the character's sheet.
    pub fn battle_candidates(&self, owner: &crate::characters::Key) -> Result<Vec<&document::Key>> {
        let mut keys: Vec<_> = self.learned_by(owner)?.iter().collect();
        keys.sort_by_key(|key| {
            self.native_priority
                .get(key)
                .map_or(u64::MAX, |&id| u64::from(id))
        });
        Ok(keys)
    }
    pub fn new(
        entries: crate::resources::Catalogue<document::Entry>,
        learning: BTreeMap<crate::characters::Key, Vec<document::Key>>,
    ) -> Result<Self> {
        for (key, entry) in entries.iter() {
            ensure!(
                entry.menu.rank <= 2
                    && (!entry.menu.event_only || entry.rules.learning.route.is_none()),
                "invalid arte menu {key}"
            );
            entry.rules.learning.validate(&entries)?;
        }
        for (owner, list) in &learning {
            ensure!(
                list.iter().collect::<BTreeSet<_>>().len() == list.len()
                    && list.iter().all(|key| entries.resolve(key).is_ok()),
                "invalid technique learning list for {owner}"
            );
        }
        Ok(Self {
            entries,
            learning,
            native_priority: BTreeMap::new(),
        })
    }

    pub fn entries(&self) -> &crate::resources::Catalogue<document::Entry> {
        &self.entries
    }

    pub fn learning(&self) -> &BTreeMap<crate::characters::Key, Vec<document::Key>> {
        &self.learning
    }
}
