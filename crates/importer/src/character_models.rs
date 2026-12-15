//! Party costume keys, reusable motion names and pose bindings.
use crate::{character_dynamics, dol, world_gpl};
use anyhow::{Context, Result, ensure};
use resonance_content::field::document::ModelKey;
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

#[derive(Deserialize)]
pub struct Costume {
    pub name: String,
    field: Option<String>,
    battle: Option<String>,
}

impl Costume {
    pub fn battle_name(&self) -> &str {
        self.battle.as_deref().unwrap_or(&self.name)
    }
}

pub type Costumes = BTreeMap<u8, BTreeMap<u8, Costume>>;

pub fn costumes() -> Result<&'static Costumes> {
    static NAMES: LazyLock<serde_json::Result<Costumes>> =
        LazyLock::new(|| serde_json::from_str(include_str!("costume-names.json")));
    NAMES.as_ref().map_err(anyhow::Error::new)
}

pub fn costume(character: u8, variant: u8) -> Result<&'static Costume> {
    costumes()?
        .get(&character)
        .and_then(|rows| rows.get(&variant))
        .context("unnamed party costume")
}

pub(crate) fn dynamics(
    mesh: &[u8],
    bindings: &[(u16, String)],
    bones: &[String],
) -> Result<resonance_content::secondary_motion::Definition> {
    let names = bindings
        .iter()
        .map(|(_, name)| name.clone())
        .collect::<Vec<_>>();
    character_dynamics::bind(&world_gpl::glb_json(mesh)?, &names, bones)
}

pub fn source_key(character: u8, variant: u8) -> Result<ModelKey> {
    let base = crate::characters::source_key(u32::from(character))?;
    let costume = costume(character, variant)?;
    if variant == 0 {
        return ModelKey::new(format!("models/field/{base}"));
    }
    let field = costume.field.as_deref().unwrap_or(&costume.name);
    ModelKey::new(format!("models/field/{base}/{field}"))
}

pub fn motion_path(base: &str, slot: u16, service: bool) -> String {
    let name: String = match (slot, service) {
        (12, false) => "idle".into(),
        (36, false) => "walk".into(),
        (40, false) => "run".into(),
        (20, true) => "field-service-open-door".into(),
        (24, true) => "field-service-pull-door".into(),
        (32, true) => "field-service-hold-block".into(),
        (36, true) => "field-service-push-block".into(),
        (40, true) => "field-service-pull-block".into(),
        (52, true) => "field-service-cast-ring".into(),
        _ => format!("motion-{slot}"),
    };
    format!("{base}/animations/{name}.glb")
}

pub fn pose_chains(
    native: &[u8],
    bindings: &[(u16, String)],
    friendly: &[String],
    dynamics: &resonance_content::secondary_motion::Definition,
) -> Result<Vec<String>> {
    let count = usize::from(dol::u16(native, 12)?);
    // Pose labels use the original Shift JIS spelling. A malformed nominal
    // table does not invalidate the track IDs.
    let names = crate::world_motion::track_names(native, |raw| {
        let (label, invalid) = encoding_rs::SHIFT_JIS.decode_without_bom_handling(raw);
        ensure!(!invalid, "invalid native motion joint name");
        Ok(label.into_owned())
    })
    .unwrap_or_default();
    let use_names = names
        .iter()
        .any(|name| bindings.iter().any(|(_, joint)| joint == name));
    let animated = (0..count)
        .filter(|&track| dol::u16(native, 36 + track * 16 + 8).is_ok_and(|keys| keys > 2))
        .filter_map(|track| {
            if use_names {
                let name = names.get(track)?;
                bindings.iter().position(|(_, joint)| joint == name)
            } else {
                let id = dol::u16(native, 36 + track * 16 + 10).ok()?;
                bindings.iter().position(|(binding, _)| *binding == id)
            }
        })
        .filter_map(|index| friendly.get(index).map(String::as_str))
        .collect::<BTreeSet<_>>();
    let mut selected = dynamics
        .chains
        .iter()
        .filter(|chain| {
            chain
                .joints
                .first()
                .is_some_and(|root| animated.contains(root.as_str()))
        })
        .map(|chain| chain.name.clone())
        .collect::<Vec<_>>();
    selected.sort();
    Ok(selected)
}

/// Reserve native names before suffixing duplicates in either model format.
pub fn unique_joint_names<'a>(names: impl Iterator<Item = &'a mut String>) {
    let names = names.collect::<Vec<_>>();
    let reserved = names
        .iter()
        .map(|name| name.to_string())
        .collect::<BTreeSet<_>>();
    let mut used = BTreeSet::new();
    for name in names {
        if used.insert(name.clone()) {
            continue;
        }
        for suffix in 2.. {
            let candidate = format!("{name}-{suffix}");
            if !reserved.contains(&candidate) && used.insert(candidate.clone()) {
                *name = candidate;
                break;
            }
        }
    }
}
