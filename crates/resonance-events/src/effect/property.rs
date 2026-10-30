//! Script changes become visible after the next particle update.
use super::{BillboardController, BillboardEffect, Blend, Fade, RotationOrder, SpriteOrientation};
use resonance_content::effect::VerticalAnchor;

#[derive(Debug, Clone)]
pub(crate) enum Change {
    Sprite(Property),
    Model(crate::model_particle::Property),
}

#[derive(Debug, Clone)]
pub(crate) enum Property {
    Position(usize, f32),
    Velocity(usize, f32),
    Size(usize, f32),
    Color(usize, u8),
    Spin(usize, f32),
    Growth(f32),
    Speed(f32),
    NormalizeVelocity(bool),
    Rotation(usize, f32),
    RotationOrder(RotationOrder),
    Orientation(SpriteOrientation),
    Blend(Option<Blend>),
    ProportionalFade,
    Anchor(VerticalAnchor),
    Fog(bool),
}

impl Property {
    fn decode(property: i32, value: i32) -> Result<Self, String> {
        let scaled = value as f32 / 100.;
        use symphonia_constants::EffectProperty as Key;
        let index = |first: Key| (property - i32::from(first)) as usize;
        Ok(match Key::try_from(property) {
            Ok(Key::PositionX | Key::PositionY | Key::PositionZ) => {
                Self::Position(index(Key::PositionX), value as f32)
            }
            Ok(Key::Width | Key::Height) => Self::Size(index(Key::Width), value as f32),
            Ok(Key::Red | Key::Green | Key::Blue | Key::Alpha) => {
                Self::Color(index(Key::Red), value as u8)
            }
            Ok(Key::VelocityXPercent | Key::VelocityYPercent | Key::VelocityZPercent) => {
                Self::Velocity(index(Key::VelocityXPercent), scaled)
            }
            Ok(Key::SpinX | Key::SpinY | Key::SpinZ) => Self::Spin(index(Key::SpinX), scaled),
            Ok(Key::Growth) => Self::Growth(scaled),
            Ok(Key::Speed) => Self::Speed(scaled),
            Ok(Key::NormalizeVelocity) => Self::NormalizeVelocity(value & 1 != 0),
            Ok(Key::VelocityX | Key::VelocityY | Key::VelocityZ) => {
                Self::Velocity(index(Key::VelocityX), value as f32)
            }
            Ok(Key::RotationX | Key::RotationY | Key::RotationZ) => {
                Self::Rotation(index(Key::RotationX), scaled)
            }
            Ok(Key::Orientation) => Self::Orientation(match value {
                2 => SpriteOrientation::WorldYUp,
                _ if value & 1 == 0 => SpriteOrientation::World,
                _ => SpriteOrientation::Camera,
            }),
            Ok(Key::Blend) => Self::Blend(if value & 3 == 3 {
                Some(Blend::Previous)
            } else {
                Some(value.try_into()?)
            }),
            Ok(Key::Fade) if value == 8 => Self::ProportionalFade,
            Ok(Key::Anchor) => Self::Anchor(match value {
                0 => VerticalAnchor::Center,
                4 => VerticalAnchor::Bottom,
                8 => VerticalAnchor::Top,
                _ => return Err("unsupported particle quad layout".into()),
            }),
            Ok(Key::Fog) => Self::Fog(value & 1 != 0),
            Ok(Key::RotationOrder) => Self::RotationOrder(match value {
                0 => RotationOrder::Zyx,
                1 => RotationOrder::Zxy,
                2 => RotationOrder::Xyz,
                4 => RotationOrder::Xzy,
                8 => RotationOrder::Yxz,
                16 => RotationOrder::Yzx,
                _ => return Err("invalid particle rotation order".into()),
            }),
            _ => return Err(format!("unsupported effect property {property}: {value}")),
        })
    }

