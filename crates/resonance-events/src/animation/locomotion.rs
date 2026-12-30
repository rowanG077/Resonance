//! Shared automatic poses for ordinary updates and immediate script releases.
use super::{AnimationSource, slot};
use crate::stride::FIELD;
use crate::{Actor, ModelResource};

pub(crate) struct Locomotion {
    pub movement_speed: Option<f32>,
    pub walking: bool,
    pub turn: f32,
    pub dialogue: bool,
    pub event_controlled: bool,
    pub player_controlled: bool,
    pub stride_scale: f32,
    /// Releasing a scripted animation forces a rebind; positive values override blending.
    pub release: Option<i32>,
}

impl Actor {
    pub(crate) fn select_automatic_animation(
        &mut self,
        model: &ModelResource,
        tick: u32,
        state: Locomotion,
    ) {
        let Some(resource) = self.model_resource() else {
            return;
        };
        use slot::*;
        let event = state.event_controlled;
        let player = state.player_controlled;
        let priority: &[u16] = if let Some(speed) = state.movement_speed {
            let running = if player {
                speed.abs() > FIELD.walk_limit * state.stride_scale
            } else {
                (!state.walking || self.enemy.is_some()) && speed > 7.
            };
            match (event, running) {
                (true, true) => &[EVENT_RUN, RUN, WALK, IDLE],
                (true, false) => &[EVENT_WALK, WALK, IDLE],
                (false, true) => &[RUN, WALK, IDLE],
                (false, false) => &[WALK, IDLE],
            }
        } else if self.enemy.is_none() && state.turn != 0. && model.clips.contains_key(&TURN_RIGHT)
        {
            if state.turn < 0. {
                &[TURN_LEFT, IDLE]
            } else {
                &[TURN_RIGHT, IDLE]
            }
        } else if state.dialogue {
            let talk = if event { EVENT_TALK } else { TALK };
            &[talk, TALK_FALLBACK, IDLE, self.idle_animation]
        } else if event {
            &[EVENT_IDLE, self.idle_animation, IDLE]
        } else {
            &[self.idle_animation, IDLE]
        };
        let Some(mut next) = model.local_animation(resource, priority, tick) else {
            return;
        };
        let stride = match next.slot {
            WALK => Some(FIELD.walk),
            RUN => Some(FIELD.run),
            _ => None,
        };
        if state.release.is_some()
            || self.animation.as_ref().is_none_or(|a| {
                a.source != AnimationSource::Model || a.resource != resource || a.slot != next.slot
            })
        {
            let turn = matches!(next.slot, TURN_RIGHT | TURN_LEFT);
            next.repeat = !turn;
            next.blend_ticks = match state.release {
                Some(ticks) if ticks > 0 => ticks as u32,
                // The player holds frame zero on entry and one more update.
                // The first stride advance is two updates after movement starts.
                _ if player && stride.is_some() => 1,
                _ if turn => 2,
                _ => 8,
            };
            self.animation = Some(next);
        }
        // Scale player gait with movement speed. Script-directed movement
        // keeps its independent authored rate and blend duration.
        if player
            && let (Some(speed), Some(stride), Some(clip)) =
                (state.movement_speed, stride, &mut self.animation)
        {
            let rate = speed.abs() / (stride * state.stride_scale);
            if clip.rate != rate {
                clip.hold_pose(tick);
                clip.rate = rate;
            }
        }
    }
}
