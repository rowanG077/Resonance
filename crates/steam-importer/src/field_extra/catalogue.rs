//! Reuse exact model-bound field curves in the shared event-bank catalogue.
use super::*;
use resonance_content::field::document::{
    AnimationBinding, AnimationMappings, AnimationTarget, SharedAnimationBinding,
    SharedBankBindings,
};

pub(super) fn cook(
    source: &Source,
    library: &Path,
    models: &Models,
    fields: Vec<FieldActors<'_>>,
) -> Result<()> {
    let resources = &models.resources;
    let mut bindings = SharedBankBindings::default();
    let mut mappings = AnimationMappings(BTreeMap::new());
    // A local numeric ID can name different models in different fields. Only
    // globally owned actors are safe to promote into reusable bank bindings.
    let global_names = models
        .mappings
        .iter()
        .filter(|&(id, _)| {
            (1..=9).contains(&id)
                || (1..=2).contains(&(id >> 16))
                || id >> 24 == 0x23
                || id == COLETTE_WINGS_RESOURCE
        })
        .map(|(_, model)| model)
        .collect::<BTreeSet<_>>();
    let mut seen = BTreeSet::new();
    for FieldActors {
        root, mut actors, ..
    } in fields
    {
        let mut promoted = Vec::new();
        for (&resource, rows) in &actors.local_animations {
            let Ok(source_name) = resources.loaded(resource) else {
                continue;
            };
            if actors.local_resources.contains(&resource)
                || !source_name.to_ascii_lowercase().ends_with(".toanmb")
            {
                continue;
            }
            let mut shared = !rows.is_empty();
            for row in rows {
                if !row.actors.iter().all(|actor| global_names.contains(actor)) {
                    shared = false;
                    continue;
                }
                // The original actor pass already caches by native descriptor
                // and motion. Repeated fields therefore share identical paths.
                let key = (
                    resource,
                    row.actors.clone(),
                    row.parts.clone(),
                    row.motion.clone(),
                    row.joints.clone(),
                    row.resource_slot,
                    row.pose_chains.clone(),
                );
                if !seen.insert(key) {
                    continue;
                }
                mappings
                    .0
                    .entry(resource)
                    .or_insert_with(|| AnimationTarget::Shared {
                        name: resonance_importer::field_actors::animation_name(resource),
                        motion: row.motion.clone(),
                    });
                bindings
                    .banks
                    .entry(resource)
                    .or_default()
                    .push(self::shared(row.clone()));
            }
            // Selecting a shared bank and a field override for the same ID is
            // ambiguous. Keep mixed banks local with all their original targets.
            if shared {
                promoted.push(resource);
            }
        }
        for id in promoted {
            actors.local_animations.remove(&id);
            actors.animations.insert(mappings.target(id)?.to_owned());
        }
        // The shared catalogue needs individual targets from mixed banks
        // before we combine adjacent body and outline parts for local use.
        for rows in actors.local_animations.values_mut() {
            rows.dedup_by(|next, previous| {
                if next.actors.len() != 1
                    || next.actors != previous.actors
                    || next.motion != previous.motion
                    || next.joints != previous.joints
                    || next.resource_slot != previous.resource_slot
                    || next.pose_chains != previous.pose_chains
                {
                    return false;
                }
                previous.parts.append(&mut next.parts);
                true
            });
        }
        output::json(&library.join(root).join("actors.jsonc"), &actors)?;
    }
    super::party_banks::cook(
        source,
        library,
        &models.mappings,
        resources,
        &mut mappings,
        &mut bindings,
    )?;
    // Scenery and battle events own local clips too. Count actual shared
    // bindings here. The field pass reports unresolved resource requests.
    eprintln!(
        "  Shared field animations: {} bank identities and {} exact actor/part bindings",
        mappings.0.len(),
        bindings.banks.values().map(Vec::len).sum::<usize>()
    );
    for rows in bindings.banks.values_mut() {
        group_targets(rows);
    }
    output::json(&library.join(document::ANIMATIONS), &mappings)?;
    output::json(&library.join(document::ANIMATION_BINDINGS), &bindings)?;
    cameras(source, library, resources)
}

pub(super) fn shared(row: AnimationBinding) -> SharedAnimationBinding {
    SharedAnimationBinding {
        actors: row.actors,
        parts: row.parts,
        motion: row.motion,
        joint_map: None,
        resource_slot: row.resource_slot,
        pose_chains: row.pose_chains,
    }
}

fn group_targets(rows: &mut Vec<SharedAnimationBinding>) {
    let same_motion = |a: &SharedAnimationBinding, b: &SharedAnimationBinding| {
        a.motion == b.motion
            && a.resource_slot == b.resource_slot
            && a.joint_map == b.joint_map
            && a.pose_chains == b.pose_chains
    };
    // The reader expands actors first, then parts. Combine adjacent body and
    // outline targets for one actor before sharing a part list across actors.
    rows.dedup_by(|next, previous| {
        if next.actors.len() != 1 || next.actors != previous.actors || !same_motion(next, previous)
        {
            return false;
        }
        previous.parts.append(&mut next.parts);
        true
    });
    rows.dedup_by(|next, previous| {
        if next.parts != previous.parts || !same_motion(next, previous) {
            return false;
        }
        previous.actors.append(&mut next.actors);
        true
    });
}

fn cameras(source: &Source, library: &Path, resources: &Resources) -> Result<()> {
    let mut mappings = BTreeMap::new();
    let mut owners = BTreeMap::<String, String>::new();
    for (&resource, entry) in &resources.entries {
        let Some(name) = entry else { continue };
        if !name.to_ascii_lowercase().ends_with(".cam") {
            continue;
        }
        if !source.contains(name)? {
            eprintln!("  Shared camera source is absent: {resource:#x} ({name})");
            continue;
        }
        let path = if let Some(path) = owners.get(&name.to_ascii_lowercase()) {
            path.clone()
        } else {
            let path = format!("cameras/event-{resource:08x}.glb");
            let bytes = crate::field_scene::camera(&source.require(name)?)?;
            output::write(&library.join(&path), &bytes)?;
            owners.insert(name.to_ascii_lowercase(), path.clone());
            path
        };
        mappings.insert(resource, path);
    }
    eprintln!(
        "  Shared field cameras: {} resource bindings",
        mappings.len()
    );
    output::json(&library.join("bindings/cameras.jsonc"), &mappings)
}
