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
    pub body_collider: profile::StandingCollider,
    pub default_strategy: Strategy,
    pub normal_attacks: BTreeMap<crate::battle_normal::document::Role, Normal>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chant_sequence: Vec<(u16, ActionPose)>,
    pub casting_voices: profile::VoicePolicy<sound::Key, crate::arte::document::Key>,
    pub contact_sound: sound::Key,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overlimit_voice: Option<sound::Key>,
    pub item_use_offset: [f32; 3],
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Normal {
    pub action: crate::action::Key,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub continuation: crate::battle_normal::document::Choices,
    pub reach: [u16; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chain_retry_at: Option<u16>,
}
impl Resource for Character {
    const FAMILY: &'static str = "battle-profile";
    const ROOT: &'static str = "battle/profiles";
    const ENTRY: &'static str = "profile.jsonc";
    fn validate(&self) -> Result<()> {
        self.body_collider.validate()?;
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
        for (role, normal) in &self.normal_attacks {
            let action = library
                .catalogue::<crate::action::Definition>()?
                .get(&normal.action)?;
            ensure!(
                matches!(
                    action.execution,
                    crate::action::Execution::Martial(_)
                        | crate::action::Execution::NativeNormal { .. }
                ),
                "profile {owner} normal {role:?} requires a martial action"
            );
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
