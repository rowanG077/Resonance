//! Moving emitters share the flight clock and advance the random stream
//! once before dispatch, including on ticks that skip emission.
use super::*;

#[derive(Debug, Clone)]
pub(super) enum Moving {
    LinearTrail {
        sprite: BillboardEffect,
        remaining: i32,
        target: [f32; 3],
        velocity: Option<[f32; 3]>,
    },
    ModelTrail {
        remaining: i32,
        target: [f32; 3],
        velocity: Option<[f32; 3]>,
    },
    ChargedTrail {
        size: f32,
        fade: f32,
        target: [f32; 3],
        flight: Option<Flight>,
    },
    Ray {
        palette: u16,
        size: f32,
        target: [f32; 3],
        velocity: Option<[f32; 3]>,
    },
    Charge {
        velocity: Option<[f32; 3]>,
        palette: i32,
        radius: i32,
        updates: i32,
        target: [f32; 3],
        travelling: bool,
    },
    Travel {
        flight: Option<Flight>,
        texture: Option<(u32, u8)>,
        palette: i32,
        size: i32,
        burst_size: i32,
        fade: i32,
        target: [f32; 3],
        afterimages: bool,
    },
    Projectile {
        completed_phase: Option<u8>,
        color: ProjectileColor,
        path: Option<mote::Path>,
        launch: [f32; 3],
        curvature: i32,
        size: f32,
        target: [f32; 3],
        texture: Option<(u32, u8)>,
    },
    Fireball {
        velocity: Option<[f32; 3]>,
        size: f32,
        updates: u32,
        target: [f32; 3],
    },
}

