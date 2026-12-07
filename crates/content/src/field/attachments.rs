//! Gameplay attachments evaluate the same glTF animation as rendering.
//! GLB materials and vertex payloads are not gameplay; indexed bones and the
//! rigid bounds used by block interaction are.
use crate::{
    ScenePart,
    animation::{FRAME_HZ, Motion, Skeleton},
};
use anyhow::{Context, Result, ensure};
use std::{collections::BTreeMap, sync::Arc};

/// A model owns its rig. Local motions use a slot on this model, and a
/// shared bank slot can have different curves on each receiving skeleton.
#[derive(Debug, Clone)]
pub struct Inputs {
    pub skeleton: Arc<Skeleton>,
    pub mesh_bounds: Option<[[f32; 3]; 2]>,
    pub clips: BTreeMap<(Option<u32>, u16), Arc<Motion>>,
}

impl Inputs {
    pub fn new(skeleton: Arc<Skeleton>) -> Result<Self> {
        skeleton.validate()?;
        Ok(Self {
            skeleton,
            mesh_bounds: None,
            clips: BTreeMap::new(),
        })
    }

    pub fn bind(&mut self, bank: Option<u32>, slot: u16, motion: Arc<Motion>) -> Result<()> {
        motion.validate(&self.skeleton)?;
        self.clips.insert((bank, slot), motion);
        Ok(())
    }

    pub fn frame(motion: &Motion, tick: f32) -> f32 {
        (tick * FRAME_HZ / crate::ANIMATION_HZ).min(motion.duration_frames)
    }
}

/// Parsed geometry belongs to its captured bytes and to the scenes using it.
#[derive(Debug)]
pub struct Geometry {
    bytes: Arc<[u8]>,
    pub(crate) bone_names: Vec<String>,
    pub(crate) material_nodes: Vec<Vec<u16>>,
    // Only the rig and bounds are shared. Each part binds its own clips.
    rig: std::sync::OnceLock<Inputs>,
}

impl Geometry {
    pub(crate) fn decode(bytes: Arc<[u8]>) -> Result<Self> {
        let (bone_names, material_nodes) = crate::animation::scene_nodes_from_glb(&bytes)?;
        Ok(Self {
            bytes,
            bone_names,
            material_nodes,
            rig: Default::default(),
        })
    }

    pub(crate) fn matches(&self, bytes: &Arc<[u8]>) -> bool {
        crate::same_bytes(&self.bytes, bytes)
    }

    fn rig(&self) -> Result<Inputs> {
        if self.rig.get().is_none() {
            let _ = self.rig.set(Inputs::decode(&self.bytes)?);
        }
        Ok(self.rig.get().unwrap().clone())
    }
}

impl Inputs {
    fn decode(bytes: &[u8]) -> Result<Self> {
        let (skeleton, mesh_bounds) = Skeleton::from_glb_with_bounds(bytes)?;
        Ok(Self {
            skeleton: Arc::new(skeleton),
            mesh_bounds,
            clips: BTreeMap::new(),
        })
    }
}

