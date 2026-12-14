//! Two foot-contact windows per field gait cycle.
use super::{AnimationSource, slot};
use crate::{Actor, AudioCommand, EventRuntime};

struct Footstep {
    joint: Option<&'static str>,
    sound: Option<i16>,
}

impl Actor {
    /// Consume a sound-producing foot contact after the field resolves the floor.
    pub fn step_footstep(&mut self, tick: u32, on_floor: bool) -> Option<i16> {
        self.step_contact(tick, on_floor)?.sound
    }

    fn step_contact(&mut self, tick: u32, on_floor: bool) -> Option<Footstep> {
        let animation = self.animation.as_ref()?;
        if animation.rate == 0. || animation.paused_at.is_some() {
            return None;
        }
        // Scripts can enable the sound after this foot has already left a mark.
        if !self.interaction_disabled {
            self.footstep_sound_consumed = false;
        }
        if !on_floor
            || !self.visible
            || self.appearance.model_hidden
            || !self.grounded
            || self.attachment.is_some()
            || self.animation_culled
            || animation.source != AnimationSource::Model
            || !matches!(
                animation.slot,
                slot::WALK | slot::RUN | slot::EVENT_WALK | slot::EVENT_RUN
            )
        {
            self.footstep_contact = None;
            return None;
        }
        let native_frames =
            resonance_content::animation::FRAME_HZ / resonance_content::ANIMATION_HZ;
        let frame =
            (animation.sample(tick, 0, animation.duration_ticks as f32) * native_frames) as u32;
        let half = (animation.duration_ticks as f32 * native_frames) as u32 / 2;
        let window_start = if (1..=3).contains(&frame) {
            1
        } else if half > 3 && (half..=half + 3).contains(&frame) {
            half
        } else {
            return None;
        };
        let contact = (
            animation.resource,
            animation.slot,
            animation.start_tick,
            window_start,
        );
        let planted = self.footstep_contact.replace(contact) != Some(contact);
        if planted {
            self.footstep_sound_consumed = false;
        }
        let sound = if self.interaction_disabled && !self.footstep_sound_consumed {
            self.footstep_sound_consumed = true;
            let material = (self.ground_attributes >> 5) & 15;
            (material <= 12).then_some(11 + material as i16)
        } else {
            None
        };
        let walking = matches!(animation.slot, slot::WALK | slot::EVENT_WALK);
        let joint = if walking == (window_start == 1) {
            "leg-01-right"
        } else {
            "leg-01-left"
        };
        Some(Footstep {
            joint: planted.then_some(joint),
            sound,
        })
    }
}

