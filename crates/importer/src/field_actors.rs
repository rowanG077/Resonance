//! Field-owned actor selections and baked motion bindings in the shared format.
use crate::prelude::*;
use crate::{
    actor_model,
    animation::{Animation, Binding, Clips},
    field_core::Field,
    field_extra,
    field_models::{Models, Selections},
    field_scene::{self, Scenery},
};
use resonance_content::field::{
    COLETTE_WINGS_RESOURCE, LOCAL_MODEL_RESOURCES,
    document::{AnimationBinding, ModelKey, model_selector},
};
use std::collections::btree_map::Entry;
use symphonia_constants::FieldAnimationId;
use symphonia_constants::{FIRST_SHARED_FIELD_RESOURCE, FieldModelId};
use symphonia_script::{NativeCall, Op, Program, scenario};

const DIRK_MOTIONS: std::ops::RangeInclusive<u32> = 68368..=68375;

pub(crate) fn cook(source: &Source, library: &Path, models: &mut Models) -> Result<Vec<Field>> {
    let mut pending = BTreeSet::new();
    let mut clips = EventClips::default();
    let mut shared = BTreeMap::<u32, (ModelKey, String)>::new();
    let services = crate::field_services::cook(models)?;
    let mut animations = BTreeMap::new();
    let mut scenery_bindings = 0;
    let mut retained_banks = 0;
    let mut fields = Vec::new();
    for (id, key) in crate::field_directory::bindings(library)?.iter() {
        let root = key.as_str();
        eprintln!("  Field: {root} ({id})");
        let bytes = crate::field_directory::archive(source, id)?;
        let package = Package::parse(bytes.as_ref())?;
        let mut field = crate::field_core::prepare(source, library, id, key, &package)
            .with_context(|| format!("field {id} scenario and collision"))?;
        let mut selections = models.party.clone();
        let mut local = BTreeMap::new();
        let mut retained = None;
        if let Some(name) = package.reference(7)? {
            let bank = source.package(name)?;
            if bank.len() > 1 {
                if extension(name, "pac") {
                    local = bank_entries(source, &bank)?;
                } else if extension(name, "bin") {
                    retained = Some(bank);
                } else {
                    pending.insert(name.to_owned());
                }
            }
        }
        for (&resource, name) in &local {
            if extension(name, "bin") {
                field.retained.push((resource, name.clone()));
            }
            if resource < FIRST_SHARED_FIELD_RESOURCE {
                field.actors.local_resources.insert(resource);
            }
        }
        let mut scenery = field_scene::cook(models, &field, &package, &mut local)
            .with_context(|| format!("field {id} scenery and cameras"))?;
        let actors = &mut field.actors;
        // The scenery pass owns caller-textured geometry. Keep its selector
        // local so script declarations don't search the global directory.
        let local_ids = local.keys().copied().collect::<BTreeSet<_>>();
        for geometry in &scenery.scene.unbound_geometry {
            local.remove(&geometry.resource);
        }
        for &resource in &field.declared {
            if local_ids.contains(&resource) {
                continue;
            }
            let selector = model_selector(resource);
            if resource != COLETTE_WINGS_RESOURCE
                && let Some(key) = models.mappings.find(selector)
            {
                models.resources.loaded(resource)?;
                selections.insert(selector, key.clone());
                continue;
            }
            if resource >= FIRST_SHARED_FIELD_RESOURCE
                && let Some(selection) = shared.get(&resource)
            {
                selections.insert(resource, selection.0.clone());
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
            if extension(&source_name, "toanmb") {
                banks.insert(resource, (source_name, true));
                continue;
            }
            if extension(&source_name, "totexb_d") || extension(&source_name, "cam") {
                continue;
            }
            if extension(&source_name, "pac") {
                let package = source.package(&source_name)?;
                if package.len() == 4 {
                    continue;
                } // A texture bank belongs to field overlays.
                if package.len() != 31 || package.reference(0)?.is_none() {
                    pending.insert(source_name);
                    continue;
                }
            } else if !extension(&source_name, "tomdlb_d") {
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
                    selections.insert(resource, key.clone());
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
                .publish(&source_name, resource, &key, |writer| {
                    writer.actor(&source_name, origin)
                })
                .with_context(|| format!("field {id} actor {resource:#x}: {source_name}"))?;
            selections.insert(resource, key);
        }
        for (&resource, key) in &selections {
            if !models.party.contains_key(&resource) {
                actors.bind_model(resource, key.clone())?;
            }
        }
        for &id in &field.services {
            actors.bind_model(id, models.names.target(id)?.clone())?;
        }
        // Retained curves win on actors, but scenery controllers replace
        // earlier selections on the same event slot.
        if let Some(bank) = retained {
            retained_banks += field_extra::motions(models, root, &bank, actors, &mut scenery)?;
        }
        if id == 552 && actors.dynamic_resources {
            // _test04's menu resolves d_ANM400–407 through i32[0x0A68][1].
            for resource in DIRK_MOTIONS {
                let name = models.resources.loaded(resource)?;
                banks
                    .entry(resource)
                    .or_insert_with(|| (name.to_owned(), false));
            }
        }
        for (resource, (name, applies_to_scenery)) in banks {
            let motion = match animations.entry(name.to_ascii_lowercase()) {
                Entry::Occupied(bank) => bank.into_mut(),
                Entry::Vacant(slot) => {
                    let Some(bytes) = source.read(&name)? else {
                        pending.insert(name);
                        continue;
                    };
                    slot.insert(EventMotion::read(&bytes)?)
                }
            };
            let bindings = clips.bind(models, &selections, motion, resource, Some((id, root)))?;
            if !bindings.is_empty() {
                actors.local_animations.entry(resource).or_insert(bindings);
            }
            if applies_to_scenery {
                scenery_bindings += clips.bind_scenery(&mut scenery, root, resource, motion)?;
            }
        }
        clips.write(library)?;
        library.save(&field.definition.scene, &scenery.scene)?;
        fields.push(field);
    }
    let shared_clips = animations.values().map(|m| m.scenery.len()).sum::<usize>();
    eprintln!("  Retained field motions: {retained_banks} banks");
    eprintln!("  Scenery event motions: {scenery_bindings} bindings, {shared_clips} shared clips");
    let additions = shared
        .into_iter()
        .map(|(id, (key, _))| (id, key))
        .chain(services);
    for (id, key) in additions {
        models.mappings.bind(id, key)?;
    }
    field_extra::cook(models, &mut fields, &mut pending)?;
    let mut unavailable = Vec::new();
    let mut unconverted = Vec::new();
    for resource in pending {
        if crate::source::validate_name(&resource).is_ok() && !source.contains(&resource)? {
            unavailable.push(resource);
        } else {
            unconverted.push(resource);
        }
    }
    for (resources, message) in [
        (
            unavailable,
            "field resource references are absent from source archives",
        ),
        (
            unconverted,
            "available field resource references are not converted yet",
        ),
    ] {
        if !resources.is_empty() {
            eprintln!("  {} {message}", resources.len());
            for resource in resources {
                eprintln!("    {resource}");
            }
        }
    }
    Ok(fields)
}

/// One archive member can drive both actors and scenery. Actor clips reset
/// all channels, while scenery writes only the channels in this controller.
pub(crate) struct EventMotion {
    animation: Animation,
    actors: BTreeMap<String, String>,
    scenery: BTreeMap<String, String>,
}

impl EventMotion {
    pub fn read(bytes: &[u8]) -> Result<Self> {
        Ok(Self {
            animation: Animation::read(bytes)?,
            actors: Default::default(),
            scenery: Default::default(),
        })
    }
}

/// Every actor event bank, including retained disc motions, binds one
/// concrete layer to the native event slot.
pub(super) fn actor_binding(
    key: &ModelKey,
    part: usize,
    motion: String,
    pose_chains: Vec<String>,
) -> AnimationBinding {
    AnimationBinding {
        actors: vec![key.clone()],
        parts: vec![part as u16],
        motion,
        joints: None,
        resource_slot: 12,
        pose_chains,
    }
}

/// The clip bank owns the receiver's rig. Two controllers using the same
/// descriptor can refer to an earlier bank, including one in another field.
#[derive(Default)]
pub(crate) struct EventClips(BTreeMap<String, Clips>);
impl EventClips {
    fn bank(&mut self, owner: String) -> &mut Clips {
        self.0
            .entry(owner)
            .or_insert_with_key(|path| Clips::new(path.clone()))
    }
    fn bind_scenery(
        &mut self,
        field: &mut Scenery,
        root: &str,
        resource: u32,
        event: &mut EventMotion,
    ) -> Result<usize> {
        let animation = &event.animation;
        let mut added = 0;
        for part in &mut field.scene.parts {
            let (descriptor, rig, skeleton) = field
                .rigs
                .get(&part.resource)
                .context("scenery has no source descriptor")?;
            if animation.binding(rig) == Binding::Unmatched {
                continue;
            }
            let motion = output::shared_path(&mut event.scenery, descriptor.clone(), |_| {
                let bank = self.bank(format!("{root}/motions/scenery-{}", part.resource));
                let clip = animation.bind_scenery(rig, skeleton)?;
                bank.push(&format!("event-{resource:08x}"), &clip, skeleton)
            })?;
            part.reset_pose = true;
            part.clips.retain(|clip| {
                clip.animation_resource != Some(resource) || clip.resource_slot != 12
            });
            part.clips.push(output::clip(motion, 12, Some(resource)));
            added += 1;
        }
        Ok(added)
    }

    pub fn write(&mut self, library: &Path) -> Result<()> {
        for clips in std::mem::take(&mut self.0).into_values() {
            clips.write(library)?;
        }
        Ok(())
    }

    pub fn bind(
        &mut self,
        models: &Models,
        targets: &Selections,
        motion: &mut EventMotion,
        resource: u32,
        field: Option<(u32, &str)>,
    ) -> Result<Vec<AnimationBinding>> {
        let animation = &motion.animation;
        let (prefix, role) = match field {
            Some((_, root)) => (format!("{root}/motions/actor"), "resource"),
            None => ("motions/party/model".into(), "event"),
        };
        let member = format!("{role}-{resource:08x}");
        // A field can play party clips on other rigs (Colette uses Lloyd's
        // A009 in Iselia 340). Dirk's clips, however, only target Dirk.
        let dirk_only = matches!(field, Some((374 | 552, _))) && DIRK_MOTIONS.contains(&resource);
        let mut rows = Vec::new();
        for (&actor, selection) in targets {
            if dirk_only && actor != FieldModelId::Dirk.raw() {
                continue;
            }
            for (part, spec, (descriptor, rig, skeleton)) in models.target(selection)?.parts() {
                match animation.binding(rig) {
                    Binding::Unmatched => continue,
                    Binding::Reset if field.is_some() => continue,
                    _ => {}
                }
                let key = if field.is_some() {
                    descriptor.to_ascii_lowercase()
                } else {
                    descriptor.clone()
                };
                let motion = output::shared_path(&mut motion.actors, key, |_| {
                    let bank = self.bank(format!("{prefix}-{actor:08x}-part-{part}"));
                    bank.push(&member, &animation.bind(rig, skeleton)?, skeleton)
                })?;
                let chains =
                    crate::character_dynamics::pose_chains(animation, rig, &spec.secondary_motion);
                rows.push(actor_binding(selection, part, motion, chains));
            }
        }
        Ok(rows)
    }
}

/// Field package section seven owns these selectors before any global lookup.
fn bank_entries(source: &Source, bank: &Package<'_>) -> Result<BTreeMap<u32, String>> {
    let ids = source.require(bank.name(0, "field bank lacks ID table")?)?;
    let resources = ids_table(&ids, bank.len())?;
    read_table(resources.into_iter().enumerate(), |(slot, resource)| {
        let name = bank.name(slot + 1, "null field bank member")?;
        Ok((resource, name.to_owned()))
    })
}

fn ids_table(bytes: &[u8], count: usize) -> Result<Vec<u32>> {
    let size = (count - 1) * 2;
    requirements!("invalid field actor ID padding" =>
        lookup!(bytes[size..] => "truncated field actor IDs")?
            .iter()
            .all(|b| matches!(b, 0 | 0xfe))
    );
    let mut seen = BTreeSet::new();
    read_rows(0..count - 1, |i| {
        native!(le bytes; id: wide @ i * 2 =>
            id > 9 && id != 24 && seen.insert(id), "duplicate or reserved field actor ID {id}");
        Ok(id)
    })
}

pub(crate) fn service_models(program: &Program, analysis: &scenario::Analysis) -> Vec<u32> {
    use NativeCall::*;
    let mut save = false;
    let mut chest = false;
    for &pc in analysis.instructions.keys() {
        let Some((Op::Native(code), _)) = program.instruction(pc) else {
            continue;
        };
        match NativeCall::from_opcode(code) {
            Some(CreateSavePoint | CreateSealedSavePoint) => save = true,
            Some(CreateTreasureChest) => chest = true,
            _ => {}
        }
        if save && chest {
            break;
        }
    }
    let groups = &crate::field_services::RESOURCES;
    let mut result = Vec::new();
    if save {
        result.push(groups[0]);
    }
    if chest {
        result.extend_from_slice(&groups[1..]);
    }
    result
}

pub fn animation_name(id: u32) -> String {
    if let Some(name) = FieldAnimationId::try_from(id)
        .ok()
        .and_then(FieldAnimationId::resource_name)
    {
        return name.to_owned();
    }
    let party = (id >> 16)
        .checked_sub(2)
        .and_then(|id| symphonia_constants::PartyCharacterId::try_from(id).ok())
        .and_then(symphonia_constants::PartyCharacterId::resource_name);
    match party {
        Some(owner) => format!("characters/{owner}/unassigned-motion-{}", id as u16),
        None => format!("unassigned/motion-{id}"),
    }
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
        observe!(ids_table(&bytes, 3)? => [71, 60], ids_table(&bytes[..3], 3).is_err());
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
