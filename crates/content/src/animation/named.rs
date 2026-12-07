//! A GLB's curves are loaded once. Each model selects joints independently;
//! neither model node order nor a second instance can change the shared asset.
use super::codec::{Boundary, Nodes};
use super::*;
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex, Weak},
};

type Binding = (Vec<String>, crate::JointMap);

#[derive(Debug)]
pub struct NamedMotion {
    nodes: Nodes,
    boundary: Boundary,
    pub joints: Vec<String>,
    bound: Mutex<VecDeque<(Binding, Weak<Motion>)>>,
}

impl NamedMotion {
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        Bank::parse(bytes)?.named(None)
    }

    pub(super) fn from_nodes(glb: &gltf::Gltf, decoded: Nodes) -> Result<Self> {
        // A clip has the same joint boundary and ordering as its parsed bank.
        let joints = decoded
            .rig
            .default_selection
            .iter()
            .map(|&index| {
                glb.as_json().nodes[index]
                    .name
                    .clone()
                    .context("animation has an unnamed joint")
            })
            .collect::<Result<Vec<_>>>()?;
        requirements!("too many animation joints" => joints.len() <= usize::from(u16::MAX));
        // Skins declare the joint boundaries. Scene-only exports fold
        // editor-added parents down to the joints selected by each model.
        let boundary = if glb.skins().next().is_some() {
            Boundary::Skin
        } else {
            Boundary::Selected
        };
        Ok(Self {
            nodes: decoded,
            boundary,
            joints,
            bound: Default::default(),
        })
    }

    /// The captured clip owns this lookup. Expired targets are removed on use;
    /// only scene/asset owners retain curves, so visiting fields adds no history.
    pub fn bind_shared(
        &self,
        bones: &[String],
        selection: &crate::JointMap,
    ) -> Result<Arc<Motion>> {
        let mut bound = self.bound.lock().unwrap();
        bound.retain(|(_, motion)| motion.strong_count() > 0);
        if let Some(index) = bound
            .iter()
            .position(|((names, joints), _)| names == bones && joints == selection)
        {
            let entry = bound.remove(index).unwrap();
            if let Some(motion) = entry.1.upgrade() {
                bound.push_back(entry);
                return Ok(motion);
            }
        }
        let motion = Arc::new(self.bind(bones, selection)?);
        if bound.len() == 128 {
            bound.pop_front();
        }
        bound.push_back(((bones.to_vec(), selection.clone()), Arc::downgrade(&motion)));
        Ok(motion)
    }

    /// Bind named channels and validate the result against the target joints.
    pub fn bind(
        &self,
        bones: &[String],
        selection: &BTreeMap<String, Option<String>>,
    ) -> Result<Motion> {
        requirements!("too many model joints" => bones.len() <= usize::from(u16::MAX));
        let model: std::collections::BTreeSet<_> = bones.iter().collect();
        ensure!(model.len() == bones.len(), "duplicate model joint name");
        let indices: BTreeMap<_, _> = self
            .joints
            .iter()
            .zip(&self.nodes.rig.default_selection)
            .collect();
        requirements!("duplicate animation joint name" => indices.len() == self.joints.len());
        for (target, source) in selection {
            ensure!(
                model.contains(target),
                "animation targets missing model joint {target}"
            );
            if let Some(source) = source {
                ensure!(
                    indices.contains_key(source),
                    "animation lacks joint {source}"
                );
            }
        }
        // A missing model channel or an explicit null leaves a joint at
        // rest. Aliases select the same immutable nodes at multiple targets.
        let selected = bones.iter().map(|name| {
            let source = match selection.get(name) {
                Some(override_name) => override_name.as_ref()?,
                None => name,
            };
            indices.get(source).map(|&&node| node)
        });
        self.nodes.project(selected, self.boundary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        animation::fixture::{clip, rotation},
        check::edit_glb,
    };
    fn fixture() -> (Skeleton, Motion) {
        let turn = rotation(glam::Quat::from_rotation_y(0.5));
        let node = NodeTrack {
            rotation: Some(turn),
            ..Default::default()
        };
        (Skeleton::single("hips"), clip(30., [node]))
    }
    crate::scenarios! {
        setup { let (skeleton, motion) = fixture(); }

        shared_curves_bind_to_each_joint_order_and_keep_model_rest_poses {
            let shared = NamedMotion::decode(&motion.encode(&skeleton)?)?;
            let mut large = Skeleton::roots(["hand", "waist"]);
            large.bones[1].bind.translation = [0., 7., 0.];
            let overrides = [("waist".into(), Some("hips".into()))].into();
            let small_rig = |motion: &NamedMotion| motion.bind(&["hips".into()], &BTreeMap::new());
            let large_rig =
                |motion: &NamedMotion| motion.bind(&["hand".into(), "waist".into()], &overrides);
            let a = small_rig(&shared)?;
            let b = large_rig(&shared)?;
            assert_eq!((a.tracks[0].bone, b.tracks[0].bone), (0, 1));
            for frame in [0., 7.5, 30.] {
                crate::observe!(format_args!("shared pose at frame {frame}");
                    skeleton.sample(&a, frame)?.local[0].rotation => large.sample(&b, frame)?.local[1].rotation;
                    large.sample(&b, frame)?.local[1].translation => [0., 7., 0.];
                );
            }
            // One edit reaches both targets, without mutating either prepared clip.
            let mut edited = motion;
            let node = Arc::make_mut(&mut edited.tracks[0].nodes[0]);
            node.rotation.as_mut().unwrap().values[1] = glam::Quat::from_rotation_y(1.).to_array();
            let edited = NamedMotion::decode(&edited.encode(&skeleton)?)?;
            assert_ne!(a.tracks, small_rig(&edited)?.tracks);
            assert_ne!(b.tracks, large_rig(&edited)?.tracks);
        }

        sparse_names_explicit_exclusions_aliases_and_invalid_overrides_are_distinct {
            let shared = NamedMotion::decode(&motion.encode(&skeleton)?)?;
            let bones = vec!["hips".into(), "accessory".into()];
            let tracks = |name: &str, source: Option<&str>| {
                let joints = [(name.into(), source.map(String::from))].into();
                shared.bind(&bones, &joints).map(|bound| bound.tracks.len())
            };
        } => [
            shared.bind(&bones, &BTreeMap::new())?.tracks.len() => 1,
            tracks("hips", None)? => 0,
            tracks("accessory", Some("hips"))? => 2,
            tracks("hips", Some("missing")).is_err(),
            tracks("missing", Some("hips")).is_err(),
        ];

        scene_export_group_transforms_are_kept_when_no_skin_declares_joint_boundaries {
            let bytes = motion.encode_nodes(&skeleton)?;
            let bytes = edit_glb(&bytes, |doc| {
                use serde_json::json;
                let group = json!({"name":"editor-group","translation":[3,4,5],"children":[0]});
                doc["nodes"].as_array_mut().unwrap().push(group);
                doc["scenes"][0]["nodes"] = json!([1]);
            })?;
            let named = NamedMotion::decode(&bytes)?;
            let bound = named.bind(&["hips".into()], &BTreeMap::new())?;
            let expected = Motion::decode_for_bones(&bytes, &["hips".into()])?;
            crate::observe!("bound motion against the reference pose";
                bound => expected;
                bound.tracks[0].sample_matrix(15., Transform::default())?[3] => [3., 4., 5., 1.];
            );
            let alias = named.bind(
                &["ankle".into()],
                &[("ankle".into(), Some("hips".into()))].into(),
            )?;
            crate::observe!("aliased motion channel sharing";
                bound => alias;
                Arc::ptr_eq(&bound.tracks[0].nodes[0], &alias.tracks[0].nodes[0]);
            );
        }
    }
}

