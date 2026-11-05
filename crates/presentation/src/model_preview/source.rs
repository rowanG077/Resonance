use anyhow::{Context as ContextExt, Result};
use bevy::{
    asset::{
        AssetPath,
        io::{AssetReader, AssetReaderError, AssetSourceBuilder, PathStream, Reader, VecReader},
    },
    prelude::*,
};
use resonance_content::prepared::Files;
use std::{
    path::Path,
    sync::{Arc, RwLock},
};
pub(super) struct Prepared {
    pub key: resonance_content::model_preview::Key,
    pub model: Arc<resonance_content::model_preview::ModelPreview>,
    pub files: Arc<Files>,
    pub behavior: Option<resonance_content::model_behavior::PreparedBehavior>,
}

#[derive(Default)]
struct Selection {
    revision: u64,
    files: Option<Arc<Files>>,
}

#[derive(Resource, Clone, Default)]
pub(super) struct Source(Arc<RwLock<Selection>>);

pub fn register(app: &mut App) {
    let source = Source::default();
    app.insert_resource(source.clone());
    app.register_asset_source(
        "preview",
        AssetSourceBuilder::new(move || {
            Box::new(crate::texture::Textures {
                reader: Box::new(source.clone()),
            })
        }),
    );
}
impl Source {
    // Retired GPU resources and outstanding Bevy loads can outlive a language
    // switch. Give the next selection fresh paths for meshes and images.
    pub fn reset(&self) {
        let mut current = self.0.write().unwrap();
        current.revision += 1;
        current.files = None;
    }

    pub fn install(&self, files: Arc<Files>) -> impl Fn(&str) -> AssetPath<'static> {
        let mut current = self.0.write().unwrap();
        current.files = Some(files);
        let revision = current.revision;
        move |path| crate::texture::model_path(&format!("{revision}/{path}")).with_source("preview")
    }

    pub fn prepare(
        &self,
        key: &resonance_content::model_preview::Key,
        library: resonance_content::library::Library,
    ) -> Result<super::Pending> {
        let key = key.clone();
        super::Pending::spawn(format!("model preview {key}"), move |cancelled| {
            capture(&library, &key, || {
                cancelled.load(std::sync::atomic::Ordering::Relaxed)
            })
        })
    }
}

