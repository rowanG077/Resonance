//! Keep the original rig, helper nodes, interpolation and exact keyframe bytes.
use anyhow::{Context, Result, ensure};
use resonance_asset_writer::gltf::{Glb, align4, pack_glb};
use serde_json::Value;

pub(crate) fn clip(bytes: &[u8], name: &str) -> Result<Vec<u8>> {
    crate::animation::Bank::parse(bytes)?;
    let glb = Glb::read(bytes)?;
    let binary = glb.binary()?;
    let mut doc: Value = serde_json::from_slice(glb.json)?;
    let clips = doc["animations"]
        .as_array_mut()
        .context("missing GLB animations")?;
    clips.retain(|clip| clip["name"] == name);
    ensure!(clips.len() == 1, "unknown animation {name}");

    // An editor can also store meshes, images or extension data in the same
    // buffer. Preserve those files' original indices and ranges. Imported
    // animation banks only reference data through their samplers.
    let shared = ["meshes", "images", "extensionsUsed"]
        .iter()
        .any(|&key| doc.get(key).is_some())
        || doc["skins"].as_array().is_some_and(|skins| {
            skins
                .iter()
                .any(|skin| !skin["inverseBindMatrices"].is_null())
        })
        || doc["accessors"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| !item["sparse"].is_null()));
    if shared {
        return pack_glb(&doc, binary);
    }

    let accessors = doc["accessors"].take();
    let views = doc["bufferViews"].take();
    let samplers = doc["animations"][0]["samplers"]
        .as_array_mut()
        .context("missing animation samplers")?;
    let indices = samplers
        .iter_mut()
        .filter_map(Value::as_object_mut)
        .flatten()
        .filter(|(key, _)| matches!(key.as_str(), "input" | "output"))
        .map(|(_, index)| index);
    let mut accessors = select(&accessors, indices)?;
    let mut views = select(&views, accessors.iter_mut().map(|a| &mut a["bufferView"]))?;

    let mut data = Vec::new();
    for view in &mut views {
        let start = usize::try_from(view["byteOffset"].as_u64().unwrap_or(0))?;
        let len = usize::try_from(view["byteLength"].as_u64().context("missing view size")?)?;
        let input = binary
            .get(start..)
            .and_then(|b| b.get(..len))
            .context("invalid animation buffer view")?;
        align4(&mut data);
        ensure!(
            data.len() + len <= crate::preparation::ASSET_LIMIT,
            "animation data exceeds export limit"
        );
        view["byteOffset"] = data.len().into();
        data.extend_from_slice(input);
    }
    doc["accessors"] = Value::Array(accessors);
    doc["bufferViews"] = Value::Array(views);
    doc["buffers"][0]["byteLength"] = data.len().into();
    pack_glb(&doc, &data)
}

/// Shared timelines and samplers keep just one copy after renumbering.
fn select<'a>(items: &Value, indices: impl Iterator<Item = &'a mut Value>) -> Result<Vec<Value>> {
    let items = items.as_array().context("missing glTF table")?;
    let mut selected = Vec::new();
    let mut remap = vec![None; items.len()];
    for index in indices {
        let old = usize::try_from(index.as_u64().context("missing glTF index")?)?;
        let slot = remap.get_mut(old).context("invalid glTF index")?;
        let new = *slot.get_or_insert_with(|| {
            selected.push(items[old].clone());
            selected.len() - 1
        });
        *index = new.into();
    }
    Ok(selected)
}
