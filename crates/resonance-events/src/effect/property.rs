//! Script changes become visible after the next particle update.
use super::{BillboardController, BillboardEffect, RotationOrder, SpriteOrientation};
use resonance_content::effect::VerticalAnchor;
use symphonia_constants::{EffectProperty as Key, ModelParticleProperty};

// Keep the native selector for infallible component writes. Bind selectors
// that need a checked conversion before queueing, even for an expired handle.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Change {
    Sprite(Key, i32),
    Anchor(VerticalAnchor),
    Order(RotationOrder),
    Model(ModelParticleProperty, i32),
}

impl Change {
    fn sprite(property: i32, value: i32) -> Result<Self, String> {
        let invalid = || format!("unsupported effect property {property}: {value}");
        let key = Key::try_from(property).map_err(|_| invalid())?;
        Ok(match key {
            Key::Fade if value != 8 => return Err(invalid()),
            Key::Anchor => Self::Anchor(match value {
                0 => VerticalAnchor::Center,
                4 => VerticalAnchor::Bottom,
                8 => VerticalAnchor::Top,
                _ => return Err("unsupported particle quad layout".into()),
            }),
            Key::RotationOrder => Self::Order(match value {
                0 => RotationOrder::Zyx,
                1 => RotationOrder::Zxy,
                2 => RotationOrder::Xyz,
                4 => RotationOrder::Xzy,
                8 => RotationOrder::Yxz,
                16 => RotationOrder::Yzx,
                _ => return Err("invalid particle rotation order".into()),
            }),
            _ => Self::Sprite(key, value),
        })
    }

    fn refraction(self) -> Result<(), String> {
        use Key::*;
        match self {
            Self::Order(_) => Ok(()),
            Self::Sprite(key, _)
                if (VelocityXPercent..=RotationZ).contains(&key) || (Red..=Blue).contains(&key) =>
            {
                Ok(())
            }
            _ => Err("refraction property is not implemented".into()),
        }
    }
}

// Both native property banks use the same motion units, axis ordering and
// flag masks. Their selector numbers and the normalization flag's name differ.
macro_rules! move_particle {
    ($p:ident, $key:ident: $bank:ident, $value:ident, $normalize:ident, $($special:tt)*) => {{
        use $bank::*;
        let scaled = $value as f32 / 100.;
        let axis = |first: $bank| usize::from($key.raw() - first.raw());
        match $key {
            VelocityXPercent | VelocityYPercent | VelocityZPercent => {
                $p.velocity[axis(VelocityXPercent)] = scaled
            }
            VelocityX | VelocityY | VelocityZ => $p.velocity[axis(VelocityX)] = $value as f32,
            SpinX | SpinY | SpinZ => $p.angular_velocity[axis(SpinX)] = scaled,
            RotationX | RotationY | RotationZ => $p.rotation[axis(RotationX)] = scaled,
            Speed => $p.speed = scaled,
            $normalize => $p.normalize_velocity = $value & 1 != 0,
            $($special)*
        }
    }};
}
pub(crate) use move_particle;

