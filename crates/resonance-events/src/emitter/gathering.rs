//! Inward stars charge a flickering glow, then disperse when released.
use super::{ParticleRandom, normalized};
use crate::effect::{Fade, STAR_SPRITE};

const PALETTE: u16 = 9;
const STAR_SIZE: f32 = 25.;
const INWARD_SPEED: f32 = 2.;
const RELEASE_SPEED: f32 = 6.;
const RELEASE_STARS: usize = 250;

const GATHERING: u8 = 0;
const CHARGING: u8 = 1;
const RELEASE: u8 = 2;
pub(super) const DONE: u8 = 3;

parameters! {
    Gathering {
        0 => delay: u32 => NONNEGATIVE,
    }
    state { size: f32, charge_ticks: u32, }
}
impl Gathering {
    pub fn emit(&mut self, visit: super::Visit<'_, '_>, phase: &mut u8) {
        let super::Visit { src, rng, out } = visit;
        if *phase == DONE {
            return;
        }
        let charged = *phase == CHARGING && src.age >= self.charge_ticks;
        let release = charged || *phase == RELEASE;
        let mut glow = |release| {
            let mut p = src.particle(PALETTE, if release { 181 } else { 2 });
            p.size = [self.size + rng.sample(10); 2];
            p.rgba[3] = if release { 200 } else { 100 };
            p.fade = Fade::Linear(if release { -2. } else { 0. });
            p.size_delta = if release { 7. } else { 0. };
            out.push(p);
        };
        if charged {
            glow(false);
        }
        glow(release);
        for _ in 0..if release {
            RELEASE_STARS
        } else {
            usize::from(*phase == GATHERING)
        } {
            let spin = rng.signed(3.);
            let direction = rng.tumble([if release { 1. } else { 100. }; 3]);
            let distance = crate::effect::emission::length(direction);
            let (lifetime, speed) = if release {
                (61, RELEASE_SPEED)
            } else {
                ((distance / INWARD_SPEED) as u32 + 1, -INWARD_SPEED)
            };
            let mut star = src.particle(PALETTE, lifetime);
            star.recipe = STAR_SPRITE;
            star.size = [STAR_SIZE; 2];
            star.rotation[2] = 45.;
            star.angular_velocity[2] = spin;
            if release {
                star.fade = Fade::Linear(-5.);
            }
            star.velocity = normalized(direction).map(|v| v * speed);
            if !release {
                star.position = std::array::from_fn(|i| src.center[i] + direction[i]);
            }
            out.push(star);
        }
        if release {
            *phase = DONE;
        } else if src.clock.is_multiple_of(5) {
            self.size = (self.size + 4.).min(200.);
        }
    }
}