impl Moving {
    #[allow(
        clippy::too_many_arguments,
        reason = "Keep independent timing and mutable emission state explicit at the call site"
    )]
    pub(super) fn step(
        &mut self,
        (owner, center): (i32, [f32; 3]),
        actor: &mut Actor,
        born: u32,
        clock: u32,
        random: &mut u32,
        out: &mut Births,
        phase: &mut u8,
        age: &mut u32,
    ) -> Result<(), String> {
        let speed = actor.movement_speed();
        crate::world::random(random);
        match self {
            Self::LinearTrail {
                sprite,
                remaining,
                target,
                velocity,
            } => {
                if *phase >= 2 {
                    return Ok(());
                }
                let velocity = velocity.get_or_insert_with(|| {
                    std::array::from_fn(|i| (target[i] - center[i]) / (*remaining).max(1) as f32)
                });
                let mut trail = sprite.clone();
                trail.position = center;
                trail.born = born;
                out.push(trail);
                if *remaining >= 0 {
                    actor.position = std::array::from_fn(|i| center[i] + velocity[i]);
                    *remaining -= 1;
                }
                *phase = if *remaining < 0 { 2 } else { 1 };
            }
            Self::Ray {
                palette,
                size,
                target,
                velocity,
            } => {
                let velocity = velocity.get_or_insert_with(|| {
                    normalized(std::array::from_fn(|i| target[i] - center[i])).map(|v| v * speed)
                });
                let mut glow = particle(center, born, *palette, 61);
                glow.field_fog = false;
                glow.size = [*size; 2];
                glow.size_delta = -0.75;
                glow.fade = Fade::Linear(-10.);
                glow.blend = Some(crate::effect::Blend::Additive);
                out.push(glow.clone());
                glow.recipe = crate::effect::ELECTRIC_ARC_SPRITE;
                glow.size = [*size * 0.75; 2];
                glow.position =
                    center.map(|v| v + 15. - (crate::world::random(random) % 30) as f32);
                glow.angular_velocity[2] = if crate::world::random(random).is_multiple_of(2) {
                    -100.
                } else {
                    100.
                };
                out.push(glow);
                actor.position = std::array::from_fn(|i| center[i] + velocity[i]);
                *phase = 1;
            }
            Self::ModelTrail {
                remaining,
                target,
                velocity,
            } => {
                let velocity = velocity.get_or_insert_with(|| {
                    std::array::from_fn(|i| (target[i] - center[i]) / (*remaining).max(1) as f32)
                });
                if *remaining >= 0 {
                    actor.position = std::array::from_fn(|i| center[i] + velocity[i]);
                    *remaining -= 1;
                }
                if *phase < 2 {
                    if let Some(resource) = actor.resource {
                        out.push_model(crate::model_particle::ModelParticle::streak(
                            resource,
                            actor.position,
                            velocity[1].atan2(velocity[0]).to_degrees(),
                        ));
                    }
                    *phase = if *remaining <= 0 { 2 } else { 1 };
                }
            }
            Self::ChargedTrail {
                size,
                fade,
                target,
                flight,
            } => {
                if *phase == 0 {
                    let mut glow = particle(center, born, palette(108, random), 87);
                    glow.size = [(10 + crate::world::random(random) % 10) as f32; 2];
                    glow.angular_velocity[2] = if crate::world::random(random).is_multiple_of(2) {
                        -3.
                    } else {
                        3.
                    };
                    glow.blend = Some(crate::effect::Blend::Subtractive);
                    let mut direction = [1.; 3];
                    for axis in [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]] {
                        direction =
                            rotated(direction, axis, (crate::world::random(random) % 360) as f32);
                    }
                    glow.position = std::array::from_fn(|i| center[i] + direction[i] * 100.);
                    glow.velocity = normalized(direction).map(|v| -v * 2.);
                    out.push(glow);
                } else if *phase < 3 {
                    if speed <= 0. {
                        return Err("charged trail needs positive flight speed".into());
                    }
                    let flight = flight.get_or_insert_with(|| {
                        let delta = std::array::from_fn(|i| target[i] - center[i]);
                        Flight {
                            velocity: normalized(delta).map(|v| v * speed),
                            remaining: (delta.iter().map(|v| v * v).sum::<f32>().sqrt() / speed)
                                as u32,
                            heading: 0.,
                        }
                    });
                    let mut glow = particle(center, born, palette(108, random), 61);
                    glow.size = [*size; 2];
                    glow.fade = Fade::Linear(*fade);
                    glow.size_delta = -10.;
                    glow.blend = Some(crate::effect::Blend::Subtractive);
                    out.push(glow);
                    *phase = if flight.remaining == 0 { 3 } else { 2 };
                    if flight.remaining > 0 {
                        actor.position = std::array::from_fn(|i| center[i] + flight.velocity[i]);
                        flight.remaining -= 1;
                    }
                }
            }
            Self::Projectile {
                completed_phase,
                color,
                path,
                launch,
                curvature,
                size,
                target,
                texture,
                ..
            } => {
                let through = matches!(color, ProjectileColor::White);
                if !through && completed_phase.is_some_and(|done| *phase >= done) {
                    return Ok(());
                }
                if speed <= 0. {
                    return Err("projectile needs positive speed".into());
                }
                let path = path.get_or_insert_with(|| {
                    mote::Path::new(center, *target, *launch, speed, *curvature)
                });
                let emitting = !path.arrived();
                actor.position = path.advance();
                if emitting {
                    let (color, fade) = match color {
                        ProjectileColor::White => (33, -10.),
                        ProjectileColor::Violet => (65, -10.),
                        ProjectileColor::Selected(color) => (*color, -10.),
                        ProjectileColor::Changing { fade } => (palette(108, random), *fade),
                    };
                    let mut trail = particle(actor.position, born, color, 61);
                    trail.field_fog = false;
                    trail.size = [*size; 2];
                    trail.fade = Fade::Linear(fade);
                    out.push(trail);
                }
                if path.arrived() {
                    if through && emitting {
                        rays::impact_spheres(actor.position, born, texture.unwrap(), random, out);
                    } else if !through && let Some(texture) = texture {
                        out.push(arrival_flash(
                            actor.position,
                            born,
                            path.impact_rotation(),
                            *texture,
                        ));
                    }
                    *phase = completed_phase.unwrap_or(1);
                } else {
                    *phase = 1;
                }
            }
            Self::Fireball {
                size,
                updates,
                target,
                velocity,
                ..
            } => {
                if *phase >= 2 || *updates == 0 {
                    return Ok(());
                }
                let velocity = velocity.get_or_insert_with(|| {
                    std::array::from_fn(|i| (target[i] - center[i]) / *updates as f32)
                });
                for (position, velocity) in actor.position.iter_mut().zip(velocity) {
                    *position += *velocity;
                }
                let core = BillboardEffect {
                    recipe: crate::effect::STATION_GLOW_SPRITE,
                    born,
                    lifetime: 2,
                    position: actor.position,
                    size: [*size * 0.4; 2],
                    rgba: [63, 32, 16, 255],
                    ..Default::default()
                };
                out.push(core);
                for _ in 0..2 {
                    let green = if crate::world::random(random).is_multiple_of(2) {
                        16
                    } else {
                        32
                    };
                    let position = std::array::from_fn(|i| {
                        actor.position[i] + 10. - (crate::world::random(random) % 21) as f32
                    });
                    let diameter = *size + (crate::world::random(random) % 16) as f32;
                    let angle = (crate::world::random(random) % 360) as f32;
                    out.push(BillboardEffect {
                        recipe: crate::effect::GLOW_SPRITE,
                        blend: Some(crate::effect::Blend::Additive),
                        born,
                        lifetime: 59,
                        position,
                        size: [diameter; 2],
                        rotation: [0., 0., angle],
                        rgba: [63, green, 16, 175],
                        fade: Fade::Linear(-15.),
                        ..Default::default()
                    });
                }
                *updates -= 1;
                *phase = if *updates == 0 { 2 } else { 1 };
            }
            Self::Travel {
                texture,
                palette: color,
                size,
                burst_size,
                fade,
                target,
                afterimages,
                flight,
            } => {
                const TRAVEL: u8 = 1;
                const DONE: u8 = 3;
                if *phase >= DONE {
                    return Ok(());
                }
                if speed <= 0. {
                    return Err("travelling effect needs positive speed".into());
                }
                if flight.is_none() && *afterimages {
                    travel_burst(center, born, *color as u16, *burst_size as f32, random, out);
                }
                let flight = flight.get_or_insert_with(|| {
                    let delta = std::array::from_fn(|i| target[i] - center[i]);
                    let distance = delta.iter().map(|v| v * v).sum::<f32>().sqrt();
                    Flight {
                        velocity: normalized(delta).map(|v| v * speed),
                        remaining: (distance / speed) as u32,
                        heading: delta[0].atan2(-delta[1]).to_degrees(),
                    }
                });
                let glow_color = if !*afterimages && (105..=108).contains(color) {
                    palette(*color, random)
                } else {
                    *color as u16
                };
                let mut glow = particle(actor.position, born, glow_color, 61);
                glow.size = [*size as f32; 2];
                glow.size_delta = -0.75;
                glow.fade = Fade::Linear(*fade as f32);
                out.push(glow);
                let arrived = flight.remaining == 0;
                if !arrived {
                    for i in 0..3 {
                        actor.position[i] += flight.velocity[i];
                    }
                }
                if *afterimages
                    && flight.remaining.is_multiple_of(3)
                    && let Some(resource) = actor.resource
                {
                    out.push_model(crate::model_particle::ModelParticle::afterimage(
                        resource,
                        actor.position,
                        flight.heading,
                    ));
                }
                if arrived {
                    if *afterimages {
                        travel_burst(center, born, *color as u16, *burst_size as f32, random, out);
                    } else if let Some(texture) = texture {
                        out.push(arrival_flash(
                            actor.position,
                            born,
                            -flight.heading,
                            *texture,
                        ));
                    }
                    *phase = DONE;
                } else {
                    flight.remaining -= 1;
                    *phase = TRAVEL;
                }
            }
            Self::Charge {
                palette: color,
                radius,
                updates,
                target,
                travelling,
                velocity,
                ..
            } => {
                let motion = velocity.get_or_insert_with(|| {
                    std::array::from_fn(|i| (target[i] - center[i]) / (*updates).max(1) as f32)
                });
                if *updates >= 0 {
                    for (position, motion) in actor.position.iter_mut().zip(motion) {
                        *position += *motion;
                    }
                    *updates -= 1;
                }
                if *phase >= 2 {
                    return Ok(());
                }
                let spin = if clock.is_multiple_of(2) { -3. } else { 3. };
                for (recipe, diameter, variation, lifetime, alpha, rotation_speed, palette) in [
                    (crate::effect::ORB_SPRITE, *radius, 16, 2, 255, spin, None),
                    (
                        crate::effect::ORB_SPRITE,
                        *radius * 2,
                        16,
                        4,
                        224,
                        0.,
                        Some(*color as u16),
                    ),
                    (
                        crate::effect::ELECTRIC_ARC_SPRITE,
                        *radius / 2 * 5,
                        32,
                        9,
                        224,
                        spin,
                        Some(*color as u16),
                    ),
                ]
                .into_iter()
                .take(if clock.is_multiple_of(2) { 3 } else { 2 })
                {
                    let size = diameter as f32 + (crate::world::random(random) % variation) as f32;
                    let angle = (crate::world::random(random) % 256) as f32;
                    out.push(BillboardEffect {
                        recipe,
                        born,
                        lifetime,
                        palette,
                        owner: (!*travelling).then_some(owner),
                        position: actor.position,
                        size: [size; 2],
                        size_delta: -3.,
                        rotation: [0., 0., angle],
                        angular_velocity: [0., 0., rotation_speed],
                        rgba: [64, 64, 64, alpha],
                        fade: Fade::tail(lifetime),
                        ..Default::default()
                    });
                }
                *phase = if *travelling && *updates <= 0 { 2 } else { 1 };
            }
        }
        *age = age.saturating_add(1);
        Ok(())
    }
}
