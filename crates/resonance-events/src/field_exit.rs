//! A field handoff can open a nearby scenery door before activating its destination.
use crate::{Actor, Operation, world::distance_squared};
use crate::{
    ActorMotion, Animation, BoneAdjustment, Fade, FieldTransition, GameWorld, ResourceLibrary,
    animation::slot,
};
use resonance_content::{
    field::{Door, ServiceMotion, document::Key as FieldKey},
    field_audio::ServiceCue,
};

const APPROACH_SPEED: f32 = 6.;
const APPROACH_LIMIT: u32 = 90;
const OPENING_CONTACT_TICK: f32 = 24.;
const FADE_TICKS: u32 = 33;
const SCENERY_ACTOR: i32 = symphonia_constants::ActorSelector::MainScenery.raw();
const HINGE_ADJUSTMENT: u8 = 255;

#[derive(Debug, Clone)]
pub(crate) struct DoorExit {
    request: FieldTransition,
    door: Door,
    phase: Phase,
    previous_fade: Option<Fade>,
}
#[derive(Debug, Clone)]
enum Phase {
    Prepare,
    Approach,
    Walking(u32),
    Facing,
    StartAnimation,
    Animation,
    Opening(f32),
    HandedOff,
}

impl crate::prediction::Fork for DoorExit {
    fn fork(&self, fork: &mut crate::OperationFork) -> Self {
        let mut result = self.clone();
        result.request.operation = fork.fork(&self.request.operation);
        result
    }
}

/// An authored transfer may have to wait for the foreground before starting.
#[derive(Debug, Clone)]
pub(crate) enum Transfer {
    Field {
        map: FieldKey,
        position: [f32; 3],
        heading: f32,
    },
    World(crate::WorldTarget),
}

impl Transfer {
    pub fn start(
        self,
        world: &mut GameWorld,
        resources: &ResourceLibrary,
    ) -> Result<crate::Operation, String> {
        match self {
            Self::World(target) => world.request_world_target(target, resources),
            Self::Field {
                map,
                position,
                heading,
            } => {
                world.check_transition()?;
                world.request_field(map, position, heading, Some(resources))
            }
        }
    }
}

fn opening_animation(
    resources: &ResourceLibrary,
    actor: &Actor,
    door: &Door,
    tick: u32,
) -> Result<Animation, String> {
    let motion = if door.pull {
        ServiceMotion::PullDoor
    } else {
        ServiceMotion::OpenDoor
    };
    resources
        .actor_model(actor)
        .ok_or("door actor has no prepared model")?
        .service_animation(motion, tick)
}

impl GameWorld {
    /// Immediate scene destinations bypass the door sequence and its entry camera.
    pub(crate) fn request_field(
        &mut self,
        map: FieldKey,
        position: [f32; 3],
        heading: f32,
        doors: Option<&ResourceLibrary>,
    ) -> Result<Operation, String> {
        let operation = self.operations.begin()?;
        let request = FieldTransition {
            map,
            position,
            heading: heading.rem_euclid(360.),
            camera: doors
                .and(self.field_camera.as_ref())
                .and_then(|rig| rig.entry.clone()),
            operation: operation.clone(),
        };
        if let Some(resources) = doors {
            self.begin_field_exit(request, resources)?;
        } else {
            self.field_transition = Some(request);
        }
        self.input_enabled = false;
        Ok(operation)
    }

    pub(crate) fn reap_cancelled_door_exit(&mut self) {
        let Some(exit) = self.field_exit.take_if(|exit| {
            exit.request.operation.progress().outcome == Some(crate::Outcome::Cancelled)
        }) else {
            return;
        };
        self.preload_field.take_if(|map| *map == exit.request.map);
        if let Some(actor) = self.actors.get_mut(&self.controlled_actor) {
            actor.scripted_animation = false;
            match exit.phase {
                Phase::Walking(_) => actor.interrupt_motion(),
                Phase::Facing => actor.target_heading = actor.heading,
                _ => {}
            }
        }
        if matches!(exit.phase, Phase::Opening(_) | Phase::HandedOff) {
            if let Some(scenery) = self.actors.get_mut(&SCENERY_ACTOR) {
                scenery
                    .appearance
                    .bone_adjustments
                    .remove(&HINGE_ADJUSTMENT);
            }
            self.fade = exit.previous_fade;
        }
    }

