//! Transfer the prop's deformation, leaving equipment's own motion intact.
use super::props::Grip;
use super::*;
use crate::sparse_animation::affine::Pose;
use bevy::math::Affine3A;
use resonance_content::ScenePart;

/// Exact joints retain articulated props (notably Genis's ball). Other joints
/// follow the corresponding body/outline draw, including independent effects.
fn bone_map(
    source: &ScenePart,
    target: &ScenePart,
    parents: &[Option<usize>],
    additive: bool,
) -> Vec<u16> {
    let body = draw_bone(source, false);
    let outline = draw_bone(source, true);
    let mut mapped: Vec<Option<u16>> = target
        .bone_names
        .iter()
        .map(|name| {
            let outline_name = format!("{name}_outline");
            let out_name = format!("{name}_out");
            let names: &[&str] = if target.outline_color.is_some() {
                &[&outline_name, &out_name, name]
            } else {
                &[name]
            };
            names.iter().find_map(|name| {
                source
                    .bone_names
                    .iter()
                    .position(|n| n == name)
                    .map(|i| i as u16)
            })
        })
        .collect();
    for (material, nodes) in target.material_nodes.iter().enumerate() {
        let fallback =
            if target.outline_color.is_some() || (!additive && target.materials[material].blend) {
                outline
            } else {
                body
            };
        for &node in nodes {
            mapped[usize::from(node)].get_or_insert(fallback);
        }
    }
    (0..mapped.len())
        .map(|index| {
            std::iter::successors(Some(index), |&i| parents[i])
                .find_map(|i| mapped[i])
                .unwrap_or(body)
        })
        .collect()
}

fn draw_bone(source: &ScenePart, outline: bool) -> u16 {
    source
        .materials
        .iter()
        .position(|m| m.blend == outline)
        .and_then(|i| source.material_nodes.get(i))
        .and_then(|n| n.first())
        .copied()
        .unwrap_or_else(|| if outline { draw_bone(source, false) } else { 0 })
}

/// Skinned meshes can live beside the skeleton, outside indexed joints.
/// Resolve visibility against the prop once, independently of skinning.
fn material_bones(
    source: &ScenePart,
    target: &ScenePart,
    mapping: &[u16],
    additive: bool,
) -> Vec<Vec<u16>> {
    target
        .material_nodes
        .iter()
        .enumerate()
        .map(|(slot, nodes)| {
            if nodes.is_empty() {
                let outline =
                    target.outline_color.is_some() || (!additive && target.materials[slot].blend);
                vec![draw_bone(source, outline)]
            } else {
                nodes.iter().map(|&n| mapping[usize::from(n)]).collect()
            }
        })
        .collect()
}

struct Source {
    entity: Joint,
    inverse: Option<Affine3A>,
    delta: Affine3A,
}
struct Target {
    path: Vec<Joint>,
    parent: Option<usize>,
    group: Affine3A,
    source: u16,
    ball_weight: Option<f32>,
    pose: Affine3A,
}

/// The actor and its equipment are instantiated together. Their cooked
/// skeletons describe the ancestry, bind frames and wrapper transforms
/// before deferred entity creation has even run.
pub(super) struct Mapping {
    materials: Vec<Vec<u16>>,
    pub(super) string: Option<Vec<u16>>,
    sources: BTreeMap<u16, Source>,
    targets: Vec<Target>,
    default: u16,
    ball: Option<u16>,
    shard: Option<Joint>,
    pub(super) broken: bool,
}

