//! Editable shared battle rules. Source provenance stays with the importer;
//! gameplay IDs are translated to named owners during preparation.
use crate::{
    battle_defense_system as defense, battle_profile as profile, battle_projectile as projectile,
    battle_recoil as recoil, battle_unison as unison_runtime, library::Snapshot,
    preparation::JSON_LIMIT, prepared::Files,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

pub const PARTY: &str = "battle/party/rules.jsonc";
pub const ENEMY_AI: &str = "battle/enemy-ai.jsonc";
pub const NORMAL_ATTACKS: &str = "bindings/normal-attacks.jsonc";
pub const MARTIAL_ATTACKS: &str = "bindings/martial-attacks.jsonc";

type Reader<'a> = dyn FnMut(&str) -> Result<Arc<[u8]>> + 'a;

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

pub type NativeNormals =
    BTreeMap<crate::overworld::PartyCharacter, crate::battle_normal::document::NativeAttacks>;

fn read_party(
    namespace: &crate::library::Library,
    read: &mut Reader<'_>,
) -> Result<profile::Table> {
    read(PARTY)?;
    let common = namespace.document::<Party>(PARTY)?.clone();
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
    Ok(profile::Table {
        members,
        common,
        native_normals: native_bank(namespace, read, NORMAL_ATTACKS)?,
        martial_attacks: native_bank(namespace, read, MARTIAL_ATTACKS)?,
        native_openers: native_bank(namespace, read, UNISON_OPENERS)?,
    })
}

fn native_bank<T: Default + Send + Sync + 'static>(
    namespace: &crate::library::Library,
    read: &mut Reader<'_>,
    path: &str,
) -> Result<Arc<T>> {
    if namespace.contains_key(path) {
        read(path)?;
        namespace.document_arc(path)
    } else {
        Ok(Arc::default())
    }
}

#[path = "battle_rules/defense.rs"]
mod defense_document;
pub use defense_document::DefenseSystem;
fn read_defense(
    namespace: &crate::library::Library,
    read: &mut Reader<'_>,
) -> Result<DefenseSystem> {
    read(defense::PATH)?;
    Ok(namespace.document::<DefenseSystem>(defense::PATH)?.clone())
}

pub mod unison;
pub use unison::{
    MATCHING as UNISON_MATCHING, Member as UnisonMember, NativeFamily, NativeMatching,
    NativeOpeners, OPENERS as UNISON_OPENERS, Unison,
};

fn read_unison(
    namespace: &crate::library::Library,
    read: &mut Reader<'_>,
) -> Result<unison_runtime::Catalogue> {
    read(unison_runtime::PATH)?;
    Ok(namespace.document::<Unison>(unison_runtime::PATH)?.clone())
}

fn read_projectiles(
    namespace: &crate::library::Library,
    read: &mut Reader<'_>,
) -> Result<projectile::Table> {
    read(projectile::PATH)?;
    let table = namespace
        .document::<projectile::Table>(projectile::PATH)?
        .clone();
    ensure!(
        table.version == projectile::VERSION,
        "unsupported projectile table version"
    );
    // Full projectile admission needs the selected actor/rig and remains in
    // encounter preparation. Preserve unused unsupported templates verbatim.
    Ok(table)
}

#[path = "battle_rules/recoil.rs"]
mod recoil_document;
pub use recoil_document::{Impulse as RecoilImpulse, Recoil};
fn read_recoil(
    namespace: &crate::library::Library,
    read: &mut Reader<'_>,
) -> Result<recoil::Table> {
    read(recoil::PATH)?;
    let value = namespace.document::<Recoil>(recoil::PATH)?.clone();
    value.prepare()
}

// Import retains authored techniques for publication; runtime keeps their prepared catalogue.
#[derive(Clone)]
pub struct Captured<Techniques = crate::arte::Catalogue> {
    pub party: profile::Table,
    pub defense: DefenseSystem,
    pub unison: unison_runtime::Catalogue,
    pub projectiles: projectile::Table,
    pub recoil: recoil::Table,
    pub techniques: Techniques,
}

pub fn capture(
    snapshot: &mut Snapshot,
    cancelled: &impl Fn() -> bool,
) -> Result<Captured<crate::arte::Catalogue>> {
    let namespace = snapshot.library().clone();
    let mut read = |path: &str| {
        ensure!(!cancelled(), "battle rules preparation cancelled");
        snapshot.read(path, JSON_LIMIT)
    };
    let techniques = crate::arte::Catalogue::from_library(&namespace)?;
    read(ENEMY_AI)?;
    let result = Captured {
        party: read_party(&namespace, &mut read)?,
        defense: read_defense(&namespace, &mut read)?,
        unison: read_unison(&namespace, &mut read)?,
        projectiles: read_projectiles(&namespace, &mut read)?,
        recoil: read_recoil(&namespace, &mut read)?,
        techniques,
    };
    ensure!(!cancelled(), "battle rules preparation cancelled");
    Ok(result)
}

pub fn party(files: &Files) -> Result<profile::Table> {
    read_party(
        files.library().context("battle namespace is unavailable")?,
        &mut |path| files.read(path),
    )
}
pub fn defense(files: &Files) -> Result<DefenseSystem> {
    read_defense(
        files.library().context("battle namespace is unavailable")?,
        &mut |path| files.read(path),
    )
}
pub fn unison(files: &Files) -> Result<unison_runtime::Catalogue> {
    read_unison(
        files.library().context("battle namespace is unavailable")?,
        &mut |path| files.read(path),
    )
}

pub fn projectiles(files: &Files) -> Result<projectile::Table> {
    read_projectiles(
        files.library().context("battle namespace is unavailable")?,
        &mut |path| files.read(path),
    )
}
pub fn recoil(files: &Files) -> Result<recoil::Table> {
    read_recoil(
        files.library().context("battle namespace is unavailable")?,
        &mut |path| files.read(path),
    )
}

#[cfg(test)]
mod declarations_tests;
