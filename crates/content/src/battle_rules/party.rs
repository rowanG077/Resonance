//! Character-owned profiles and genuinely shared battle policies.
use crate::{
    battle_action::{ActionPose, TargetPolicy},
    battle_profile as profile,
    resources::{Key, Resource},
    sound,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type ProfileKey = Key<Character>;
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Party {
    pub technique_strategies: BTreeMap<TechniqueStrategy, Limits>,
    pub target_strategies: BTreeMap<TargetPolicy, TargetPolicy>,
    pub companion_positioning: profile::CompanionPositioning,
    pub companion_normal_selection: profile::CompanionNormalSelection,
    pub entry: profile::Entry,
    pub death_voice_pairs: Vec<[crate::characters::Key; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub affinity_voice: Option<AffinityVoice>,
    pub elemental_contact_sounds: ContactSounds<sound::Key>,
    /// Equipped weapon overrides for neutral, non-projectile hits.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub weapon_contact_sounds: BTreeMap<crate::items::Key, sound::Key>,
    pub lethal_rescue_names: RescueNames,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct AffinityVoice {
    pub center: crate::characters::Key,
    /// Order breaks equal-affinity ties.
    pub among: Vec<crate::characters::Key>,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Character {
    pub profile: profile::Profile<sound::Key>,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub combat: profile::Combat,
    pub body_collider: profile::StandingCollider,
    pub default_strategy: Strategy,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub companion_tactics: profile::CompanionTactics,
    pub normal_attacks: BTreeMap<crate::battle_normal::document::Role, Normal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub special_guard: Option<SpecialGuard>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chant_sequence: Vec<(u16, ActionPose)>,
    /// Hidden commands in selection order. The output need not be learned.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub finishers: Vec<Finisher>,
    pub casting_voices: profile::VoicePolicy<sound::Key, crate::arte::document::Key>,
    pub contact_sound: sound::Key,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overlimit_voice: Option<sound::Key>,
    pub item_use_offset: [f32; 3],
}

/// The character's defensive arte and its startup feedback.
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct SpecialGuard {
    pub arte: crate::arte::document::Key,
    /// Program in the shared technique effect bank.
    pub effect: u16,
    pub sound: sound::Key,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<sound::Key>,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Finisher {
    pub output: crate::arte::document::Key,
    pub trigger: FinisherTrigger,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_flag: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum_story: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub learn_on_victory: Option<crate::arte::document::Key>,
}

impl Finisher {
    /// Hidden commands need prepared actions even before the character learns them.
    pub(crate) fn required_artes(&self) -> impl Iterator<Item = &crate::arte::document::Key> {
        let (input, training) = match &self.trigger {
            FinisherTrigger::ChanceCast {
                input,
                required_uses,
                ..
            } => (Some(input), Some(required_uses.keys())),
            FinisherTrigger::OverlimitCast { input, .. }
            | FinisherTrigger::OverlimitAttack { input, .. } => (Some(input), None),
            FinisherTrigger::Buttons { .. } => (None, None),
        };
        std::iter::once(&self.output)
            .chain(&self.learn_on_victory)
            .chain(input)
            .chain(training.into_iter().flatten())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum FinisherTrigger {
    ChanceCast {
        input: crate::arte::document::Key,
        required_uses: BTreeMap<crate::arte::document::Key, u16>,
        one_in: u16,
    },
    OverlimitCast {
        input: crate::arte::document::Key,
        uses: u16,
    },
    OverlimitAttack {
        input: crate::arte::document::Key,
        uses: u16,
        condition: FinisherCondition,
    },
    /// Hold Attack, Technique and Guard together.
    Buttons {
        hp_below_percent: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        weapon: Option<crate::items::Key>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        item: Option<crate::items::Key>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unless_equipped: Option<(crate::characters::Key, crate::items::Key)>,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
pub enum FinisherCondition {
    Charged,
    LastSurvivorStrongCharge { maximum_hp_percent: u8 },
    LowHp { maximum_hp_percent: u8 },
    GroundAntiAirAerialCombo,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Normal {
    pub action: crate::action::Key,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub continuation: crate::battle_normal::document::Choices,
    pub reach: [u16; 2],
    /// A second combo decision on the same attack timeline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chain_retry_at: Option<u16>,
}
impl Resource for Character {
    const FAMILY: &'static str = "battle-profile";
    const ROOT: &'static str = "battle/profiles";
    const ENTRY: &'static str = "profile.jsonc";
    fn validate(&self) -> Result<()> {
        self.combat.validate()?;
        self.body_collider.validate()?;
        self.companion_tactics.validate()?;
        ensure!(
            crate::battle_normal::document::Role::ALL
                .iter()
                .all(|role| self.normal_attacks.contains_key(role)),
            "battle profile requires every directional normal role"
        );
        ensure!(
            self.item_use_offset.iter().all(|v| v.is_finite()),
            "invalid item-use offset"
        );
        Ok(())
    }
    fn validate_links(&self, owner: &ProfileKey, library: &crate::library::Library) -> Result<()> {
        crate::resources::property(
            "$[\"contact_sound\"]",
            sound::require_role(library, &self.contact_sound, sound::Role::Effect),
        )?;
        if let Some(guard) = &self.special_guard {
            crate::resources::property(
                "$[\"special_guard\"][\"sound\"]",
                sound::require_role(library, &guard.sound, sound::Role::Effect),
            )?;
        }
        for (role, normal) in &self.normal_attacks {
            let action = library
                .catalogue::<crate::action::Definition>()?
                .get(&normal.action)?;
            ensure!(
                matches!(
                    action.execution,
                    crate::action::Execution::Martial(_) | crate::action::Execution::Normal { .. }
                ),
                "profile {owner} normal {role:?} requires a normal or martial action"
            );
        }
        use crate::action::Execution;
        let artes = library.catalogue::<crate::arte::document::Entry>()?;
        let actions = library.catalogue::<crate::action::Definition>()?;
        let mut rewards = BTreeMap::new();
        for (index, rule) in self.finishers.iter().enumerate() {
            for key in rule.required_artes() {
                let arte = artes.get(key)?;
                ensure!(
                    matches!(
                        (
                            &actions.get(&arte.action)?.execution,
                            arte.rules.capabilities.spell
                        ),
                        (Execution::Cast { .. } | Execution::Spell(_), true)
                            | (Execution::Technique { .. } | Execution::Martial(_), false)
                    ),
                    "profile {owner} finishers[{index}] requires {key} with a compatible action, got {}",
                    arte.action
                );
            }
            let output = artes.get(&rule.output)?;
            if let Some((previous, reward)) =
                rewards.insert(&rule.output, (index, &rule.learn_on_victory))
            {
                ensure!(
                    reward == &rule.learn_on_victory,
                    "profile {owner} finishers[{previous}] and finishers[{index}] disagree on learn_on_victory for {}",
                    rule.output
                );
            }
            ensure!(
                output.rules.capabilities.family == Some(crate::arte::ArteFamily::Finisher)
                    && output.rules.capabilities.spell
                        == matches!(
                            rule.trigger,
                            FinisherTrigger::OverlimitCast { .. }
                                | FinisherTrigger::ChanceCast { .. }
                        ),
                "profile {owner} has incompatible finisher {}",
                rule.output
            );
            ensure!(
                rule.learn_on_victory.is_none() || !output.rules.capabilities.spell,
                "only martial finishers grant an arte on victory"
            );
            if let FinisherTrigger::OverlimitAttack {
                condition:
                    FinisherCondition::LastSurvivorStrongCharge { maximum_hp_percent }
                    | FinisherCondition::LowHp { maximum_hp_percent },
                ..
            } = rule.trigger
            {
                ensure!(
                    (1..=100).contains(&maximum_hp_percent),
                    "profile {owner} finishers[{index}] for {} requires maximum_hp_percent in 1..=100",
                    rule.output
                );
            }
            match &rule.trigger {
                FinisherTrigger::ChanceCast {
                    input,
                    required_uses,
                    one_in,
                } => {
                    ensure!(
                        *one_in > 0
                            && !required_uses.is_empty()
                            && required_uses
                                .values()
                                .all(|uses| (1..=crate::arte::MAX_USES).contains(uses))
                            && input != &rule.output
                            && artes.get(input)?.rules.capabilities.spell,
                        "profile {owner} finishers[{index}] has invalid cast replacement for {}",
                        rule.output
                    );
                }
                FinisherTrigger::OverlimitCast { input, uses }
                | FinisherTrigger::OverlimitAttack { input, uses, .. } => {
                    ensure!(
                        (1..=crate::arte::MAX_USES).contains(uses)
                            && input != &rule.output
                            && artes.get(input)?.rules.capabilities.spell
                                == output.rules.capabilities.spell,
                        "invalid finisher prerequisite for {}",
                        rule.output
                    );
                }
                FinisherTrigger::Buttons {
                    hp_below_percent,
                    weapon,
                    item,
                    unless_equipped,
                } => {
                    ensure!(
                        (1..=100).contains(hp_below_percent),
                        "invalid finisher HP threshold"
                    );
                    let items = library.catalogue::<crate::items::Entry>()?;
                    for key in weapon.iter().chain(item) {
                        items.get(key)?;
                    }
                    if let Some((character, key)) = unless_equipped {
                        library
                            .catalogue::<crate::characters::Entry>()?
                            .get(character)?;
                        items.get(key)?;
                    }
                }
            }
        }
        Ok(())
    }
}
use crate::strategy::{PositionStrategy, TechniqueStrategy};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Strategy {
    pub target: TargetPolicy,
    pub techniques: TechniqueStrategy,
    pub position: PositionStrategy,
}

impl Strategy {
    pub fn from_ids([target, techniques, position]: [u8; 3]) -> Result<Self> {
        ensure!(
            (1..=8).contains(&target),
            "invalid party targeting strategy"
        );
        Ok(Self {
            target: target.try_into()?,
            techniques: techniques.try_into()?,
            position: position.try_into()?,
        })
    }

    pub fn choices(self) -> Result<[u8; 3]> {
        let target = match self.target {
            TargetPolicy::Nearest => 1,
            TargetPolicy::Farthest => 2,
            TargetPolicy::Leader => 3,
            TargetPolicy::Spread => 4,
            TargetPolicy::Flying => 5,
            TargetPolicy::Casting => 6,
            TargetPolicy::LowestHp => 7,
            TargetPolicy::Protect => 8,
            _ => anyhow::bail!("invalid party targeting strategy"),
        };
        Ok([target, self.techniques as u8, self.position as u8])
    }
}

pub use profile::CompanionLimits as Limits;

/// Eight element-specific contact cues; neutral contacts belong to each character.
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct ContactSounds<A = u8> {
    pub water: A,
    pub wind: A,
    pub fire: A,
    pub earth: A,
    pub lightning: A,
    pub ice: A,
    pub light: A,
    pub darkness: A,
}

impl<A> From<[A; 8]> for ContactSounds<A> {
    fn from([water, wind, fire, earth, lightning, ice, light, darkness]: [A; 8]) -> Self {
        Self {
            water,
            wind,
            fire,
            earth,
            lightning,
            ice,
            light,
            darkness,
        }
    }
}

impl<A> From<ContactSounds<A>> for [A; 8] {
    fn from(v: ContactSounds<A>) -> Self {
        [
            v.water,
            v.wind,
            v.fire,
            v.earth,
            v.lightning,
            v.ice,
            v.light,
            v.darkness,
        ]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct RescueNames {
    pub angel_tear: String,
    pub revive: String,
    pub resurrect: String,
    pub resurrection_ring: String,
    pub reverse_doll: String,
}

impl From<[String; 5]> for RescueNames {
    fn from(
        [
            angel_tear,
            revive,
            resurrect,
            resurrection_ring,
            reverse_doll,
        ]: [String; 5],
    ) -> Self {
        Self {
            angel_tear,
            revive,
            resurrect,
            resurrection_ring,
            reverse_doll,
        }
    }
}

impl From<RescueNames> for [String; 5] {
    fn from(v: RescueNames) -> Self {
        [
            v.angel_tear,
            v.revive,
            v.resurrect,
            v.resurrection_ring,
            v.reverse_doll,
        ]
    }
}

impl Party {
    pub fn validate(&self) -> Result<()> {
        self.companion_positioning.validate()?;
        self.companion_normal_selection.validate()?;
        ensure!(
            TechniqueStrategy::ALL
                .iter()
                .all(|key| self.technique_strategies.contains_key(key)),
            "party strategies require every technique policy"
        );
        for value in self.technique_strategies.values() {
            value.validate()?;
        }
        ensure!(
            TargetPolicy::PARTY.iter().all(|key| self
                .target_strategies
                .get(key)
                .is_some_and(|v| TargetPolicy::PARTY.contains(v))),
            "party strategies require all living-opponent handlers"
        );
        Ok(())
    }
    pub(crate) fn validate_links(
        &self,
        path: &str,
        library: &crate::library::Library,
    ) -> Result<()> {
        for key in <[sound::Key; 8]>::from(self.elemental_contact_sounds.clone()) {
            for property in
                library.reference_properties(path, &key, "$[\"elemental_contact_sounds\"]")
            {
                crate::resources::property(
                    property,
                    crate::sound::require_role(library, &key, sound::Role::Effect),
                )?;
            }
        }
        for (weapon, key) in &self.weapon_contact_sounds {
            let item = library.catalogue::<crate::items::Entry>()?.get(weapon)?;
            ensure!(
                item.category.equipment_kind() == Some(symphonia_constants::EquipmentClass::Weapon),
                "contact sound requires a weapon, found {weapon}"
            );
            sound::require_role_at(
                library,
                path,
                "$[\"weapon_contact_sounds\"]",
                key,
                sound::Role::Effect,
            )?;
        }
        if let Some(policy) = &self.affinity_voice {
            ensure!(
                !policy.among.contains(&policy.center)
                    && policy
                        .among
                        .iter()
                        .collect::<std::collections::BTreeSet<_>>()
                        .len()
                        == policy.among.len(),
                "affinity voice cohort must contain distinct characters apart from its center"
            );
        }
        Ok(())
    }
}
