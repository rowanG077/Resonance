//! Memory-circle targeting and continuous visuals; dialogue is an authored task.
use anyhow::{Context, Result};
use resonance_content::field_audio::ServiceCue;
use resonance_events::{
    AudioCommand, EventRuntime, GameWorld,
    effect::{BillboardEffect, NEUTRAL_PALETTE, RefractionPulse},
};

const TUTORIAL_SEEN: u16 = 0x208;
const ACTIVATION_RADIUS: f32 = 80.;
const EXAMINE_RADIUS: f32 = 30.;
const IDLE_RATE: f32 = 0.1;
const ACTIVE_RATE: f32 = 0.2;
const RATE_STEP: f32 = 0.04;
const IDLE_GLOW: f32 = 0.08;
const SPARK_PERIOD: u32 = 4;

/// A single field script set drives both memory circles and chests.
/// Only memory-circle tasks suspend the circle's continuous visual effects.
#[derive(Default, Clone)]
pub(super) struct FieldObjects {
    services: Option<std::sync::Arc<crate::authored::FieldServices>>,
    active: Option<i32>,
}

fn within_reach(player: [f32; 3], point: [f32; 3]) -> bool {
    super::separation_squared(player, point) < ACTIVATION_RADIUS.powi(2)
}

impl FieldObjects {
    fn suspended(world: &GameWorld) -> bool {
        !super::scene_active(world) || super::fading(world)
    }

    pub fn new(services: Option<std::sync::Arc<crate::authored::FieldServices>>) -> Self {
        Self {
            services,
            active: None,
        }
    }

    fn busy(&self, events: &EventRuntime) -> bool {
        self.active.is_some_and(|handle| events.is_active(handle))
    }

    fn services(&self) -> Result<&crate::authored::FieldServices> {
        self.services
            .as_deref()
            .context("memory-circle scripts were not prepared")
    }

    pub fn sealed_target(world: &GameWorld) -> Option<usize> {
        let player = super::player(world)?.position;
        world.save_points.iter().position(|p| {
            !p.is_open(&world.event_flags)
                && super::separation_squared(player, p.position) < EXAMINE_RADIUS.powi(2)
        })
    }

    pub fn interact(&mut self, events: &mut EventRuntime) -> Result<()> {
        if events.player_has_control()
            && !Self::suspended(&events.world)
            && let Some(point) = Self::sealed_target(&events.world)
        {
            let service = &self.services()?.memory_unlock;
            self.active =
                Some(service.start_with_arguments(events, &[i32::try_from(point)?.into()])?);
        }
        // Starting the unlock task can take control before chest interaction.
        if events.player_has_control()
            && let Some(index) = super::treasure::target(&events.world)
        {
            let scripts = self
                .services
                .as_ref()
                .context("treasure script was not prepared")?;
            scripts
                .treasure
                .start_with_arguments(events, &[i32::try_from(index)?.into()])?;
        }
        Ok(())
    }

    pub fn tutorial(&mut self, events: &mut EventRuntime, control: bool) -> Result<()> {
        let world = &events.world;
        if !control
            || self.busy(events)
            || Self::suspended(world)
            || world.event_flags.contains(&TUTORIAL_SEEN)
        {
            return Ok(());
        }
        let Some(player) = super::player(world) else {
            return Ok(());
        };
        if world
            .save_points
            .iter()
            .any(|p| p.is_open(&world.event_flags) && within_reach(player.position, p.position))
        {
            let service = &self.services()?.memory_tutorial;
            self.active = Some(service.start(events)?);
        }
        Ok(())
    }

