//! Prepare a single next visit at publication. The device latch and simulation
//! stay committed. A cache miss drops all derived poses with the old branch.
use super::*;
use crate::field_view::prediction::Prediction;
use crate::performance::smoothing_profile::Timer;
use resonance_events::OperationFork;
pub(crate) use resonance_game::battle::Prediction as Endpoint;

/// Identity of one battle forecast, including external inputs that can
/// change while the simulation clock is stopped.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Sample {
    request: u64,
    source: Source,
    visit: Visit,
}

/// Born in the same prediction arena and valid for exactly the same visits.
pub(crate) struct Branch {
    pub(super) next: Endpoint,
    pub(super) blend: interpolation::Blend,
}

impl Branch {
    pub(super) fn predict(
        scene: &Scene,
        visit: &Visit,
        sources: &mut OperationFork,
    ) -> Result<Option<Box<Self>>> {
        let next = {
            let _timer = Timer::start(0);
            scene.sim.predict(visit.resolve(scene)?, sources)?
        };
        Ok(next.map(|next| {
            let _timer = Timer::start(5);
            let blend = interpolation::Blend::new(&scene.frame, &next.frame);
            Box::new(Self { next, blend })
        }))
    }
}

/// World, HUD, dialogue and transition layers see one immutable draw sample.
/// A held visit can still move a menu cursor without moving a battle actor.
#[derive(Clone, Copy, Default)]
pub(super) struct Draw<'a> {
    pub time: HudTime<'a>,
    interpolated: Option<&'a BattleFrame>,
    generation: u64,
}

impl<'a> Draw<'a> {
    #[cfg(test)]
    pub fn from_time(time: HudTime<'a>) -> Self {
        Self { time, ..default() }
    }

    pub fn sample(
        cache: &'a mut Prediction,
        request: u64,
        scene: &Scene,
        controls: &input::Controls,
        playback: Option<&battle_audio::Playback>,
        viewer: Option<&'a crate::menu_scene::Viewer>,
    ) -> Self {
        let mut draw = Self {
            time: HudTime {
                tick: scene.source.tick,
                viewer,
                ..default()
            },
            ..default()
        };
        if !scene.active() || cache.alpha <= 0. || !scene.sim.lifecycle.prediction_available() {
            return draw;
        }
        let visit = Visit::new(
            scene,
            controls.peek(),
            playback.map_or_default(|p| p.voice_activity()),
        );
        let sample = Sample {
            request,
            source: scene.source,
            visit,
        };
        cache.predict_battle(sample, |sample, sources| {
            Branch::predict(scene, &sample.visit, sources)
        });
        let alpha = cache.alpha;
        if let Some((branch, generation)) = cache.battle() {
            let _timer = Timer::start(5);
            let frame = &branch.next.frame;
            draw.generation = generation;
            draw.interpolated = Some(branch.blend.sample(&scene.frame, frame, alpha));
            draw.time.next = Some(&branch.next);
            draw.time.visit = alpha;
            if frame.update != scene.frame.update {
                draw.time.update = alpha;
            }
            if !frame.clock.feedback_paused() {
                draw.time.feedback = alpha;
            }
        }
        draw
    }

    pub fn frame<'b>(&'b self, committed: &'b BattleFrame) -> &'b BattleFrame {
        self.interpolated.unwrap_or(committed)
    }

    pub fn view<'b>(&'b self, source: &'b BattleFrame) -> battle_view::interpolation::Input<'b> {
        battle_view::interpolation::Input {
            source,
            next: self.time.next.map(|next| &next.frame),
            revision: (self.time.tick, self.generation),
            alpha: self.time.visit,
        }
    }
}
