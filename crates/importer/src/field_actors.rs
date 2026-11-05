//! Field-owned actor selections and baked motion bindings in the shared format.
use crate::{
    actor_model,
    animation::{Animation, Clips},
    field_core::Field,
    field_extra::{self, FieldActors, Scenery},
    field_models::Models,
    model,
    package::Package,
    pe,
    source::Source,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    animation::Skeleton,
    appearance::costume_resource,
    field::{
        LOCAL_MODEL_RESOURCES, STANDALONE_MODEL_RESOURCE_BASE,
        document::{self, Actor, Actors, AnimationBinding, ModelBinding, ModelKey, ModelMappings},
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use symphonia_constants::FieldAnimationId;
use symphonia_constants::{FIRST_SHARED_FIELD_RESOURCE, FieldModelId};
use symphonia_script::{NativeCall, Op, Program, scenario};

const DIRK_MOTIONS: std::ops::RangeInclusive<u32> = 68368..=68375;

pub(crate) fn cook(
    source: &Source,
    library: &Path,
    models: &mut Models,
    fields: &[Field],
) -> Result<()> {
    let mut motions = BTreeMap::<String, BTreeMap<String, String>>::new();
    let mut pending = BTreeSet::new();
    let mut rigs = EventRigs::new(source, library);
    let mut shared = Selections::new();
    let mut party = Selections::new();
    for character in 1..=9 {
        party.extend(costumes(source, &models.mappings, character)?);
    }
    let services = crate::field_services::cook(source, library, &models.names)?;
    let mut animations = BTreeMap::new();
    let mut scenery = Scenery::default();
    let mut documents = Vec::new();
    for field in fields {
        let id = field.id;
        let root = field.key.as_str();
        eprintln!("  Field actors: {root} ({id})");
        let bytes = crate::field_directory::archive(source, id)?;
        let package = Package::parse(bytes.as_ref())?;
        let mut actors = Actors::default();
        actors.models.push(ModelBinding::Group {
            group: "party".into(),
        });
        let mut selections = party.clone();
        let mut local = BTreeMap::new();
        if let Some(name) = package.reference(7)? {
            if name.to_ascii_lowercase().ends_with(".pac") {
                local.extend(bank_entries(source, name)?);
            } else if !name.to_ascii_lowercase().ends_with(".bin")
                && source.package(name)?.len() > 1
            {
                pending.insert(name.to_owned());
            }
        }
        let retained = local
            .iter()
            .filter(|(_, name)| name.to_ascii_lowercase().ends_with(".bin"))
            .map(|(&id, name)| (id, name.clone()))
            .collect();
        for slot in 16..package.len() {
            if let Some(name) = package.reference(slot)?
                && !name.to_ascii_lowercase().ends_with(".cam")
            {
                local.insert(
                    LOCAL_MODEL_RESOURCES.start + (slot - 16) as u32,
                    name.to_owned(),
                );
            }
        }
        let local_ids = local.keys().copied().collect::<BTreeSet<_>>();
        // The scenery pass owns caller-textured geometry. Keep its selector
        // local so script declarations don't search the global directory.
        if crate::field_scene::caller_textured_model(id, 16) {
            local.remove(&LOCAL_MODEL_RESOURCES.start);
        }
        actors.local_resources.extend(
            local_ids
                .iter()
                .copied()
                .filter(|id| *id < FIRST_SHARED_FIELD_RESOURCE),
        );
        actors.dynamic_resources = field.dynamic;
        for &resource in &field.declared {
            if local_ids.contains(&resource) {
                continue;
            }
            if resource < FIRST_SHARED_FIELD_RESOURCE {
                if let Some(key) = models.standalone.find(resource) {
                    let source_name = models.resources.loaded(resource)?.to_owned();
                    selections.insert(
                        STANDALONE_MODEL_RESOURCE_BASE | resource,
                        (key.clone(), source_name),
                    );
                    continue;
                }
            } else if let Some(key) = models.mappings.find(resource)
                && resource != resonance_content::field::COLETTE_WINGS_RESOURCE
            {
                selections.insert(
                    resource,
                    (key.clone(), models.resources.loaded(resource)?.to_owned()),
                );
                continue;
            } else if let Some(selection) = shared.get(&resource) {
                selections.insert(resource, selection.clone());
                continue;
            }
            match models.resources.loaded(resource) {
                Ok(name) => {
                    local.insert(resource, name.to_owned());
                }
                Err(_) => {
                    pending.insert(format!("field {id} resource {resource:#x}"));
                }
            }
        }
        let mut banks = BTreeMap::new();
        for (resource, source_name) in local {
            let extension = source_name
                .rsplit_once('.')
                .map(|(_, e)| e.to_ascii_lowercase())
                .unwrap_or_default();
            if extension == "toanmb" {
                banks.insert(resource, source_name);
                continue;
            }
            if matches!(extension.as_str(), "totexb_d" | "cam") {
                continue;
            }
            if extension == "pac" {
                let package = source.package(&source_name)?;
                if package.len() == 4 {
                    continue;
                } // A texture bank belongs to field overlays.
                if package.len() != 31 || package.reference(0)?.is_none() {
                    pending.insert(source_name);
                    continue;
                }
            } else if extension != "tomdlb_d" {
                pending.insert(source_name);
                continue;
            }
            // MAP sections can reuse the same numeric ID for unrelated models.
            // Bind that selector only in this field, never in the shared lookup.
            let key = if LOCAL_MODEL_RESOURCES.contains(&resource) {
                let index = resource - LOCAL_MODEL_RESOURCES.start + 1;
                ModelKey::new(format!("models/field/{root}/unidentified-{index}"))?
            } else if let Some((key, previous)) = shared.get(&resource) {
                if previous.eq_ignore_ascii_case(&source_name) {
                    selections.insert(resource, (key.clone(), source_name));
                    continue;
                }
                ModelKey::new(format!("models/field/{root}/model-{resource}"))?
            } else {
                let key = match models.names.find(resource) {
                    Some(key) => key.clone(),
                    None => ModelKey::new(format!("models/field/unidentified/model-{resource}"))?,
                };
                shared.insert(resource, (key.clone(), source_name.clone()));
                key
            };
            let origin = if local_ids.contains(&resource) {
                actor_model::Origin::Field
            } else {
                actor_model::Origin::Shared
            };
            models
                .publish(source, library, &source_name, resource, &key, origin)
                .with_context(|| format!("field {id} actor {resource:#x}: {source_name}"))?;
            selections.insert(resource, (key, source_name));
        }
        let mut native = Vec::new();
        for (&resource, (key, _)) in &selections {
            if party.contains_key(&resource) {
                continue;
            }
            native.push((resource, key.clone()));
            actors.models.push(ModelBinding::Local(Actor {
                model: key.clone(),
                hidden_geometry: None,
            }));
        }
        for &id in &field.services {
            let model = models.names.target(id)?.clone();
            actors.models.push(ModelBinding::Shared(model.clone()));
            native.push((id, model));
        }
        actors.native_models = ModelMappings::new(native)?;
        let scenery_banks = banks.clone();
        if id == 552 && field.dynamic {
            // _test04's menu resolves d_ANM400–407 through i32[0x0A68][1].
            for resource in DIRK_MOTIONS {
                let name = models.resources.loaded(resource)?;
                banks.entry(resource).or_insert_with(|| name.to_owned());
            }
        }
        for (resource, name) in banks {
            let bank = name.to_ascii_lowercase();
            if !animations.contains_key(&bank) {
                let Some(bytes) = source.read(&name)? else {
                    pending.insert(name);
                    continue;
                };
                animations.insert(bank.clone(), Animation::read(&bytes)?);
            }
            let bindings = rigs.bind(
                &selections,
                &animations[&bank],
                resource,
                Some(field),
                motions.entry(bank).or_default(),
            )?;
            if !bindings.is_empty() {
                actors.local_animations.insert(resource, bindings);
            }
        }
        rigs.write_clips()?;
        let mut document = FieldActors {
            root,
            actors,
            retained,
        };
        scenery.bind(
            source,
            library,
            &mut document,
            &package,
            &scenery_banks,
            &animations,
        )?;
        documents.push(document);
    }
    scenery.report();
    models.mappings = ModelMappings::new(
        models
            .mappings
            .iter()
            .map(|(id, key)| (id, key.clone()))
            .chain(shared.into_iter().map(|(id, (key, _))| (id, key)))
            .chain(services),
    )?;
    field_extra::cook(source, library, models, documents, &mut pending)?;
    let mut unavailable = Vec::new();
    let mut unconverted = Vec::new();
    for resource in pending {
        if crate::source::validate_name(&resource).is_ok() && !source.contains(&resource)? {
            unavailable.push(resource);
        } else {
            unconverted.push(resource);
        }
    }
    if !unavailable.is_empty() {
        eprintln!(
            "  {} field resource references are absent from source archives",
            unavailable.len()
        );
        for resource in unavailable {
            eprintln!("    {resource}");
        }
    }
    if !unconverted.is_empty() {
        eprintln!(
            "  {} available field resource references are not converted yet",
            unconverted.len()
        );
        for resource in unconverted {
            eprintln!("    {resource}");
        }
    }
    Ok(())
}

type Selections = BTreeMap<u32, (ModelKey, String)>;

pub(crate) fn costumes(
    source: &Source,
    models: &ModelMappings,
    character: u32,
) -> Result<Selections> {
    let mut costumes = Selections::new();
    for variant in 0..7 {
        let resource = costume_resource(character, variant);
        if let Some(target) = models.find(resource) {
            let name =
                crate::character_models::field_package(&source.executable, character, variant)?;
            costumes.insert(resource, (target.clone(), name.to_owned()));
        }
    }
    Ok(costumes)
}

type Part = (String, resonance_content::secondary_motion::Definition);

/// Field-local and dedicated party banks share the same body/outline rules.
pub(crate) struct EventRigs<'a> {
    source: &'a Source,
    library: &'a Path,
    rigs: BTreeMap<String, (model::Rig, Skeleton)>,
    parts: BTreeMap<(ModelKey, String), Vec<Part>>,
    clips: BTreeMap<(u32, usize), Clips>,
}

impl<'a> EventRigs<'a> {
    pub fn new(source: &'a Source, library: &'a Path) -> Self {
        Self {
            source,
            library,
            rigs: BTreeMap::new(),
            parts: BTreeMap::new(),
            clips: BTreeMap::new(),
        }
    }

    /// Flush each field or party member separately. Keep the rig and path
    /// caches so subsequent fields can reuse identical bound animations.
    pub fn write_clips(&mut self) -> Result<()> {
        for clips in std::mem::take(&mut self.clips).into_values() {
            clips.write(self.library)?;
        }
        Ok(())
    }

    pub fn bind(
        &mut self,
        targets: &Selections,
        animation: &Animation,
        resource: u32,
        field: Option<&Field>,
        paths: &mut BTreeMap<String, String>,
    ) -> Result<Vec<AnimationBinding>> {
        // A field can play party clips on other rigs (Colette uses Lloyd's
        // A009 in Iselia 340). Dirk's clips, however, only target Dirk.
        let dirk_only =
            field.is_some_and(|f| matches!(f.id, 374 | 552)) && DIRK_MOTIONS.contains(&resource);
        let mut rows = Vec::new();
        for (&actor, selection) in targets {
            if dirk_only && actor != FieldModelId::Dirk.raw() {
                continue;
            }
            if !self.parts.contains_key(selection) {
                let parts = self.read_parts(&selection.0, &selection.1)?;
                self.parts.insert(selection.clone(), parts);
            }
            for (part, (descriptor, dynamics)) in self.parts[selection].iter().enumerate() {
                let (rig, skeleton) = &self.rigs[descriptor];
                match animation.binding(rig) {
                    crate::animation::Binding::Unmatched => continue,
                    crate::animation::Binding::Reset if field.is_some() => continue,
                    _ => {}
                }
                let key = if field.is_some() {
                    descriptor.to_ascii_lowercase()
                } else {
                    descriptor.clone()
                };
                let motion = if let Some(path) = paths.get(&key) {
                    path.clone()
                } else {
                    let clips = self.clips.entry((actor, part)).or_insert_with(|| {
                        Clips::new(match field {
                            Some(field) => {
                                format!("{}/motions/actor-{actor:08x}-part-{part}", field.key)
                            }
                            None => format!("motions/party/model-{actor:08x}-part-{part}"),
                        })
                    });
                    let name = match field {
                        Some(_) => format!("resource-{resource:08x}"),
                        None => format!("event-{resource:08x}"),
                    };
                    let path = clips.push(&name, &animation.bind(rig, skeleton)?, skeleton)?;
                    paths.insert(key, path.clone());
                    path
                };
                rows.push(AnimationBinding {
                    actors: vec![selection.0.clone()],
                    parts: vec![part as u16],
                    motion,
                    joints: Default::default(),
                    resource_slot: 12,
                    pose_chains: crate::character_dynamics::pose_chains(animation, rig, dynamics),
                });
            }
        }
        Ok(rows)
    }

    fn read_parts(&mut self, key: &ModelKey, member: &str) -> Result<Vec<Part>> {
        let document: document::Model =
            crate::authoring::read_json(self.library, &key.entry_path())?;
        let bytes = (!member.to_ascii_lowercase().ends_with(".tomdlb_d"))
            .then(|| self.source.require(member))
            .transpose()?;
        let package = bytes.as_deref().map(Package::parse).transpose()?;
        let mut parts = Vec::new();
        for (index, spec) in document.parts.into_iter().enumerate() {
            let descriptor = match &package {
                Some(package) => package
                    .reference(index)?
                    .or(package.reference(0)?)
                    .context("actor has no body")?,
                None => member,
            };
            if !self.rigs.contains_key(descriptor) {
                let rig = model::Rig::read(&self.source.require(descriptor)?)?;
                let skeleton =
                    Skeleton::from_glb(&crate::output::read(&self.library.join(spec.mesh))?)?;
                self.rigs.insert(descriptor.to_owned(), (rig, skeleton));
            }
            parts.push((descriptor.to_owned(), spec.secondary_motion));
        }
        Ok(parts)
    }
}

/// Field package section seven owns these selectors before any global lookup.
pub(crate) fn bank_entries(source: &Source, name: &str) -> Result<BTreeMap<u32, String>> {
    let bank = source.package(name)?;
    if bank.len() <= 1 {
        return Ok(BTreeMap::new());
    }
    let ids = source.require(bank.name(0, "field bank lacks ID table")?)?;
    ids_table(&ids, bank.len())?
        .into_iter()
        .enumerate()
        .map(|(slot, resource)| {
            let name = bank.name(slot + 1, "null field bank member")?;
            Ok((resource, name.to_owned()))
        })
        .collect()
}

fn ids_table(bytes: &[u8], count: usize) -> Result<Vec<u32>> {
    let size = (count - 1) * 2;
    ensure!(
        bytes
            .get(size..)
            .context("truncated field actor IDs")?
            .iter()
            .all(|b| matches!(b, 0 | 0xfe)),
        "invalid field actor ID padding"
    );
    let mut seen = BTreeSet::new();
    (0..count - 1)
        .map(|i| {
            let id = u32::from(pe::half(bytes, i * 2)?);
            ensure!(
                id > 9 && id != 24 && seen.insert(id),
                "duplicate or reserved field actor ID {id}"
            );
            Ok(id)
        })
        .collect()
}

pub fn service_models(program: &Program, analysis: &scenario::Analysis) -> Vec<u32> {
    let mut save_point = false;
    let mut treasures = false;
    for &pc in analysis.instructions.keys() {
        let Some((op, _)) = program.instruction(pc) else {
            continue;
        };
        save_point |= [
            NativeCall::CreateSavePoint,
            NativeCall::CreateSealedSavePoint,
        ]
        .into_iter()
        .any(|call| op == Op::Native(call as u8));
        treasures |= op == Op::Native(NativeCall::CreateTreasureChest as u8);
    }
    let mut resources = Vec::new();
    if save_point {
        resources.push(resonance_content::field::SAVE_POINT_RESOURCE);
    }
    if treasures {
        resources
            .extend((0..3).map(|kind| resonance_content::field::TREASURE_RESOURCE_BASE + kind));
    }
    resources
}

pub fn animation_name(id: u32) -> String {
    FieldAnimationId::try_from(id)
        .ok()
        .and_then(FieldAnimationId::resource_name)
        .map(str::to_owned)
        .unwrap_or_else(|| {
            let group = id >> 16;
            if (3..=11).contains(&group) {
                let party = [
                    "lloyd", "colette", "genis", "raine", "sheena", "zelos", "presea", "regal",
                    "kratos",
                ];
                format!(
                    "characters/{}/unassigned-motion-{}",
                    party[group as usize - 3],
                    id as u16
                )
            } else {
                format!("unassigned/motion-{id}")
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actor_ids_keep_native_order_and_reject_bad_tables() -> Result<()> {
        let bytes = [71u16, 60, 0xfefe]
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        assert_eq!(ids_table(&bytes, 3)?, [71, 60]);
        assert!(ids_table(&bytes[..3], 3).is_err());
        for ids in [[71u16, 71], [71, 24], [1, 71]] {
            let bytes = ids
                .into_iter()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>();
            assert!(ids_table(&bytes, 3).is_err());
        }
        Ok(())
    }
}
