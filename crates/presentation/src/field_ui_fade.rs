//! Composite the field fade before drawing dialogue.
use super::*;

#[cfg(test)]
#[path = "field_ui_fade_gpu_tests.rs"]
mod gpu_tests;

// Ordinary overlays occupy 2..3, action hints 3..3.03, dialogue starts at 10.
pub(super) const DEPTH: f32 = 4.;

fn fade(world: &GameWorld) -> [f32; 2] {
    world.fade.as_ref().map_or([0., 1.], |fade| {
        [
            if fade.white { 1. } else { 0. },
            f32::from(fade.alpha(world.tick) as u8) / 255.,
        ]
    })
}

fn batch(world: &GameWorld, resolution: Resolution, next: Option<(&GameWorld, f32)>) -> Batch {
    let [mut shade, mut alpha] = fade(world);
    if let Some((next, fraction)) = next {
        let [target, opacity] = fade(next);
        if alpha == 0. && opacity == 0. {
            return Batch::default();
        }
        // A transparent endpoint inherits the opposite color, retaining the
        // quad through fade completion without tinting the scene.
        if alpha == 0. {
            shade = target;
        } else if opacity != 0. {
            shade += (target - shade) * fraction;
        }
        alpha += (opacity - alpha) * fraction;
    } else if alpha == 0. {
        return Batch::default();
    }
    Batch::single(
        resolution.ui_rect(),
        [0., 0., 1., 1.],
        [shade, shade, shade, alpha],
    )
}

impl Artwork {
    pub(super) fn render_fade(
        &mut self,
        world: &GameWorld,
        prediction: Option<&Prediction>,
        commands: &mut Commands,
    ) -> Result<()> {
        let next = prediction.and_then(|p| Some((&p.field()?.events.world, p.alpha)));
        let draw = batch(world, self.resolution, next);
        self.hud
            .as_mut()
            .context("field fade was not prepared")?
            .fade
            .paint(commands, |emit| emit(DEPTH, &self.fade_surface, &draw));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_return_fade_blends_completed_color_without_tinting_dialogue() {
        let mut world = resonance_events::GameWorld::default();
        world.fade = Some(resonance_events::Fade {
            start_tick: 20440,
            duration: 20,
            from: 255.,
            to: -1.,
            white: false,
        });
        let resolution = super::super::super::Resolution::default();
        // Sample the fade on three consecutive return updates.
        for (tick, alpha) in [(20440, 242_u8), (20441, 229), (20442, 216)] {
            world.tick = tick;
            let drawn = batch(&world, resolution, None);
            assert_eq!(
                drawn.only().colors,
                [[0., 0., 0., f32::from(alpha) / 255.]; 4]
            );
            // The circle's additive passes have already saturated in the scene
            // target. Applying this layer preserves neutral saturated white.
            let completed = [1.5_f32, 1.5, 3.];
            let composed = completed.map(|v| v.min(1.) * (1. - drawn.only().colors[0][3]));
            assert_eq!(composed, [1. - f32::from(alpha) / 255.; 3]);
        }
        world.tick = 20482;
        assert!(batch(&world, resolution, None).is_empty());
        let transparent = std::mem::take(&mut world);
        world.fade = transparent.fade.clone();
        world.fade.as_mut().unwrap().white = true;
        world.tick = 20441;
        assert_eq!(
            batch(&world, resolution, None).only().colors,
            [[1., 1., 1., 229. / 255.]; 4]
        );
        for (from, to) in [(&world, &transparent), (&transparent, &world)] {
            let draw = batch(from, resolution, Some((to, 0.5)));
            assert_eq!(draw.only().colors, [[1., 1., 1., 229. / 510.]; 4]);
        }
        world.fade = None;
        assert_eq!(
            batch(&world, resolution, None).only().colors,
            [[0., 0., 0., 1.]; 4]
        );
        // Existing UI ownership: scene overlays precede the fade; dialogue follows.
        assert!((3.01..10.).contains(&DEPTH));
    }
}
