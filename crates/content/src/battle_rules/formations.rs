//! Named formations retain enemy identities; slots are private to each encounter.
use crate::{
    battle_enemy::document::Key as EnemyKey,
    battle_formation as runtime,
    resources::{Key, Resource},
};
use anyhow::{Result, ensure};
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

#[symphonia_script::asset(sparse(hunting), strict, PartialEq, Eq)]
pub struct Pool {
    /// Order is significant for the same random draw.
    pub choices: Vec<runtime::WeightedFormation<FormationKey>>,
    pub hunting: Hunting,
}

/// How the initiating field symbol contributes to Presea's Hunter title.
#[symphonia_script::asset(snake_case, Default, Copy, PartialEq, Eq)]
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
#[symphonia_script::asset(sparse(reserves, escape_restricted), strict, PartialEq, Eq)]
pub struct Formation {
    pub actors: Vec<Actor>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub bonus_drops: crate::monster::BonusDrops,
    pub reserves: Vec<Reserve>,
    #[initial(true)]
    pub play_music: bool,
    #[initial(true)]
    pub celebrate: bool,
    /// Play the pose and speech after staging the victory lineup.
    #[initial(true)]
    pub victory_performance: bool,
    #[initial(true)]
    pub entry_voice: bool,
    pub escape_restricted: bool,
}
#[symphonia_script::asset(sparse(hidden_name), strict, PartialEq, Eq)]
pub struct Reserve {
    pub enemy: EnemyKey,
    pub hidden_name: bool,
}
#[symphonia_script::asset(sparse, strict, PartialEq, Eq)]
pub struct Actor {
    #[required]
    pub enemy: EnemyKey,
    #[initial(1)]
    pub count: u8,
    pub hidden_name: bool,
    #[serde(
        default,
        skip_serializing_if = "crate::defaults::is_default",
        rename = "statistics_variant"
    )]
    pub variant: u8,
    pub texture_variant: u8,
    pub weapon_variant: u8,
    pub position: Option<[i16; 2]>,
    pub unsupported_reason: Option<String>,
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