impl Mapping {
    pub(super) fn bind(
        source: &Part,
        layer: &equipment::Layer,
        grip: Option<Grip>,
        rig: &crate::field_animation::Rig,
        live: &crate::model_asset::Instance,
    ) -> Result<Self> {
        let target = &layer.art.spec;
        let layout = &source
            .plan
            .as_ref()
            .context("missing prop choreography layout")?
            .layout;
        let source = &source.spec;
        let data = &live.data;
        let mut targets = Vec::new();
        for (&node, name) in data.bones.iter().zip(&target.bone_names) {
            let ancestors = std::iter::successors(Some(node), |&i| data.nodes[i].parent);
            let parent = data.nodes[node].parent.map(|i| &data.nodes[i]);
            let segment = name
                .strip_prefix("SP_himo")
                .and_then(|n| n.parse::<u8>().ok())
                .filter(|n| (1..=9).contains(n));
            targets.push(Target {
                path: ancestors.map(|i| live.node(i)).collect(),
                parent: parent.and_then(|n| n.bone),
                group: parent.map_or(Affine3A::IDENTITY, |n| Affine3A::from_mat4(n.suffix)),
                source: 0,
                ball_weight: segment.map(|n| f32::from(n) / 9.),
                pose: Affine3A::IDENTITY,
            });
        }
        // A staged rig animates the grip itself. Its bind translation is part
        // of the blocking, and its helper joints are not equipment joints.
        let (default, offset, shard) = match grip {
            Some(Grip::Held(index)) => (index, Some(Affine3A::IDENTITY), None),
            // Equipment extends along -Y. The upright prop extends along +Z
            // from the base joint, with the blade still pointing along +X.
            Some(Grip::Breakable { base, shard }) => (
                base,
                Some(Affine3A::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
                rig.bone_at(shard),
            ),
            None => (
                draw_bone(source, target.outline_color.is_some()),
                None,
                None,
            ),
        };
        let bones = if grip.is_some() {
            vec![default; targets.len()]
        } else {
            bone_map(
                source,
                target,
                &targets.iter().map(|p| p.parent).collect::<Vec<_>>(),
                layer.additive,
            )
        };
        let ball = source
            .bone_names
            .iter()
            .position(|n| n == "obj_gen000_tama")
            .map(|i| i as u16);
        for (target, &source) in targets.iter_mut().zip(&bones) {
            target.source = source;
        }
        let names = &target.bone_names;
        let string = (target.outline_color.is_none() && names.iter().any(|n| n == "SP_himo01"))
            .then(|| {
                target
                    .material_nodes
                    .iter()
                    .flatten()
                    .filter_map(|&node| {
                        let i = usize::from(node);
                        (names[i].starts_with("SP_himo") || names[i] == "obj_gen000_tama")
                            .then_some(bones[i])
                    })
                    .collect()
            });
        let mut sources = BTreeMap::new();
        for index in bones.iter().copied().chain([default]).chain(ball) {
            if sources.contains_key(&index) {
                continue;
            }
            let entity = rig
                .bone_at(index)
                .context("missing prop choreography joint")?;
            let inverse = if let Some(offset) = offset {
                Some(offset)
            } else {
                let node = &layout.nodes[layout.bones[usize::from(index)]];
                let authored = Affine3A::from_mat4(node.global);
                (authored.matrix3.determinant().abs() > 1e-8).then(|| authored.inverse())
            };
            sources.insert(
                index,
                Source {
                    entity,
                    inverse,
                    delta: Affine3A::IDENTITY,
                },
            );
        }
        Ok(Self {
            materials: material_bones(source, target, &bones, layer.additive),
            string,
            sources,
            targets,
            default,
            ball,
            shard,
            broken: false,
        })
    }
}

impl Mapping {
    pub(super) fn show(&self, actor: &resonance_events::Actor, batch: &mut Batch) {
        batch.set_visibility(|_, draw| {
            !self.materials[draw.slot.0]
                .iter()
                .any(|bone| actor.appearance.hidden_nodes.contains(bone))
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply<const VISIT: u8>(
        &mut self,
        entity: Entity,
        owner: Entity,
        layer: &equipment::Layer,
        model: &crate::model_asset::Instance,
        helper: &Helper,
        projected: &mut impl FnMut(Joint) -> crate::sparse_animation::affine::Placement,
        frame: &mut ActorFrame,
    ) -> Result<Affine3A> {
        if VISIT == DRAW
            && let Some(shard) = self.shard
        {
            // The two parallel joints shake together until impact.
            // Ignore sub-degree differences from quantized keys.
            let rotation = |entity| -> Result<_> {
                Ok(crate::sparse_animation::affine::rotation(
                    helper.local(entity)?.global().affine(),
                ))
            };
            let base = self.sources[&self.default].entity;
            self.broken = rotation(base)?.angle_between(rotation(shard)?) > 1f32.to_radians();
        }
        let owner_world = projected(owner.into())?.global().affine();
        let translation = Affine3A::from_translation(Vec3::from_array(layer.art.spec.translation));
        for source in self.sources.values_mut() {
            source.delta = match source.inverse {
                Some(inverse) => projected(source.entity)?.global().affine() * inverse,
                None => owner_world,
            };
        }
        let delta = |index| self.sources[&index].delta;
        for target in &mut self.targets {
            let local =
                target
                    .path
                    .iter()
                    .try_fold(Affine3A::IDENTITY, |pose, &bone| -> Result<_> {
                        Ok(frame.local(helper, bone)?.global().affine() * pose)
                    })?;
            let local = translation * local;
            target.pose = delta(target.source) * local;
            // The generic prop moves the ball separately from its handle.
            if let (Some(ball), Some(weight)) = (self.ball, target.ball_weight) {
                target.pose.translation = target
                    .pose
                    .translation
                    .lerp((delta(ball) * local).translation, weight);
            }
        }
        let world = delta(self.default) * translation;
        let mut scale = Vec3::new(
            world.matrix3.x_axis.length(),
            world.matrix3.y_axis.length(),
            world.matrix3.z_axis.length(),
        );
        if world.matrix3.determinant() < 0. {
            scale.x = -scale.x;
        }
        let Pose::Trs(root) = helper.local(entity)? else {
            anyhow::bail!("equipment root has no scale")
        };
        let mut base = Cell::new(root.with_scale(scale));
        base.world = Some(world.into());
        frame.rows.insert(entity.into(), base);
        for (target, (bone, _)) in self.targets.iter().zip(model.bones()) {
            let parent = target.parent.map_or(world, |p| self.targets[p].pose) * target.group;
            let row = frame
                .rows
                .get_mut(&bone)
                .context("missing equipment pose")?;
            if parent.matrix3.determinant().abs() > 1e-8 {
                row.pose = Pose::Affine(parent.inverse() * target.pose);
            } else {
                row.set_world(target.pose.into());
            }
        }
        Ok(world)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn maps_articulated_joints_and_independent_effects() {
        let mut source: ScenePart = serde_json::from_value(
            serde_json::json!({"mesh":"source", "materials":[{"draw_order":0}, {"draw_order":1,"blend":true}]}),
        )
        .unwrap();
        source.bone_names = vec![
            "body".into(),
            "ball".into(),
            "body_outline".into(),
            "ball_outline".into(),
        ];
        source.material_nodes = vec![vec![0, 1], vec![2, 3]];
        let mut target = source.clone();
        target.bone_names = vec!["body".into(), "string".into(), "ball".into()];
        target.material_nodes = vec![vec![0, 1, 2], vec![]];
        assert_eq!(
            bone_map(&source, &target, &[None, Some(0), Some(1)], false),
            [0, 0, 1]
        );
        target.outline_color = Some([0; 4]);
        assert_eq!(
            bone_map(&source, &target, &[None, Some(0), Some(1)], false),
            [2, 2, 3]
        );
        target.outline_color = None;
        target.bone_names = vec!["electric-arc".into()];
        target.material_nodes = vec![vec![], vec![0]];
        assert_eq!(bone_map(&source, &target, &[None], true), [0]);
        target.material_nodes = vec![vec![], vec![]];
        let materials = material_bones(&source, &target, &[], false);
        assert!(materials[0].contains(&0));
        assert!(!materials[1].contains(&0));
        assert!(materials[1].contains(&2));
    }
}
