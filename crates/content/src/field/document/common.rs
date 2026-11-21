//! Fixed default characters and weak lookups into the live fields' preparations.
use super::*;
use std::sync::{Mutex, Weak};
use symphonia_constants::PartyCharacterId;

type WeakMotion = (Weak<[u8]>, Weak<crate::animation::NamedMotion>);

pub struct Common {
    pub actors: Vec<ActorAssets>,
    pub defaults: Option<Defaults>,
    motions: Motions,
    recent: Mutex<BTreeMap<crate::animation::MotionRef, WeakMotion>>,
    geometry: Mutex<BTreeMap<String, Weak<crate::field::attachments::Geometry>>>,
}

/// Admitted default artwork shared by preparations in the same content namespace.
pub struct Defaults {
    pub settings: Arc<settings::Settings>,
}

impl Defaults {
    fn capture(
        snapshot: &mut crate::library::Snapshot,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self> {
        ensure!(!cancelled(), "shared field settings cancelled");
        let settings: Arc<settings::Settings> = snapshot.document_arc(settings::PATH)?;
        snapshot.document::<BTreeMap<String, String>>(JOINT_MAPPINGS)?;
        for path in settings
            .effects
            .references()
            .chain([
                settings.contact_shadow.texture.as_str(),
                settings.toon_ramp.as_str(),
            ])
            .chain(
                settings
                    .particles
                    .values()
                    .map(|particle| particle.texture.as_str()),
            )
        {
            ensure!(!cancelled(), "shared field settings cancelled");
            snapshot.read(path, crate::preparation::ASSET_LIMIT)?;
        }
        ensure!(!cancelled(), "shared field settings cancelled");
        Ok(Self { settings })
    }
}

impl Common {
    pub fn capture(
        snapshot: &mut crate::library::Snapshot,
        diagnostics: &crate::diagnostics::Diagnostics,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self> {
        ensure!(!cancelled(), "common field preparation cancelled");
        let defaults = diagnostics.preload("shared field settings", cancelled, || {
            Defaults::capture(snapshot, cancelled)
        })?;
        snapshot.document::<SharedBankBindings>(actors::ANIMATION_BINDINGS)?;
        let mappings = snapshot.document_arc::<ModelMappings>(MODELS)?;
        let namespace = snapshot.library().clone();
        use crate::media::Reader as _;
        let mut read = snapshot.reader(cancelled);
        let mut actors = Vec::new();
        let mut motions = Motions::new();
        for id in PartyCharacterId::ALL {
            let captured = diagnostics.preload(
                &format!("common field character {id}"),
                cancelled,
                || -> Result<_> {
                    let model = mappings.target(id.into())?;
                    let mut selected = Actors {
                        models: vec![ModelBinding::Shared(model.clone())],
                        ..Default::default()
                    }
                    .assemble(&namespace, &mut read, None)?
                    .0;
                    prepare_clips(
                        selected.iter_mut().flat_map(|actor| &mut actor.parts),
                        &mut read,
                        None,
                        None,
                        &mut motions,
                    )?;
                    for part in selected.iter().flat_map(|actor| &actor.parts) {
                        for path in &part.textures {
                            read.read(path)?;
                        }
                    }
                    Ok(selected)
                },
            )?;
            if let Some(selected) = captured {
                actors.extend(selected);
            }
        }
        let geometry = actors
            .iter()
            .flat_map(|actor| &actor.parts)
            .filter_map(|part| {
                Some((
                    part.mesh.clone(),
                    Arc::downgrade(part.prepared_geometry.as_ref()?),
                ))
            })
            .collect();
        Ok(Self {
            actors,
            defaults,
            motions,
            recent: Default::default(),
            geometry: Mutex::new(geometry),
        })
    }

    pub(super) fn prepare_geometry(
        part: &mut ScenePart,
        bytes: Arc<[u8]>,
        common: Option<&Self>,
    ) -> Result<()> {
        use crate::field::attachments::Geometry;
        let geometry = if let Some(common) = common {
            let mut cache = common.geometry.lock().unwrap();
            match cache
                .get(&part.mesh)
                .and_then(Weak::upgrade)
                .filter(|geometry| geometry.matches(&bytes))
            {
                Some(geometry) => geometry,
                None => {
                    let geometry = Arc::new(Geometry::decode(bytes)?);
                    cache.insert(part.mesh.clone(), Arc::downgrade(&geometry));
                    geometry
                }
            }
        } else {
            Arc::new(Geometry::decode(bytes)?)
        };
        part.prepare_geometry(geometry);
        Ok(())
    }

    pub(super) fn prune(&self) {
        self.geometry
            .lock()
            .unwrap()
            .retain(|_, geometry| geometry.strong_count() > 0);
        self.recent
            .lock()
            .unwrap()
            .retain(|_, (_, motion)| motion.strong_count() > 0);
    }

    pub(super) fn decode(
        &self,
        path: &crate::animation::MotionRef,
        bytes: &Arc<[u8]>,
        sources: &mut crate::MotionSources,
    ) -> Result<Arc<crate::animation::NamedMotion>> {
        if let Some((captured, motion)) = self.motions.get(path)
            && crate::same_bytes(captured, bytes)
        {
            return Ok(motion.clone());
        }
        let recent = self.recent.lock().unwrap();
        if let Some((captured, motion)) = recent.get(path)
            && let Some((captured, motion)) = captured.upgrade().zip(motion.upgrade())
            && crate::same_bytes(&captured, bytes)
        {
            return Ok(motion);
        }
        drop(recent);
        let motion = crate::MotionSource::capture(sources, path, bytes)?.named(path)?;
        self.recent.lock().unwrap().insert(
            path.clone(),
            (Arc::downgrade(bytes), Arc::downgrade(&motion)),
        );
        Ok(motion)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_and_joint_maps_reuse_only_matching_inputs() -> Result<()> {
        let root = tempfile::tempdir()?;
        let settings = settings::test_fixture();
        let bytes: Arc<[u8]> = serde_json::to_vec(&settings)?.into();
        let joints: Arc<[u8]> = Arc::from(&br#"{"native-root":"root"}"#[..]);
        std::fs::create_dir(root.path().join("fields"))?;
        std::fs::create_dir(root.path().join("bindings"))?;
        std::fs::create_dir(root.path().join("effects"))?;
        std::fs::write(root.path().join(settings::PATH), &bytes)?;
        std::fs::write(root.path().join(JOINT_MAPPINGS), &joints)?;
        std::fs::write(
            root.path().join("effects/default.ktx2"),
            b"captured image bytes",
        )?;
        std::fs::write(
            root.path().join(crate::library::DESCRIPTOR),
            serde_json::to_vec(&crate::library::Descriptor {
                version: crate::library::VERSION,
                game: crate::library::GAME.into(),
            })?,
        )?;
        let library = crate::library::Library::open(root.path(), &[])?;
        let mut snapshot = library.snapshot();
        // Reuse is defined over admitted inputs, including metadata normalization.
        let bytes = snapshot.read(settings::PATH, crate::preparation::JSON_LIMIT)?;
        let defaults = Defaults::capture(&mut snapshot, &|| false)?;
        assert!(Defaults::capture(&mut library.snapshot(), &|| true).is_err());
        let settings_arc = snapshot.document_arc::<settings::Settings>(settings::PATH)?;
        let joints_arc = snapshot.document_arc::<BTreeMap<String, String>>(JOINT_MAPPINGS)?;
        assert!(Arc::ptr_eq(&settings_arc, &defaults.settings));
        assert!(Arc::ptr_eq(
            &joints_arc,
            &library.document_arc(JOINT_MAPPINGS)?
        ));
        let files = crate::prepared::Files::from_snapshot(snapshot, || false, Default::default())?;
        assert!(Arc::ptr_eq(
            &files.document_arc(settings::PATH)?,
            &defaults.settings
        ));
        assert!(Arc::ptr_eq(
            &files.document_arc(JOINT_MAPPINGS)?,
            &joints_arc
        ));

        let mut changed = settings.clone();
        changed.contact_shadow.alpha = 64;
        std::fs::write(
            root.path().join(settings::PATH),
            serde_json::to_vec(&changed)?,
        )?;
        let changed_library = crate::library::Library::open(root.path(), &[])?;
        let changed = changed_library.document_arc::<settings::Settings>(settings::PATH)?;
        assert!(!Arc::ptr_eq(&changed, &defaults.settings));
        assert_eq!(changed.contact_shadow.alpha, 64);
        assert_eq!(defaults.settings.contact_shadow.alpha, 128);
        let mut invalid = settings.clone();
        invalid.effects.palette.clear();
        std::fs::write(
            root.path().join(settings::PATH),
            serde_json::to_vec(&invalid)?,
        )?;
        assert!(crate::library::Library::open(root.path(), &[]).is_err());
        defaults.settings.validate()?;
        std::fs::write(root.path().join(settings::PATH), &bytes)?;
        std::fs::write(
            root.path().join(JOINT_MAPPINGS),
            br#"{"native-root":"other"}"#,
        )?;
        let changed_library = crate::library::Library::open(root.path(), &[])?;
        let changed = changed_library.document_arc::<BTreeMap<String, String>>(JOINT_MAPPINGS)?;
        assert!(!Arc::ptr_eq(&changed, &joints_arc));
        assert_eq!(changed["native-root"], "other");
        std::fs::write(root.path().join(settings::PATH), b"invalid")?;
        assert!(crate::library::Library::open(root.path(), &[]).is_err());
        std::fs::write(root.path().join(settings::PATH), &bytes)?;
        std::fs::write(root.path().join(JOINT_MAPPINGS), b"invalid")?;
        assert!(crate::library::Library::open(root.path(), &[]).is_err());
        Ok(())
    }

    #[test]
    fn shared_field_curves_require_the_current_source_bytes() -> Result<()> {
        let skeleton = crate::animation::Skeleton::single("root");
        let clip = crate::animation::Motion {
            duration_frames: 12.,
            tracks: vec![],
        };
        let bytes: Arc<[u8]> = clip.encode(&skeleton)?.into();
        let idle = crate::media::Binding::file("idle.glb").motion()?;
        let common = Common {
            actors: vec![],
            defaults: None,
            motions: [(
                idle.clone(),
                (
                    bytes.clone(),
                    Arc::new(crate::animation::NamedMotion::decode(&bytes)?),
                ),
            )]
            .into(),
            recent: Default::default(),
            geometry: Default::default(),
        };
        let root = tempfile::tempdir()?;
        std::fs::create_dir(root.path().join("bindings"))?;
        std::fs::write(
            root.path().join(crate::library::DESCRIPTOR),
            serde_json::to_vec(&crate::library::Descriptor {
                version: crate::library::VERSION,
                game: crate::library::GAME.into(),
            })?,
        )?;
        std::fs::write(
            root.path().join(ANIMATION_BINDINGS),
            br#"{"joint_maps":{},"banks":{}}"#,
        )?;
        let library = crate::library::Library::open(root.path(), &[])?;
        let bindings = library.document_arc::<SharedBankBindings>(ANIMATION_BINDINGS)?;
        let mut selected = library.snapshot();
        assert!(Arc::ptr_eq(
            &selected.document_arc(ANIMATION_BINDINGS)?,
            &bindings
        ));
        assert!(selected.contains_key(ANIMATION_BINDINGS));
        std::fs::write(
            root.path().join(ANIMATION_BINDINGS),
            br#"{"joint_maps":{"edited":{"root":null}},"banks":{}}"#,
        )?;
        let edited = crate::library::Library::open(root.path(), &[])?;
        let fresh = edited.document_arc::<SharedBankBindings>(ANIMATION_BINDINGS)?;
        assert!(!Arc::ptr_eq(&fresh, &bindings));
        assert!(fresh.joint_maps.contains_key("edited"));
        std::fs::write(root.path().join(ANIMATION_BINDINGS), b"invalid")?;
        assert!(crate::library::Library::open(root.path(), &[]).is_err());
        let copied: Arc<[u8]> = bytes.to_vec().into();
        assert!(Arc::ptr_eq(
            &common.decode(&idle, &copied, &mut crate::MotionSources::new())?,
            &common.motions[&idle].1
        ));
        let changed: Arc<[u8]> = crate::animation::Motion {
            duration_frames: 24.,
            ..clip
        }
        .encode(&skeleton)?
        .into();
        let decoded = common.decode(&idle, &changed, &mut crate::MotionSources::new())?;
        assert!(!Arc::ptr_eq(&decoded, &common.motions[&idle].1));
        assert_eq!(
            decoded
                .bind(&["root".into()], &BTreeMap::new())?
                .duration_frames,
            24.
        );
        assert!(Arc::ptr_eq(
            &decoded,
            &common.decode(&idle, &changed, &mut crate::MotionSources::new())?
        ));
        assert!(
            common
                .decode(
                    &idle,
                    &Arc::from(&b"invalid"[..]),
                    &mut crate::MotionSources::new()
                )
                .is_err()
        );
        let retired = Arc::downgrade(&decoded);
        drop(decoded);
        assert!(
            retired.upgrade().is_none(),
            "lookup retained a retired field's decoded clip"
        );
        common.prune();
        assert!(common.recent.lock().unwrap().is_empty());
        let mut part: ScenePart = serde_json::from_value(serde_json::json!({"mesh":"body.glb"}))?;
        Common::prepare_geometry(&mut part, bytes.clone(), Some(&common))?;
        let original = part.prepared_geometry.clone().unwrap();
        Common::prepare_geometry(&mut part, bytes.clone(), Some(&common))?;
        assert!(Arc::ptr_eq(
            &original,
            part.prepared_geometry.as_ref().unwrap()
        ));
        Common::prepare_geometry(&mut part, changed, Some(&common))?;
        assert!(!Arc::ptr_eq(
            &original,
            part.prepared_geometry.as_ref().unwrap()
        ));
        let retired = Arc::downgrade(part.prepared_geometry.as_ref().unwrap());
        drop(part);
        assert!(
            retired.upgrade().is_none(),
            "geometry lookup kept a retired scene alive"
        );
        common.prune();
        assert!(common.geometry.lock().unwrap().is_empty());
        Ok(())
    }

    #[test]
    #[ignore = "requires current named content at RESONANCE_TEST_ASSETS; CPU only"]
    fn installed_common_curves_match_fresh_fields_without_capturing_alternate_costumes()
    -> Result<()> {
        use crate::{diagnostics::Diagnostics, library::Library, prepared::Files};
        let root =
            std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?;
        let library = Library::open(std::path::Path::new(&root), &[])?;
        let mut snapshot = library.snapshot();
        let common = Common::capture(&mut snapshot, &Diagnostics::new(true), &|| false)?;
        assert_eq!(common.actors.len(), 9);
        let files = Files::from_snapshot(snapshot, || false, Diagnostics::new(true))?;
        assert!(
            !files
                .keys()
                .any(|path| path.contains("/nobleman/") || path.contains("/maid/"))
        );
        let mut recent = Vec::new();
        for id in [332, 340, 341] {
            let start = std::time::Instant::now();
            let mut published = false;
            let mut snapshot = library.snapshot_with(&files)?;
            let key = library
                .document::<crate::resources::NativeBindings<Definition>>("bindings/fields.jsonc")?
                .target(id)?
                .clone();
            let shared = Definition::read(&mut snapshot, &key)?.capture_scene(
                &mut snapshot,
                &key,
                || false,
                Some(&common),
                &mut |snapshot, field| {
                    assert!(!published);
                    published = true;
                    assert!(snapshot.contains_key(&field.toon_ramp));
                    for part in field
                        .parts
                        .iter()
                        .chain(field.actors.iter().flat_map(|actor| &actor.parts))
                    {
                        assert!(snapshot.contains_key(&part.mesh));
                        assert!(
                            part.prepared_motions.is_none(),
                            "geometry publication must precede binding"
                        );
                    }
                    Ok(())
                },
            )?;
            assert!(published);
            let shared_time = start.elapsed();
            let start = std::time::Instant::now();
            let (_, fresh) = capture_scene(&mut library.snapshot(), &key, || false)?;
            eprintln!(
                "field {id}: shared {:?}, fresh {:?}",
                shared_time,
                start.elapsed()
            );
            assert_eq!(
                serde_json::to_value(&shared)?,
                serde_json::to_value(&fresh)?
            );
            let mut reused = 0;
            for part in shared.actors.iter().flat_map(|actor| &actor.parts) {
                assert_eq!(
                    (0..part.clips.len())
                        .map(|index| {
                            let input = part.retained_motion(index).unwrap().0;
                            assert!(input._source.is_some());
                            Arc::as_ptr(input)
                        })
                        .collect::<BTreeSet<_>>()
                        .len(),
                    (0..part.clips.len())
                        .map(|index| &part.retained_motion(index).unwrap().0.reference)
                        .collect::<BTreeSet<_>>()
                        .len(),
                    "clip aliases must retain their shared source only once"
                );
                for (index, clip) in part.clips.iter().enumerate() {
                    let (input, _) = part.retained_motion(index).context("missing motion")?;
                    if let Some((_, named)) = common.motions.get(&input.reference) {
                        let expected = named.bind_shared(&part.bone_names, &clip.joints)?;
                        let actual = &part
                            .prepared_motion_snapshot()
                            .context("missing prepared curves")?[index];
                        assert!(Arc::ptr_eq(&expected, actual));
                        reused += 1;
                    }
                }
            }
            assert!(reused > 100, "common curves were not reused");
            recent.push(shared);
        }
        drop(recent);
        common.prune();
        assert!(common.recent.lock().unwrap().is_empty());
        // Only the fixed nine defaults keep geometry alive after scene retirement.
        assert!(
            common
                .geometry
                .lock()
                .unwrap()
                .values()
                .all(|geometry| geometry.strong_count() > 0)
        );
        let overlay = tempfile::tempdir()?;
        crate::library::init_mod(overlay.path())?;
        let mappings: ModelMappings = library
            .snapshot()
            .json(MODELS, crate::preparation::JSON_LIMIT)?;
        let ninth = mappings.target(9)?;
        let broken = library.catalogue::<Model>()?.get(ninth)?.parts[0]
            .mesh
            .clone();
        let handle = u32::try_from(library.catalogue::<Model>()?.resolve(ninth)?)?;
        let path = overlay.path().join(&broken);
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, b"invalid unused model")?;
        let changed =
            Library::open_paths(std::path::Path::new(&root), &[overlay.path().to_owned()])?;
        let diagnostics = Diagnostics::default();
        let warmed = Common::capture(&mut changed.snapshot(), &diagnostics, &|| false)?;
        assert_eq!(warmed.actors.len(), 8);
        assert!(warmed.actors.iter().all(|actor| actor.resource != handle));
        assert!(
            Common::capture(&mut changed.snapshot(), &Diagnostics::new(true), &|| false).is_err()
        );
        Ok(())
    }
}
