//! The installed port retains a few original actor and motion payloads.
use super::*;
use crate::animation::Clips;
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
        .map(|(id, key)| (key, id))
        .collect::<BTreeMap<_, _>>();
    let mut added = 0;
    let mut clips = BTreeMap::new();
    for slot in 1..bank.len() {
        let Some(motion) = bank.member(slot)? else {
            continue;
        };
        if !motion.starts_with(&0x007b7960u32.to_le_bytes()) {
            continue;
        }
        let resource = u32::from(pe::half(ids, (slot - 1) * 2)?);
        let name = format!("resource-{resource:08x}");
        let mut bindings = Vec::new();
        for (&actor, &id) in &targets {
            let model: Model = read_json(library, &actor.entry_path())?;
            for (part, spec) in model.parts.iter().enumerate() {
                let bank = clips
                    .entry(format!("actor-{id:08x}-part-{part}"))
                    .or_insert_with_key(|key| Clips::new(format!("{root}/motions/retained-{key}")));
                if let Some((path, pose_chains)) = bind(library, motion, spec, bank, &name)? {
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
            let bank = clips
                .entry(format!("scenery-{}", part.resource))
                .or_insert_with_key(|key| Clips::new(format!("{root}/motions/retained-{key}")));
            if let Some((path, _)) = bind(library, motion, part, bank, &name)? {
                part.clips
                    .retain(|clip| clip.animation_resource != Some(resource));
                part.clips.push(clip(path, 12, Some(resource)));
            }
        }
        actors.local_animations.insert(resource, bindings);
        added += 1;
    }
    for bank in clips.into_values() {
        bank.write(library)?;
    }
    Ok(added)
}

fn bind(
    library: &Path,
    motion: &[u8],
    part: &ScenePart,
    bank: &mut Clips,
    name: &str,
) -> Result<Option<(String, Vec<String>)>> {
    let mesh = read(&library.join(&part.mesh))?;
    // Rigid scenery may have no indexed bones and cannot receive a motion.
    let names = resonance_content::animation::joint_names_from_glb(&mesh)?;
    let count = usize::from(pe::half(motion, 10)?);
    let start = pe::word(motion, 28)? as usize;
    for index in 0..count {
        if usize::from(pe::half(motion, start + index * 16 + 10)?) < names.len() {
            let mut skeleton = Skeleton::from_glb(&mesh)?;
            let (clip, chains) = crate::legacy_motion::convert_with_chains(
                motion,
                &mut skeleton,
                &names,
                &part.secondary_motion,
            )?;
            return Ok(Some((bank.push(name, &clip, &skeleton)?, chains)));
        }
    }
    Ok(None)
}
