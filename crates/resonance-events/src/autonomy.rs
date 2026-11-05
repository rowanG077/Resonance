//! Ambient actor decisions. Scripted destinations take priority over wandering.
use crate::Actor;
use serde::{Deserialize, Serialize};
use symphonia_constants::ActorBehavior;

mod enemy;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Behavior {
    Stationary,
    /// Field enemies have their own decisions, independent of NPC roaming.
    Enemy(u8),
    Wander,
    WanderNearHome,
    FollowPath,
    RandomPath,
    WatchPlayer,
    ApproachPlayer,
    Player,
    ChasePlayer,
    AnchoredToPlayer,
    /// An unassigned movement selector leaves movement entirely to scripts.
    ScriptOnly(u8),
}
impl Behavior {
    pub(crate) fn enemy(mode: u8) -> Self {
        Self::Enemy(if mode <= 6 { mode } else { 2 })
    }

    pub fn code(self) -> u8 {
        match self {
            Self::Stationary | Self::Enemy(_) => ActorBehavior::Stationary.raw(),
            Self::Wander => ActorBehavior::Wander.raw(),
            Self::WanderNearHome => ActorBehavior::WanderNearHome.raw(),
            Self::FollowPath => ActorBehavior::FollowPath.raw(),
            Self::WatchPlayer => ActorBehavior::WatchPlayer.raw(),
            Self::ApproachPlayer => ActorBehavior::ApproachPlayer.raw(),
            Self::Player => ActorBehavior::Player.raw(),
            Self::RandomPath => ActorBehavior::RandomPath.raw(),
            Self::ChasePlayer => ActorBehavior::ChasePlayer.raw(),
            Self::AnchoredToPlayer => resonance_content::field::ANCHORED_PLAYER_BEHAVIOR,
            Self::ScriptOnly(code) => code,
        }
    }
}
impl From<u8> for Behavior {
    fn from(value: u8) -> Self {
        match ActorBehavior::try_from(value) {
            Ok(ActorBehavior::Stationary) => Self::Stationary,
            Ok(ActorBehavior::Wander) => Self::Wander,
            Ok(ActorBehavior::WanderNearHome) => Self::WanderNearHome,
            Ok(ActorBehavior::FollowPath) => Self::FollowPath,
            Ok(ActorBehavior::RandomPath) => Self::RandomPath,
            Ok(ActorBehavior::WatchPlayer) => Self::WatchPlayer,
            Ok(ActorBehavior::ApproachPlayer) => Self::ApproachPlayer,
            Ok(ActorBehavior::Player) => Self::Player,
            Ok(ActorBehavior::ChasePlayer) => Self::ChasePlayer,
            Ok(ActorBehavior::AnchoredToPlayer) => Self::AnchoredToPlayer,
            _ => Self::ScriptOnly(value),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Activity {
    Select,
    Idle,
    Walk,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Autonomy {
    pub behavior: Behavior,
    pub speed: f32,
    pub home: [f32; 3],
    pub radius: f32,
    pub activity: Activity,
    pub remaining: i32,
    pub initialized: bool,
    pub floor_available: bool,
    #[serde(default)]
    pub conversing: bool,
}
impl Autonomy {
    pub fn new(behavior: Behavior, speed: f32, home: [f32; 3]) -> Self {
        Self {
            behavior,
            speed,
            home,
            radius: 600.,
            activity: Activity::Select,
            remaining: 0,
            initialized: false,
            floor_available: true,
            conversing: false,
        }
    }
    fn select(&mut self, activity: Activity) {
        self.activity = activity;
        self.initialized = false;
    }
    /// Advance a field actor's decision without moving it. A selection-only
    /// update retains the current animation until the new activity starts.
    fn step_decision(
        &mut self,
        free_control: bool,
        position: [f32; 3],
        target_heading: &mut f32,
        player: Option<[f32; 3]>,
        random: &mut impl FnMut() -> u32,
    ) -> bool {
        let activity = match self.behavior {
            Behavior::Stationary | Behavior::Player | Behavior::WatchPlayer => Activity::Idle,
            Behavior::Wander
            | Behavior::WanderNearHome
            | Behavior::ApproachPlayer
            | Behavior::ChasePlayer => Activity::Walk,
            _ => return false,
        };
        if self.activity == Activity::Select {
            if self.behavior == Behavior::WatchPlayer
                && let Some(player) = player
            {
                *target_heading = heading(position, player);
            }
            self.select(activity);
            // Free player input selects idle before the actor update. Events
            // leave selection and initialization to separate actor updates.
            if self.behavior != Behavior::Player || !free_control {
                return true;
            }
        }
        if self.activity == Activity::Idle {
            if !self.initialized {
                self.remaining = (random() & 63) as i32 + 120;
                if self.behavior == Behavior::ChasePlayer {
                    self.remaining = (random() & 63) as i32 + 10;
                }
                self.initialized = true;
            }
            self.remaining -= 1;
            if self.remaining < -1 {
                self.select(Activity::Select);
            }
        }
        false
    }
    pub fn begin_conversation(&mut self) {
        self.conversing = true;
    }
    pub(crate) fn set_behavior(&mut self, behavior: Behavior) {
        self.behavior = behavior;
        self.conversing = false;
        self.select(Activity::Select);
    }
    /// A rejected floor probe requests a new decision on the next update.
    pub fn resolve_floor(&mut self, available: bool) {
        self.floor_available = available;
        if !available && !self.conversing {
            self.remaining = -1;
        }
    }
}

/// Native actors retain up to twelve patrol destinations, independent of AI state.
#[derive(Debug, Clone, Default)]
pub struct Path {
    pub points: [[f32; 3]; 12],
    pub count: u8,
    pub next: u8,
    pub reverse_at_end: bool,
    pub reverse: bool,
}

impl Path {
    fn target(&mut self) -> Option<[f32; 3]> {
        self.next = self.next.min(self.count.checked_sub(1)?);
        Some(self.points[usize::from(self.next)])
    }

    /// Reversing consumes one update at the endpoint in each direction.
    fn advance(&mut self, random_path: bool, random: &mut impl FnMut() -> u32) {
        if random_path {
            self.next = (random() % u32::from(self.count)) as u8;
        } else if self.reverse {
            if self.next == 0 {
                self.reverse = false;
            } else {
                self.next -= 1;
            }
        } else if self.next + 1 < self.count {
            self.next += 1;
        } else if self.reverse_at_end {
            self.reverse = true;
        } else {
            self.next = 0;
        }
    }
}

#[derive(Default)]
pub(crate) struct AmbientMotion {
    pub walking: bool,
    pub movement_paused: bool,
    pub animation_paused: bool,
    pub selecting: bool,
}
impl crate::GameWorld {
    /// Update the actor's activity for an animation command. Return true if
    /// selection should keep the current pose for this update.
    pub(crate) fn step_field_animation_decision(
        &mut self,
        id: i32,
        resolve: &mut dyn FnMut(&mut Self, i32, [f32; 3]),
    ) -> bool {
        if self.battle_event.is_some() || self.skit.is_some() {
            return false;
        }
        let player = self.actors.get(&self.controlled_actor).map(|a| a.position);
        let actor = self.actors.get_mut(&id).unwrap();
        // Imported scenarios can advance walking during an animation change.
        // Authored and player movement advance only on the field clock.
        if actor.motion.is_some() {
            if actor.motion_control == crate::world::MotionControl::Scenario
                && actor
                    .enemy
                    .as_ref()
                    .is_none_or(|enemy| enemy.pause_ticks == 0)
            {
                let previous = actor.position;
                actor.step_motion(false);
                resolve(self, id, previous);
                let actor = self.actors.get_mut(&id).unwrap();
                actor.step_heading(
                    self.input_enabled && id == self.controlled_actor,
                    actor.motion.is_some() || actor.position[..2] != previous[..2],
                );
            }
            return false;
        }
        let Some(ai) = &mut actor.autonomy else {
            return false;
        };
        !actor.pushable
            && actor.enemy.as_ref().is_none_or(|e| e.pause_ticks == 0)
            && !ai.conversing
            && ai.step_decision(
                false,
                actor.position,
                &mut actor.target_heading,
                player,
                &mut || crate::world::random(&mut self.random_state),
            )
    }

    pub(crate) fn anchor_followers_to_player(&mut self) {
        // Cutscenes can direct followers to their own destinations. Block grips
        // also disable ordinary input, but remain player-controlled movement.
        if !self.input_enabled && self.grabbed_block.is_none() {
            return;
        }
        let Some(position) = self.actors.get(&self.controlled_actor).map(|a| a.position) else {
            return;
        };
        for (&id, actor) in &mut self.actors {
            if id != self.controlled_actor && actor.anchored_to_player() {
                actor.position = position;
            }
        }
    }
}

impl Actor {
    /// Scripted destinations temporarily take priority over following.
    pub fn anchored_to_player(&self) -> bool {
        self.motion.is_none()
            && self
                .autonomy
                .is_some_and(|ai| ai.behavior == Behavior::AnchoredToPlayer)
    }

    pub(crate) fn step_autonomy(
        &mut self,
        free_control: bool,
        conversation_active: bool,
        player: Option<[f32; 3]>,
        random: &mut impl FnMut() -> u32,
        floor: &mut impl FnMut([f32; 3]) -> bool,
        speed_multiplier: f32,
    ) -> AmbientMotion {
        let mut intent = AmbientMotion::default();
        if self.pushable {
            return intent;
        }
        let Some(ai) = &mut self.autonomy else {
            return intent;
        };
        if matches!(
            ai.behavior,
            Behavior::ScriptOnly(_) | Behavior::AnchoredToPlayer
        ) {
            return intent;
        }
        if let Some(enemy) = &mut self.enemy
            && enemy.pause_ticks != 0
        {
            if enemy.pause_ticks > 0 {
                enemy.pause_ticks -= 1;
            }
            // Preserve the current clip while movement and decisions are paused.
            intent.movement_paused = true;
            intent.animation_paused = !free_control;
            intent.selecting = true;
            return intent;
        }
        if self.motion.is_some() {
            ai.conversing = false;
            ai.select(Activity::Select);
            return intent;
        }
        if ai.conversing {
            if !conversation_active {
                ai.conversing = false;
                ai.select(Activity::Select);
            }
            // Conversation leaves the decision timer alone. Resume through a
            // separate selection update before initializing another activity.
            return intent;
        }
        if let Behavior::Enemy(mode) = ai.behavior {
            return enemy::step(
                self,
                mode,
                free_control,
                player,
                random,
                floor,
                speed_multiplier,
            );
        }
        if matches!(ai.behavior, Behavior::FollowPath | Behavior::RandomPath) {
            let path = &mut self.path;
            if path.count == 0 {
                return intent;
            }
            intent.movement_paused = !free_control;
            intent.animation_paused = !free_control;
            if intent.movement_paused {
                return intent;
            }
            let target = path.target().unwrap();
            let delta: [f32; 3] = std::array::from_fn(|i| {
                if i == 2 && self.grounded {
                    0.
                } else {
                    target[i] - self.position[i]
                }
            });
            let distance = delta.iter().map(|v| v * v).sum::<f32>().sqrt();
            if distance < 1. {
                // A stationary NPC with one destination consumes no random input.
                if path.count > 1 {
                    path.advance(ai.behavior == Behavior::RandomPath, random);
                }
                return intent;
            }
            self.target_heading = heading(self.position, target);
            intent.walking = true;
            let fraction = (ai.speed / distance).min(1.);
            for (position, delta) in self.position.iter_mut().zip(delta) {
                *position += delta * fraction;
            }
            return intent;
        }
        match ai.activity {
            Activity::Select | Activity::Idle => {
                intent.selecting = ai.step_decision(
                    free_control,
                    self.position,
                    &mut self.target_heading,
                    player,
                    random,
                );
            }
            Activity::Walk => {
                if !ai.initialized {
                    ai.remaining = 0;
                    ai.initialized = true;
                }
                intent.walking = true;
                intent.movement_paused = !free_control;
                intent.animation_paused = !free_control;
                if intent.movement_paused {
                    return intent;
                }
                let outside_home = ai.behavior == Behavior::WanderNearHome
                    && (ai.radius < 0.
                        || self
                            .position
                            .iter()
                            .zip(ai.home)
                            .map(|(a, b)| (a - b).powi(2))
                            .sum::<f32>()
                            > ai.radius * ai.radius);
                ai.remaining -= 1;
                if ai.remaining < -1 {
                    if random() & 15 == 0 {
                        ai.select(Activity::Idle);
                        return intent;
                    }
                    ai.remaining = (random() & 63) as i32 + 32;
                    if !ai.floor_available {
                        self.target_heading += if ai.remaining & 1 != 0 { 90. } else { -90. };
                        ai.remaining = (random() & 31) as i32 + 8;
                    } else {
                        self.target_heading += (random() & 63) as f32 - 32.;
                        match ai.behavior {
                            Behavior::WanderNearHome if outside_home => {
                                ai.remaining = 60;
                                self.target_heading = heading(self.position, ai.home);
                            }
                            Behavior::ApproachPlayer | Behavior::ChasePlayer => {
                                if let Some(player) = player {
                                    self.target_heading = heading(self.position, player);
                                }
                                if ai.behavior == Behavior::ApproachPlayer {
                                    self.target_heading += (random() & 63) as f32 - 32.;
                                } else {
                                    ai.remaining = (random() & 15) as i32;
                                }
                            }
                            _ => {}
                        }
                    }
                }
                let angle = self.target_heading.to_radians();
                let mut delta = [angle.sin() * ai.speed, -angle.cos() * ai.speed];
                if self.heading.trunc() != self.target_heading.trunc() {
                    delta = delta.map(|v| (f64::from(v) / 1.5) as f32);
                }
                for (p, delta) in self.position.iter_mut().zip(delta) {
                    *p += delta;
                }
            }
        }
        intent
    }
}

fn heading(from: [f32; 3], to: [f32; 3]) -> f32 {
    (to[0] - from[0]).atan2(from[1] - to[1]).to_degrees()
}

#[cfg(test)]
mod path_tests {
    use super::*;

    #[test]
    fn patrol_reverses_at_end_and_pauses_for_dialogue() {
        let mut actor = Actor::new(1, [0.; 3]);
        actor.autonomy = Some(Autonomy::new(Behavior::FollowPath, 2., actor.position));
        actor.path.count = 2;
        actor.path.points[0] = [4., 0., 0.];
        actor.path.points[1] = [8., 0., 0.];
        actor.path.reverse_at_end = true;
        let mut random = || panic!("a fixed patrol must not consume random state");
        actor.step_autonomy(true, false, None, &mut random, &mut |_| true, 1.);
        assert_eq!(actor.position[0], 2.);
        actor.step_autonomy(false, true, None, &mut random, &mut |_| true, 1.);
        assert_eq!(actor.position[0], 2.);
        // A timed hold in an interaction must not set the patrol speed to zero.
        let position = actor.position;
        actor.move_toward(position, i32::MIN | 1, true).unwrap();
        actor.step_motion(false);
        actor.finish_authored_motion(position);
        for _ in 0..8 {
            actor.step_autonomy(true, false, None, &mut random, &mut |_| true, 1.);
        }
        assert!(actor.path.reverse);
        assert_eq!(actor.position[0], 4.);
    }
}