impl EventRuntime {
    /// Resolve floor attributes and emit sound and visual effects at each planted foot.
    pub fn step_field_footsteps(
        &mut self,
        mut resolve_floor: impl FnMut(&mut Actor) -> Option<[f32; 3]>,
    ) -> anyhow::Result<()> {
        let world = &mut self.world;
        for index in 0..world.actor_order.len() {
            let id = world.actor_order[index];
            let Some(actor) = world.actors.get_mut(&id) else {
                continue;
            };
            let normal = resolve_floor(actor);
            let Some((contact, [x, y, z])) =
                actor.step_contact(world.tick, normal.is_some()).zip(normal)
            else {
                continue;
            };
            if let Some(id) = contact.sound {
                world.audio_commands.push(AudioCommand::Sound {
                    id,
                    volume: 127,
                    pan: 64,
                    slot: None,
                });
            }
            let Some(joint) = contact.joint else { continue };
            if (actor.ground_attributes >> 13) & 63 == 0
                || self.resources.attachment_pose(actor).is_none()
            {
                continue;
            }
            let Some(node) = self
                .resources
                .model(actor.model_resource())
                .and_then(|model| model.names.iter().position(|name| name == joint))
            else {
                continue;
            };
            let point = self
                .resources
                .attachment_point(actor, node, world.tick)
                .map_err(anyhow::Error::msg)?;
            let scale = if id == world.controlled_actor {
                world.player_size.model_scale()
            } else {
                1.
            };
            let position = [
                actor.position[0] + (point[0] - actor.position[0]) * scale,
                actor.position[1] + (point[1] - actor.position[1]) * scale,
                actor.position[2] + 4.,
            ];
            let rotation = [
                -y.clamp(-1., 1.).asin().to_degrees(),
                x.atan2(z).to_degrees(),
                actor.model_heading(),
            ];
            let attributes = actor.ground_attributes;
            world
                .emit_footstep(attributes, position, rotation)
                .map_err(anyhow::Error::msg)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Animation;

    fn walker() -> Actor {
        let mut actor = Actor::new(1, [0.; 3]);
        actor.interaction_disabled = true;
        actor.animation = Some(Animation::new(1, slot::WALK, 60, 0));
        actor
    }

    #[test]
    fn footsteps_follow_gait_contacts_and_material_changes() {
        let mut actor = walker();
        let mut heard = Vec::new();
        for tick in 0..=122 {
            if tick == 10 {
                actor.ground_attributes = 6 << 5;
            }
            if let Some(id) = actor.step_footstep(tick, true) {
                heard.push((tick, id));
            }
        }
        assert_eq!(heard, [(2, 11), (30, 17), (62, 17), (90, 17), (122, 17)]);
        for material in 0..16 {
            let mut actor = walker();
            actor.ground_attributes = material << 5 | 0x8000_001f;
            assert_eq!(
                actor.step_footstep(2, true),
                (material <= 12).then_some(11 + material as i16)
            );
        }
    }

    #[test]
    fn running_rate_and_blending_control_contact_times() {
        let mut actor = walker();
        let animation = actor.animation.as_mut().unwrap();
        animation.slot = slot::RUN;
        animation.rate = 2.;
        animation.blend_ticks = 2;
        let heard: Vec<_> = (0..=63)
            .filter(|&tick| actor.step_footstep(tick, true).is_some())
            .collect();
        assert_eq!(heard, [3, 17, 33, 47, 63]);

        let mut actor = walker();
        assert_eq!(actor.step_footstep(2, true), Some(11));
        for (slot, start) in [(slot::RUN, 4), (slot::RUN, 8), (slot::WALK, 12)] {
            actor.animation = Some(Animation::new(1, slot, 40, start));
            assert_eq!(actor.step_footstep(start + 2, true), Some(11));
            assert_eq!(actor.step_footstep(start + 3, true), None);
        }
    }

    #[test]
    fn idle_airborne_hidden_and_paused_actors_are_quiet() {
        for mode in 0..6 {
            let mut actor = walker();
            match mode {
                0 => actor.interaction_disabled = false,
                1 => actor.grounded = false,
                2 => actor.visible = false,
                3 => actor.animation_culled = true,
                4 => actor.animation.as_mut().unwrap().slot = slot::IDLE,
                _ => actor.appearance.model_hidden = true,
            }
            assert!((0..60).all(|tick| actor.step_footstep(tick, true).is_none()));
        }
        let mut muted = walker();
        muted.interaction_disabled = false;
        let contact = muted.step_contact(2, true).unwrap();
        assert_eq!((contact.joint, contact.sound), (Some("leg-01-right"), None));
        muted.interaction_disabled = true;
        let contact = muted.step_contact(3, true).unwrap();
        assert_eq!((contact.joint, contact.sound), (None, Some(11)));
        assert_eq!(muted.step_footstep(4, true), None);
        let mut actor = walker();
        assert_eq!(actor.step_footstep(2, false), None);
        actor.attachment = Some(crate::Attachment {
            actor: 2,
            bone: "root".into(),
        });
        assert_eq!(actor.step_footstep(2, true), None);
        actor.attachment = None;
        assert_eq!(actor.step_footstep(2, true), Some(11));
        actor.animation.as_mut().unwrap().script_pause(true, 2);
        assert!((3..60).all(|tick| actor.step_footstep(tick, true).is_none()));
        actor.animation.as_mut().unwrap().script_pause(false, 60);
        assert_eq!(actor.step_footstep(61, true), None);
        assert_eq!(actor.step_footstep(88, true), Some(11));
    }
}