#[cfg(test)]
mod shared_nodes_tests {
    use super::*;
    use crate::animation::fixture::{clip, keys};
    crate::scenarios! {
        setup { let skeleton = Skeleton::single("root"); }

        overflowing_duration_is_rejected_before_binding {
            let scale = keys(Interpolation::Step, [f32::MAX], [[1.; 3]]);
            let source = clip(
                1.,
                [NodeTrack {
                    scale: Some(scale),
                    ..Default::default()
                }],
            );
            let bytes = source.encode(&skeleton)?;
        } => [
            NamedMotion::decode(&bytes).is_err(),
            Motion::decode(&bytes).is_err(),
        ];

        distinct_rigs_share_validated_curves_and_node_edits_are_independent {
            let movement = keys(Interpolation::Linear, [0., 1.], [[0.; 3], [1.; 3]]);
            let source = clip(
                FRAME_HZ,
                [NodeTrack {
                    translation: Some(movement),
                    ..Default::default()
                }],
            );
            let named = NamedMotion::decode(&source.encode(&skeleton)?)?;
            let first = named.bind(&["root".into()], &BTreeMap::new())?;
            let mut second = named.bind(&["other".into(), "root".into()], &BTreeMap::new())?;
            assert_eq!(first.tracks[0].bone, 0);
            assert_eq!(second.tracks[0].bone, 1);
            let a = &first.tracks[0].nodes[0];
            let b = &mut second.tracks[0].nodes[0];
            assert!(Arc::ptr_eq(a, b));
            Arc::make_mut(b).translation.as_mut().unwrap().values[1] = [2.; 3];
            assert_eq!(a.translation.as_ref().unwrap().values[1], [1.; 3]);
            assert_eq!(named.bind(&["root".into()], &BTreeMap::new())?, first);
            first.validate_bones(1)?;
            second.validate_bones(2)?;
            let round_trip: Motion = serde_json::from_value(serde_json::to_value(&first)?)?;
        } => [round_trip => first];
    }
}
