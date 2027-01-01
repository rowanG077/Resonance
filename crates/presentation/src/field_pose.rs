//! Apply native skeletal adjustments and attachments to model-local joints.
use super::sparse_animation::affine::{
    Cell, Cells, Helper as TransformHelper, Joint, Locals, Pose, Poses,
};
use super::{
    field_audit::{Applied, Request},
    field_view::{ActorPart, State, save_point_for_actor},
};
use bevy::prelude::*;
use std::collections::BTreeMap;

pub(super) fn has_relative_translation(actor: &resonance_events::Actor) -> bool {
    actor.appearance.bone_adjustments.values().any(|a| {
        a.translation
            .as_ref()
            .is_some_and(|translation| !translation.absolute)
    })
}

/// A model and its outline keep their material handles for the instance's lifetime.
#[derive(Default)]
pub(super) struct Winding(Option<crate::materials::Facing>);

impl Winding {
    pub(super) fn apply(
        &mut self,
        surfaces: &mut Assets<crate::materials::TitleSurface>,
        batch: &crate::model_asset::Batch,
        spec: &resonance_content::ScenePart,
        world: bevy::math::Affine3A,
        double_sided: bool,
    ) {
        use crate::materials::Facing;
        let mode = if double_sided {
            Facing::Both
        } else if world.matrix3.determinant() < 0. {
            Facing::Mirrored
        } else {
            Facing::Authored
        };
        if self.0 == Some(mode) {
            return;
        }
        self.0 = Some(mode);
        for (slot, material) in batch.slots.iter().zip(&spec.materials) {
            let handle = &slot.material;
            let cull = mode.cull(material.cull);
            if surfaces.get(handle).is_some_and(|s| s.cull != cull) {
                surfaces.get_mut(handle).unwrap().cull = cull;
            }
        }
    }
}

pub(super) fn finish_models(
    art: Res<super::field_view::Art>,
    state: State,
    mut actors: Query<(
        Entity,
        &mut ActorPart,
        Option<&super::field_animation::Rig>,
        &crate::model_asset::Batch,
    )>,
    mut surfaces: ResMut<Assets<crate::materials::TitleSurface>>,
    mut transforms: ParamSet<(TransformHelper, Query<&mut Locals>)>,
) {
    let helper = transforms.p0();
    let primary: BTreeMap<_, Vec<_>> = actors
        .iter()
        .filter(|(_, part, ..)| part.part == 0 && part.prepared)
        .filter_map(|(_, part, rig, _)| {
            let rig = rig?;
            let matrices = helper
                .compute_global_transforms((0..).map_while(|i| rig.bone_at(i)))
                .expect("prepared bones");
            Some((part.actor, matrices))
        })
        .collect();
    let mut poses = Vec::new();
    let scene = &state.events.world;
    for (entity, mut part, rig, batch) in &mut actors {
        let part = &mut *part;
        if part.disabled || !part.prepared {
            continue;
        }
        let Some(actor) = scene.field_model_actor(part.actor) else {
            continue;
        };
        let spec = &art.models[&part.resource][part.part].spec;
        let double_sided = actor.ring_station || save_point_for_actor(scene, part.actor).is_some();
        let world = helper
            .compute_global_transform(entity)
            .expect("prepared model root")
            .affine();
        part.winding
            .apply(&mut surfaces, batch, spec, world, double_sided);
        let Some(rig) = rig.filter(|_| spec.outline_color.is_some()) else {
            continue;
        };
        let Some(primary) = primary.get(&part.actor) else {
            continue;
        };
        poses.extend(
            primary
                .iter()
                .enumerate()
                .filter_map(|(i, pose)| rig.bone_at(i as u16).map(|bone| (bone, *pose))),
        );
    }
    let mut affine = transforms.p1();
    for (bone, pose) in poses {
        if let Ok(mut rig) = affine.get_mut(bone.root) {
            rig.cell(bone).set_world(pose);
        }
    }
}

pub(super) fn adjust_bone(
    row: &mut Cell,
    adjustment: &resonance_events::BoneAdjustment,
    rest: Transform,
    tick: u32,
) {
    let [x, y, z] = adjustment.sample(tick).map(f32::to_radians);
    let rotation = Quat::from_euler(EulerRot::ZYX, z, y, x);
    if adjustment.absolute_rotation {
        // Door scripts supply the complete angle including the authored hinge.
        row.pose = Pose::Trs(row.trs(rest).with_rotation(rotation));
    } else if [x, y, z] != [0.; 3] {
        row.rotate_local(rotation);
    }
    if let Some(scale) = &adjustment.scale {
        row.pose = row
            .pose
            .with_scale(Vec3::from_array(scale.sample(tick, rest.scale.to_array())));
    }
    if let Some(translation) = &adjustment.translation {
        let position = Vec3::from_array(adjustment.translation(tick));
        if translation.absolute {
            match &mut row.pose {
                Pose::Trs(t) => t.translation = position,
                Pose::Affine(a) => a.translation = position.into(),
            }
        } else {
            *row.offset.get_or_insert_default() += position;
        }
    }
}

#[derive(Component)]
pub(super) struct AttachmentFrame {
    actor: i32,
    bone: String,
    parent: Transform,
}

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct AttachedActors<'w, 's> {
    actors: Query<'w, 's, (Entity, &'static ActorPart, Option<&'static AttachmentFrame>)>,
}

