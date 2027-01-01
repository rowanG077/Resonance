//! Battle technique and learning rules.
use crate::prelude::*;
use symphonia_constants::CommonEffect;

pub mod document;
pub mod elemental;

pub const MAX_USES: u16 = 999;

#[symphonia_script::asset(sparse, Default, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Definition {
    pub tp_cost: u8,
    pub element: Option<crate::menu_data::Element>,
    pub learning: LearningRules<document::Key>,
    pub capabilities: TechniqueCapabilities,
    pub admission_flash: Option<AdmissionFlash>,
    pub learn_on_level_up: bool,
    pub casting: Casting,
    /// Maximum target distance in world units.
    pub action_range: f32,
    pub cast_time_adjustment: i16,
    pub recovery_ticks: i16,
    pub required_level: u16,
}

/// Requirements evaluated when a technique is used. Every prerequisite group must
/// contain a currently learned technique with the requested usage count.
#[symphonia_script::asset(sparse, PartialEq, Eq, defaults)]
#[derive(symphonia_script::TryMap)]
#[serde(
    default,
    deny_unknown_fields,
    bound(serialize = "I: Serialize", deserialize = "I: Deserialize<'de>")
)]
pub struct LearningRules<I = u16> {
    pub route: Option<LearningRoute>,
    pub parent: Option<I>,
    pub technical_successor: Option<I>,
    pub strike_successor: Option<I>,
    pub parent_uses: u16,
    pub prerequisites: Vec<LearningPrerequisite<I>>,
    pub excludes: Vec<I>,
    pub minimum_angel_progress: u32,
}

#[symphonia_script::asset(snake_case, Copy, PartialEq, Eq)]
pub enum LearningRoute {
    Technical,
    Strike,
}

impl LearningRoute {
    /// A neutral T/S balance favors the technical path.
    pub fn from_balance(balance: i8) -> Self {
        if balance > 0 {
            Self::Strike
        } else {
            Self::Technical
        }
    }
}

#[symphonia_script::asset(strict, PartialEq, Eq)]
#[derive(symphonia_script::TryMap)]
pub struct LearningPrerequisite<I = u16> {
    pub any_of: Vec<I>,
    pub minimum_uses: u16,
}

impl Definition {
    /// The original menu sprites and effect palettes reserve index zero for no element.
    pub fn element_index(&self) -> u8 {
        self.element.map_or(0, |element| element as u8 + 1)
    }
}
#[symphonia_script::asset(snake_case, Copy, PartialEq, Eq)]
pub enum ArteFamily {
    Basic,
    Advanced,
    Arcane,
    Finisher,
}

#[symphonia_script::asset(snake_case, Copy, PartialEq, Eq)]
pub enum RegalArteFamily {
    Ground,
    AntiAir,
    Aerial,
}

#[symphonia_script::asset(snake_case, Copy, Default, PartialEq, Eq)]
pub enum TechniqueTarget {
    Unavailable,
    #[default]
    Enemy,
    Ally,
    SelfTarget,
}

/// Autonomous admission scope, independent of a spell's eventual effect area.
#[symphonia_script::asset(snake_case, Copy, Default, PartialEq, Eq)]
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

#[symphonia_script::asset(sparse, Copy, Default, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct TechniqueCapabilities {
    pub family: Option<ArteFamily>,
    pub regal_family: Option<RegalArteFamily>,
    pub spell: bool,
    pub aerial: bool,
    pub uses_weapon_reach: bool,
    pub chains_without_contact: bool,
    pub target: TechniqueTarget,
    pub ai_target_scope: AiTargetScope,
    pub summon: bool,
    pub offensive: bool,
    pub revives: bool,
    pub healing: bool,
    pub requires_overlimit: bool,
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

    /// Keep the command's target and posture compatible with its replacement.
    /// The variant can change combo family, effect area and AI target scope.
    pub fn validate_elemental_variant(self, base: Self) -> Result<()> {
        (self.spell == base.spell && !self.summon && !base.summon).require(
            "elemental substitution requires two martial artes or two spells without summons",
        )?;
        (!self.has_activation_gate() && !base.has_activation_gate())
            .require("elemental substitution cannot require Over Limit or low HP")?;
        (self.target == base.target
            && self.revives == base.revives
            && self.offensive == base.offensive)
            .require(
                "elemental substitution requires matching targets, revival and offensive flags",
            )?;
        (self.regal_family == base.regal_family && self.aerial == base.aerial)
            .require("elemental substitution requires matching Regal and aerial availability")
    }
}

