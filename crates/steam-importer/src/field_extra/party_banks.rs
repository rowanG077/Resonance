//! Native per-character event directories also own script-computed party banks.
use super::*;
use crate::{animation::Animation, field_actors};
use resonance_content::field::document::{AnimationMappings, AnimationTarget, SharedBankBindings};
use symphonia_constants::PartyCharacterId;

pub(super) fn cook(
    source: &Source,
    library: &Path,
    models: &ModelMappings,
    resources: &Resources,
    mappings: &mut AnimationMappings,
    bindings: &mut SharedBankBindings,
) -> Result<()> {
    let mut rigs = field_actors::EventRigs::new(source, library);
    let mut added = 0;
    let mut aliases = 0;
    for owner in PartyCharacterId::ALL {
        let character = u32::from(owner.raw());
        let bank = character + 2;
        let targets = field_actors::costumes(source, models, character)?;
        let Some((primary, _)) = targets.values().next() else {
            continue;
        };
        for (&resource, entry) in resources.entries.range(bank << 16..(bank + 1) << 16) {
            if let Some(AnimationTarget::Shared { motion, .. }) = mappings.0.get_mut(&resource) {
                // Field bindings include other compatible rigs, often Lloyd first.
                // Advertise the same owner's body as a bank baked here.
                let body = bindings.banks[&resource]
                    .iter()
                    .find(|row| row.actors.contains(primary) && row.parts.contains(&0))
                    .with_context(|| format!("missing {owner:?} body for event bank {resource}"))?;
                motion.clone_from(&body.motion);
                continue;
            }
            let Some(name) = entry else { continue };
            if !name.to_ascii_lowercase().ends_with(".toanmb") || !source.contains(name)? {
                continue;
            }
            let animation = Animation::read(&source.require(name)?)?;
            let rows = rigs.bind(&targets, &animation, resource, None, &mut BTreeMap::new())?;
            let Some(first) = rows.first() else { continue };
            mappings.0.insert(
                resource,
                AnimationTarget::Shared {
                    name: resonance_importer::field_actors::animation_name(resource),
                    motion: first.motion.clone(),
                },
            );
            bindings.banks.insert(
                resource,
                rows.into_iter().map(super::catalogue::shared).collect(),
            );
            added += 1;
        }
        rigs.write_clips()?;
        // Native null slots select member zero while retaining the requested
        // gameplay identity. Reuse those exact cooked curves without a bake.
        let fallback = bank << 16;
        let owners = targets
            .values()
            .map(|(name, _)| name)
            .collect::<BTreeSet<_>>();
        let fallback_rows = bindings
            .banks
            .get(&fallback)
            .into_iter()
            .flatten()
            .filter(|row| row.actors.iter().all(|actor| owners.contains(actor)))
            .cloned()
            .collect::<Vec<_>>();
        if !fallback_rows.is_empty() {
            for (&resource, entry) in resources.entries.range(bank << 16..(bank + 1) << 16) {
                if entry.is_none() && !mappings.0.contains_key(&resource) {
                    mappings.0.insert(
                        resource,
                        AnimationTarget::Alias {
                            name: resonance_importer::field_actors::animation_name(resource),
                            resource: fallback,
                        },
                    );
                    bindings.banks.insert(resource, fallback_rows.clone());
                    aliases += 1;
                }
            }
        }
    }
    eprintln!(
        "  Dedicated party event directories: {added} additional concrete banks and {aliases} native fallback slots"
    );
    Ok(())
}
