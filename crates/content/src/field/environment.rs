//! Automatic field atmosphere and scenery lighting, independent of scenario emitters.
use super::RenderValue;
use crate::effect::SpriteRecipe;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
mod document;
pub use document::{EnvironmentDefaults, EnvironmentDocument};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldEnvironment {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub particles: Vec<AmbientParticles>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wind: Option<FieldWind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heat_haze: Option<HeatHaze>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lights: Option<SceneryLighting>,
}
impl FieldEnvironment {
    pub fn is_empty(&self) -> bool {
        self.particles.is_empty()
            && self.wind.is_none()
            && self.heat_haze.is_none()
            && self.lights.is_none()
    }
    pub fn textures(&self) -> impl Iterator<Item = &String> {
        self.particles
            .iter()
            .map(|p| &p.sprite.texture)
            .chain(self.heat_haze.iter().map(|h| &h.sprite.texture))
    }
    pub fn validate(&self) -> Result<()> {
        for particle in &self.particles {
            particle.gate.validate()?;
            particle.sprite.validate()?;
            match &particle.emission {
                AmbientEmission::Drifting {
                    interval_ticks,
                    lifetime_ticks,
                    spawn_position,
                    spawn_step,
                    spawn_counts,
                    velocity_per_tick,
                    size,
                    ..
                } => ensure!(
                    *interval_ticks > 0
                        && *lifetime_ticks > 0
                        && *lifetime_ticks <= 65_536
                        && spawn_counts.iter().all(|n| *n > 0)
                        && spawn_position
                            .iter()
                            .chain(spawn_step)
                            .chain(velocity_per_tick)
                            .chain(size)
                            .all(|v| v.is_finite())
                        && size.iter().all(|v| *v > 0.),
                    "invalid drifting field particles"
                ),
                AmbientEmission::Fire { position, size } => ensure!(
                    position.iter().all(|v| v.is_finite()) && size.is_finite() && *size > 0.,
                    "invalid ambient fire"
                ),
                AmbientEmission::Snow {
                    count,
                    horizontal_offsets,
                    spawn_height,
                    fall_speed_per_tick,
                    size,
                    fog_range,
                    ..
                } => ensure!(
                    *count > 0
                        && *count <= 4096
                        && horizontal_offsets[0] <= horizontal_offsets[1]
                        && i64::from(horizontal_offsets[1]) - i64::from(horizontal_offsets[0])
                            < i64::from(u32::MAX)
                        && spawn_height.is_finite()
                        && *spawn_height > 0.
                        && fall_speed_per_tick[0] > 0
                        && fall_speed_per_tick[0] <= fall_speed_per_tick[1]
                        && size.is_finite()
                        && *size > 0.
                        && fog_range.iter().all(|v| v.is_finite())
                        && fog_range[0] < fog_range[1],
                    "invalid field snow"
                ),
            }
        }
        if let Some(wind) = &self.wind {
            wind.gate.validate()?;
            ensure!(
                wind.count > 0 && wind.first.iter().chain(&wind.step).all(|v| v.is_finite()),
                "invalid field wind"
            );
        }
        if let Some(haze) = &self.heat_haze {
            haze.gate.validate()?;
            haze.sprite.validate()?;
            ensure!(
                haze.scroll_per_tick.is_finite()
                    && haze.rotation_degrees.is_finite()
                    && haze.scale.is_finite()
                    && haze.scale > 0.,
                "invalid field heat haze"
            );
        }
        if let Some(lights) = &self.lights {
            lights.gate.validate()?;
            lights.target.validate()?;
            ensure!(
                !lights.lights.is_empty()
                    && lights.lights.len() <= 2
                    && lights.attenuation.iter().all(|v| v.is_finite() && *v >= 0.)
                    && lights.attenuation.iter().any(|v| *v > 0.),
                "invalid scenery lighting"
            );
            for light in &lights.lights {
                light.actor.validate()?;
                ensure!(
                    light.height.is_finite() && light.intensity.is_finite() && light.intensity > 0.,
                    "invalid scenery light"
                );
            }
        }
        Ok(())
    }
}

