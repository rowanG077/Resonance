//! Editable shared battle rules. Source provenance stays with the importer;
//! gameplay IDs are translated to named owners during preparation.
use crate::prelude::*;
use crate::{
    battle_defense_system as defense, battle_profile as profile, battle_projectile as projectile,
    battle_recoil as recoil, battle_unison as unison_runtime, prepared::Files,
};
use crate::{library::Documents, media::Reader};

pub const PARTY: &str = "battle/party/rules.jsonc";
pub const ENEMY_AI: &str = "battle/enemy-ai.jsonc";

mod formations;
pub use formations::{
    Actor as FormationActor, Formation, FormationKey, Hunting, Pool as FormationPool, PoolKey,
    Reserve as FormationReserve,
};

mod party;
pub use party::{
    AffinityVoice, CastReplacementTrigger, Character, Finisher, FinisherCondition, FinisherTrigger,
    MartialTrigger, Normal, Party, ProfileKey, SpecialGuard, Strategy,
};

pub fn party(mut reader: impl Reader) -> Result<profile::Table> {
    let namespace = reader.metadata()?;
    reader.read_file(PARTY, JSON_LIMIT)?;
    let common = namespace.document_arc(PARTY)?;
    let mut members = BTreeMap::new();
    for (owner, character) in namespace.catalogue::<crate::characters::Entry>()?.iter() {
        if let Some(key) = &character.battle {
            reader.read_file(&key.entry_path(), JSON_LIMIT)?;
            members.insert(
                owner.clone(),
                namespace.catalogue::<Character>()?.shared(key)?,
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

/// Encounters share the complete startup catalogues. A transformed fighter
/// replaces one profile reference and retains the shared learning and Unison rules.
#[derive(Clone)]
pub struct Captured {
    pub party: Arc<profile::Table>,
    pub defense: Arc<DefenseSystem>,
    pub unison: Arc<unison_runtime::Catalogue>,
    pub projectiles: Arc<projectile::Table>,
    pub recoil: Arc<recoil::Table>,
    pub techniques: Arc<crate::arte::Catalogue>,
}

/// Record each rule document in the replay, sharing its admitted value.
pub fn capture(snapshot: &mut Snapshot) -> Result<Captured> {
    let namespace = snapshot.library().clone();
    snapshot.read(ENEMY_AI, JSON_LIMIT)?;
    Ok(Captured {
        techniques: namespace.artes()?,
        party: Arc::new(party(&mut *snapshot)?),
        defense: snapshot.document_arc(defense::PATH)?,
        unison: snapshot.document_arc(unison_runtime::PATH)?,
        projectiles: snapshot.document_arc(projectile::PATH)?,
        recoil: snapshot.document_arc(recoil::PATH)?,
    })
}

pub fn defense(files: &Files) -> Result<DefenseSystem> {
    files.document(defense::PATH).cloned()
}
pub fn unison(files: &Files) -> Result<unison_runtime::Catalogue> {
    files.document(unison_runtime::PATH).cloned()
}
pub fn projectiles(files: &Files) -> Result<projectile::Table> {
    files.document(projectile::PATH).cloned()
}
pub fn recoil(files: &Files) -> Result<recoil::Table> {
    files.document(recoil::PATH).cloned()
}

#[cfg(test)]
mod declarations_tests;