impl BillboardEffect {
    fn edit(&mut self, key: Key, value: i32, tick: u32) {
        use Key::*;
        let scaled = value as f32 / 100.;
        if let Some(BillboardController::Flutter(f)) = &mut self.controller {
            // Flutter controls change its fall, wind heading and turn interval.
            match key {
                VelocityZPercent | VelocityZ => {
                    let speed = if key == VelocityZ {
                        value as f32
                    } else {
                        scaled
                    };
                    f.fall_speed = if f.rising { -speed } else { speed };
                    return;
                }
                SpinY => {
                    f.heading = scaled;
                    return;
                }
                Growth => {
                    f.turn_after = scaled;
                    return;
                }
                k if (VelocityXPercent..=VelocityZ).contains(&k) => return,
                _ => {}
            }
        }
        let axis = |first: Key| usize::from(key.raw() - first.raw());
        move_particle!(self, key: Key, value, NormalizeVelocity,
            PositionX | PositionY | PositionZ => self.position[axis(PositionX)] = value as f32,
            Width | Height => self.size[axis(Width)] = value as f32,
            Red | Green | Blue => self.rgba[axis(Red)] = value as u8,
            Alpha if matches!(self.fade, super::Fade::Linear(delta) if delta != 0.) => {
                self.alpha_override = Some((self.born.max(tick + 1), value as u8));
            }
            Alpha => {
                if let super::Fade::Tail { after } = &mut self.fade {
                    *after = (*after).max((tick + 1).saturating_sub(self.born));
                }
                self.rgba[3] = value as u8;
            }
            Growth => self.size_delta = scaled,
            Orientation => self.orientation = match value {
                2 => SpriteOrientation::WorldYUp,
                _ if value & 1 == 0 => SpriteOrientation::World,
                _ => SpriteOrientation::Camera,
            },
            Blend => self.blend = Some(match value & 3 {
                3 => super::Blend::Previous,
                index => super::Blend::ALL[index as usize],
            }),
            Fade => {
                self.rgba[3] = self.alpha(tick + 1) as u8;
                self.fade = super::Fade::Proportional;
            }
            Fog => self.field_fog = value & 1 != 0,
            Anchor | RotationOrder => unreachable!("checked selector"),
        );
    }
}

impl super::Pool {
    pub(crate) fn set_particle_property(
        &mut self,
        tick: u32,
        model: bool,
        handle: i32,
        property: i32,
        value: i32,
    ) -> Result<(), String> {
        let (born, change) = if model {
            // Model writes ignore expired handles before interpreting the selector.
            let Some(p) = self.model_particles.get(&handle) else {
                return Ok(());
            };
            let key = ModelParticleProperty::try_from(property)
                .map_err(|_| format!("unsupported model-particle property {property}"))?;
            match key {
                ModelParticleProperty::Shading => return Ok(()), // explicit tint only
                ModelParticleProperty::Blend => {
                    super::Blend::try_from(value)?;
                }
                _ => {}
            }
            (p.born, Change::Model(key, value))
        } else {
            let change = Change::sprite(property, value)?;
            let born = if let Some(p) = self.refractions.get(&handle) {
                change.refraction()?;
                p.born
            } else if let Some(p) = self.billboards.get(&handle) {
                p.born
            } else {
                return Ok(());
            };
            (born, change)
        };
        // Constructor settings apply before presentation; changes to an already
        // presented particle apply after its following motion update.
        if tick < born || handle > self.particles_before_update {
            self.apply_effect_change(handle, tick, change);
        } else {
            self.effect_changes.push((handle, tick, change));
        }
        Ok(())
    }

    fn apply_effect_change(&mut self, handle: i32, tick: u32, change: Change) {
        use Change::*;
        if let Model(key, value) = change {
            if let Some(model) = self.model_particles.get_mut(&handle) {
                model.edit(key, value);
            }
        } else if let Some(p) = self.billboards.get_mut(&handle) {
            match change {
                Order(order) => p.rotation_order = order,
                Anchor(anchor) => p.anchor = anchor,
                Sprite(key, value) => p.edit(key, value, tick),
                Model(..) => unreachable!(),
            }
        } else if let Some(p) = self.refractions.get_mut(&handle) {
            match change {
                Order(order) => p.rotation_order = order,
                Sprite(key, value) => move_particle!(p, key: Key, value, NormalizeVelocity,
                    Growth => p.growth = value as f32 / 100.,
                    Red | Green | Blue => {
                        p.tint[usize::from(key.raw() - Red.raw())] = Some(value as u8);
                    }
                    _ => unreachable!("validated refraction property"),
                ),
                _ => unreachable!("validated refraction property"),
            }
        }
    }

    pub(crate) fn apply_effect_changes(&mut self) {
        for (handle, tick, change) in std::mem::take(&mut self.effect_changes) {
            self.apply_effect_change(handle, tick, change);
        }
    }
}
