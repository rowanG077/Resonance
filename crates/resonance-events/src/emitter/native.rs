//! Translate scenario constructors and properties into the live effect settings.
use super::{
    Emitter, Kind, Moving, PHASE_PROPERTY, ProjectileColor, Template,
    moving::{Appearance, Flight, Style},
    stream,
};
use crate::effect::BILLBOARD_LIMIT;
use symphonia_constants::{ActorProperty, EmitterRecipe};

macro_rules! setting {
    ($field:expr, $value:expr) => {
        setting!($field, $value, Ok::<i32, String>)
    };
    ($field:expr, $value:expr, $parse:expr) => {{
        let field = &mut $field;
        let previous = *field as i32;
        if let Some(value) = $value {
            *field = $parse(value)? as _;
        }
        Ok::<i32, String>(previous)
    }};
}

// The script slot, storage type and input rule form one declaration. Arrays
// list their slots in component order because several recipes interleave
// sizes and variations. State fields are never exposed to script writes.
macro_rules! parameters {
    ($name:ident { $($index:tt => $field:ident : $ty:ty $(=> $rule:ident)?,)+ }
        $(state { $($state:ident : $other:ty,)+ })?) => {
        #[derive(Debug, Clone, Default)]
        pub(super) struct $name {
            $(pub $field: $ty,)+
            $($(pub $state: $other,)+)?
        }
        impl $name {
            pub(super) fn property(&mut self, slot: usize, value: Option<i32>) -> Result<i32, String> {
                $(parameters!(@slot slot, value, self.$field, $index $(, $rule)?);)+
                Ok(0)
            }
        }
    };
    (@slot $slot:ident, $v:ident, $field:expr, [$($i:literal),+] $(, $rule:ident)?) => {
        if let Some(axis) = [$($i),+].iter().position(|&i| i == $slot) {
            return parameters!(@set $field[axis], $v $(, $rule)?);
        }
    };
    (@slot $slot:ident, $v:ident, $field:expr, $i:literal $(, $rule:ident)?) => {
        if $slot == $i {
            return parameters!(@set $field, $v $(, $rule)?);
        }
    };
    (@set $field:expr, $v:ident, flag) => { super::native::flag(&mut $field, $v) };
    (@set $field:expr, $v:ident, whole_degrees) => { super::native::whole_degrees(&mut $field, $v) };
    (@set $field:expr, $v:ident, duration) => { super::native::duration(&mut $field, $v) };
    (@set $field:expr, $v:ident, hundredths) => { super::native::scaled(&mut $field, $v, 100.) };
    (@set $field:expr, $v:ident $(, $rule:ident)?) => {
        setting!($field, $v $(, super::native::$rule)?)
    };
}