pub fn read(
    part: &ScenePart,
    motions: &mut crate::MotionSources,
    mut read: impl crate::media::Reader,
) -> Result<Option<Inputs>> {
    if part.bone_names.is_empty() {
        return Ok(None);
    }
    let bytes = read.read(&part.mesh)?;
    let mut inputs = match &part.prepared_geometry {
        Some(geometry) if geometry.matches(&bytes) => geometry.rig(),
        _ => Inputs::decode(&bytes),
    }
    .with_context(|| format!("field attachment geometry {}", part.mesh))?;
    if !part.matches_skeleton(&inputs.skeleton) {
        return Err(anyhow::anyhow!("attachment skeleton differs from scene"))
            .context(part.mesh.clone());
    }
    for (index, clip) in part.clips.iter().enumerate() {
        let input = clip.capture(&mut read)?;
        let motion = match part.prepared_motion(index, &input) {
            Some(motion) => motion,
            None => {
                clip.bind_captured(input, &part.bone_names, motions)
                    .with_context(|| format!("field attachment motion {}", clip.motion))?
                    .1
            }
        };
        let key = (clip.animation_resource, clip.resource_slot);
        ensure!(
            inputs.clips.insert(key, motion).is_none(),
            "duplicate field attachment motion slot in {}",
            part.mesh
        );
    }
    Ok(Some(inputs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn load(
        part: &ScenePart,
        mesh: &Arc<[u8]>,
        bytes: &Arc<[u8]>,
        decoded: &mut crate::MotionSources,
    ) -> Result<Inputs> {
        read(
            part,
            decoded,
            crate::media::plain(|path| match path {
                "body.glb" => Ok(mesh.clone()),
                "walk.glb" => Ok(bytes.clone()),
                _ => anyhow::bail!("unexpected presentation payload {path}"),
            }),
        )?
        .context("missing attachment rig")
    }
    fn still(skeleton: &Skeleton, duration_frames: f32) -> Result<Arc<[u8]>> {
        Ok(Motion {
            duration_frames,
            tracks: vec![],
        }
        .encode(skeleton)?
        .into())
    }

    fn inputs(geometry: &Value, duration: f32) -> Result<Inputs> {
        let mut part: ScenePart = serde_json::from_value(json!({
            "resource":0, "mesh":"body.glb", "textures":["unneeded.png"],
            "materials":[], "translation":[0.,0.,0.], "autoplay":false,
            "texture_animations":[],
            "clips":[{"motion":"walk.glb", "resource_slot":3}]
        }))?;
        let mesh: Arc<[u8]> = resonance_formats::gltf::pack_glb(geometry, &[])?.into();
        part.prepare_bones(&mesh)?;
        let motion = still(&Skeleton::from_glb(&mesh)?, duration)?;
        load(&part, &mesh, &motion, &mut BTreeMap::new())
    }

    #[test]
    fn gameplay_attachment_inputs_follow_rigs_bounds_and_clips_without_material_payloads()
    -> Result<()> {
        let mut model = json!({
            "asset":{"version":"2.0"},
            "nodes":[{"name":"root", "extras":{"resonance_bone":0}, "children":[1],
                "translation":[0.,0.,0.], "rotation":[0.,0.,0.,1.], "scale":[1.,1.,1.]},
                {"mesh":0}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],
            "accessors":[{"min":[-1.,-2.,-3.],"max":[1.,2.,3.]}]
        });
        let original = inputs(&model, 12.)?;
        assert_eq!(original.mesh_bounds, Some([[-1., -2., -3.], [1., 2., 3.]]));
        assert_eq!(original.clips[&(None, 3)].duration_frames, 12.);
        model["meshes"][0]["primitives"][0]["material"] = 7.into();
        model["materials"] = json!([{"name":"Repainted"}]);
        let painted = inputs(&model, 12.)?;
        crate::observe!("painted mesh skeleton and bounds";
            serde_json::to_value(&*painted.skeleton)? => serde_json::to_value(&*original.skeleton)?;
            painted.mesh_bounds => original.mesh_bounds;
        );
        model["nodes"][0]["translation"] = json!([5., 0., 0.]);
        let moved = inputs(&model, 24.)?;
        assert_eq!(moved.mesh_bounds, Some([[4., -2., -3.], [6., 2., 3.]]));
        assert_eq!(moved.skeleton.bones[0].bind.translation, [5., 0., 0.]);
        assert_eq!(moved.clips[&(None, 3)].duration_frames, 24.);
        model["nodes"][0]["children"] = json!([99]);
        assert!(inputs(&model, 12.).is_err());
        Ok(())
    }
    #[test]
    fn prepared_curves_are_shared_but_changed_bytes_and_bindings_are_fresh() -> Result<()> {
        let mesh = crate::check::mesh(&["root"])?;
        let mut part: ScenePart = serde_json::from_value(json!({
            "mesh":"body.glb", "clips":[{"motion":"walk.glb","resource_slot":3}]
        }))?;
        part.prepare_geometry(Arc::new(Geometry::decode(mesh.clone())?));
        let skeleton = Skeleton::from_glb(&mesh)?;
        let motion = Arc::new(Motion {
            duration_frames: 12.,
            tracks: vec![],
        });
        let bytes: Arc<[u8]> = motion.encode(&skeleton)?.into();
        part.clips[0].duration_seconds = 12. / crate::animation::FRAME_HZ;
        let input = part.clips[0].capture(crate::media::plain(|_| Ok(bytes.clone())))?;
        part.retain_motions(vec![Some((input.clone(), motion.clone()))]);
        let mut decoded = BTreeMap::new();
        let load = |part: &ScenePart, bytes: &Arc<[u8]>, sources: &mut crate::MotionSources| {
            load(part, &mesh, bytes, sources)
        };
        let shared = load(&part, &bytes, &mut decoded)?;
        let again = load(&part, &bytes, &mut decoded)?;
        assert!(Arc::ptr_eq(&shared.skeleton, &again.skeleton));
        assert!(
            read(
                &part,
                &mut decoded,
                crate::media::plain(|_| Ok(Arc::from(&b"invalid geometry"[..])))
            )
            .is_err()
        );
        assert!(decoded.is_empty(), "decoded already prepared curves");
        crate::observe!("retained attachment motion";
            Arc::ptr_eq(&shared.clips[&(None, 3)], &motion);
            Arc::ptr_eq(&part.prepared_motion_snapshot().unwrap()[0], &motion);
        );
        let round_trip: ScenePart = serde_json::from_value(serde_json::to_value(&part)?)?;
        assert!(
            round_trip.prepared_motions.is_none(),
            "persisted a prepared snapshot"
        );
        let fresh = load(&part, &still(&skeleton, 24.)?, &mut decoded)?;
        assert_eq!(fresh.clips[&(None, 3)].duration_frames, 24.);
        let again = load(&part, &still(&skeleton, 36.)?, &mut decoded)?;
        assert_eq!(again.clips[&(None, 3)].duration_frames, 36.);
        assert!(!Arc::ptr_eq(&fresh.clips[&(None, 3)], &motion));
        let corrupt: Arc<[u8]> = Arc::from(b"invalid current animation".as_slice());
        assert!(load(&part, &corrupt, &mut decoded).is_err());
        Arc::make_mut(&mut part.clips[0].joints).insert("root".into(), None);
        assert!(part.prepared_motion_snapshot().is_none());
        let fresh = load(&part, &bytes, &mut BTreeMap::new())?;
        assert!(!Arc::ptr_eq(&fresh.clips[&(None, 3)], &motion));
        assert!(fresh.clips[&(None, 3)].tracks.is_empty());
        part.bone_names[0] = "other".into();
        assert!(part.prepared_motion(0, &input).is_none());
        Ok(())
    }
}