fn capture(
    library: &resonance_content::library::Library,
    key: &resonance_content::model_preview::Key,
    cancelled: impl Fn() -> bool,
) -> Result<Prepared> {
    use resonance_content::{model_preview::document, preparation};
    anyhow::ensure!(!cancelled(), "preview load cancelled");
    let mut snapshot = library.snapshot();
    let mut model = snapshot.capture_resource(key)?;
    let path = key.entry_path();
    document::prepare(&mut model, snapshot.reader(&cancelled))
        .with_context(|| format!("prepare model {path}"))?;
    if model.parts.iter().any(|part| {
        part.scene.outline_color.is_none() && part.scene.materials.iter().any(|m| m.color.is_some())
    }) {
        snapshot.read(document::TOON_RAMP, preparation::ASSET_LIMIT)?;
    }
    let behavior = model
        .behavior
        .as_ref()
        .map(|binding| {
            let sources = preparation::scripts(&mut snapshot, &cancelled)?;
            resonance_content::model_behavior::PreparedBehavior::prepare(&sources, binding, &model)
        })
        .transpose()?;
    let files = resonance_content::prepared::Files::from_snapshot(
        snapshot,
        cancelled,
        resonance_content::diagnostics::Diagnostics::new(true),
    )?;
    Ok(Prepared {
        key: key.clone(),
        model: Arc::new(model),
        files: Arc::new(files.without_library()),
        behavior,
    })
}
impl AssetReader for Source {
    async fn read<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        let current = self.0.read().unwrap();
        path.strip_prefix(current.revision.to_string())
            .ok()
            .and_then(|relative| current.files.as_ref()?.read(relative.to_str()?).ok())
            .map(|b| VecReader::new(b.to_vec()))
            .ok_or_else(|| AssetReaderError::NotFound(path.into()))
    }
    async fn read_meta<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        Err::<VecReader, _>(AssetReaderError::NotFound(path.into()))
    }
    async fn read_directory<'a>(
        &'a self,
        path: &'a Path,
    ) -> Result<Box<PathStream>, AssetReaderError> {
        Err(AssetReaderError::NotFound(path.into()))
    }
    async fn is_directory<'a>(&'a self, _: &'a Path) -> Result<bool, AssetReaderError> {
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_preview_captures_model_edits_mod_assets_and_current_motion_timing() -> Result<()> {
        use resonance_content::{
            animation::{BankWriter, Motion, Skeleton},
            library::{Library, Mod},
        };
        use std::fs;
        let work = tempfile::tempdir()?;
        let root = work.path().join("base");
        let modification = work.path().join("mod");
        let owner = "models/previews/torent";
        let descriptor = format!("{owner}/model.jsonc");
        let key = resonance_content::model_preview::Key::new(owner)?;
        let mesh = format!("{owner}/body.glb");
        let texture = format!("{owner}/body.ktx2");
        let bank = format!("{owner}/motions");
        let motion = format!("media/{bank}/idle.glb");
        let packed = "_packed/animations.glb";
        fs::create_dir_all(root.join(owner))?;
        fs::create_dir_all(root.join("_packed"))?;
        fs::create_dir_all(modification.join(owner))?;
        fs::create_dir_all(modification.join(format!("media/{bank}")))?;
        fs::write(
            root.join(resonance_content::library::DESCRIPTOR),
            &serde_json::to_vec(&resonance_content::library::Descriptor {
                version: resonance_content::library::VERSION,
                game: resonance_content::library::GAME.into(),
            })?,
        )?;
        let mut definition = serde_json::json!({
             "scale": 1, "elevation": 4, "hidden_geometry": [], "behavior": null,
            "parts": [{"animation": 4, "attached_to": null, "additive": false,
                "resource": 0, "mesh": mesh, "textures": [texture],
                    "materials": [], "translation": [0,0,0], "autoplay": false,
                    "texture_animations": [],
                    "clips": [
                        {"motion": format!("{bank}#idle"), "slots":[4], "duration_seconds": 99},
                        {"motion": format!("{bank}#run"), "slots":[5]}
                    ]}
            ]
        });
        fs::write(root.join(&descriptor), serde_json::to_vec(&definition)?)?;
        let mesh_bytes = resonance_formats::gltf::pack_glb(
            &serde_json::json!({
                "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}],
                "nodes": [{"name": "root", "extras": {"resonance_bone": 0}}]
            }),
            &[],
        )?;
        fs::write(root.join(&mesh), &mesh_bytes)?;
        fs::write(root.join(&texture), b"original texture")?;
        let skeleton = Skeleton::single("root");
        let hold = |duration_frames| Motion {
            duration_frames,
            tracks: vec![],
        };
        let mut writer = BankWriter::default();
        writer.push("run", &hold(60.), &skeleton)?;
        writer.push("Rest", &hold(30.), &skeleton)?;
        fs::write(root.join(packed), &writer.finish()?[0])?;
        fs::write(
            root.join("motions.collection.jsonc"),
            serde_json::to_vec(&serde_json::json!({
                (format!("{bank}#idle")): {"source": packed, "clip": "Rest"},
                (format!("{bank}#run")): {"source": packed, "clip": "run"}
            }))?,
        )?;
        let base = Library::open(&root, &[])?;
        let first = capture(&base, &key, || false)?;
        assert_eq!(first.key, key);
        assert!(first.files.contains_key(&descriptor));
        assert_eq!(first.model.parts[0].scene.clips[0].duration_seconds, 1.);
        assert!(first.model.parts[0].scene.clips[0].pose_chains.is_empty());
        assert_eq!(&*first.files.read(&texture)?, b"original texture");
        assert!(first.behavior.is_none());

        definition["scale"] = 2.into();
        definition["behavior"] = serde_json::json!({"module":"appearance", "function":"apply"});
        let script = modification.join("scripts/appearance.sym");
        fs::create_dir_all(script.parent().unwrap())?;
        let source =
            "script model; use model; pub fn apply() { model::set_translation(0.0, 0.0, 2.0); }";
        fs::write(&script, source)?;
        fs::write(
            modification.join(&descriptor),
            serde_json::to_vec(&definition)?,
        )?;
        fs::write(modification.join(&texture), b"mod texture")?;
        fs::write(modification.join(&motion), hold(90.).encode(&skeleton)?)?;
        let library = Library::open(
            &root,
            &[Mod {
                name: "model".into(),
                root: modification.clone(),
            }],
        )?;
        let second = capture(&library, &key, || false)?;
        fs::write(&script, source.replace("2.0", "3.0"))?;
        let edited = capture(&library, &key, || false)?;
        for (prepared, height) in [(&second, 2.), (&edited, 3.)] {
            let pose = prepared.behavior.as_ref().unwrap().evaluate(|_| false)?;
            assert_eq!(pose.translation, Some([0., 0., height]));
        }
        assert_eq!(second.model.scale, 2.);
        assert_eq!(second.model.parts[0].scene.clips[0].duration_seconds, 3.);
        for (preview, frames) in [(&first, 30.), (&second, 90.)] {
            let part = &preview.model.parts[0].scene;
            let curves = part
                .prepared_motion_snapshot()
                .context("preview render curves")?;
            let captured = part.motion_for_skeleton(0, preview.files.as_ref(), &skeleton)?;
            assert!(Arc::ptr_eq(&curves[0], &captured));
            assert_eq!(captured.duration_frames, frames);
            assert_eq!(curves[1].duration_frames, 60., "shared run clip changed");
        }
        assert_eq!(
            &*second.files.read(&mesh)?,
            mesh_bytes.as_slice(),
            "unchanged geometry is inherited"
        );
        assert_eq!(&*second.files.read(&texture)?, b"mod texture");
        assert!(
            second
                .files
                .overrides()
                .iter()
                .any(|change| change.path == texture && change.replacement == "model")
        );
        assert_eq!(
            &*first.files.read(&texture)?,
            b"original texture",
            "retained preview is immutable"
        );
        assert_eq!(capture(&base, &key, || false)?.model.scale, 1.);
        assert!(capture(&library, &key, || true).is_err());
        let reads = std::cell::Cell::new(0);
        assert!(
            capture(&library, &key, || {
                reads.set(reads.get() + 1);
                reads.get() > 2
            })
            .is_err()
        );

        fs::write(modification.join(&motion), b"invalid edited motion")?;
        let error = match capture(&library, &key, || false) {
            Ok(_) => anyhow::bail!("invalid motion reused old preview"),
            Err(error) => format!("{error:#}"),
        };
        assert!(
            error.contains(&format!("{bank}#idle")) && error.contains(&descriptor),
            "{error}"
        );
        Ok(())
    }

    #[test]
    fn script_snapshot_uses_only_prepared_utf8_sources() {
        let mut files = resonance_content::prepared::Files::default();
        files.insert(
            "scripts/model/appearance.sym".into(),
            Arc::from(&b"verified"[..]),
        );
        files.insert("scripts/field.ssb".into(), Arc::from(&b"\xff"[..]));
        let sources = files.script_sources().unwrap();
        files.clear();
        assert_eq!(
            sources,
            std::collections::BTreeMap::from([("model::appearance".into(), "verified".into())])
        );
        files.insert("scripts/model/broken.sym".into(), Arc::from(&b"\xff"[..]));
        assert!(files.script_sources().is_err());
    }
}