impl Emitter {
    pub fn from_native(a: &[i32], assets: super::Assets) -> Result<Self, String> {
        if a.len() != 18 {
            return Err("invalid emitter arguments".into());
        }
        let impact_texture = assets.textures[0];
        // Selectors 2 and 3 share the smoke variant of the fire emitter.
        let recipe = match a[5] {
            2 | 3 => EmitterRecipe::FireWithSmoke,
            id => EmitterRecipe::try_from(id).map_err(|_| format!("unsupported emitter {id}"))?,
        };
        use EmitterRecipe::*;
        let moving = |style| Kind::Moving(Moving::new(style));
        let kind = match recipe {
            SoftBurst => Kind::SoftBurst(Default::default()),
            Awakening => Kind::Awakening { size: 0. },
            ChargedRay => Kind::ChargedRay(Default::default()),
            Cylinder => Kind::Cylinder(super::planes::Cylinder {
                palette: 0,
                textures: [
                    assets.textures[0].ok_or("cylinder texture 0 is not bound")?,
                    assets.textures[1].ok_or("cylinder texture 1 is not bound")?,
                ],
            }),
            Sheet | BurstSheet => Kind::Sheet(super::planes::Sheet {
                burst: recipe == BurstSheet,
                ..Default::default()
            }),
            Gathering => Kind::Gathering(Default::default()),
            Seal => Kind::Seal(Default::default()),
            Contract => Kind::Contract(Default::default()),
            Burst => Kind::Burst(Default::default()),
            Mote => Kind::Mote(Default::default()),
            Column | ExpandingColumn => Kind::Column(super::column::Column {
                expands: recipe == ExpandingColumn,
                single_tick_stack: assets.single_tick_column_stacks,
                ..Default::default()
            }),
            Fire | FireWithSmoke => Kind::Fire {
                size: 0.,
                smoke: recipe != Fire,
            },
            Splash | Rain | ConvergingShafts | Spiral | Smoke | Flame | TargetedStars
            | Lightning | RisingSmoke | FilledStars | Stars | PlanarLights | Embers
            | RisingCircle | FilledSplash => Kind::Stream(stream::Stream::new(recipe)),
            Glow => Kind::Glow(Default::default()),
            Scatter => Kind::Scatter(Default::default()),
            Cloud => Kind::Scatter(super::scatter::Scatter::cloud()),
            Orbiting | ExpandingOrbit => Kind::Orbiting(super::orbiting::Orbiting {
                expanding: recipe == ExpandingOrbit,
                ..Default::default()
            }),
            Portal => Kind::Portal(Default::default()),
            RisingOrbs | DriftingOrbs | DestinationOrbs => {
                Kind::RisingOrbs(super::rays::RisingOrbs {
                    drifting: recipe != RisingOrbs,
                    alpha: 255,
                    fade: -1.,
                    field_fog: true,
                    destination: if recipe == DestinationOrbs {
                        Some(
                            assets
                                .rising_light_destination
                                .ok_or("light destination is not cooked")?,
                        )
                    } else {
                        None
                    },
                    ..Default::default()
                })
            }
            Crown => Kind::Crown(Default::default()),
            TravelWithAfterimages | Travel => {
                let settings = super::moving::Travel {
                    texture: impact_texture,
                    afterimages: recipe == TravelWithAfterimages,
                    ..Default::default()
                };
                moving(Flight::style(Appearance::Travel(settings)))
            }
            Charge => moving(Style::Charge {
                palette: 0,
                radius: 0,
                updates: 1,
                travelling: false,
            }),
            Quake => Kind::Quake,
            Shafts => Kind::Shafts(Default::default()),
            Convergence => Kind::Convergence(Default::default()),
            Aura => Kind::Aura {
                palette: 0,
                offset: 0.,
            },
            TwinTrail => Kind::TwinTrail {
                sprite: Template::new(61, Some(0.)),
                radius: 0.,
            },
            Ray => moving(Style::Ray {
                palette: 0,
                size: 0.,
            }),
            Bloom => Kind::Bloom(Default::default()),
            TwinGlow => Kind::TwinGlow(Default::default()),
            Explosion => Kind::Explosion(Default::default()),
            RadialSpray => Kind::RadialSpray { palette: 0 },
            Inward => Kind::Inward(Default::default()),
            Rising => Kind::Rising(Default::default()),
            Fireball => moving(Style::Fireball {
                size: 0.,
                updates: 1,
            }),
            AttachedTrail => Kind::AttachedTrail {
                sprite: Template::new(1, None),
                offset: 0.,
                interval: 1,
            },
            ModelTrail => moving(Style::Model(1)),
            ChargedTrail => moving(Flight::style(Appearance::Charged { size: 0., fade: 0. })),
            SparkFlash | Flash => Kind::Flash {
                sparks: recipe == SparkFlash,
                lifetime: 11,
            },
            LinearTrail => moving(Style::Linear(
                Template {
                    size_delta: -0.75,
                    ..Template::new(61, Some(0.))
                },
                1,
            )),
            Cardinal => Kind::Cardinal(Default::default()),
            VioletProjectile
            | PaletteProjectile
            | WhiteProjectile
            | ColorChangingProjectile
            | ColorChangingProjectileWithImpact => {
                let projectile = super::mote::Projectile {
                    completed_phase: match recipe {
                        PaletteProjectile => None,
                        ColorChangingProjectileWithImpact => Some(3),
                        _ => Some(2),
                    },
                    color: match recipe {
                        WhiteProjectile => ProjectileColor::White,
                        VioletProjectile => ProjectileColor::Violet,
                        PaletteProjectile => ProjectileColor::Selected(0),
                        _ => ProjectileColor::Changing { fade: 0. },
                    },
                    launch: [0.; 3],
                    texture: match recipe {
                        WhiteProjectile => {
                            Some(impact_texture.ok_or("projectile impact texture is not bound")?)
                        }
                        ColorChangingProjectileWithImpact => impact_texture,
                        _ => None,
                    },
                };
                Kind::Mote(super::mote::Mote {
                    projectile: Some(projectile),
                    ..Default::default()
                })
            }
        };
        let mut emitter = Self {
            kind,
            phase: 0,
            age: 0,
        };
        for (slot, &value) in a[8..].iter().enumerate() {
            emitter.property(
                i32::from(ActorProperty::EmitterParameter0) + slot as i32,
                Some(value),
            )?;
        }
        Ok(emitter)
    }