    /// Emit scene effects after actor updates, before particles and scripts.
    pub fn step_effects(&self, events: &mut EventRuntime, effect_tick: u32) -> Result<()> {
        if self.busy(events) || Self::suspended(&events.world) {
            return Ok(());
        }
        let Some(player) = super::player(&events.world).map(|p| p.position) else {
            return Ok(());
        };
        for index in 0..events.world.save_points.len() {
            let point = &events.world.save_points[index];
            if !point.is_open(&events.world.event_flags) {
                continue;
            }
            let hidden_nodes = point.unlock_flag.and_then(|_| {
                events.resources().model(point.resource).map(|model| {
                    model
                        .names
                        .iter()
                        .enumerate()
                        .filter(|(_, name)| name.starts_with("HID_"))
                        .map(|(i, _)| i as u16)
                        .collect()
                })
            });
            let world = &mut events.world;
            let point = &mut world.save_points[index];
            let unlock = point.unlock_flag.take().is_some();
            let active =
                world.event_flags.contains(&TUTORIAL_SEEN) && within_reach(player, point.position);
            let entered = active && !point.active;
            point.active = active;
            point.glow_scale = match active {
                true if point.glow_scale < 1. => point.glow_scale + 0.02,
                true => 1.,
                false => (point.glow_scale - 0.01).max(IDLE_GLOW),
            };
            let animation = world.actors.get_mut(&point.actor).and_then(|actor| {
                if let Some(nodes) = hidden_nodes {
                    actor.appearance.hidden_nodes = nodes;
                }
                actor.animation.as_mut()
            });
            if let Some(animation) = animation {
                if unlock && animation.rate == 0. {
                    animation.phase_tick = world.tick;
                    animation.rate = IDLE_RATE;
                }
                let rate = match active {
                    true if animation.rate < ACTIVE_RATE => animation.rate + RATE_STEP,
                    false if animation.rate > IDLE_RATE => animation.rate - RATE_STEP,
                    _ => animation.rate,
                };
                if rate != animation.rate {
                    // The new speed applies to this update, including a loop wrap.
                    animation.start_frame = animation.sample(
                        world.tick.saturating_sub(1),
                        0,
                        animation.duration_ticks as f32,
                    ) + rate;
                    animation.phase_tick = world.tick;
                    animation.rate = rate;
                }
            }
            let [x, y, z] = point.position;
            if entered {
                let pulse = RefractionPulse {
                    palette: NEUTRAL_PALETTE,
                    size: 20.,
                    growth: 40.,
                    alpha: 224.,
                    fade: resonance_events::effect::Fade::Tail { after: 0 },
                    ..RefractionPulse::ripple([x, y, z + 10.], world.tick, 30)
                };
                world
                    .effects
                    .emit_refraction(pulse)
                    .map_err(anyhow::Error::msg)?;
                world.audio_commands.push(AudioCommand::Sound {
                    id: ServiceCue::Recovery as i16,
                    volume: 100,
                    pan: 64,
                    slot: None,
                });
            }
            if active && effect_tick.is_multiple_of(SPARK_PERIOD) {
                let dx = (world.random() & 63) as f32 - 31.;
                let dy = (world.random() & 63) as f32 - 31.;
                let size = (world.random() & 15) as f32 + 32.;
                let speed = (world.random() & 31) as f32 * 0.125 + 2.;
                let spark = BillboardEffect::rising_spark(
                    [x + dx, y + dy, z],
                    size,
                    speed,
                    world.tick,
                    effect_tick,
                );
                // Existing billboards have already advanced, preserving this birth pose.
                world
                    .effects
                    .emit_billboard(spark)
                    .map_err(anyhow::Error::msg)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::tests::{empty_program, service_runtime, timeline};
    use resonance_events::{Actor, Animation, SavePoint, animation::slot};

    fn circle(player_x: f32, actor: i32, unlock_flag: Option<u16>) -> GameWorld {
        let mut world = GameWorld::default();
        world.controlled_actor = 1;
        world.input_enabled = true;
        world.actors.insert(1, Actor::new(0, [player_x, 0., 0.]));
        world.save_points.push(SavePoint {
            actor,
            position: [0.; 3],
            resource: 0,
            born: 0,
            active: unlock_flag.is_none(),
            unlock_flag,
            glow_scale: if unlock_flag.is_none() { 1. } else { 0.08 },
        });
        world
    }

    fn step(
        points: &mut FieldObjects,
        events: &mut EventRuntime,
        control: bool,
        tick: u32,
    ) -> Result<()> {
        points.tutorial(events, control)?;
        // Run a queued dialogue task; visual-only checks retain their explicit simulation clock.
        if points.busy(events) {
            events.step()?;
        }
        points.step_effects(events, tick)
    }

    #[test]
    fn circle_decelerates_on_departure_even_at_a_loop_boundary() {
        let mut world = circle(81., 0, None);
        world.tick = 10;
        world.event_flags.insert(TUTORIAL_SEEN);
        let mut circle = Actor::new(0, [0.; 3]);
        let mut animation = Animation::new(0, slot::IDLE, 120, world.tick);
        animation.start_frame = 119.9;
        animation.rate = 0.22;
        circle.animation = Some(animation);
        world.actors.insert(0, circle);
        let mut points = FieldObjects::default();
        let mut events = EventRuntime::with_state(
            empty_program(),
            Default::default(),
            world,
            Default::default(),
        )
        .unwrap();
        for expected in [0.08, 0.22, 0.32, 0.38] {
            events.world.tick += 1;
            let tick = events.world.tick;
            step(&mut points, &mut events, true, tick).unwrap();
            let animation = events.world.actors[&0].animation.as_ref().unwrap();
            assert!((animation.sample(events.world.tick, 0, 120.) - expected).abs() < 0.00001);
        }
        assert!(!events.world.save_points[0].active);
    }

    #[test]
    fn sealed_circle_needs_its_unlock_flag_before_tutorial_and_recovery() {
        let world = circle(79., i32::MIN, Some(851));
        let (services, mut events) = service_runtime(world);
        let mut points = FieldObjects::new(Some(services));
        step(&mut points, &mut events, true, 0).unwrap();
        assert!(events.world.dialogue.is_empty());
        assert!(!events.world.save_points[0].active);
        assert!(events.world.effects.refractions.is_empty());
        events.world.event_flags.insert(851);
        step(&mut points, &mut events, false, 0).unwrap();
        assert!(events.world.dialogue.is_empty());
        step(&mut points, &mut events, true, 0).unwrap();
        assert!(!events.world.input_enabled);
        assert!(!events.world.event_flags.contains(&TUTORIAL_SEEN));
        let pages = crate::dialogue::pages(&events.world.dialogue[&0].body, 0).unwrap();
        assert_eq!(pages[0].glyphs[6].input_glyph, Some(6));
        let operation = events.world.dialogue[&0].operation.clone();
        step(&mut points, &mut events, true, 0).unwrap();
        assert_eq!(events.world.dialogue[&0].operation.id(), operation.id());
        operation.complete(None).unwrap();
        events.step().unwrap();
        assert!(events.world.input_enabled);
        assert!(events.world.event_flags.contains(&TUTORIAL_SEEN));
        events.world.tick = 1;
        step(&mut points, &mut events, true, 132).unwrap();
        assert!(!points.busy(&events));
        assert_eq!(events.world.dialogue[&0].operation.id(), operation.id());
        assert!(events.world.save_points[0].active);
        assert_eq!(events.world.effects.refractions.len(), 1);
        assert_eq!(events.world.effects.billboards.len(), 1);
        assert_eq!(events.world.audio_commands.len(), 1);
        let update =
            |events: &mut EventRuntime, points: &mut FieldObjects, tick, x| -> Result<()> {
                events.world.tick = tick;
                events.world.actors.get_mut(&1).unwrap().position = [x, 0., 0.];
                step(points, events, true, tick + 131)
            };
        timeline! {
            1, update(&mut events, &mut points, 4, 79.) => [events.world.effects.billboards.len() => 1];
            1, update(&mut events, &mut points, 5, 79.) => [
                events.world.effects.billboards.len() => 2, events.world.audio_commands.len() => 1
            ];
            1, update(&mut events, &mut points, 6, 81.) => [!events.world.save_points[0].active];
            1, update(&mut events, &mut points, 7, 79.) => [
                events.world.effects.refractions.len() => 2, events.world.audio_commands.len() => 2
            ];
            61, events.step() => [events.world.effects.billboards.is_empty(), events.world.effects.refractions.is_empty()];
        }
    }
}
