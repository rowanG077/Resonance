use crate::prelude::*;
use anyhow::{Context as ContextExt, Result};
use resonance_content::prepared::Files;
pub(super) struct Prepared {
    pub key: resonance_content::model_preview::Key,
    pub model: resonance_content::model_preview::ModelPreview,
    pub files: Arc<Files>,
    pub behavior: Option<resonance_content::model_behavior::PreparedBehavior>,
}

pub(super) fn prepare(
    key: resonance_content::model_preview::Key,
    library: resonance_content::library::Library,
) -> Result<super::Pending> {
    super::Pending::spawn(format!("model preview {key}"), move |cancelled| {
        capture(&library, &key, cancelled)
    })
}

pub(super) fn needs_toon(part: &resonance_content::model_preview::PreviewPart) -> bool {
    part.scene.outline_color.is_none() && part.scene.materials.iter().any(|m| m.color.is_some())
}

fn capture(
    library: &resonance_content::library::Library,
    key: &resonance_content::model_preview::Key,
    cancelled: impl Fn() -> bool + Sync,
) -> Result<Prepared> {
    use resonance_content::{model_preview::document, preparation};
    (!cancelled()).require("preview load cancelled")?;
    let mut snapshot = library.prepare(
        resonance_content::diagnostics::Diagnostics::new(true),
        &cancelled,
    );
    let mut model = snapshot.capture_resource(key)?;
    let path = key.entry_path();
    document::prepare(&mut model, &mut snapshot)
        .with_context(|| format!("prepare model {path}"))?;
    if model.parts.iter().any(needs_toon) {
        snapshot.read(document::TOON_RAMP, preparation::ASSET_LIMIT)?;
    }
    let behavior = model
        .behavior
        .as_ref()
        .map(|binding| {
            let sources = preparation::scripts(&mut snapshot)?;
            resonance_content::model_behavior::PreparedBehavior::prepare(&sources, binding, &model)
        })
        .transpose()?;
    let files = resonance_content::prepared::Files::from_snapshot(snapshot)?;
    Ok(Prepared {
        key: key.clone(),
        model,
        files: Arc::new(files.without_library()),
        behavior,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_preview_captures_model_edits_mod_assets_and_current_motion_timing() -> Result<()> {
        use crate::test_support::Overlay;
        use resonance_content::animation::{BankWriter, Motion, Skeleton};
        let root = Overlay::base()?;
        let modification = Overlay::empty()?;
        let owner = "models/previews/torent";
        let descriptor = format!("{owner}/model.jsonc");
        let key = resonance_content::model_preview::Key::new(owner)?;
        let mesh = format!("{owner}/body.glb");
        let texture = format!("{owner}/body.ktx2");
        let bank = format!("{owner}/motions");
        let motion = format!("media/{bank}/idle.glb");
        let packed = "_packed/animations.glb";

        let mut definition = serde_json::json!({
             "scale": 1, "elevation": 4, "hidden_geometry": [], "behavior": null,
            "parts": [{"animation": 4, "attached_to": null, "additive": false,
                "resource": 0, "mesh": mesh, "textures": [texture],
                    "materials": [], "translation": [0,0,0], "autoplay": false,
                    "texture_animations": [],
                    "clips": [
                        {"motion": format!("{bank}#idle"), "resource_slot":4, "duration_seconds": 99},
                        {"motion": format!("{bank}#run"), "resource_slot":5}
                    ]}
            ]
        });
        root.save(&descriptor, &definition)?;
        let mesh_bytes = resonance_formats::gltf::pack_glb(
            &serde_json::json!({
                "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}],
                "nodes": [{"name": "root", "extras": {"resonance_bone": 0}}]
            }),
            &[],
        )?;
        root.write(&mesh, &mesh_bytes)?;
        root.write(&texture, b"original texture")?;
        let skeleton = Skeleton::single("root");
        let hold = |duration_frames| Motion {
            duration_frames,
            tracks: vec![],
        };
        let mut writer = BankWriter::default();
        writer.push("run", &hold(60.), &skeleton)?;
        writer.push("Rest", &hold(30.), &skeleton)?;
        root.write(packed, &writer.finish()?[0])?;
        root.save(
            "motions.collection.jsonc",
            serde_json::json!({
                (format!("{bank}#idle")): {"source": packed, "clip": "Rest"},
                (format!("{bank}#run")): {"source": packed, "clip": "run"}
            }),
        )?;
        let base = root.library()?;
        let first = capture(&base, &key, || false)?;
        assert_eq!(first.key, key);
        assert!(first.files.contains_key(&descriptor));
        assert_eq!(first.model.parts[0].scene.clips[0].duration_seconds, 1.);
        assert!(first.model.parts[0].scene.clips[0].pose_chains.is_empty());
        assert_eq!(&*first.files.read(&texture)?, b"original texture");
        assert!(first.behavior.is_none());

        definition["scale"] = 2.into();
        definition["behavior"] = "appearance::apply".into();
        let script = "scripts/appearance.sym";
        let source =
            "script model; use model; pub fn apply() { model::set_translation(0.0, 0.0, 2.0); }";
        modification.write(script, source)?;
        modification.save(&descriptor, &definition)?;
        modification.write(&texture, b"mod texture")?;
        modification.write(&motion, hold(90.).encode(&skeleton)?)?;
        let library = root.modded("model", &modification)?;
        let second = capture(&library, &key, || false)?;
        modification.write(script, source.replace("2.0", "3.0"))?;
        let edited = capture(&library, &key, || false)?;
        for (prepared, height) in [(&second, 2.), (&edited, 3.)] {
            let pose = prepared.behavior.as_ref().unwrap().evaluate(|_| false)?;
            assert_eq!(pose.translation, Some([0., 0., height]));
        }
        assert_eq!(second.model.scale, 2.);
        assert_eq!(second.model.parts[0].scene.clips[0].duration_seconds, 3.);
        for (preview, frames) in [(&first, 30.), (&second, 90.)] {
            let part = &preview.model.parts[0].scene;
            let curves = [
                part.motion(0).context("preview render curve")?,
                part.motion(1).context("run curve")?,
            ];
            let captured = part.motion_for_skeleton(0, preview.files.as_ref(), &skeleton)?;
            assert!(Arc::ptr_eq(curves[0], &captured));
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
        crate::test_support::check_cancellation(|stop| capture(&library, &key, stop))?;

        modification.write(&motion, b"invalid edited motion")?;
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
        assert!(sources.iter().eq([("model::appearance", "verified")]));
        files.insert("scripts/model/broken.sym".into(), Arc::from(&b"\xff"[..]));
        assert!(files.script_sources().is_err());
    }
}
