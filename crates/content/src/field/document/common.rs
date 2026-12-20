//! Fixed default characters and weak lookups into the live fields' preparations.
use super::*;
use crate::MotionInput;
use std::sync::{Mutex, Weak};
use symphonia_constants::PartyCharacterId;

type Motions = BTreeMap<MotionRef, Weak<MotionInput>>;

#[derive(Default)]
pub struct Common {
    pub actors: Vec<ActorAssets>,
    pub defaults: Option<Arc<settings::Settings>>,
    motions: Motions,
    recent: Mutex<Motions>,
    geometry: Mutex<BTreeMap<String, Weak<crate::Geometry>>>,
}

/// Admitted default artwork shared by preparations in the same content namespace.
fn capture_defaults(snapshot: &mut Snapshot) -> Result<Arc<settings::Settings>> {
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
        snapshot.read(path, ASSET_LIMIT)?;
    }
    snapshot.check()?;
    Ok(settings)
}

impl Common {
    pub fn capture(snapshot: &mut Snapshot) -> Result<Self> {
        let defaults = snapshot.preload("shared field settings", capture_defaults)?;
        snapshot.document::<AnimationMappings>(actors::ANIMATIONS)?;
        let mappings = snapshot.document_arc::<ModelMappings>(MODELS)?;
        let mut common = Self {
            defaults,
            ..Default::default()
        };
        for id in PartyCharacterId::ALL {
            let captured =
                snapshot.preload(&format!("common field character {id}"), |snapshot| {
                    let key = mappings.target(id.into())?;
                    let mut actor = ActorAssets::prepare(key, None, snapshot, Some(&common))?;
                    prepare_clips(actor.parts.iter_mut(), snapshot, |_| true, Some(&common))?;
                    for path in actor.parts.iter().flat_map(|p| &p.textures) {
                        snapshot.read(path, ASSET_LIMIT)?;
                    }
                    Ok(actor)
                })?;
            if let Some(selected) = captured {
                common.actors.push(selected);
            }
        }
        // Default actors own their inputs. Keep their index separate so an
        // edited file cannot evict an original selection on a later capture.
        common.prune();
        common.motions = std::mem::take(common.recent.get_mut().unwrap());
        Ok(common)
    }

    pub(super) fn prepare_geometry(
        part: &mut ScenePart,
        bytes: Arc<[u8]>,
        common: Option<&Self>,
        scenery: Option<&serde_json::Value>,
    ) -> Result<()> {
        let mut cache = common.map(|c| c.geometry.lock().unwrap());
        if let Some(geometry) = cache
            .as_ref()
            .and_then(|index| index.get(&part.mesh))
            .and_then(Weak::upgrade)
            .filter(|geometry| geometry.matches(&bytes))
        {
            part.geometry = geometry;
            return Ok(());
        }
        part.geometry = Arc::new(match scenery {
            Some(json) => crate::Geometry::from_json(bytes, json)?,
            None => crate::Geometry::decode(bytes)?,
        });
        if let Some(index) = &mut cache {
            index.insert(part.mesh.clone(), Arc::downgrade(&part.geometry));
        }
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
            .retain(|_, motion| motion.strong_count() > 0);
    }
}

