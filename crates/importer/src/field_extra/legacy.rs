//! The installed port retains a few original actor and motion payloads.
use super::*;
use crate::{animation::Clips, world_motion::Decoded};
use resonance_content::{ScenePart, field::document::ModelKey};

pub(super) fn actors(
    models: &mut Models,
    fields: &mut [Field],
    pending: &mut BTreeSet<String>,
) -> Result<()> {
    let mut added = 0;
    for field in fields {
        let root = &field.key;
        for (resource, filename) in field.retained.drain(..) {
            let bytes = models.source.require(&filename)?;
            if !bytes.starts_with(&31u32.to_be_bytes()) {
                continue;
            }
            let model = if let Some(key) = models.names.find(resource)
                && models.mappings.find(resource).is_none()
            {
                models.mappings.bind(resource, key.clone())?;
                key.clone()
            } else {
                ModelKey::new(format!("models/field/{root}/model-{resource}"))?
            };
            crate::field_npc_models::convert(models.library, resource, &model, &bytes)?;
            pending.remove(&filename);
            field.actors.bind_model(resource, model)?;
            added += 1;
        }
    }
    eprintln!("  Retained field resources: {added} actor packages");
    Ok(())
}

pub(crate) fn motions(
    models: &Models,
    root: &str,
    bank: &Package<'_>,
    actors: &mut Actors,
    scenery: &mut crate::field_scene::Scenery,
) -> Result<usize> {
    let ids = bank.data(0, "retained field bank has no IDs")?;
    let party = models
        .mappings
        .iter()
        .filter(|(id, _)| *id == COLETTE_WINGS_RESOURCE || models.party.contains_key(id));
    let targets = actors
        .local_routes()
        .chain(party)
        .map(|(id, key)| (key.clone(), id))
        .collect::<BTreeMap<_, _>>();
    let mut motions = Vec::new();
    for slot in 1..bank.len() {
        if let Some(bytes) = bank.member(slot)?
            && bytes.starts_with(&0x007b7960u32.to_le_bytes())
        {
            let resource = u32::from(half(ids, (slot - 1) * 2)?);
            actors.local_animations.insert(resource, Vec::new());
            motions.push((resource, Decoded::retained(bytes)?));
        }
    }
    if motions.is_empty() {
        return Ok(0);
    }
    // Retained curves use cooked names and can add absent joints. Keep the
    // original rig immutable for the other banks and native Steam clips.
    let bind = |part: &ScenePart, original: &Skeleton, key: String| -> Result<Vec<_>> {
        let mut bank = Clips::new(format!("{root}/motions/retained-{key}"));
        let names = &part.bone_names;
        let mut clips = Vec::new();
        for (resource, motion) in &motions {
            if motion.first_target() >= names.len() {
                continue;
            }
            let mut skeleton = original.clone();
            let (clip, chains) =
                motion.bind_retained(&mut skeleton, names, &part.secondary_motion)?;
            let path = bank.push(&format!("resource-{resource:08x}"), &clip, &skeleton)?;
            clips.push((*resource, path, chains));
        }
        if !clips.is_empty() {
            bank.write(models.library)?;
        }
        Ok(clips)
    };
    for (actor, id) in targets {
        for (part, spec, (_, _, skeleton)) in models.target(&actor)?.parts() {
            for (resource, motion, pose_chains) in
                bind(spec, skeleton, format!("actor-{id:08x}-part-{part}"))?
            {
                let row = crate::field_actors::actor_binding(&actor, part, motion, pose_chains);
                actors
                    .local_animations
                    .entry(resource)
                    .or_default()
                    .push(row);
            }
        }
    }
    for part in &mut scenery.scene.parts {
        let (_, _, skeleton) = scenery
            .rigs
            .get(&part.resource)
            .context("missing scenery rig")?;
        for (resource, path, _) in bind(part, skeleton, format!("scenery-{}", part.resource))? {
            part.clips
                .retain(|clip| clip.animation_resource != Some(resource));
            part.clips.push(clip(path, 12, Some(resource)));
        }
    }
    Ok(motions.len())
}