    pub(crate) fn begin_field_exit(
        &mut self,
        request: FieldTransition,
        resources: &ResourceLibrary,
    ) -> Result<(), String> {
        let has_scenery = self.actors.contains_key(&SCENERY_ACTOR);
        let selected = self
            .actors
            .get_mut(&self.controlled_actor)
            .and_then(|actor| {
                let door = if let Some(bone) = self.exit_door {
                    resources.doors.iter().find(|door| door.bone == bone)
                } else {
                    let radius = self.door_interaction_radius.unwrap_or(250.);
                    let distance = |d: &Door| distance_squared(d.position, actor.position).sqrt();
                    resources
                        .doors
                        .iter()
                        .filter(|door| distance(door) <= radius)
                        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
                };
                door.map(|door| (actor, door))
            });
        let Some((actor, door)) = selected else {
            self.field_transition = Some(request);
            return Ok(());
        };
        opening_animation(resources, actor, door, self.tick)?;
        if !has_scenery {
            return Err("door scenery actor is missing".into());
        }
        actor.scripted_animation = true;
        self.preload_field = Some(request.map.clone());
        self.field_exit = Some(DoorExit {
            request,
            door: door.clone(),
            phase: Phase::Prepare,
            previous_fade: None,
        });
        Ok(())
    }