/// The worker already groups aliases and clips by GLB. Parse a bank only
/// on the first cold clip, without building another file or clip index.
pub(super) fn decoder<'a>(
    bytes: &'a Arc<[u8]>,
    common: Option<&'a Common>,
) -> impl FnMut(MotionRef) -> Result<(Arc<MotionInput>, Arc<NamedMotion>)> + 'a {
    let mut bank = None;
    move |reference| {
        if let Some(common) = common {
            let lookup = |index: &Motions| {
                index
                    .get(&reference)?
                    .upgrade()
                    .filter(|input| crate::same_bytes(&input.bytes, bytes))
            };
            if let Some(input) =
                lookup(&common.motions).or_else(|| lookup(&common.recent.lock().unwrap()))
            {
                let named = input
                    .source
                    .as_ref()
                    .expect("shared clip has no source")
                    .clone();
                return Ok((input, named));
            }
        }
        let bank = match &mut bank {
            Some(bank) => bank,
            slot => slot.insert(crate::animation::Bank::parse(bytes)?),
        };
        let named = bank.named(reference.clip.as_deref())?;
        let input = Arc::new(MotionInput {
            reference,
            bytes: bytes.clone(),
            source: common.map(|_| named.clone()),
        });
        if let Some(common) = common {
            common
                .recent
                .lock()
                .unwrap()
                .insert(input.reference.clone(), Arc::downgrade(&input));
        }
        Ok((input, named))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::tests::Fixture;
    use serde_json::json;

    #[test]
    fn default_settings_and_joint_maps_reuse_only_matching_inputs() -> Result<()> {
        let fixture = Fixture::new();
        let settings = settings::test_fixture();
        fixture.base(settings::PATH, &settings);
        fixture.base(JOINT_MAPPINGS, json!({"native-root":"root"}));
        fixture.write("base/effects/default.ktx2", b"captured image bytes");
        let library = fixture.open(&[])?;
        let mut snapshot = library.snapshot();
        // Reuse is defined over admitted inputs, including metadata normalization.
        let bytes = snapshot.read(settings::PATH, crate::preparation::JSON_LIMIT)?;
        let defaults = capture_defaults(&mut snapshot)?;
        let cancelled = library.prepare(Default::default(), &|| true).concurrent();
        assert!(capture_defaults(&mut cancelled.view()).is_err());
        let settings_arc = snapshot.document_arc::<settings::Settings>(settings::PATH)?;
        let joints_arc = snapshot.document_arc::<BTreeMap<String, String>>(JOINT_MAPPINGS)?;
        crate::observe!("snapshot field defaults";
            Arc::ptr_eq(&settings_arc, &defaults);
            Arc::ptr_eq(&joints_arc, &library.document_arc(JOINT_MAPPINGS)?);
        );
        let files = crate::prepared::Files::from_snapshot(snapshot)?;
        crate::observe!("published field defaults";
            Arc::ptr_eq(&files.document_arc(settings::PATH)?, &defaults);
            Arc::ptr_eq(&files.document_arc(JOINT_MAPPINGS)?, &joints_arc);
        );

        let mut changed = settings.clone();
        changed.contact_shadow.alpha = 64;
        fixture.base(settings::PATH, changed);
        let changed_library = fixture.open(&[])?;
        let changed = changed_library.document_arc::<settings::Settings>(settings::PATH)?;
        assert!(!Arc::ptr_eq(&changed, &defaults));
        assert_eq!(changed.contact_shadow.alpha, 64);
        assert_eq!(defaults.contact_shadow.alpha, 128);
        let mut invalid = settings.clone();
        invalid.effects.palette.clear();
        fixture.base(settings::PATH, invalid);
        fixture.rejects(&[], &[]);
        defaults.validate()?;
        let restore_settings = || fixture.write(&format!("base/{}", settings::PATH), &bytes);
        restore_settings();
        fixture.base(JOINT_MAPPINGS, json!({"native-root":"other"}));
        let changed_library = fixture.open(&[])?;
        let changed = changed_library.document_arc::<BTreeMap<String, String>>(JOINT_MAPPINGS)?;
        crate::observe!(!Arc::ptr_eq(&changed, &joints_arc), changed["native-root"] => "other");
        for path in [settings::PATH, JOINT_MAPPINGS] {
            fixture.write(&format!("base/{path}"), b"invalid");
            fixture.rejects(&[], &[]);
            restore_settings();
        }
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
        let mut common = Common::default();
        let (original, source) = decoder(&bytes, Some(&common))(idle.clone())?;
        common.motions = std::mem::take(common.recent.get_mut().unwrap());
        let fixture = Fixture::new();
        let publish = |maps| fixture.base(ANIMATIONS, json!({"joint_maps":maps,"banks":{}}));
        publish(json!({}));
        let library = fixture.open(&[])?;
        let bindings = library.document_arc::<AnimationMappings>(ANIMATIONS)?;
        let mut selected = library.snapshot();
        crate::observe!("selected animation bindings";
            Arc::ptr_eq(&selected.document_arc(ANIMATIONS)?, &bindings);
            selected.contains_key(ANIMATIONS);
        );
        publish(json!({"edited":{"root":null}}));
        let edited = fixture.open(&[])?;
        let fresh = edited.document_arc::<AnimationMappings>(ANIMATIONS)?;
        assert!(!Arc::ptr_eq(&fresh, &bindings));
        assert!(fresh.joint_maps.contains_key("edited"));
        fixture.write(&format!("base/{ANIMATIONS}"), b"invalid");
        fixture.rejects(&[], &[]);
        let decode = |bytes: &Arc<[u8]>| decoder(bytes, Some(&common))(idle.clone());
        let copied: Arc<[u8]> = bytes.to_vec().into();
        let (shared, named) = decode(&copied)?;
        assert!(Arc::ptr_eq(&shared, &original));
        assert!(Arc::ptr_eq(&named, &source));
        let changed: Arc<[u8]> = crate::animation::Motion {
            duration_frames: 24.,
            ..clip
        }
        .encode(&skeleton)?
        .into();
        let (input, decoded) = decode(&changed)?;
        crate::observe!("recapture after editing a shared field clip";
            !Arc::ptr_eq(&decoded,&source);
            decoded.bind(&["root".into()], &BTreeMap::new())?.duration_frames => 24.;
            Arc::ptr_eq(&decoded,&decode(&changed)?.1);
            decode(&Arc::from(&b"invalid"[..])).is_err();
        );
        let retired = Arc::downgrade(&decoded);
        drop((input, decoded));
        assert!(
            retired.upgrade().is_none(),
            "lookup retained a retired field's decoded clip"
        );
        common.prune();
        assert!(common.recent.lock().unwrap().is_empty());
        let mut part: ScenePart = serde_json::from_value(json!({"mesh":"body.glb"}))?;
        let mut prepare = |bytes| -> Result<_> {
            Common::prepare_geometry(&mut part, bytes, Some(&common), None)?;
            Ok(part.geometry.clone())
        };
        let original = prepare(bytes.clone())?;
        assert!(Arc::ptr_eq(&original, &prepare(bytes)?));
        let changed = prepare(changed)?;
        assert!(!Arc::ptr_eq(&original, &changed));
        let retired = Arc::downgrade(&changed);
        drop(changed);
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
        let root = crate::library::tests::installed_root()?;
        let library = Library::open(&root, &[])?;
        let mut snapshot = library.prepare(Diagnostics::new(true), &|| false);
        let common = Common::capture(&mut snapshot)?;
        assert_eq!(common.actors.len(), 9);
        let files = Files::from_snapshot(snapshot)?;
        assert!(
            !files
                .keys()
                .any(|path| path.contains("/nobleman/") || path.contains("/maid/"))
        );
        let mut recent = Vec::new();
        for id in [332, 340, 341] {
            let start = std::time::Instant::now();
            let mut published = false;
            let mut snapshot = library.snapshot().with_common(&files)?;
            let key = library.native_key::<Definition>(id)?;
            let shared = Definition::read(&mut snapshot, &key)?.capture_scene(
                &mut snapshot,
                &key,
                Some(&common),
                &mut |snapshot, field| {
                    assert!(!published);
                    published = true;
                    assert!(snapshot.contains_key(&field.toon_ramp));
                    for part in field.all_parts() {
                        crate::observe!("prepared field part";
                            snapshot.contains_key(&part.mesh);
                            part.clips.iter().all(|clip| clip.prepared.is_none()), "geometry publication must precede binding";
                        );
                    }
                    Ok(())
                },
            )?;
            assert!(published);
            let shared_time = start.elapsed();
            let start = std::time::Instant::now();
            let (_, fresh) = capture_scene(&mut library.snapshot(), &key)?;
            eprintln!(
                "field {id}: shared {:?}, fresh {:?}",
                shared_time,
                start.elapsed()
            );
            crate::check::same_value(&shared, &fresh)?;
            let mut reused = 0;
            for part in shared.actors.iter().flat_map(|actor| &actor.parts) {
                let inputs = || {
                    part.clips
                        .iter()
                        .map(|clip| clip.prepared.as_ref().unwrap().input.as_ref().unwrap())
                };
                assert!(inputs().all(|input| input.source.is_some()));
                let pointers: BTreeSet<_> = inputs().map(Arc::as_ptr).collect();
                let references: BTreeSet<_> = inputs().map(|input| &input.reference).collect();
                assert_eq!(
                    pointers.len(),
                    references.len(),
                    "clip aliases must retain their shared source only once"
                );
                for (index, clip) in part.clips.iter().enumerate() {
                    let input = clip
                        .prepared
                        .as_ref()
                        .and_then(|curve| curve.input.as_ref())
                        .context("missing motion")?;
                    if let Some(default) =
                        common.motions.get(&input.reference).and_then(Weak::upgrade)
                    {
                        let expected = default
                            .source
                            .as_ref()
                            .unwrap()
                            .bind_shared(&part.geometry, &clip.joints)?;
                        let actual = part.motion(index).context("missing prepared curves")?;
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
        let fixture = Fixture::new();
        let overlay = fixture.packages(["overlay"])?;
        let mappings: ModelMappings = library
            .snapshot()
            .json(MODELS, crate::preparation::JSON_LIMIT)?;
        let ninth = mappings.target(9)?;
        let broken = library.entry(ninth)?.parts[0].mesh.clone();
        let handle = u32::try_from(library.catalogue::<Model>()?.resolve(ninth)?)?;
        fixture.write(&format!("overlay/{broken}"), b"invalid unused model");
        let changed = Library::open_paths(&root, &overlay)?;
        let warmed = Common::capture(&mut changed.snapshot())?;
        crate::observe!("partial warmup after a missing costume";
            warmed.actors.len() => 8;
            warmed.actors.iter().all(|actor| actor.resource != handle);
            Common::capture(&mut changed.prepare(Diagnostics::new(true), &|| false)).is_err();
        );
        Ok(())
    }
}
