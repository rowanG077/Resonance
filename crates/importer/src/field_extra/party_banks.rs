//! Native per-character event directories also own script-computed party banks.
use super::*;
use crate::field_actors;
use resonance_content::field::document::{AnimationBank, AnimationMappings, AnimationTarget};
use symphonia_constants::PartyCharacterId;

pub(super) fn cook(models: &Models, mappings: &mut AnimationMappings) -> Result<()> {
    let (source, resources) = (models.job.source, &models.resources);
    let banks = &mut mappings.banks;
    let mut clips = field_actors::EventClips::default();
    let mut added = 0;
    let mut aliases = 0;
    for owner in PartyCharacterId::ALL {
        let character = u32::from(owner.raw());
        let bank = character + 2;
        let targets = (0..7)
            .map(|slot| resonance_content::appearance::costume_resource(character, slot))
            .filter_map(|id| Some((id, models.party.get(&id)?.clone())))
            .collect::<BTreeMap<_, _>>();
        let Some(primary) = targets.values().next() else {
            continue;
        };
        for (&resource, entry) in resources.entries.range(bank << 16..(bank + 1) << 16) {
            if let Some(bank) = banks.get_mut(&resource) {
                // Field bindings include other compatible rigs, often Lloyd first.
                // Advertise the same owner's body as a bank baked here.
                let body = bank
                    .bindings
                    .iter()
                    .find(|row| row.actors.contains(primary) && row.parts.contains(&0))
                    .with_context(|| format!("missing {owner:?} body for event bank {resource}"))?;
                bank.source = AnimationTarget::Shared {
                    motion: body.motion.clone(),
                    tracks: Vec::new(),
                };
                continue;
            }
            let Some(name) = entry else { continue };
            if !extension(name, "toanmb") || !source.contains(name)? {
                continue;
            }
            let mut motion = field_actors::EventMotion::read(&source.require(name)?)?;
            let rows = clips.bind(models, &targets, &mut motion, resource, None)?;
            let Some(first) = rows.first() else { continue };
            let mut selected = super::catalogue::bank(resource, &first.motion);
            selected.bindings = rows;
            banks.insert(resource, selected);
            added += 1;
        }
        clips.write(models.job.output)?;
        // Native null slots select member zero while retaining the requested
        // gameplay identity. Reuse those exact cooked curves without a bake.
        let fallback = bank << 16;
        let owners = targets.values().collect::<BTreeSet<_>>();
        let fallback_rows = banks
            .get(&fallback)
            .into_iter()
            .flat_map(|bank| &bank.bindings)
            .filter(|row| row.actors.iter().all(|actor| owners.contains(actor)))
            .cloned()
            .collect::<Vec<_>>();
        if !fallback_rows.is_empty() {
            for (&resource, entry) in resources.entries.range(bank << 16..(bank + 1) << 16) {
                if entry.is_none() && !banks.contains_key(&resource) {
                    banks.insert(
                        resource,
                        AnimationBank {
                            name: field_actors::animation_name(resource),
                            source: AnimationTarget::Alias { resource: fallback },
                            bindings: fallback_rows.clone(),
                        },
                    );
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
