//! Fixed startup factories; dynamic models use the ordinary preparation path.
use super::*;
use resonance_battle::{PreparedEffectModel, ResourceId};
#[cfg(test)]
use resonance_content::animation::fixture::clip as animation;
use resonance_content::{battle_model::SharedPart, media};

type Key = (usize, bool);
struct Factory {
    // Pin the allocation for the lifetime of the pointer key.
    source: SharedPart,
    model: PreparedEffectModel,
    dependencies: BTreeMap<String, Arc<[u8]>>,
    bindings: BTreeMap<String, media::Binding>,
}

impl Factory {
    fn capture(files: &Files, part: &SharedPart, animate: bool) -> Result<Self> {
        let mut dependencies = BTreeMap::new();
        let mut bindings = BTreeMap::new();
        let reader = media::reader(
            |path| {
                let bytes = files.read(path)?;
                dependencies.insert(path.to_owned(), bytes.clone());
                Ok(bytes)
            },
            |name| {
                let binding = files.resolve(name)?;
                bindings.insert(name.to_owned(), binding.clone());
                Ok(binding)
            },
        );
        let model = super::effect_from(part, ResourceId(0), animate, reader)?;
        Ok(Self {
            source: part.clone(),
            model,
            dependencies,
            bindings,
        })
    }

    fn matches(&self, files: &Files) -> bool {
        // A new collection can select a different clip in the very same GLB.
        self.bindings.iter().all(|(name, previous)| {
            files
                .resolve(name)
                .is_ok_and(|current| &current == previous)
        }) && self.dependencies.iter().all(|(path, previous)| {
            files
                .read(path)
                .is_ok_and(|current| resonance_content::same_bytes(previous, &current))
        })
    }
}

#[derive(Default)]
pub(crate) struct EffectCache {
    entries: BTreeMap<Key, Factory>,
    #[cfg(any(test, feature = "test-support"))]
    hits: std::sync::atomic::AtomicU64,
}

