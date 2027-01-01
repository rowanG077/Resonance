//! A skill portrait uses the ordinary HUD surface and its owning action's lifetime.
use super::*;
use resonance_battle::{ActionId, ArteScene, Cue};
use resonance_content::Required;

const PORTRAIT_TOP: f32 = 40.;
const VIEWPORT_WIDTH: f32 = 640.;
const FADE_TICKS: u16 = 16;
const SLIDE_DISTANCE: f32 = 87.5;

type Portrait = (ArteScene, u8);

#[derive(Default)]
pub(super) struct State {
    pub(super) layers: BTreeMap<Portrait, HudLayer>,
    active: Option<Active>,
    last_update: Option<u64>,
}

struct Active {
    action: ActionId,
    portrait: Portrait,
    vertical_x: Option<f32>,
    age: u16,
    duration: u16,
}

impl Artwork {
    pub(crate) fn add_cutin(
        &mut self,
        portrait: Portrait,
        texture: &resonance_content::font::UiTexture,
        server: &AssetServer,
        required: bool,
    ) {
        let image = menu::menu_image(server, texture.path.clone(), false);
        self.pending_images.push(PendingImage {
            image: image.clone(),
            required,
        });
        let layer = HudLayer::texture(image, texture, Depth::Cutin);
        self.cutin.layers.insert(portrait, layer);
    }

    pub(crate) fn load_cutins<'a>(
        &mut self,
        cutins: impl IntoIterator<Item = (ArteScene, &'a resonance_content::battle_scene::Texture)>,
        server: &AssetServer,
    ) -> Result<()> {
        for (scene, cutin) in cutins {
            (!cutin.images.is_empty()).require("empty skill cut-in")?;
            for (image, texture) in cutin.images.iter().enumerate() {
                self.add_cutin((scene, image.try_into()?), texture, server, true);
            }
        }
        Ok(())
    }
}

impl State {
    pub(super) fn advance(&mut self, frame: &BattleFrame) -> Result<()> {
        // Portraits advance during cinematic holds; a user pause produces no new update.
        let elapsed = u16::from(
            self.last_update
                .is_some_and(|update| update != frame.update),
        );
        self.last_update = Some(frame.update);
        if let Some(active) = &mut self.active {
            active.age = active.age.saturating_add(elapsed);
            if active.age >= active.duration
                || !frame.actions.iter().any(|&(id, _, _)| id == active.action)
                || frame.cues.iter().any(|cue| matches!(cue,
                    Cue::Interrupted { action } | Cue::Completed { action } if *action == active.action))
            {
                self.active = None;
            }
        }
        for cue in &frame.cues {
            if let Cue::Cutin {
                action,
                scene,
                image,
                duration,
            } = cue
            {
                let portrait = (*scene, *image);
                let layer = self
                    .layers
                    .get(&portrait)
                    .with_context(|| format!("unprepared cut-in {scene:?} image {image}"))?;
                let Some(&(_, actor, _)) = frame.actions.iter().find(|&&(id, _, _)| id == *action)
                else {
                    continue;
                };
                let [width, height] = layer.material.size;
                // Tall artwork slides up on the side opposite the caster.
                // Capture the side once, before the scene camera can move.
                let vertical_x = (height > width).then(|| {
                    let left = frame.camera.is_some_and(|camera| {
                        let eye = Vec3::from(camera.eye);
                        let right = (Vec3::from(camera.focus) - eye).cross(Vec3::Y);
                        (Vec3::from(frame.actors[actor.index()].position) - eye).dot(right) < 0.
                    });
                    if left { 326. } else { 64. }
                });
                self.active = (*duration != 0).then_some(Active {
                    action: *action,
                    portrait,
                    vertical_x,
                    age: 0,
                    duration: *duration,
                });
            }
        }
        Ok(())
    }

    pub(super) fn render(&mut self, fraction: f32) {
        for layer in self.layers.values_mut() {
            layer.clear();
        }
        let Some(active) = &self.active else {
            return;
        };
        let Some(layer) = self.layers.get_mut(&active.portrait) else {
            return;
        };
        let [width, source_height] = layer.material.size;
        let uv = [0., 0., width as f32, source_height as f32];
        if let Some(x) = active.vertical_x {
            // Native styles 3 and 4 use a 500 by 1200 quad in double
            // HUD units, moving four units every two combat ticks.
            let age = f32::from(active.age) + fraction;
            let y = 8. - age;
            let alpha = (age * 12.)
                .min(255. - (age - 70.).max(0.) * 8.)
                .clamp(0., 255.)
                / 255.;
            layer.quad([x, y, x + 250., y + 600.], uv, [1., 1., 1., alpha]);
            return;
        }
        let height = source_height as f32 * VIEWPORT_WIDTH / width as f32;
        let sample = |age: u16| {
            let exit_at = active.duration.saturating_sub(FADE_TICKS);
            if age < FADE_TICKS {
                let progress = f32::from(age) / f32::from(FADE_TICKS);
                Vec2::new(SLIDE_DISTANCE * (1. - progress * progress), progress)
            } else if age >= exit_at {
                let progress = f32::from(age - exit_at) / f32::from(FADE_TICKS);
                let alpha = f32::from(active.duration.saturating_sub(age.saturating_add(1)))
                    / f32::from(FADE_TICKS);
                Vec2::new(SLIDE_DISTANCE * progress * progress, alpha)
            } else {
                Vec2::Y
            }
        };
        let [offset, alpha] = sample(active.age)
            .lerp(sample(active.age.saturating_add(1)), fraction)
            .to_array();
        for x in [-offset, offset] {
            layer.quad(
                [x, PORTRAIT_TOP, x + VIEWPORT_WIDTH, PORTRAIT_TOP + height],
                uv,
                [1., 1., 1., alpha],
            );
        }
    }
}
