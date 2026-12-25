//! Named formations retain enemy identities; slots are private to each encounter.
use crate::{
    battle_enemy::document::Key as EnemyKey,
    battle_formation as runtime,
    resources::{Key, Resource},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub type FormationKey = Key<Formation>;
pub type PoolKey = Key<Pool>;
impl Resource for Formation {
    const FAMILY: &'static str = "formation";
    const ROOT: &'static str = "battle/formations";
    const ENTRY: &'static str = "formation.jsonc";
    fn validate(&self) -> Result<()> {
        ensure!(
            self.actors.iter().all(|actor| actor.count > 0),
            "formation has an empty actor group"
        );
        ensure!(
            self.actors
                .iter()
                .map(|actor| usize::from(actor.count))
                .sum::<usize>()
                <= usize::from(u8::MAX) + 1,
            "formation exceeds actor capacity"
        );
        let limit = usize::from(u8::MAX) + 1;
        if self.actors.len() + self.reserves.len() > limit {
            let resources = self
                .actors
                .iter()
                .map(|a| (&a.enemy, a.hidden_name))
                .chain(self.reserves.iter().map(|r| (&r.enemy, r.hidden_name)))
                .collect::<BTreeSet<_>>();
            ensure!(
                resources.len() <= limit,
                "too many formation resource slots"
            );
        }
        Ok(())
    }
}
impl Resource for Pool {
    const FAMILY: &'static str = "encounter-pool";
    const ROOT: &'static str = "battle/encounter-pools";
    const ENTRY: &'static str = "pool.jsonc";
    fn validate(&self) -> Result<()> {
        ensure!(
            !self.choices.is_empty() && self.choices.iter().all(|choice| choice.weight > 0),
            "empty encounter pool choice"
        );
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Pool {
    /// Order is significant for the same random draw.
    pub choices: Vec<runtime::WeightedFormation<FormationKey>>,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub hunting: Hunting,
}

/// How the initiating field symbol contributes to Presea's Hunter title.
#[derive(
    Debug,
    Default,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Hunting {
    #[default]
    Model,
    Skip,
    Group(u8),
}
impl Pool {
    pub fn select(&self, random: u32) -> Result<FormationKey> {
        runtime::select(&self.choices, random)
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Formation {
    pub actors: Vec<Actor>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub bonus_drops: crate::monster::BonusDrops,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reserves: Vec<Reserve>,
    #[serde(
        default = "crate::defaults::enabled",
        skip_serializing_if = "crate::defaults::is_enabled"
    )]
    pub play_music: bool,
    #[serde(
        default = "crate::defaults::enabled",
        skip_serializing_if = "crate::defaults::is_enabled"
    )]
    pub celebrate: bool,
    /// Play the pose and speech after staging the victory lineup.
    #[serde(
        default = "crate::defaults::enabled",
        skip_serializing_if = "crate::defaults::is_enabled"
    )]
    pub victory_performance: bool,
    #[serde(
        default = "crate::defaults::enabled",
        skip_serializing_if = "crate::defaults::is_enabled"
    )]
    pub entry_voice: bool,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub escape_restricted: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Reserve {
    pub enemy: EnemyKey,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub hidden_name: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Actor {
    pub enemy: EnemyKey,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub count: u8,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub hidden_name: bool,
    #[serde(
        default,
        skip_serializing_if = "crate::defaults::is_default",
        rename = "statistics_variant"
    )]
    pub variant: u8,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub texture_variant: u8,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub weapon_variant: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<[i16; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsupported_reason: Option<String>,
}
fn one() -> u8 {
    1
}
fn is_one(value: &u8) -> bool {
    *value == 1
}
/// Native observations number each distinct (enemy, hidden name) pair in first-use order.
pub struct Slots<'a> {
    pub resources: indexmap::IndexSet<(&'a EnemyKey, bool)>,
    pub actors: Vec<(usize, &'a Actor)>,
}
impl Formation {
    pub fn settings(&self) -> runtime::Settings {
        runtime::Settings {
            play_music: self.play_music,
            celebrate: self.celebrate,
            victory_performance: self.victory_performance,
            entry_voice: self.entry_voice,
            escape_restricted: self.escape_restricted,
        }
    }

    /// Bind all declared resources, including reserves, before yielding the counted spawns.
    pub fn bind<'a, S: Copy>(
        &'a self,
        mut slot: impl FnMut(&'a EnemyKey, bool) -> Result<S>,
    ) -> Result<Vec<(S, &'a Actor)>> {
        let mut spawns = Vec::with_capacity(self.actors.len());
        for actor in &self.actors {
            let slot = slot(&actor.enemy, actor.hidden_name)?;
            spawns.extend(std::iter::repeat_n((slot, actor), usize::from(actor.count)));
        }
        for reserve in &self.reserves {
            slot(&reserve.enemy, reserve.hidden_name)?;
        }
        Ok(spawns)
    }

    pub fn slots(&self) -> Result<Slots<'_>> {
        self.validate()?;
        let mut resources = indexmap::IndexSet::new();
        let actors = self.bind(|enemy, hidden| Ok(resources.insert_full((enemy, hidden)).0))?;
        Ok(Slots { resources, actors })
    }
}