impl EffectCache {
    /// Only fixed startup inputs are admitted here. Invalid unused art remains
    /// subject to the encounter's normal diagnostics when it is selected.
    pub(crate) fn warm(&mut self, files: &Files, part: &SharedPart, animate: bool) {
        let key = (Arc::as_ptr(part) as usize, animate);
        if self.entries.contains_key(&key) {
            return;
        }
        if let Ok(factory) = Factory::capture(files, part, animate) {
            self.entries.insert(key, factory);
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn hits(&self) -> u64 {
        self.hits.load(std::sync::atomic::Ordering::Relaxed)
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }
}

pub(crate) type EffectModels = Arc<EffectCache>;

impl EffectCache {
    pub(crate) fn prepare(
        &self,
        files: &Files,
        part: &SharedPart,
        resource: ResourceId,
        animate: bool,
    ) -> Result<PreparedEffectModel> {
        let key = (Arc::as_ptr(part) as usize, animate);
        if let Some(factory) = self.entries.get(&key)
            && Arc::ptr_eq(&factory.source, part)
            && factory.matches(files)
        {
            #[cfg(any(test, feature = "test-support"))]
            self.hits.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return Ok(factory.model.clone().with_resource(resource));
        }
        super::effect_from(part, resource, animate, files)
    }
}

#[cfg(test)]
pub(in crate::battle) fn root_mesh() -> Result<Vec<u8>> {
    let geometry = serde_json::json!({
        "asset":{"version":"2.0"},
        "nodes":[{"name":"root","extras":{"resonance_bone":0}}]
    });
    resonance_formats::gltf::pack_glb(&geometry, &[])
}

#[cfg(test)]
pub(in crate::battle) fn fixture(mut files: Files, animated: bool) -> Result<(Files, SharedPart)> {
    use resonance_content::battle_model::{ModelPart, Rig};
    use serde_json::json;
    let skeleton = Skeleton::single("root");

    files.insert("mesh.glb".into(), root_mesh()?.into());
    let scene = if animated {
        files.insert(
            "motion.glb".into(),
            animation(8., []).encode(&skeleton)?.into(),
        );
        json!({
            "mesh":"mesh.glb", "clips":[{"motion":"motion.glb", "resource_slot":0}], "animation":0
        })
    } else {
        json!({"mesh":"mesh.glb"})
    };
    let mut layer: resonance_content::model_preview::PreviewPart = serde_json::from_value(scene)?;
    layer.scene.bone_names = vec!["root".into()];
    Ok((
        files,
        Arc::new(ModelPart {
            rig: Rig {
                skeleton,
                attachments: Default::default(),
            },
            layer_skeletons: Default::default(),
            layers: vec![layer],
        }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn factory_rechecks_the_clip_selection_even_when_glb_bytes_match() -> Result<()> {
        use resonance_content::{diagnostics::Diagnostics, library};
        use std::fs;

        let (files, mut part) = fixture(Files::default(), true)?;
        let member = "effects#burst";
        Arc::make_mut(&mut part).layers[0].scene.clips[0].motion = member.into();
        let root = tempfile::tempdir()?;
        use crate::menu_fixture::write;
        write(
            root.path(),
            library::DESCRIPTOR,
            &json!({"version":library::VERSION,"game":library::GAME}),
        )?;
        fs::create_dir(root.path().join("_packed"))?;
        let source = "_packed/effects.glb";
        fs::write(root.path().join(source), files.read("motion.glb")?)?;
        fs::write(root.path().join("mesh.glb"), files.read("mesh.glb")?)?;
        let capture = |clip: Option<&str>| -> Result<Files> {
            write(
                root.path(),
                "effects.collection.jsonc",
                &json!({(member):{"source":source,"clip":clip}}),
            )?;
            let mut snapshot = library::Library::open(root.path(), &[])?
                .prepare(Diagnostics::new(true), &|| false);
            snapshot.read(member, 4096)?;
            snapshot.read("mesh.glb", 4096)?;
            Ok(Files::from_snapshot(snapshot)?.without_library())
        };
        let original = capture(None)?;
        let factory = Factory::capture(&original, &part, true)?;
        assert!(factory.matches(&original));
        let changed = capture(Some("absent"))?;
        assert_eq!(original.read(member)?, changed.read(member)?);
        assert!(!factory.matches(&changed));
        Ok(())
    }

    #[test]
    fn common_factories_rebind_resources_and_revalidate_changed_inputs() -> Result<()> {
        let (files, part) = fixture(Files::default(), true)?;
        let mut common = EffectCache::default();
        common.warm(&files, &part, false);
        common.warm(&files, &part, true);
        assert_eq!(common.len(), 2);
        let common = Arc::new(common);
        let models = common.clone();
        for resource in [ResourceId(11), ResourceId(22)] {
            assert_eq!(
                models.prepare(&files, &part, resource, true)?.resource(),
                resource
            );
        }
        assert_eq!(common.hits(), 2);

        let mut changed = files.clone();
        let edited: Arc<[u8]> = animation(12., []).encode(&part.rig.skeleton)?.into();
        changed.insert("motion.glb".into(), edited);
        models.prepare(&changed, &part, ResourceId(33), true)?;
        assert_eq!(
            common.hits(),
            2,
            "changed curves cannot hit the startup factory"
        );
        let entry = &common.entries[&(Arc::as_ptr(&part) as usize, true)];
        assert!(!entry.matches(&changed));
        assert!(entry.matches(&files));
        for (path, replacement) in [
            ("motion.glb", None),
            ("motion.glb", Some(&b"invalid motion"[..])),
            ("mesh.glb", Some(&b"invalid mesh"[..])),
        ] {
            let mut changed = files.clone();
            if let Some(bytes) = replacement {
                changed.insert(path.into(), Arc::from(bytes));
            } else {
                changed.remove(path);
            }
            assert!(
                models
                    .prepare(&changed, &part, ResourceId(33), true)
                    .is_err(),
                "unexpectedly accepted {path} with {replacement:?}"
            );
        }
        let reject = |reason: &str, change: fn(&mut resonance_content::battle_model::ModelPart)| {
            let mut altered = part.clone();
            change(Arc::make_mut(&mut altered));
            assert!(
                models
                    .prepare(&files, &altered, ResourceId(44), true)
                    .is_err(),
                "unexpectedly accepted {reason}"
            );
        };
        reject("missing bones", |part| {
            part.layers[0].scene.bone_names.clear()
        });
        reject("changed bind pose", |part| {
            part.rig.skeleton.bones_mut()[0].bind.translation[0] = 9.
        });
        reject("unknown animation", |part| {
            part.layers[0].animation = Some(99)
        });
        models.prepare(&files, &part, ResourceId(55), true)?;
        assert_eq!(
            common.len(),
            2,
            "encounter edits cannot expand the fixed startup set"
        );
        Ok(())
    }
}
