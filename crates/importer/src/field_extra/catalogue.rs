//! Reuse exact model-bound field curves in the shared event-bank catalogue.
use super::*;
use resonance_content::field::document::{AnimationBank, AnimationMappings, AnimationTarget};

pub(super) fn bank(resource: u32, motion: &str) -> AnimationBank {
    AnimationBank {
        name: crate::field_actors::animation_name(resource),
        source: AnimationTarget::Shared {
            motion: motion.to_owned(),
            tracks: Vec::new(),
        },
        bindings: Vec::new(),
    }
}

pub(crate) fn cook(
    models: &mut Models,
    fields: &mut [Field],
    pending: &mut BTreeSet<String>,
) -> Result<()> {
    super::legacy::actors(models, fields, pending)?;
    let (library, resources) = (models.job.output, &models.resources);
    library.save(document::MODELS, &models.mappings)?;
    let mut mappings = AnimationMappings::default();
    // A local numeric ID can name different models in different fields. Only
    // globally owned actors are safe to promote into reusable bank bindings.
    let global_names = models
        .mappings
        .iter()
        .filter(|&(id, _)| {
            models.party.contains_key(&id)
                || (1..=2).contains(&(id >> 16))
                || id == COLETTE_WINGS_RESOURCE
        })
        .map(|(_, model)| model)
        .collect::<BTreeSet<_>>();
    let mut seen = BTreeSet::new();
    for field in fields {
        let mut actors = std::mem::take(&mut field.actors);
        actors.local_animations.retain(|&resource, rows| {
            if rows.is_empty()
                || actors.local_resources.contains(&resource)
                || !resources
                    .loaded(resource)
                    .is_ok_and(|name| extension(name, "toanmb"))
            {
                return true;
            }
            // Promote globally owned rows. A mixed bank stays local in full to
            // avoid selecting a shared bank and a local override for one ID.
            let mut mixed = false;
            for row in rows {
                if !row.actors.iter().all(|actor| global_names.contains(actor)) {
                    mixed = true;
                } else if seen.insert((resource, row.clone())) {
                    mappings
                        .banks
                        .entry(resource)
                        .or_insert_with(|| bank(resource, &row.motion))
                        .bindings
                        .push(row.clone());
                }
            }
            if !mixed {
                actors
                    .animations
                    .insert(mappings.banks[&resource].name.clone());
            }
            mixed
        });
        library.save(&field.definition.actors, &actors)?;
    }
    super::party_banks::cook(models, &mut mappings)?;
    eprintln!(
        "  Shared field animations: {} bank identities and {} exact actor/part bindings",
        mappings.banks.len(),
        mappings
            .banks
            .values()
            .map(|bank| bank.bindings.len())
            .sum::<usize>()
    );
    library.save(document::ANIMATIONS, &mappings)?;
    cameras(models.job, resources)
}

fn cameras(job: Import<'_>, resources: &Resources) -> Result<()> {
    let mut mappings = BTreeMap::new();
    let mut owners = BTreeMap::<String, String>::new();
    for (&resource, entry) in &resources.entries {
        let Some(name) = entry else { continue };
        if !extension(name, "cam") {
            continue;
        }
        if !job.source.contains(name)? {
            eprintln!("  Shared camera source is absent: {resource:#x} ({name})");
            continue;
        }
        let path = output::shared_path(&mut owners, name.to_ascii_lowercase(), |_| {
            let path = format!("cameras/event-{resource:08x}.glb");
            job.output.save_bytes(
                &path,
                &crate::field_scene::camera(&job.source.require(name)?)?,
            )?;
            Ok(path)
        })?;
        mappings.insert(resource, path);
    }
    eprintln!(
        "  Shared field cameras: {} resource bindings",
        mappings.len()
    );
    job.output.save("bindings/cameras.jsonc", &mappings)
}