    pub fn property(&mut self, property: i32, value: Option<i32>) -> Result<i32, String> {
        if property == PHASE_PROPERTY {
            return self.phase_property(value);
        }
        const FIRST_PARAMETER: i32 = ActorProperty::EmitterParameter0.raw() as i32;
        let Some(slot @ 0..10) = property
            .checked_sub(FIRST_PARAMETER)
            .and_then(|i| usize::try_from(i).ok())
        else {
            return Ok(0);
        };
        match &mut self.kind {
            Kind::Moving(motion) => motion.property(slot, value),
            Kind::SoftBurst(p) => p.property(slot, value),
            Kind::Awakening { size } | Kind::Fire { size, .. } => match slot {
                0 => setting!(*size, value, NONNEGATIVE),
                _ => Ok(0),
            },
            Kind::ChargedRay(p) => p.property(slot, value),
            Kind::Cylinder(p) => p.property(slot, value),
            Kind::Sheet(p) => p.property(slot, value),
            Kind::RadialSpray { palette: color } => match slot {
                0 => setting!(*color, value, PALETTE_INDEX),
                _ => Ok(0),
            },
            Kind::Explosion(p) => p.property(slot, value),
            Kind::TwinGlow(p) => p.property(slot, value),
            Kind::Flash { sparks, lifetime } => {
                if *sparks && slot == 0 {
                    duration(lifetime, value)
                } else {
                    Ok(0)
                }
            }
            Kind::Burst(p) => p.property(slot, value),
            Kind::Mote(mote) => match (&mut mote.projectile, slot) {
                (_, 0) => setting!(mote.curvature, value),
                (None, 1) => setting!(mote.size, value),
                (Some(p), 1) => match &mut p.color {
                    ProjectileColor::Selected(color) => setting!(*color, value, PALETTE_INDEX),
                    _ => setting!(mote.size, value, NONNEGATIVE),
                },
                (Some(p), 2) if matches!(p.color, ProjectileColor::Selected(_)) => {
                    setting!(mote.size, value, NONNEGATIVE)
                }
                (Some(p), 3) => match &mut p.color {
                    ProjectileColor::Changing { fade } => scaled(fade, value, 16.),
                    _ => Ok(0),
                },
                (_, 4..=6) => setting!(mote.target[slot - 4], value),
                (Some(p), 7..=9) => setting!(p.launch[slot - 7], value),
                _ => Ok(0),
            },
            Kind::Gathering(p) => p.property(slot, value),
            Kind::Column(p) => p.property(slot, value),
            Kind::Contract(p) => p.property(slot, value),
            Kind::Seal(p) => p.property(slot, value),
            Kind::Stream(stream) => stream.property(slot, value),
            Kind::TwinTrail { sprite, radius, .. } => match slot {
                0 => setting!(sprite.palette, value, PALETTE),
                1 => setting!(*radius, value),
                2 => setting!(sprite.diameter, value),
                3 => {
                    let old = i32::from(sprite.alpha) * 16;
                    if let Some(v) = value {
                        sprite.alpha = (v / 16).clamp(0, 255) as u8;
                    }
                    Ok(old)
                }
                4 => linear_fade(sprite, value, 16.),
                _ => Ok(0),
            },
            Kind::AttachedTrail {
                sprite,
                offset,
                interval,
                ..
            } => match slot {
                0 => setting!(sprite.palette, value, PALETTE),
                1 => setting!(*offset, value),
                2 => duration(&mut sprite.lifetime, value),
                3 => setting!(sprite.diameter, value),
                4 => setting!(sprite.alpha, value, ALPHA),
                5 => fades(sprite, value),
                6 => setting!(sprite.size_delta, value),
                7 => setting!(*interval, value, POSITIVE),
                8 => {
                    if value.is_some_and(|v| !matches!(v, 0 | 1)) {
                        return Err("invalid sprite orientation".into());
                    }
                    flag(&mut sprite.world, value)
                }
                _ => Ok(0),
            },
            Kind::RisingOrbs(s) => match slot {
                0 => setting!(
                    s.palette,
                    value,
                    if s.drifting { PALETTE } else { PALETTE_INDEX }
                ),
                1 => setting!(s.radius, value, NONNEGATIVE),
                2 => setting!(s.size, value),
                3 => setting!(s.variation, value, AT_LEAST_ONE),
                4 if s.destination.is_some() => flag(&mut s.field_fog, value),
                5 => setting!(s.speed_variation, value, AT_LEAST_ONE),
                6 if s.destination.is_some() => setting!(s.alpha, value, ALPHA),
                7 if s.destination.is_some() => {
                    let previous = s.fade as i32;
                    if let Some(v) = value {
                        s.fade = v.wrapping_mul(16) as i16 as f32 / 16.;
                    }
                    Ok(previous)
                }
                8 => setting!(s.interval, value, AT_LEAST_ONE),
                9 => {
                    let old = i32::from(!s.preserve_particles);
                    if let Some(v) = value {
                        s.preserve_particles = !s.drifting && v != 1;
                    }
                    Ok(old)
                }
                _ => Ok(0),
            },
            Kind::Crown(p) => p.property(slot, value),
            Kind::Bloom(p) => p.property(slot, value),
            Kind::Shafts(p) => p.property(slot, value),
            Kind::Convergence(p) => p.property(slot, value),
            Kind::Aura {
                palette: color,
                offset,
                ..
            } => match slot {
                0 => setting!(*color, value, PALETTE),
                1 => setting!(*offset, value),
                _ => Ok(0),
            },
            Kind::Glow(p) => p.property(slot, value),
            Kind::Portal(p) => p.property(slot, value),
            Kind::Orbiting(p) => p.property(slot, value),
            Kind::Scatter(s) if s.cloud.is_some() => {
                let cloud = s.cloud.as_mut().unwrap();
                match slot {
                    0 => setting!(s.palette, value, PALETTE_GROUP),
                    1..=2 => setting!(s.size[slot - 1], value),
                    3..=4 => setting!(s.lifetime[slot - 3], value, NONNEGATIVE),
                    5..=6 => setting!(cloud.alpha[slot - 5], value, NONNEGATIVE),
                    7..=8 => scaled(
                        &mut cloud.fade[slot - 7],
                        value.map(|v| i32::from(v as i16)),
                        16.,
                    ),
                    9 => flag(&mut cloud.cleanup, value),
                    _ => Ok(0),
                }
            }
            Kind::Scatter(s) => match slot {
                0 => setting!(s.palette, value, |v| bounded(
                    v,
                    0,
                    super::scatter::MAX_PALETTE
                )),
                1 => setting!(s.size[0], value),
                2 => setting!(s.variation[0], value, AT_LEAST_ONE),
                3 => setting!(s.size[1], value),
                4 => setting!(s.variation[1], value, AT_LEAST_ONE),
                5..=6 => duration(&mut s.lifetime[slot - 5], value),
                _ => Ok(0),
            },
            Kind::Inward(p) => p.property(slot, value),
            Kind::Rising(p) => p.property(slot, value),
            Kind::Cardinal(p) => p.property(slot, value),
            Kind::Quake => Ok(0),
        }
    }