#[symphonia_script::asset(snake_case, Copy, PartialEq, Eq)]
pub enum AdmissionFlash {
    Basic,
    Advanced,
    Arcane,
}

#[symphonia_script::asset(sparse, Default, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Casting {
    /// Preserve the authored cast duration despite equipment or Over Limit.
    pub fixed_timing: bool,
    /// Allow a shorter chant at its own lead time if the caster is silent.
    pub fallback_when_idle: bool,
    pub effects: CastingEffects,
}

#[symphonia_script::asset(snake_case, Copy, Default, PartialEq, Eq)]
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

/// Identity in the shared technique catalogue, distinct from an action handle or use count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TechniqueId(pub u16);

impl TechniqueId {
    pub fn index(self) -> usize {
        usize::from(self.0)
    }
}

impl std::fmt::Display for TechniqueId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

pub type LearningSheets = BTreeMap<crate::characters::Key, std::sync::Arc<Vec<document::Key>>>;

/// Learning links share the stable handle order of the admitted entries.
/// Every battle in this namespace can use the same resolved prerequisites.
#[derive(Debug, Clone)]
pub struct Catalogue {
    links: Vec<LearningRules<TechniqueId>>,
    pub(crate) entries: crate::resources::Catalogue<document::Entry>,
    learning: LearningSheets,
    native_priority: BTreeMap<document::Key, u32>,
}
impl Catalogue {
    pub fn definition(&self, key: &document::Key) -> Result<&Definition> {
        Ok(&self
            .entries
            .get(key)
            .with_context(|| format!("missing arte {key}"))?
            .rules)
    }
    pub fn technique_id(&self, key: &document::Key) -> Result<TechniqueId> {
        self.entries.technique_id(key)
    }
    pub fn links(&self) -> &[LearningRules<TechniqueId>] {
        &self.links
    }

    pub fn learned_by(&self, owner: &crate::characters::Key) -> Result<&[document::Key]> {
        self.learning
            .get(owner)
            .map(|sheet| sheet.as_slice())
            .with_context(|| format!("missing learning list for {owner}"))
    }
    /// AI scans the original arte numbers first. Stable sorting keeps
    /// additional artes in the order declared on the character sheet.
    pub fn battle_priority(&self, id: u16) -> u64 {
        self.entries
            .key(usize::from(id))
            .ok()
            .and_then(|key| self.native_priority.get(key))
            .map_or(u64::MAX, |&id| u64::from(id))
    }
    pub fn new(
        entries: crate::resources::Catalogue<document::Entry>,
        learning: LearningSheets,
    ) -> Result<Self> {
        let links = entries.learning_links()?;
        for (owner, list) in &learning {
            (list.iter().collect::<BTreeSet<_>>().len() == list.len()
                && list.iter().all(|key| entries.resolve(key).is_ok()))
            .require_with(|| format!("invalid technique learning list for {owner}"))?;
        }
        Ok(Self {
            entries,
            learning,
            native_priority: BTreeMap::new(),
            links,
        })
    }

    pub fn entries(&self) -> &crate::resources::Catalogue<document::Entry> {
        &self.entries
    }

    pub fn learning(&self) -> &LearningSheets {
        &self.learning
    }
}

impl crate::resources::Catalogue<document::Entry> {
    pub fn technique_id(&self, key: &document::Key) -> Result<TechniqueId> {
        Ok(TechniqueId(u16::try_from(
            self.resolve(key)
                .with_context(|| format!("unknown learning arte {key}"))?,
        )?))
    }

    pub(crate) fn learning_links(&self) -> Result<Vec<LearningRules<TechniqueId>>> {
        (self.len() <= usize::from(u16::MAX) + 1).require("too many techniques")?;
        self.iter()
            .map(|(key, entry)| {
                (entry.menu.rank <= 2
                    && (!entry.menu.event_only || entry.rules.learning.route.is_none())
                    && entry
                        .menu
                        .forget_with
                        .iter()
                        .all(|key| self.contains_key(key)))
                .require_with(|| format!("invalid arte menu {key}"))?;
                let rule = &entry.rules.learning;
                rule.prerequisites
                    .iter()
                    .all(|group| !group.any_of.is_empty())
                    .require("invalid technique learning rule")?;
                rule.clone()
                    .try_map(|key| self.technique_id(&key))
                    .context("invalid technique learning rule")
            })
            .collect()
    }
}