#[derive(
    Debug, Clone, Default, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum EnvironmentGate {
    #[default]
    Always,
    RenderingEnabled,
    SettingNonzero(u8),
    ActorExists(RenderValue),
}
impl EnvironmentGate {
    pub fn active(
        &self,
        enabled: bool,
        settings: &BTreeMap<i32, i32>,
        actor_exists: impl Fn(i32) -> bool,
    ) -> bool {
        match self {
            Self::Always => true,
            Self::RenderingEnabled => enabled,
            Self::SettingNonzero(slot) => {
                settings.get(&i32::from(*slot)).copied().unwrap_or(0) != 0
            }
            Self::ActorExists(actor) => actor_exists(actor.resolve(settings)),
        }
    }
    fn validate(&self) -> Result<()> {
        match self {
            Self::SettingNonzero(slot) => ensure!(*slot < 8, "invalid environment setting slot"),
            Self::ActorExists(actor) => actor.validate()?,
            _ => {}
        }
        Ok(())
    }
}
impl RenderValue {
    fn validate(&self) -> Result<()> {
        match self {
            Self::Fixed(_) => {}
            Self::Setting(slot) | Self::SettingOffset { slot, .. } => {
                ensure!(*slot < 8, "invalid rendering setting slot")
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AmbientParticles {
    #[serde(default, rename = "when")]
    pub gate: EnvironmentGate,
    pub sprite: SpriteRecipe,
    #[serde(flatten)]
    pub emission: AmbientEmission,
}
// An atmosphere property has one Rust type. The runtime requires its resolved
// value; declarations may omit it to inherit the corresponding shared value.
macro_rules! overrides {
    ($record:ident { $($field:ident: $ty:ty),* $(,)? }) => {
        #[derive(Debug, Clone, Default, Serialize, Deserialize, symphonia_script::AssetSchema)]
        #[serde(deny_unknown_fields)]
        struct $record {
            #[serde(skip_serializing_if = "Option::is_none")]
            when: Option<EnvironmentGate>,
            $(#[serde(skip_serializing_if = "Option::is_none")]
            $field: Option<$ty>,)*
        }
        impl $record {
            fn overlay(self, shared: Option<&Self>, mode: document::Overlay) -> Self {
                let inherited_gate = shared.and_then(|record| record.when.as_ref());
                let mut when = mode.property(self.when, inherited_gate);
                if matches!(mode, document::Overlay::Compact)
                    && inherited_gate.is_none()
                    && matches!(when, Some(EnvironmentGate::Always))
                {
                    when = None;
                }
                Self {
                    when,
                    $($field: mode.property(self.$field, shared.and_then(|record| record.$field.as_ref())),)*
                }
            }
        }
    };
}

macro_rules! atmosphere_effect {
    ($effect:ident, $overrides:ident { $($(#[serde($($attr:tt)*)])? $field:ident: $ty:ty),* $(,)? }) => {
        #[derive(Debug, Clone, Serialize, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct $effect {
            #[serde(default, rename = "when")]
            pub gate: EnvironmentGate,
            $($(#[serde($($attr)*)])? pub $field: $ty,)*
        }
        overrides!($overrides { $($field: $ty),* });
    };
}

macro_rules! emitters {
    ($($kind:ident($key:ident, $overrides:ident) { $($field:ident: $ty:ty),* $(,)? }),* $(,)?) => {
        #[derive(Debug, Clone, Serialize, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
        pub enum AmbientEmission {
            $($kind { $($field: $ty),* }),*
        }
        $(overrides!($overrides { sprite: SpriteRecipe, $($field: $ty),* });)*
        #[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum ParticleDocument { $($kind($overrides)),* }
        impl ParticleDocument {
            fn overlay(self, shared: &EnvironmentDefaults, mode: document::Overlay) -> Self {
                match self { $(Self::$kind(record) => Self::$kind(record.overlay(shared.$key.as_ref(), mode))),* }
            }
            fn sprite_mut(&mut self) -> Option<&mut SpriteRecipe> {
                match self { $(Self::$kind(record) => record.sprite.as_mut()),* }
            }
        }
    };
}

emitters! {
    Drifting(drifting, DriftingOverrides) {
        interval_ticks: u32,
        lifetime_ticks: u32,
        spawn_position: [f32; 3],
        spawn_step: [f32; 3],
        spawn_counts: [u16; 3],
        velocity_per_tick: [f32; 3],
        size: [f32; 2],
        color: [u8; 4],
    },
    Fire(fire, FireOverrides) { position: [f32; 3], size: f32 },
    Snow(snow, SnowOverrides) {
        count: u16,
        horizontal_offsets: [i32; 2],
        spawn_height: f32,
        fall_speed_per_tick: [u8; 2],
        size: f32,
        color: [u8; 4],
        fog_color: [u8; 4],
        fog_range: [f32; 2],
    },
}

atmosphere_effect!(
    FieldWind,
    WindOverrides {
        first: [f32; 3],
        step: [f32; 3],
        count: u16,
    }
);
atmosphere_effect!(
    HeatHaze,
    HeatHazeOverrides {
        sprite: SpriteRecipe,
        scroll_per_tick: f32,
        rotation_degrees: f32,
        scale: f32,
        alpha: u8,
    }
);
atmosphere_effect!(SceneryLighting, LightingOverrides {
    #[serde(default = "primary_scenery")]
    target: RenderValue, ambient: [u8; 3], color: [u8; 3], attenuation: [f32; 3], lights: Vec<SceneryLight>,
});
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct SceneryLight {
    pub actor: RenderValue,
    pub height: f32,
    pub intensity: f32,
}

fn primary_scenery() -> RenderValue {
    RenderValue::Fixed(super::scenery_actor(0))
}
