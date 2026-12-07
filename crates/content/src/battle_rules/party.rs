//! Character-owned profiles and genuinely shared battle policies.
use crate::arte::document::Key as Arte;
use crate::{
    battle_action::{ActionPose, TargetPolicy},
    battle_profile as profile,
    resources::{Key, Resource},
    sound,
};
use anyhow::{Result, ensure};
use std::collections::BTreeMap;

pub type ProfileKey = Key<Character>;
#[symphonia_script::asset(sparse(weapon_contact_sounds), omit_none, strict)]
pub struct Party {
    pub technique_strategies: BTreeMap<TechniqueStrategy, Limits>,
    pub target_strategies: BTreeMap<TargetPolicy, TargetPolicy>,
    pub companion_positioning: profile::CompanionPositioning,
    pub companion_normal_selection: profile::CompanionNormalSelection,
    pub entry: profile::Entry,
    pub death_voice_pairs: Vec<[crate::characters::Key; 2]>,
    pub affinity_voice: Option<AffinityVoice>,
    #[asset_schema(as = "ContactSounds<sound::EffectKey>")]
    pub elemental_contact_sounds: ContactSounds<sound::Key>,
    /// Equipped weapon overrides for neutral, non-projectile hits.
    #[asset_schema(as = "BTreeMap<crate::items::Key, sound::EffectKey>")]
    pub weapon_contact_sounds: BTreeMap<crate::items::Key, sound::Key>,
    pub lethal_rescue_names: RescueNames,
}
#[symphonia_script::asset(strict)]
pub struct AffinityVoice {
    pub center: crate::characters::Key,
    /// Order breaks equal-affinity ties.
    pub among: Vec<crate::characters::Key>,
}
#[symphonia_script::asset(omit_none, strict)]
pub struct Character {
    pub profile: profile::Profile<sound::Key>,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub combat: profile::Combat,
    pub body_collider: profile::StandingCollider,
    pub default_strategy: Strategy,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub companion_tactics: profile::CompanionTactics,
    pub normal_attacks: BTreeMap<crate::battle_normal::document::Role, Normal>,
    pub special_guard: Option<SpecialGuard>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chant_sequence: Vec<(u16, ActionPose)>,
    /// Hidden commands in selection order. The output need not be learned.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub finishers: Vec<Finisher>,
    pub casting_voices: profile::VoicePolicy<sound::Key, crate::arte::document::Key>,
    #[asset_schema(as = "sound::EffectKey")]
    pub contact_sound: sound::Key,
    pub overlimit_voice: Option<sound::Key>,
    pub item_use_offset: [f32; 3],
}

/// The character's defensive arte and its startup feedback.
#[symphonia_script::asset(omit_none, strict)]
pub struct SpecialGuard {
    pub arte: crate::arte::document::Key,
    /// Program in the shared technique effect bank.
    pub effect: u16,
    #[asset_schema(as = "sound::EffectKey")]
    pub sound: sound::Key,
    pub voice: Option<sound::Key>,
}

#[symphonia_script::asset(omit_none, strict)]
pub struct Finisher {
    pub output: Arte,
    pub trigger: FinisherTrigger,
    pub event_flag: Option<u16>,
    pub minimum_story: Option<i32>,
    pub item: Option<crate::items::Key>,
    pub learn_on_victory: Option<Arte>,
}

impl Finisher {
    /// Hidden commands need prepared actions even before the character learns them.
    pub(crate) fn required_artes(&self) -> impl Iterator<Item = &Arte> {
        let (input, training) = match &self.trigger {
            FinisherTrigger::Cast {
                input,
                required_uses,
                ..
            } => (Some(input), Some(required_uses.keys())),
            FinisherTrigger::Martial(MartialTrigger::Overlimit { input, .. }) => {
                (Some(input), None)
            }
            _ => (None, None),
        };
        std::iter::once(&self.output)
            .chain(&self.learn_on_victory)
            .chain(input)
            .chain(training.into_iter().flatten())
    }
}

#[symphonia_script::asset(snake_case, strict)]
pub enum FinisherTrigger {
    Cast {
        input: Arte,
        required_uses: BTreeMap<Arte, u16>,
        payment: CastReplacementTrigger,
    },
    #[serde(untagged)]
    Martial(MartialTrigger),
}

#[symphonia_script::asset(snake_case, strict, Copy)]
pub enum CastReplacementTrigger {
    Chance {
        one_in: u16,
    },
    /// Consume Over Limit when the replacement starts its release.
    SpendOverlimit,
}

/// Resolve named command inputs and the optional blocking actor once at entry.
/// A form supplies links, while a character profile supplies native activations.
#[symphonia_script::asset(snake_case, strict, omit_none, PartialEq, symphonia_script::TryMap)]
pub enum MartialTrigger<A = Arte, B = Option<(crate::characters::Key, crate::items::Key)>> {
    Replace(Vec<A>),
    FollowUp {
        after: Vec<A>,
        #[serde(default)]
        hold_attack: bool,
    },
    Overlimit {
        input: A,
        uses: u16,
        condition: FinisherCondition,
    },
    Buttons {
        hp_below_percent: u8,
        weapon: Option<crate::items::Key>,
        #[serde(default)]
        unless_equipped: B,
    },
}

