//! Named catalogue models. Menu records retain their canonical resource key;
//! geometry, textures and motions are prepared only when the viewer needs them.
use super::ModelPreview;
use anyhow::{Context, Result};
use std::sync::Arc;

pub const TOON_RAMP: &str = "effects/field/textures/toon-ramp.ktx2";

/// Capture catalogue metadata without cloning the records or loading their models.
pub(crate) fn capture_catalogue<T: crate::resources::Resource>(
    snapshot: &mut crate::library::Snapshot,
    labels: &str,
    preview: fn(&T) -> &super::Key,
    cancelled: &impl Fn() -> bool,
) -> Result<()> {
    snapshot.read(labels, crate::preparation::JSON_LIMIT)?;
    let entries = snapshot.catalogue::<T>()?.clone();
    for (key, entry) in entries.iter() {
        anyhow::ensure!(!cancelled(), "{} catalogue capture cancelled", T::FAMILY);
        snapshot.resource(key)?;
        snapshot.resource(preview(entry))?;
    }
    Ok(())
}

pub fn read(path: &str, mut read: impl FnMut(&str) -> Result<Arc<[u8]>>) -> Result<ModelPreview> {
    crate::library::validate_path(path)?;
    crate::library::decode(&read(path)?).with_context(|| format!("decode model document {path}"))
}

impl super::PreviewPart {
    pub(crate) fn prepare_mesh(&mut self, mut read: impl crate::media::Reader) -> Result<()> {
        self.scene.validate_textures(&mut read)?;
        self.scene
            .prepare_bones(&read.read(&self.scene.mesh)?)
            .with_context(|| self.scene.mesh.clone())
    }
}

/// Current motion data supplies duration; bone/cloth relationships remain explicit.
pub fn prepare(model: &mut ModelPreview, mut read: impl crate::media::Reader) -> Result<()> {
    for part in &mut model.parts {
        part.prepare_mesh(&mut read)?;
        for texture in &part.scene.textures {
            read.read(texture)?;
        }
        part.scene
            .prepare_motions(&mut read, "decode preview motion")?;
    }
    model.validate()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{library::tests::Fixture, media::plain};
    use serde_json::Value;

    #[test]
    fn joint_names_follow_current_glb_nodes_and_catalogues_stay_lazy() -> Result<()> {
        let definition = serde_json::json!({
             "scale": 1, "elevation": 0,
            "hidden_geometry": ["root"], "behavior": null,
            "parts": [
                {"mesh": "body.glb"},
                {"mesh": "carried.glb", "attached_to": "hand"}
            ]
        });
        let files = Fixture::new();
        let key = super::super::Key::new("models/previews/lazy")?;
        files.base(&key.entry_path(), definition);
        let declaration = files
            .snapshot(&[])?
            .capture_resource(&key)
            .context("catalogue must not open media")?;
        assert!(!files.path("base/body.glb").exists());
        declaration.validate_definition()?;
        assert!(declaration.parts[0].scene.bone_names.is_empty());
        assert!(declaration.validate().is_err());

        // Rigid and skinned models have the same game-node interface. Node order
        // may change in an editor without changing gameplay indices.
        for skinned in [false, true] {
            let mut gltf = serde_json::json!({
                "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [1]}],
                "nodes": [
                    {"name": "hand", "extras": {"resonance_bone": 1}},
                    {"name": "root", "children": [0], "extras": {"resonance_bone": 0}}
                ]
            });
            if skinned {
                gltf["skins"] = serde_json::json!([{"joints": [1, 0]}]);
            }
            let load = |model: &mut ModelPreview, gltf: &Value| {
                let bytes: Arc<[u8]> = resonance_formats::gltf::pack_glb(gltf, &[])?.into();
                prepare(
                    model,
                    plain(|path| {
                        assert!(["body.glb", "carried.glb"].contains(&path));
                        Ok(bytes.clone())
                    }),
                )
            };
            let mut model = declaration.clone();
            load(&mut model, &gltf)?;
            assert_eq!(model.parts[0].scene.bone_names, ["root", "hand"]);
            let wire = serde_json::to_value(&model)?;
            assert!(wire["parts"][0].get("bone_names").is_none());
            for path in ["/parts/1/attached_to", "/hidden_geometry/0"] {
                let changed = crate::check::changed(&wire, path, "absent".into());
                let mut invalid: ModelPreview = serde_json::from_value(changed)?;
                invalid.validate_definition()?;
                assert!(load(&mut invalid, &gltf).is_err());
            }

            gltf["nodes"][0]["name"] = "finger".into();
            model.parts[1].attached_to = Some("finger".into());
            load(&mut model, &gltf)?;
            assert_eq!(model.parts[0].scene.bone_names, ["root", "finger"]);

            gltf["nodes"][0]["extras"]["resonance_bone"] = 2.into();
            assert!(load(&mut model, &gltf).is_err());
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires installed library; reads current model declarations and GLB metadata"]
    fn installed_model_documents_derive_joints_and_visibility_from_glb() -> Result<()> {
        let source = crate::library::Source::directory(&crate::library::tests::installed_root()?)?;
        let mut meshes = std::collections::BTreeSet::new();
        let mut count = 0;
        // Parts and layers are ordinary records at any nesting depth. Inspect
        // the raw documents as well as reading each model against its GLB.
        source.visit_entries(|path, directory| {
            if directory || !path.ends_with(".jsonc") {
                return Ok(());
            }
            let document: Value = crate::library::decode(&source.read_media(path)?)
                .with_context(|| path.to_owned())?;
            let mut pending = vec![&document];
            while let Some(node) = pending.pop() {
                match node {
                    Value::Array(values) => pending.extend(values),
                    Value::Object(object) => {
                        requirements!("duplicated GLB joint or geometry metadata in {path}" =>
                            !object.contains_key("bone_names"), !object.contains_key("material_nodes")
                        );
                        pending.extend(object.values());
                    }
                    _ => continue,
                }
                let Some(mesh) = node.get("mesh").and_then(Value::as_str) else { continue };
                let glb = source.read_media(mesh)?;
                if node.get("draws").is_some() {
                    let mut scene: crate::physical_scene::Scene = serde_json::from_value(node.clone())?;
                    scene.prepare_bones(&glb)?;
                    scene.validate().with_context(|| format!("{path}: {mesh}"))?;
                } else {
                    let mut part: crate::ScenePart = serde_json::from_value(node.clone())?;
                    part.prepare_bones(&glb)?;
                    part.validate(|_| true).with_context(|| format!("{path}: {mesh}"))?;
                }
                meshes.insert(mesh.to_owned());
                count += 1;
            }
            Ok(())
        })?;
        requirements!("no installed model bindings were checked" => count > 0, !meshes.is_empty());
        println!(
            "All {count} current model/physical-scene bindings derive joints and visibility from {} GLB files.",
            meshes.len()
        );
        Ok(())
    }
}
