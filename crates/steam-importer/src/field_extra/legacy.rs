//! The installed port retains a few original actor and motion payloads.
use super::*;
use resonance_content::{
    ScenePart,
    field::document::{AnimationBinding, ModelKey, Scene},
};

pub(super) fn actors(
    source: &Source,
    library: &Path,
    models: &mut Models,
    fields: &mut [FieldActors<'_>],
    pending: &mut BTreeSet<String>,
) -> Result<()> {
    let mut shared = BTreeMap::new();
    let mut added = 0;
    for FieldActors {
        root,
        actors,
        retained,
    } in fields
    {
        let mut additions = Vec::new();
        for (resource, filename) in retained.drain(..) {
            let bytes = source.require(&filename)?;
            if !bytes.starts_with(&31u32.to_be_bytes()) {
                continue;
            }
            let model = if let Some(key) = models.names.find(resource)
                && models.mappings.find(resource).is_none()
                && !shared.contains_key(&resource)
            {
                shared.insert(resource, key.clone());
                key.clone()
            } else {
                ModelKey::new(format!("models/field/{root}/model-{resource}"))?
            };
            resonance_importer::field_npc_models::convert(library, resource, &model, &bytes)?;
            pending.remove(&filename);
            additions.push((resource, model.clone()));
            actors.models.push(ModelBinding::Local(Actor {
                model,
                hidden_geometry: None,
            }));
            added += 1;
        }
        if !additions.is_empty() {
            actors.native_models = ModelMappings::new(
                actors
                    .native_models
                    .iter()
                    .map(|(id, key)| (id, key.clone()))
                    .chain(additions),
            )?;
        }
    }
    models.mappings = ModelMappings::new(
        models
            .mappings
            .iter()
            .map(|(id, key)| (id, key.clone()))
            .chain(shared),
    )?;
    eprintln!("  Retained field resources: {added} actor packages");
    Ok(())
}

pub(super) fn motions(
    library: &Path,
    root: &str,
    bank: &Package<'_>,
    actors: &mut Actors,
    scene: &mut Scene,
) -> Result<usize> {
    let ids = bank.member(0)?.context("retained field bank has no IDs")?;
    let groups: BTreeMap<String, document::ModelGroup> =
        read_json(library, document::MODEL_GROUPS)?;
    let party = groups.get("party").context("missing model group")?;
    let targets = actors
        .native_models
        .iter()
        .chain(party.native_models.iter())
        .map(|(_, key)| key)
        .collect::<BTreeSet<_>>();
    let mut added = 0;
    for slot in 1..bank.len() {
        let Some(motion) = bank.member(slot)? else {
            continue;
        };
        if !motion.starts_with(&0x007b7960u32.to_le_bytes()) {
            continue;
        }
        let resource = u32::from(pe::half(ids, (slot - 1) * 2)?);
        let base = format!("{root}/animations/retained-{resource:08x}");
        let mut bindings = Vec::new();
        for &actor in &targets {
            let model: Model = read_json(library, &actor.entry_path())?;
            for (part, spec) in model.parts.iter().enumerate() {
                let path = format!("{base}/actor-{}.glb", bindings.len());
                if let Some(pose_chains) = bind(library, motion, spec, &path)? {
                    bindings.push(AnimationBinding {
                        actors: vec![actor.clone()],
                        parts: vec![part as u16],
                        motion: path,
                        joints: Default::default(),
                        resource_slot: 12,
                        pose_chains,
                    });
                }
            }
        }
        for part in &mut scene.parts {
            let path = format!("{base}/scenery-{}.glb", part.resource);
            if bind(library, motion, part, &path)?.is_some() {
                part.clips
                    .retain(|clip| clip.animation_resource != Some(resource));
                part.clips.push(clip(path, 12, Some(resource)));
            }
        }
        actors.local_animations.insert(resource, bindings);
        added += 1;
    }
    Ok(added)
}

fn bind(
    library: &Path,
    motion: &[u8],
    part: &ScenePart,
    path: &str,
) -> Result<Option<Vec<String>>> {
    let mesh = read(&library.join(&part.mesh))?;
    let names = resonance_content::animation::joint_names_from_glb(&mesh)?;
    let count = usize::from(pe::half(motion, 10)?);
    let start = pe::word(motion, 28)? as usize;
    for index in 0..count {
        if usize::from(pe::half(motion, start + index * 16 + 10)?) < names.len() {
            let (bytes, chains) = crate::legacy_motion::convert_with_chains(
                motion,
                &mesh,
                &names,
                &part.secondary_motion,
            )?;
            output::write(&library.join(path), &bytes)?;
            return Ok(Some(chains));
        }
    }
    Ok(None)
}
