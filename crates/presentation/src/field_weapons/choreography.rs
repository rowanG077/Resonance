//! Transfer the prop's deformation, leaving equipment's own motion intact.
use super::props::Grip;
use super::*;
use crate::{
    secondary_motion::Deformation,
    sparse_animation::affine::{Helper, Pose},
};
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
    entity: Entity,
    inverse: Option<Affine3A>,
    delta: Affine3A,
}
struct Target {
    path: Vec<Entity>,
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
    shard: Option<Entity>,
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
                path: ancestors.map(|i| live.nodes[i]).collect(),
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

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(crate) fn apply<const VISIT: u8>(
    state: State,
    cache: Res<EquipmentCache>,
    actors: Query<&ActorPart>,
    attachments: crate::field_pose::AttachedActors,
    mut roots: Query<(Entity, &mut Instance)>,
    mut visibility: Query<&mut Visibility, Without<Instance>>,
    mut surfaces: ResMut<Assets<TitleSurface>>,
    mut transforms: ParamSet<(Helper, (Query<&mut Transform>, ResMut<Locals>))>,
    mut failures: Failures,
) {
    let mut poses = Vec::new();
    let mut root_scales = Vec::new();
    {
        let helper = transforms.p0();
        let attached_roots = if VISIT != DRAW {
            attachments.roots(&state.events.world, &helper, |_, _, _| {})
        } else {
            BTreeMap::new()
        };
        for (entity, mut root) in &mut roots {
            let root = &mut *root;
            if !root.sampled {
                continue;
            }
            let binding = &root.playback.binding;
            let Ok(owner) = actors.get(root.owner) else {
                continue;
            };
            if !owner.prepared {
                continue;
            }
            let model = &cache.equipment[&root.item];
            if VISIT != DRAW && !model.has_dynamics(root.layer) {
                continue;
            }
            let layer = &model.layers[root.layer];
            let Some(map) = root.choreography.as_mut() else {
                continue;
            };
            let result = (|| -> Result<()> {
                if VISIT == DRAW
                    && let Some(shard) = map.shard
                {
                    // The two parallel joints shake together until impact.
                    // Ignore sub-degree differences from quantized keys.
                    let rotation = |entity| -> Result<_> {
                        Ok(crate::sparse_animation::affine::rotation(
                            helper.local(entity)?.global().affine(),
                        ))
                    };
                    let base = map.sources[&map.default].entity;
                    map.broken =
                        rotation(base)?.angle_between(rotation(shard)?) > 1f32.to_radians();
                }
                let owner_world = helper
                    .global_with(root.owner, &attached_roots, None)?
                    .affine();
                let translation =
                    Affine3A::from_translation(Vec3::from_array(layer.art.spec.translation));
                for source in map.sources.values_mut() {
                    source.delta = match source.inverse {
                        Some(inverse) => {
                            helper
                                .global_with(source.entity, &attached_roots, None)?
                                .affine()
                                * inverse
                        }
                        None => owner_world,
                    };
                }
                let delta = |index| map.sources[&index].delta;
                for target in &mut map.targets {
                    let local = target.path.iter().try_fold(
                        Affine3A::IDENTITY,
                        |pose, &bone| -> Result<_> {
                            Ok(helper.local(bone)?.global().affine() * pose)
                        },
                    )?;
                    let local = translation * local;
                    target.pose = delta(target.source) * local;
                    // The generic prop moves the ball separately from its handle.
                    if let (Some(ball), Some(weight)) = (map.ball, target.ball_weight) {
                        target.pose.translation = target
                            .pose
                            .translation
                            .lerp((delta(ball) * local).translation, weight);
                    }
                }
                let world = delta(map.default) * translation;
                if VISIT == DRAW {
                    root.winding.apply(
                        &mut surfaces,
                        &root.materials,
                        &layer.art.spec,
                        world,
                        false,
                    );
                }
                let mut scale = Vec3::new(
                    world.matrix3.x_axis.length(),
                    world.matrix3.y_axis.length(),
                    world.matrix3.z_axis.length(),
                );
                if world.matrix3.determinant() < 0. {
                    scale.x = -scale.x;
                }
                root_scales.push((entity, scale));
                poses.push((entity, Deformation::World(world.into())));
                for (target, &(bone, _)) in map.targets.iter().zip(&binding.0) {
                    let parent =
                        target.parent.map_or(world, |p| map.targets[p].pose) * target.group;
                    let world = target.pose;
                    poses.push((
                        bone,
                        if parent.matrix3.determinant().abs() > 1e-8 {
                            Deformation::Local(Pose::Affine(parent.inverse() * world))
                        } else {
                            Deformation::World(world.into())
                        },
                    ));
                }
                Ok(())
            })();
            if let Err(error) = result {
                failures.skip("field weapon choreography", error);
                continue;
            }
            root.prepared = true;
            if VISIT == DRAW
                && let Some(actor) = state.events.world.field_model_actor(root.actor)
            {
                for draw in &root.geometry {
                    let hidden = map.materials[draw.slot]
                        .iter()
                        .any(|bone| actor.appearance.hidden_nodes.contains(bone));
                    if let Ok(mut visible) = visibility.get_mut(draw.entity) {
                        *visible = crate::field_view::visibility(!hidden);
                    }
                }
            }
        }
    }
    let (mut nodes, mut affine) = transforms.p1();
    for (entity, scale) in root_scales {
        if let Ok(mut transform) = nodes.get_mut(entity) {
            transform.scale = scale;
        }
    }
    for (entity, pose) in poses {
        if let Ok(mut transform) = nodes.get_mut(entity) {
            pose.apply(entity, &mut transform, &mut affine);
        }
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