impl AttachedActors<'_, '_> {
    pub(super) fn carriers(
        &self,
        world: &resonance_events::GameWorld,
        helper: &TransformHelper,
        cells: &Cells,
    ) -> BTreeMap<Entity, GlobalTransform> {
        let mut carriers = BTreeMap::new();
        self.roots(world, helper, cells, |root, _, frame| {
            if let Some((_, parent)) = frame {
                carriers.insert(root, parent.into());
            }
        });
        carriers
    }
    /// Resolve each carrier from the same actor cells used by animation and equipment.
    pub(super) fn roots(
        &self,
        world: &resonance_events::GameWorld,
        helper: &TransformHelper,
        cells: &Cells,
        mut resolved: impl FnMut(Entity, &ActorPart, Option<(&resonance_events::Attachment, Transform)>),
    ) -> Cells {
        let mut parents = Cells::default();
        let mut ordered: Vec<_> = self.actors.iter().collect();
        ordered.sort_by_key(|(_, part, _)| {
            std::iter::successors(Some(part.actor), |id| {
                world
                    .field_model_actor(*id)?
                    .attachment
                    .as_ref()
                    .map(|a| a.actor)
            })
            .take(world.actors.len())
            .count()
        });
        for (root, part, retained) in ordered {
            let Some(actor) = world.field_model_actor(part.actor) else {
                continue;
            };
            let Some(attachment) = actor
                .wings
                .as_ref()
                .and_then(|w| w.layer(part.pass, world.effect_tick).echo)
                .map_or(actor.attachment.as_ref(), |echo| echo.attachment.as_ref())
            else {
                continue;
            };
            let owner = self
                .actors
                .iter()
                .find(|(_, other, _)| other.actor == attachment.actor && other.part == 0);
            if !part.prepared || owner.is_some_and(|(_, owner, _)| !owner.prepared) {
                resolved(root, part, None);
                continue;
            }
            let parent = if let Some((owner, _, _)) = owner {
                helper
                    .socket(owner, |name| name == attachment.bone)
                    .and_then(|entity| {
                        let pose = helper.attached(&parents, cells)(entity).ok()?.global();
                        Some(
                            Transform::from_translation(pose.translation()).with_rotation(
                                super::sparse_animation::affine::rotation(pose.affine()),
                            ),
                        )
                    })
            } else {
                // Triet removes and recreates Colette while her wings remain;
                // retain the last resolved frame during that gap. A never-resolved
                // or changed attachment still fails the ordinary presentation audit.
                retained
                    .filter(|frame| {
                        frame.actor == attachment.actor && frame.bone == attachment.bone
                    })
                    .map(|frame| frame.parent)
            };
            if let Some(parent) = parent {
                // sync() already applied the child's own scale, Euler rotation,
                // fixed facing and visual displacement to its root.
                let Some(local) = cells
                    .get(&Joint::from(root))
                    .map(|r| r.pose)
                    .or_else(|| helper.local(root).ok())
                else {
                    continue;
                };
                let target = Pose::Affine(parent.compute_affine() * local.global().affine());
                parents.insert(root.into(), Cell::new(target));
                resolved(root, part, Some((attachment, parent)));
            }
        }
        parents
    }
}

pub(super) fn attachments(
    mut commands: Commands,
    state: State,
    actors: AttachedActors,
    mut transforms: Poses,
    mut applied: ResMut<Applied>,
) {
    let parents = actors.roots(
        &state.events.world,
        &transforms.actors.p0(),
        &default(),
        |root, part, frame| {
            let request = Request::Attachment(part.actor, part.part);
            if let Some((attachment, parent)) = frame {
                commands.entity(root).insert(AttachmentFrame {
                    actor: attachment.actor,
                    bone: attachment.bone.clone(),
                    parent,
                });
                applied.ack(request);
            } else {
                applied.loading(request);
            }
        },
    );
    transforms.publish(parents);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn door_setters_do_not_add_the_authored_hinge_angle_twice() {
        let rest = Transform::from_xyz(40., 20., 10.)
            .with_rotation(Quat::from_rotation_z(-45_f32.to_radians()));
        for (absolute_rotation, angle, expected) in [
            (true, -45., -45_f32),
            (true, -60., -60.),
            (true, -90., -90.),
            (false, -30., -75.),
        ] {
            let adjustment = resonance_events::BoneAdjustment {
                bone: resonance_events::BoneTarget::Name("Door_L".into()),
                absolute_rotation,
                angles: [0., 0., angle],
                from: [0.; 3],
                duration_ticks: 1,
                start_tick: 0,
                translation: None,
                scale: None,
            };
            let mut row = Cell::new(rest);
            adjust_bone(&mut row, &adjustment, rest, 0);
            let Pose::Trs(pose) = row.pose else { panic!() };
            let direction = pose.rotation * Vec3::X;
            let expected = Quat::from_rotation_z(expected.to_radians()) * Vec3::X;
            assert!(direction.distance(expected) < 0.0001);
            assert_eq!(pose.translation, rest.translation);
            assert_eq!(pose.scale, rest.scale);
        }
    }
}
