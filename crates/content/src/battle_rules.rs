//! Editable shared battle rules. Source provenance stays with the importer;
//! gameplay IDs are translated to named owners during preparation.
use crate::{
    battle_defense_system as defense, battle_profile as profile, battle_projectile as projectile,
    battle_recoil as recoil, battle_unison as unison_runtime,
    library::{Library, Snapshot},
    preparation::JSON_LIMIT,
    prepared::Files,
};
use anyhow::{Context, Result, ensure};
use std::{collections::BTreeMap, sync::Arc};

pub const PARTY: &str = "battle/party/rules.jsonc";
pub const ENEMY_AI: &str = "battle/enemy-ai.jsonc";

mod formations;
pub use formations::{
    Actor as FormationActor, Formation, FormationKey, Hunting, Pool as FormationPool, PoolKey,
    Reserve as FormationReserve,
};

mod party;
pub use party::{
    AffinityVoice, Character, Finisher, FinisherCondition, FinisherTrigger, Normal, Party,
    ProfileKey, SpecialGuard, Strategy,
};

fn read_party(
    namespace: &Library,
    mut read: impl FnMut(&str) -> Result<Arc<[u8]>>,
) -> Result<profile::Table> {
    let common = rule(namespace, &mut read, PARTY)?;
    let mut members = BTreeMap::new();
    for (owner, character) in namespace.catalogue::<crate::characters::Entry>()?.iter() {
        if let Some(key) = &character.battle {
            read(&key.entry_path())?;
            members.insert(
                owner.clone(),
                namespace.catalogue::<Character>()?.get(key)?.clone(),
            );
        }
    }
    Ok(profile::Table { members, common })
}

#[path = "battle_rules/defense.rs"]
mod defense_document;
pub use defense_document::DefenseSystem;
pub mod unison;
pub use unison::{MATCHING as UNISON_MATCHING, Member as UnisonMember, NativeMatching, Unison};

#[path = "battle_rules/recoil.rs"]
mod recoil_document;
pub use recoil_document::{Impulse as RecoilImpulse, Recoil};
#[derive(Clone)]
pub struct Captured {
    pub party: profile::Table,
    pub defense: DefenseSystem,
    pub unison: unison_runtime::Catalogue,
    pub projectiles: projectile::Table,
    pub recoil: recoil::Table,
    pub techniques: crate::arte::Catalogue,
}

/// A rule read records the source bytes for replay, but always returns the
/// already admitted document. Unused projectile templates stay cold until a
/// particular actor and rig request them.
fn rule<T: Clone + Send + Sync + 'static>(
    namespace: &Library,
    mut read: impl FnMut(&str) -> Result<Arc<[u8]>>,
    path: &str,
) -> Result<T> {
    read(path)?;
    namespace.document(path).cloned()
}

pub fn capture(snapshot: &mut Snapshot, cancelled: &impl Fn() -> bool) -> Result<Captured> {
    let namespace = snapshot.library().clone();
    let mut read = |path: &str| {
        ensure!(!cancelled(), "battle rules preparation cancelled");
        snapshot.read(path, JSON_LIMIT)
    };
    let techniques = crate::arte::Catalogue::from_library(&namespace)?;
    read(ENEMY_AI)?;
    let result = Captured {
        party: read_party(&namespace, &mut read)?,
        defense: rule(&namespace, &mut read, defense::PATH)?,
        unison: rule(&namespace, &mut read, unison_runtime::PATH)?,
        projectiles: rule(&namespace, &mut read, projectile::PATH)?,
        recoil: rule::<Recoil>(&namespace, read, recoil::PATH)?.prepare()?,
        techniques,
    };
    ensure!(!cancelled(), "battle rules preparation cancelled");
    Ok(result)
}

fn library(files: &Files) -> Result<&Library> {
    files.library().context("battle namespace is unavailable")
}

pub fn party(files: &Files) -> Result<profile::Table> {
    read_party(library(files)?, |path| files.read(path))
}
pub fn defense(files: &Files) -> Result<DefenseSystem> {
    rule(library(files)?, |path| files.read(path), defense::PATH)
}
pub fn unison(files: &Files) -> Result<unison_runtime::Catalogue> {
    rule(
        library(files)?,
        |path| files.read(path),
        unison_runtime::PATH,
    )
}
pub fn projectiles(files: &Files) -> Result<projectile::Table> {
    rule(library(files)?, |path| files.read(path), projectile::PATH)
}
pub fn recoil(files: &Files) -> Result<recoil::Table> {
    rule::<Recoil>(library(files)?, |path| files.read(path), recoil::PATH)?.prepare()
}

#[cfg(test)]
mod declarations_tests;