#[symphonia_script::asset(snake_case, Copy, PartialEq)]
pub enum FinisherCondition {
    Charged,
    LastSurvivorStrongCharge { maximum_hp_percent: u8 },
    LowHp { maximum_hp_percent: u8 },
    GroundAntiAirAerialCombo,
}

#[symphonia_script::asset(sparse(continuation, buffer_aerial_input), omit_none, strict)]
pub struct Normal {
    pub action: crate::action::Key,
    pub continuation: crate::battle_normal::document::Choices,
    /// Read follow-up inputs as aerial directions even before this attack lifts off.
    pub buffer_aerial_input: bool,
    pub reach: [u16; 2],
    /// A second combo decision on the same attack timeline.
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
        requirements! {
            "battle profile requires every directional normal role" =>
                crate::battle_normal::document::Role::ALL
                    .iter()
                    .all(|role| self.normal_attacks.contains_key(role));
            "invalid item-use offset" => self.item_use_offset.iter().all(|v| v.is_finite());
        }
        Ok(())
    }
    fn validate_links(&self, owner: &ProfileKey, library: &crate::library::Library) -> Result<()> {
        for (role, normal) in &self.normal_attacks {
            let action = library.entry(&normal.action)?;
            requirements!("profile {owner} normal {role:?} requires a normal or martial action" =>
                matches!(
                    action.execution,
                    crate::action::Execution::Martial(_) | crate::action::Execution::Normal { .. }
                )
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
                    !matches!(actions.get(&arte.action)?.execution, Execution::Unavailable),
                    "profile {owner} finishers[{index}] requires {key}, but {} is unavailable",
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
            use FinisherTrigger::{Cast, Martial};
            use MartialTrigger::{Buttons, Overlimit};
            let spell = output.rules.capabilities.spell;
            requirements! {
                "profile {owner} has incompatible finisher {}" , rule.output =>
                    output.rules.capabilities.family == Some(crate::arte::ArteFamily::Finisher),
                    spell == matches!(rule.trigger, Cast { .. });
                "only martial finishers grant an arte on victory" =>
                    rule.learn_on_victory.is_none() || !spell;
            }
            match &rule.trigger {
                Cast {
                    input,
                    required_uses,
                    payment,
                } => {
                    let valid = match payment {
                        CastReplacementTrigger::Chance { one_in } => *one_in > 0,
                        CastReplacementTrigger::SpendOverlimit => {
                            required_uses.len() == 1 && required_uses.contains_key(input)
                        }
                    };
                    requirements!("profile {owner} finishers[{index}] has invalid cast replacement for {}", rule.output =>
                        valid, !required_uses.is_empty(),
                        required_uses.values().all(|uses| (1..=crate::arte::MAX_USES).contains(uses)),
                        input != &rule.output, artes.get(input)?.rules.capabilities.spell
                    );
                }
                Martial(Overlimit {
                    input,
                    uses,
                    condition,
                }) => {
                    requirements!("invalid finisher prerequisite for {}", rule.output =>
                        (1..=crate::arte::MAX_USES).contains(uses),
                        input != &rule.output, !artes.get(input)?.rules.capabilities.spell
                    );
                    if let FinisherCondition::LastSurvivorStrongCharge { maximum_hp_percent }
                    | FinisherCondition::LowHp { maximum_hp_percent } = condition
                    {
                        ensure!(
                            (1..=100).contains(maximum_hp_percent),
                            "profile {owner} finishers[{index}] for {} requires maximum_hp_percent in 1..=100",
                            rule.output
                        );
                    }
                }
                Martial(Buttons {
                    hp_below_percent, ..
                }) => {
                    ensure!(
                        (1..=100).contains(hp_below_percent),
                        "invalid finisher HP threshold"
                    );
                }
                Martial(_) => {
                    anyhow::bail!("profile {owner} finishers[{index}] requires a profile trigger")
                }
            }
        }
        Ok(())
    }
}
use crate::strategy::{PositionStrategy, TechniqueStrategy};

#[symphonia_script::asset(strict, Copy)]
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
#[symphonia_script::asset(strict, array)]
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

#[symphonia_script::asset(strict, array)]
pub struct RescueNames {
    pub angel_tear: String,
    pub revive: String,
    pub resurrect: String,
    pub resurrection_ring: String,
    pub reverse_doll: String,
}

impl Party {
    pub fn validate(&self) -> Result<()> {
        self.companion_positioning.validate()?;
        self.companion_normal_selection.validate()?;
        requirements!("party strategies require every technique policy" =>
            TechniqueStrategy::ALL
                .iter()
                .all(|key| self.technique_strategies.contains_key(key))
        );
        for value in self.technique_strategies.values() {
            value.validate()?;
        }
        requirements!("party strategies require all living-opponent handlers" =>
            TargetPolicy::PARTY.iter().all(|key| self
                .target_strategies
                .get(key)
                .is_some_and(|v| TargetPolicy::PARTY.contains(v)))
        );
        Ok(())
    }
    pub(crate) fn validate_links(
        &self,
        _path: &str,
        library: &crate::library::Library,
    ) -> Result<()> {
        for weapon in self.weapon_contact_sounds.keys() {
            let item = library.entry(weapon)?;
            requirements!("contact sound requires a weapon, found {weapon}" =>
                item.category.equipment_kind() == Some(symphonia_constants::EquipmentClass::Weapon)
            );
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