    fn phase_property(&mut self, value: Option<i32>) -> Result<i32, String> {
        let previous = match &mut self.kind {
            Kind::Awakening { size } => {
                if value == Some(1) {
                    *size = 0.;
                }
                setting!(self.phase, value, |v| bounded(v, 0, 4))
            }
            Kind::Gathering(g) => {
                use super::gathering::Phase::*;
                stage(
                    &mut g.phase,
                    value,
                    "gathering",
                    &[Gathering, Charging(g.delay), Release, Done],
                )
            }
            Kind::Seal(s) => {
                use super::seal::Phase::*;
                stage(
                    &mut s.phase,
                    value,
                    "seal",
                    &[Idle, Release, Pulsing, Collapse, Done],
                )
            }
            Kind::Column(c) => {
                use super::column::Phase::*;
                stage(
                    &mut c.phase,
                    value,
                    "column",
                    &[Stacked, Releasing(0), Done],
                )
            }
            Kind::Contract(c) => {
                use super::contract::Phase::*;
                stage(
                    &mut c.phase,
                    value,
                    "contraction",
                    &[Contracting, Waiting, Release, Done],
                )
            }
            _ => setting!(self.phase, value, |v| bounded(v, 0, 4)),
        }?;
        if let Some(value) = value {
            self.age = 0;
            if value == 0 {
                match &mut self.kind {
                    Kind::Moving(motion) => motion.velocity = None,
                    Kind::Mote(mote) => mote.path = None,
                    Kind::Contract(c) => c.batches = 0,
                    Kind::Stream(stream) => {
                        if let stream::Shape::Smoke(p) = &mut stream.shape
                            && p.alpha_variation.is_none()
                        {
                            p.emitted = 0;
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(previous)
    }
}

// Script slots select a phase, never the counter carried by its active
// variant. A write starts a fresh counter, including a write of the same slot.
fn stage<T: Copy>(
    phase: &mut T,
    value: Option<i32>,
    kind: &str,
    stages: &[T],
) -> Result<i32, String> {
    let current = std::mem::discriminant(phase);
    let previous = stages
        .iter()
        .position(|v| std::mem::discriminant(v) == current)
        .unwrap();
    if let Some(value) = value {
        *phase = *stages
            .get(value as usize)
            .ok_or_else(|| format!("invalid {kind} phase"))?;
    }
    Ok(previous as i32)
}

impl Moving {
    fn property(&mut self, slot: usize, value: Option<i32>) -> Result<i32, String> {
        use Style::*;
        match (&mut self.style, slot) {
            (Model(n), 1) | (Linear(_, n), 2) => setting!(*n, value, NONNEGATIVE),
            (Linear(sprite, _), 0) => setting!(sprite.palette, value, PALETTE_INDEX),
            (Linear(sprite, _), 1) => setting!(sprite.diameter, value),
            (Linear(sprite, _), 3) => linear_fade(sprite, value, 1.),
            // Linear trails keep exposing launch coordinates. The other
            // straight paths expose the displacement once flight begins.
            (Linear(..), 4..=6) => setting!(self.target[slot - 4], value),
            (_, 4..=6) => setting!(
                self.velocity.as_mut().unwrap_or(&mut self.target)[slot - 4],
                value
            ),
            (Ray { palette: p, .. } | Charge { palette: p, .. }, 0) => {
                setting!(*p, value, PALETTE_INDEX)
            }
            (Ray { size, .. }, 1) => setting!(*size, value),
            (Fireball { size, .. }, 0) => setting!(*size, value, NONNEGATIVE),
            (Charge { updates, .. } | Fireball { updates, .. }, 1) => {
                setting!(*updates, value, POSITIVE)
            }
            (Charge { travelling, .. }, 2) => flag(travelling, value),
            (Charge { radius, .. }, 3) => setting!(*radius, value),
            (Flight(f), _) => match &mut f.appearance {
                Appearance::Charged { size, fade } => match slot {
                    1 => setting!(*size, value),
                    3 => setting!(*fade, value),
                    _ => Ok(0),
                },
                Appearance::Travel(t) => t.property(slot, value),
            },
            _ => Ok(0),
        }
    }
}

impl stream::Stream {
    fn property(&mut self, slot: usize, value: Option<i32>) -> Result<i32, String> {
        use stream::Shape::*;
        let sprite = &mut self.sprite;
        match (&mut self.shape, slot) {
            (Lightning | Splash { .. } | Stars { .. }, 0) | (Flame { .. }, 1) => {
                setting!(sprite.palette, value, PALETTE_INDEX)
            }
            (TargetedStars(_), 0) => setting!(sprite.palette, value, PALETTE_GROUP),
            (PlanarLights(_) | Embers, 0)
            | (Splash { .. } | TargetedStars(_), 1)
            | (Lightning, 2) => setting!(self.radius, value, NONNEGATIVE),
            (PlanarLights(_) | Stars { .. }, 3)
            | (RisingCircle { .. } | Embers, 2)
            | (TargetedStars(_), 7)
            | (Splash { .. }, 9)
            | (Smoke(_), 6) => setting!(self.variation, value, NONNEGATIVE),
            (PlanarLights(_), 6) | (Splash { .. }, 3) | (Stars { .. }, 8) => {
                setting!(self.interval, value, POSITIVE)
            }
            (PlanarLights(_) | Stars { .. } | TargetedStars(_), 2)
            | (RisingCircle { .. } | Embers, 1)
            | (Splash { .. } | Smoke(_), 5) => setting!(sprite.diameter, value),
            (PlanarLights(_) | Lightning, 1)
            | (Splash { .. }, 2)
            | (TargetedStars(_), 3)
            | (Stars { filled: true, .. }, 4)
            | (Stars { filled: false, .. }, 7) => duration(&mut sprite.lifetime, value),
            (PlanarLights(_), 4)
            | (Splash { .. } | Stars { filled: true, .. }, 6)
            | (Smoke(_), 7) => setting!(sprite.alpha, value, ALPHA),
            (PlanarLights(_), 5) => optional_fade(sprite, value, 16),
            (PlanarLights(spin), 7) => setting!(*spin, value),
            (RisingCircle { radius, .. }, 0) => setting!(*radius, value),
            (RisingCircle { .. }, 3) => setting!(self.interval, value, NONNEGATIVE),
            (RisingCircle { jitter, .. }, 4) => setting!(*jitter, value, NONNEGATIVE),
            (Flame { size, .. }, 0) => setting!(*size, value, NONNEGATIVE),
            (Flame { tint, .. }, 2..=4) => setting!(tint[slot - 2], value),
            (Flame { cleanup, .. }, 9) => flag(cleanup, value),
            (Splash { angle, .. }, 4) => setting!(*angle, value, POSITIVE),
            (Splash { rise, .. }, 7) => setting!(*rise, value),
            (Splash { speed, .. }, 8) => setting!(*speed, value),
            (Stars { radius, .. }, 1) => setting!(*radius, value, NONNEGATIVE),
            (
                Stars {
                    speed_variation,
                    filled,
                    ..
                },
                5,
            ) => {
                let old = setting!(*speed_variation, value, NONNEGATIVE)?;
                if !*filled {
                    sprite.alpha = (*speed_variation).min(255) as u8;
                }
                Ok(old)
            }
            (Stars { filled: false, .. }, 6) => fades(sprite, value),
            (Stars { filled: true, .. }, 7) => optional_fade(sprite, value, 1),
            (TargetedStars(target), 4..=6) => setting!(target[slot - 4], value),
            (Smoke(p), 0) => setting!(p.limit, value, NONNEGATIVE),
            (Smoke(p), 1) if p.alpha_variation.is_some() => duration(&mut sprite.lifetime, value),
            (Smoke(p), 1) => setting!(p.count, value, POSITIVE),
            (Smoke(p), 2..=3) => setting!(p.radius[slot - 2], value, NONNEGATIVE),
            (Smoke(p), 4) => setting!(p.height_step, value),
            (Smoke(p), 8) if p.alpha_variation.is_some() => {
                setting!(*p.alpha_variation.as_mut().unwrap(), value, NONNEGATIVE)
            }
            (Smoke(p), 9) if p.alpha_variation.is_none() => linear_fade(sprite, value, 1.),
            _ => Ok(0),
        }
    }
}

fn optional_fade(sprite: &mut Template, value: Option<i32>, units: i32) -> Result<i32, String> {
    let previous = sprite.fade.unwrap_or(0.) as i32;
    if let Some(v) = value {
        sprite.fade = (v != 0).then(|| v.wrapping_mul(units) as i16 as f32 / units as f32);
    }
    Ok(previous)
}

pub(super) fn whole_degrees(field: &mut f32, value: Option<i32>) -> Result<i32, String> {
    let old = (*field * 100.) as i32;
    if let Some(v) = value {
        *field = (v / 100) as f32;
    }
    Ok(old)
}
pub(super) fn flag(field: &mut bool, value: Option<i32>) -> Result<i32, String> {
    let previous = i32::from(*field);
    if let Some(v) = value {
        *field = v != 0;
    }
    Ok(previous)
}
pub(super) fn scaled(field: &mut f32, value: Option<i32>, divisor: f32) -> Result<i32, String> {
    let previous = (*field * divisor) as i32;
    if let Some(v) = value {
        *field = v as f32 / divisor;
    }
    Ok(previous)
}
pub(super) fn duration(field: &mut u32, value: Option<i32>) -> Result<i32, String> {
    let previous = field.saturating_sub(1) as i32;
    if let Some(v) = value {
        *field = NONNEGATIVE(v)? as u32 + 1;
    }
    Ok(previous)
}
fn fades(sprite: &mut Template, value: Option<i32>) -> Result<i32, String> {
    let previous = i32::from(sprite.fade.is_none());
    if let Some(v) = value {
        sprite.fade = (v == 0).then_some(0.);
    }
    Ok(previous)
}
fn linear_fade(sprite: &mut Template, value: Option<i32>, divisor: f32) -> Result<i32, String> {
    let fade = sprite.fade.as_mut().expect("linear trail");
    scaled(fade, value.map(|v| i32::from(v as i16)), divisor)
}

pub(super) fn bounded(value: i32, min: i32, max: i32) -> Result<i32, String> {
    (min..=max)
        .contains(&value)
        .then_some(value)
        .ok_or_else(|| "invalid emitter settings".into())
}
// Constructor and runtime writes share both the rejection bounds and
// the handful of native slots that clamp or wrap instead.
type Rule = fn(i32) -> Result<i32, String>;
const COLORS: i32 = resonance_content::effect::FIELD_PALETTE_COLORS as i32;
pub(super) const COUNT: Rule = |v| bounded(v, 0, BILLBOARD_LIMIT as i32);
pub(super) const CARDINAL_COUNT: Rule = |v| bounded(v, 0, 4);
pub(super) const POSITIVE: Rule = |v| bounded(v, 1, i32::MAX);
pub(super) const NONNEGATIVE: Rule = |v| bounded(v, 0, i32::MAX);
pub(super) const BYTE: Rule = |v| bounded(v, 0, 255);
pub(super) const PALETTE: Rule = |v| bounded(v, 0, 108);
pub(super) const PALETTE_INDEX: Rule = |v| bounded(v, 0, COLORS - 1);
pub(super) const PALETTE_GROUP: Rule = |v| bounded(v, 0, COLORS - 4);
pub(super) const AT_LEAST_ONE: Rule = |v| Ok(v.max(1));
pub(super) const AT_LEAST_ZERO: Rule = |v| Ok(v.max(0));
pub(super) const ALPHA: Rule = |v| Ok(v.clamp(0, 255));
pub(super) const CLUSTER: Rule = |v| Ok(v.clamp(1, 100));
pub(super) const SIGNED_SHORT: Rule = |v| Ok(i32::from(v as i16));
pub(super) const MAGNITUDE: Rule = |v| Ok(v.unsigned_abs() as i32);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn emitters_reject_invalid_palettes_without_losing_their_settings() {
        for (preset, maximum) in [(13, 106), (26, 108), (27, 109), (36, 106), (49, 106)] {
            let mut args = [0; 18];
            args[5] = preset;
            args[8] = 33;
            let mut emitter = Emitter::from_native(&args, Default::default()).unwrap();
            for palette in [-1, maximum + 1, i32::MAX] {
                args[8] = palette;
                assert!(Emitter::from_native(&args, Default::default()).is_err());
                assert!(emitter.property(113, Some(palette)).is_err());
                assert_eq!(emitter.property(113, None).unwrap(), 33);
            }
            emitter.property(113, Some(maximum)).unwrap();
            let mut actor = crate::Actor::empty([0.; 3]);
            let mut random = 1;
            let mut output = super::super::Births::default();
            for tick in 0..30 {
                emitter
                    .step(
                        (500, [0.; 3]),
                        &mut actor,
                        tick,
                        tick,
                        [0.; 3],
                        &mut random,
                        &mut output,
                    )
                    .unwrap();
            }
            let mut world = crate::GameWorld::default();
            for birth in output.items {
                if let super::super::Birth::Sprite(particle, _) = birth {
                    world.emit_billboard(particle).unwrap();
                }
            }
        }
    }

    #[test]
    fn stationary_column_layers_follow_the_authored_overlap() -> Result<(), String> {
        for recipe in [EmitterRecipe::Column, EmitterRecipe::ExpandingColumn] {
            let id = i32::from(recipe.raw());
            for (single_tick_column_stacks, layers) in [(false, 120), (true, 60)] {
                let mut world = crate::GameWorld::default();
                let mut actor = crate::Actor::empty([0.; 3]);
                actor.emitter = Some(Emitter::from_native(
                    &[500, 0, 0, 0, 0, id, 0, 0, 48, 250, 60, 15, 0, 4, 0, 0, 0, 0],
                    crate::emitter::Assets {
                        single_tick_column_stacks,
                        ..Default::default()
                    },
                )?);
                world.insert_actor(500, actor);
                let resources = crate::ResourceLibrary::default();
                for tick in 0..2 {
                    world.tick = tick;
                    world.step_billboards(tick);
                    world.step_emitter(500, &resources)?;
                }
                assert_eq!(world.billboards.len(), layers);
                assert!(world.billboards.values().all(|disc| disc.rgba[3] == 15));
            }
        }
        Ok(())
    }

    #[test]
    fn changing_seal_opacity_preserves_its_descent() {
        let mut emitter = Emitter::from_native(
            &[
                500, 0, 0, 0, 0, 31, 0, 0, 33, 20, 60, 1, 10, 20, 20, 255, 0, 0,
            ],
            Default::default(),
        )
        .unwrap();
        let mut actor = crate::Actor::empty([0.; 3]);
        actor.set_movement_speed(-2.);
        let mut random = 1;
        let mut output = super::super::Births::default();
        for tick in 0..=5 {
            if tick == 2 {
                emitter.property(120, Some(128)).unwrap();
            }
            emitter
                .step(
                    (500, actor.position),
                    &mut actor,
                    tick,
                    tick,
                    [0.; 3],
                    &mut random,
                    &mut output,
                )
                .unwrap();
        }
        assert_eq!(actor.position, [0., 0., -48.]);
        let super::super::Birth::Sprite(particle, _) = output.items.last().unwrap() else {
            panic!("expected a descending sprite");
        };
        assert_eq!(particle.rgba[3], 128);
    }

    #[test]
    fn invalid_count_updates_leave_a_usable_emitter() {
        let mut emitter = Emitter::from_native(
            &[500, 0, 0, 0, 0, 60, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            Default::default(),
        )
        .unwrap();
        for count in [-1, 5, i32::MAX] {
            assert!(emitter.property(113, Some(count)).is_err());
            assert_eq!(emitter.property(113, None).unwrap(), 4);
        }
    }
}