    pub(crate) fn step_field_exit(&mut self, resources: &ResourceLibrary) -> Result<(), String> {
        let Some(mut exit) = self.field_exit.take() else {
            return Ok(());
        };
        self.input_enabled = false;
        let actor = self
            .actors
            .get_mut(&self.controlled_actor)
            .ok_or("door approach actor is missing")?;
        use Phase::*;
        exit.phase = match exit.phase {
            Prepare => {
                // A request preserves the current pose until the door service
                // runs. Preparation does not start the approach in the same poll.
                if let Some(model) = resources.actor_model(actor)
                    && let Some(mut idle) = model.local_animation(
                        actor.model_resource().ok_or("door actor has no model")?,
                        &[slot::EVENT_IDLE],
                        self.tick,
                    )
                {
                    idle.blend_ticks = 8;
                    actor.animation = Some(idle);
                }
                Approach
            }
            Approach => {
                actor.scripted_animation = false;
                actor.set_script_motion(ActorMotion {
                    target: exit.door.approach,
                    speed: APPROACH_SPEED,
                });
                Walking(self.tick)
            }
            Walking(start) if actor.motion.is_none() || self.tick - start > APPROACH_LIMIT => {
                actor.interrupt_motion();
                actor.target_heading = exit.door.heading;
                actor.scripted_animation = true;
                Facing
            }
            Facing if actor.heading == actor.target_heading => StartAnimation,
            StartAnimation => {
                let mut animation = opening_animation(resources, actor, &exit.door, self.tick)?;
                animation.blend_ticks = 1;
                animation.repeat = false;
                actor.animation = Some(animation);
                actor.scripted_animation = true;
                Animation
            }
            Animation
                if actor
                    .animation
                    .as_ref()
                    .ok_or("door-opening animation disappeared")?
                    .elapsed(self.tick, 0)
                    >= OPENING_CONTACT_TICK =>
            {
                let alpha = self
                    .fade
                    .as_ref()
                    .map_or(0., |f| f.before_update(self.tick));
                exit.previous_fade = self
                    .fade
                    .replace(Fade::new(self.tick, FADE_TICKS, alpha, 256., false));
                self.service_sound(ServiceCue::Door, 127);
                Opening(0.)
            }
            Opening(angle) => {
                let scenery = self
                    .actors
                    .get_mut(&SCENERY_ACTOR)
                    .ok_or("door scenery actor disappeared")?;
                scenery.appearance.bone_adjustments.insert(
                    HINGE_ADJUSTMENT,
                    BoneAdjustment {
                        bone: crate::BoneTarget::Index(exit.door.bone),
                        absolute_rotation: false,
                        angles: [0., 0., angle],
                        from: [0., 0., angle],
                        duration_ticks: 1,
                        start_tick: self.tick,
                        translation: None,
                        scale: None,
                    },
                );
                // Present the current hinge pose before advancing the next one.
                let angle =
                    angle + (if exit.door.pull { 0.5 } else { 0.9375 }) * exit.door.angle.signum();
                if angle.abs() > exit.door.angle.abs() {
                    // Retain the door pose until the transfer commits or is cancelled.
                    self.field_transition = Some(exit.request.clone());
                    HandedOff
                } else {
                    Opening(angle)
                }
            }
            HandedOff if !exit.request.operation.is_pending() => return Ok(()),
            waiting => waiting,
        };
        self.field_exit = Some(exit);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelling_the_nearest_or_named_door_releases_the_exit() {
        let mut world = GameWorld::default();
        world.actors.insert(1, crate::Actor::new(1, [0.; 3]));
        world
            .actors
            .insert(SCENERY_ACTOR, crate::Actor::new(10, [0.; 3]));
        world.controlled_actor = 1;
        let resources = ResourceLibrary {
            doors: [0, 1]
                .map(|bone| Door {
                    bone,
                    position: [f32::from(bone) * 1000., 0., 0.],
                    approach: [0.; 3],
                    heading: 0.,
                    pull: false,
                    angle: 90.,
                })
                .into(),
            models: [(
                1,
                crate::ModelResource {
                    service_motions: [(
                        ServiceMotion::OpenDoor,
                        crate::Animation {
                            source: crate::animation::AnimationSource::Resource,
                            ..crate::Animation::new(7, 20, 60, 0)
                        },
                    )]
                    .into(),
                    ..Default::default()
                },
            )]
            .into(),
            animations: [(
                7,
                [(
                    20,
                    crate::resources::AnimationClip {
                        duration_ticks: 60,
                        attachments: None,
                    },
                )]
                .into(),
            )]
            .into(),
            ..Default::default()
        };
        for (selected, expected) in [(None, 0), (Some(1), 1)] {
            world.exit_door = selected;
            let request = FieldTransition {
                map: resonance_content::field::document::Key::new("fields/door-destination")
                    .unwrap(),
                position: [0.; 3],
                heading: 0.,
                camera: None,
                operation: world.operations.begin().unwrap(),
            };
            let operation = request.operation.clone();
            world.begin_field_exit(request, &resources).unwrap();
            assert_eq!(world.field_exit.as_ref().unwrap().door.bone, expected);
            world.step_field_exit(&resources).unwrap();
            world.step_field_exit(&resources).unwrap();
            assert!(world.actors[&1].motion.is_some());
            // Cancel during the first approach and after the second door opens.
            if selected.is_some() {
                world.actors.get_mut(&1).unwrap().motion = None;
                for _ in 0..200 {
                    world.tick += 1;
                    world.step_field_exit(&resources).unwrap();
                    if world.field_transition.is_some() {
                        break;
                    }
                }
                assert!(world.field_transition.is_some());
                assert!(world.fade.is_some());
            }
            operation.cancel();
            world.reap_authored_resources();
            assert!(world.field_exit.is_none());
            assert!(world.field_transition.is_none());
            assert!(world.preload_field.is_none());
            assert!(world.actors[&1].motion.is_none());
            assert!(!world.actors[&1].scripted_animation);
            assert!(world.fade.is_none());
            assert!(
                world.actors[&SCENERY_ACTOR]
                    .appearance
                    .bone_adjustments
                    .is_empty()
            );
        }
    }
}