    fn apply(self, effect: &mut BillboardEffect, tick: u32) {
        if let Some(BillboardController::Flutter(flutter)) = &mut effect.controller {
            // Flutter controls change its fall, wind heading and turn interval.
            match self {
                Self::Velocity(2, value) => {
                    flutter.fall_speed = if flutter.rising { -value } else { value };
                    return;
                }
                Self::Spin(1, value) => {
                    flutter.heading = value;
                    return;
                }
                Self::Growth(value) => {
                    flutter.turn_after = value;
                    return;
                }
                Self::Velocity(..)
                | Self::Spin(..)
                | Self::Speed(..)
                | Self::NormalizeVelocity(..) => return,
                _ => {}
            }
        }
        match self {
            Self::Position(axis, value) => effect.position[axis] = value,
            Self::Velocity(axis, value) => effect.velocity[axis] = value,
            Self::Size(axis, value) => effect.size[axis] = value,
            Self::Color(3, value) if matches!(effect.fade, Fade::Linear(delta) if delta != 0.) => {
                effect.alpha_override = Some((effect.born.max(tick + 1), value));
            }
            Self::Color(3, value) => {
                if let Fade::Tail { after } = &mut effect.fade {
                    *after = (*after).max((tick + 1).saturating_sub(effect.born));
                }
                effect.rgba[3] = value;
            }
            Self::Color(channel, value) => effect.rgba[channel] = value,
            Self::Spin(axis, value) => effect.angular_velocity[axis] = value,
            Self::Growth(value) => effect.size_delta = value,
            Self::Speed(value) => effect.speed = value,
            Self::NormalizeVelocity(value) => effect.normalize_velocity = value,
            Self::Rotation(axis, value) => effect.rotation[axis] = value,
            Self::RotationOrder(value) => effect.rotation_order = value,
            Self::Orientation(value) => effect.orientation = value,
            Self::Blend(value) => effect.blend = value,
            Self::ProportionalFade => {
                effect.rgba[3] = effect.alpha(tick + 1) as u8;
                effect.fade = Fade::Proportional;
            }
            Self::Anchor(value) => effect.anchor = value,
            Self::Fog(value) => effect.field_fog = value,
        }
    }
}

impl crate::GameWorld {
    pub(crate) fn set_effect_property(
        &mut self,
        handle: i32,
        property: i32,
        value: i32,
    ) -> Result<(), String> {
        let change = Property::decode(property, value)?;
        let born = if let Some(effect) = self.refractions.get(&handle) {
            if !matches!(
                change,
                Property::Growth(_)
                    | Property::Color(0..=2, _)
                    | Property::Rotation(_, _)
                    | Property::Spin(_, _)
                    | Property::Velocity(_, _)
                    | Property::Speed(_)
                    | Property::NormalizeVelocity(_)
                    | Property::RotationOrder(_)
            ) {
                return Err("refraction property is not implemented".into());
            }
            effect.born
        } else if let Some(effect) = self.billboards.get(&handle) {
            effect.born
        } else {
            return Ok(());
        };
        self.queue_effect_change(handle, born, Change::Sprite(change));
        Ok(())
    }

    pub(crate) fn queue_effect_change(&mut self, handle: i32, born: u32, change: Change) {
        // Constructor settings apply before presentation; changes to an already
        // presented particle apply after its following motion update.
        if self.tick < born || handle > self.particles_before_update {
            self.apply_effect_change(handle, self.tick, change);
        } else {
            self.effect_changes.push((handle, self.tick, change));
        }
    }

    fn apply_effect_change(&mut self, handle: i32, tick: u32, change: Change) {
        match change {
            Change::Sprite(change) => {
                if let Some(effect) = self.billboards.get_mut(&handle) {
                    change.apply(effect, tick);
                } else if let Some(effect) = self.refractions.get_mut(&handle) {
                    match change {
                        Property::Growth(value) => effect.growth = value,
                        Property::Color(channel, value) => effect.tint[channel] = Some(value),
                        Property::Velocity(axis, value) => effect.velocity[axis] = value,
                        Property::Speed(value) => effect.speed = value,
                        Property::NormalizeVelocity(value) => effect.normalize_velocity = value,
                        Property::Rotation(axis, value) => effect.rotation[axis] = value,
                        Property::RotationOrder(value) => effect.rotation_order = value,
                        Property::Spin(axis, value) => effect.angular_velocity[axis] = value,
                        _ => unreachable!("validated refraction property"),
                    }
                }
            }
            Change::Model(change) => {
                if let Some(particle) = self.model_particles.get_mut(&handle) {
                    change.apply(particle);
                }
            }
        }
    }

    pub(crate) fn apply_effect_changes(&mut self) {
        for (handle, tick, change) in std::mem::take(&mut self.effect_changes) {
            self.apply_effect_change(handle, tick, change);
        }
    }
}
