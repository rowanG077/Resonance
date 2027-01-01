//! Scheduled feedback with direct settings for each particle birth.
pub use super::range::ValueRange;
use crate::prelude::*;
use std::sync::LazyLock;

static EMPTY_BIRTH: LazyLock<Arc<ParticleBirth>> = LazyLock::new(Arc::default);

#[symphonia_script::asset(PartialEq)]
pub struct ScheduledEvent {
    pub at: u32,
    pub operation: EffectOperation,
}
#[symphonia_script::asset(sparse(blend, palette, priority), kind, strict, PartialEq)]
#[derive(symphonia_script::TryMap)]
pub enum EffectOperation<Particle = u8> {
    Spawn {
        particle: Particle,
        blend: Option<super::ParticleBlend>,
        palette: Option<u8>,
        #[initial(EMPTY_BIRTH.clone())]
        birth: Arc<ParticleBirth>,
    },
    /// Count back from this operation, skipping non-spawn events.
    SetMotion {
        previous_spawn: usize,
        #[serde(flatten)]
        motion: Box<MotionChange>,
    },
    Sound {
        id: u16,
        priority: u8,
    },
    Shake {
        duration: u32,
        amplitude: u32,
    },
    StageTint {
        color: [u8; 3],
        duration: u16,
    },
    Notice {
        text: String,
    },
    Unsupported {
        reason: String,
    },
}

/// Motion changes applied to one retained particle.
#[symphonia_script::asset(sparse, strict, Default, PartialEq)]
pub struct MotionChange {
    pub offset: [Option<f32>; 3],
    pub size: [Option<f32>; 3],
    pub animation: Option<ModelAnimation>,
    pub velocity: [Option<f32>; 3],
    pub velocity_add: Option<[f32; 3]>,
    pub acceleration: [Option<f32>; 3],
    /// Replace the change in acceleration per tick, relative to the retained emitter heading.
    pub local_jerk: Option<[f32; 3]>,
    pub angles: [Option<f32>; 3],
    pub angles_add: Option<[f32; 3]>,
    pub angular_velocity: [Option<f32>; 3],
    pub angular_velocity_add: Option<[f32; 3]>,
    pub forward_motion: Option<ForwardMotion>,
    /// Multiply the current velocity after any explicit assignment.
    pub velocity_scale: Option<[f32; 3]>,
    pub size_velocity: [Option<f32>; 3],
    pub size_acceleration: [Option<f32>; 3],
}

/// Assign world motion along the particle's retained emitter heading.
#[symphonia_script::asset(omit_none, strict, Copy, Default, PartialEq)]
pub struct ForwardMotion {
    pub velocity: Option<f32>,
    pub acceleration: Option<f32>,
}

#[symphonia_script::asset(sparse, strict, Copy, PartialEq)]
pub struct PolarSpread {
    pub angles: [f32; 3],
    pub radius: f32,
    pub radius_jitter: f32,
    pub angle_jitter: f32,
    pub radius_draw: Option<i64>,
    pub angle_draw: Option<i64>,
}
impl PolarSpread {
    pub fn validate(self) -> Result<()> {
        (self
            .angles
            .into_iter()
            .chain([self.radius, self.radius_jitter, self.angle_jitter])
            .all(f32::is_finite)
            && self.radius_jitter >= 0.
            && self.angle_jitter >= 0.)
            .require("invalid particle spread")
    }
}

type QuadEdits = [[Option<Parameter>; 3]; 4];

#[symphonia_script::asset(strict, Copy, PartialEq, Eq)]
pub struct ModelParent {
    pub previous_spawn: usize,
    pub joint: u8,
}

#[symphonia_script::asset(sparse(frame, blend_ticks, repeat), strict, Copy, PartialEq)]
pub struct ModelAnimation {
    pub model: u8,
    pub clip: u16,
    pub frame: f32,
    pub blend_ticks: u8,
    #[initial(1.0)]
    pub rate: f32,
    pub repeat: bool,
}
impl ModelAnimation {
    pub fn validate(self) -> Result<()> {
        (self.rate.is_finite() && (self.rate == 0. || (0.01..=4.).contains(&self.rate)))
            .require("invalid effect model playback rate")?;
        (self.frame.is_finite() && self.frame >= 0.).require("invalid effect model initial frame")
    }
}

/// A single range or an ordered sum of independently drawn terms. Attaching
/// terms to their channel makes duplicate and out-of-bounds targets impossible.
#[symphonia_script::asset(PartialEq)]
#[serde(untagged)]
pub enum Parameter {
    Value(ValueRange),
    Sum(Vec<ValueRange>),
}

impl Parameter {
    pub fn as_range(&self) -> Option<ValueRange> {
        match self {
            Self::Value(range) => Some(*range),
            Self::Sum(_) => None,
        }
    }

    pub fn terms(&self) -> &[ValueRange] {
        match self {
            Self::Value(range) => std::slice::from_ref(range),
            Self::Sum(terms) => terms,
        }
    }

    fn terms_mut(&mut self) -> &mut [ValueRange] {
        match self {
            Self::Value(range) => std::slice::from_mut(range),
            Self::Sum(terms) => terms,
        }
    }
}

impl From<ValueRange> for Parameter {
    fn from(value: ValueRange) -> Self {
        Self::Value(value)
    }
}

/// Final birth settings. Absent fields retain the prepared particle template.
/// Ranges reference explicit shared draws; unrelated settings vary independently.
#[symphonia_script::asset(sparse, Default, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct ParticleBirth {
    /// Sample this owner body bone's world position once when the particle is born.
    pub origin_bone: Option<u8>,
    /// Replace the bone of an existing attachment without changing its mode.
    pub attachment_bone: Option<u8>,
    /// New unit draws consumed in authored order before applying this birth.
    pub random_draws: u32,
    pub offset: [Option<Parameter>; 3],
    pub velocity: [Option<Parameter>; 3],
    pub acceleration: [Option<ValueRange>; 3],
    pub angles: [Option<ValueRange>; 3],
    pub angular_velocity: [Option<ValueRange>; 3],
    pub segment_offset: [Option<ValueRange>; 3],
    pub orbit: [Option<ValueRange>; 3],
    pub orbit_velocity: [Option<ValueRange>; 3],
    pub size: [Option<Parameter>; 3],
    pub size_velocity: [Option<ValueRange>; 3],
    pub size_acceleration: [Option<ValueRange>; 3],
    /// Per-corner position and motion, in triangle strip order.
    pub vertices: QuadEdits,
    pub vertex_velocity: QuadEdits,
    pub color: [Option<ValueRange>; 4],
    pub end_color: [Option<ValueRange>; 4],
    pub uv: [Option<Parameter>; 4],
    pub brighten: [Option<ValueRange>; 4],
    pub fade: [Option<ValueRange>; 4],
    pub segment_angle_step: Option<ValueRange>,
    pub brighten_until: Option<ValueRange>,
    pub lifetime: Option<ValueRange>,
    pub fade_from: Option<ValueRange>,
    pub geometry_count: Option<ValueRange>,
    pub effect_group: Option<u8>,
    pub phase: Option<ValueRange>,
    pub palette: Option<ValueRange>,
    pub alpha_palette: Option<ValueRange>,
    pub model: Option<ValueRange>,
    pub model_parent: Option<ModelParent>,
    /// Start a prepared clip at birth, optionally holding a selected frame.
    pub animation: Option<ModelAnimation>,
    pub offset_spread: Option<PolarSpread>,
    pub velocity_spread: Option<PolarSpread>,
    /// Emitter heading contribution to the prepared yaw.
    pub yaw_heading: f32,
    pub cull_back: bool,
    pub element_tint: bool,
    pub ribbon_depth: bool,
}
fn bounds(terms: &[ValueRange]) -> (f32, f32) {
    terms.iter().fold((0., 0.), |(low, high), term| {
        (low + term.min, high + term.max)
    })
}

// Validation and rewriting of sample indices must visit exactly the same fields
// in the same order. Keep the two traversals together, including all quad corners.
macro_rules! birth_ranges {
    (channels: [$($channel:ident),+], vectors: [$($vector:ident),+], values: [$($value:ident),+]) => {
        pub fn parameters(&self) -> impl Iterator<Item = &Parameter> {
            [$(&self.$channel[..],)+ self.vertices.as_flattened(), self.vertex_velocity.as_flattened()]
                .into_iter().flatten().flatten()
        }

        pub fn ranges(&self) -> impl Iterator<Item = &ValueRange> {
            self.parameters().flat_map(Parameter::terms)
                .chain([$(&self.$vector[..]),+].into_iter().flatten().chain([$(&self.$value),+]).flatten())
        }

        fn ranges_mut(&mut self) -> impl Iterator<Item = &mut ValueRange> {
            [$(&mut self.$channel[..],)+ self.vertices.as_flattened_mut(), self.vertex_velocity.as_flattened_mut()]
                .into_iter().flatten().flatten().flat_map(Parameter::terms_mut)
                .chain([$(&mut self.$vector[..]),+].into_iter().flatten().chain([$(&mut self.$value),+]).flatten())
        }
    };
}

impl ParticleBirth {
    birth_ranges! {
        channels: [offset, velocity, size, uv],
        vectors: [
            acceleration, angles, angular_velocity, segment_offset, orbit, orbit_velocity,
            size_velocity, size_acceleration, color, end_color, brighten, fade
        ],
        values: [
            segment_angle_step, brighten_until, lifetime, fade_from, geometry_count,
            phase, palette, alpha_palette, model
        ]
    }

    /// Draws are relative to the first sample consumed at this birth.
    /// Negative offsets can read earlier births, never another program.
    pub fn next_draw(&self, first: u32) -> Result<u32> {
        let next = first
            .checked_add(self.random_draws)
            .context("too many effect random samples")?;
        let valid = -i64::from(first)..i64::from(self.random_draws);
        self.draw_references()
            .all(|draw| valid.contains(&draw))
            .require("unbound effect random sample")?;
        Ok(next)
    }

    /// Convert correlated draws at the native import and evidence boundaries.
    pub fn map_draws(&mut self, mut map: impl FnMut(i64) -> Result<i64>) -> Result<()> {
        for range in self.ranges_mut() {
            if let Some(draw) = &mut range.draw {
                *draw = map(*draw)?;
            }
        }
        for spread in [&mut self.offset_spread, &mut self.velocity_spread]
            .into_iter()
            .flatten()
        {
            for draw in [&mut spread.radius_draw, &mut spread.angle_draw]
                .into_iter()
                .flatten()
            {
                *draw = map(*draw)?;
            }
        }
        Ok(())
    }
    pub fn draw_references(&self) -> impl Iterator<Item = i64> + '_ {
        self.ranges().filter_map(|range| range.draw).chain(
            [self.offset_spread, self.velocity_spread]
                .into_iter()
                .flatten()
                .flat_map(|spread| [spread.radius_draw, spread.angle_draw])
                .flatten(),
        )
    }
    pub fn validate(&self) -> Result<()> {
        self.yaw_heading
            .is_finite()
            .require("nonfinite particle heading")?;
        for parameter in self.parameters() {
            if let Parameter::Sum(terms) = parameter {
                (terms.len() >= 2
                    && (terms
                        .iter()
                        .all(|term| term.draw.is_some() || term.min == term.max)))
                .require("invalid particle sum")?;
                let (low, high) = bounds(terms);
                (low.is_finite() && high.is_finite()).require("unbounded particle sum")?;
            }
        }
        for parameter in self.uv.iter().flatten() {
            if let Parameter::Sum(terms) = parameter {
                let (low, high) = bounds(terms);
                (low >= f32::from(i16::MIN)
                    && high <= f32::from(i16::MAX)
                    && terms.iter().all(|term| {
                        term.min.fract() == 0. && term.max.fract() == 0. && term.step.fract() == 0.
                    }))
                .require("particle UV sum requires bounded integer choices")?;
            }
        }
        (self.effect_group.is_none_or(|group| group < 16)
            && (self.effect_group.is_none() || self.attachment_bone.is_none()))
        .require("invalid particle effect group")?;
        for value in self.ranges() {
            value.validate()?;
        }
        for (range, maximum) in [
            (self.lifetime, i16::MAX as f32 + 1.),
            (self.fade_from, 255.),
        ] {
            if let Some(range) = range {
                range
                    .is_integer_choice(maximum)
                    .require("particle duration requires bounded integer choices")?;
            }
        }
        (self.animation.is_none() || self.model.is_some())
            .require("model animation start has no model selection")?;
        if let Some(animation) = self.animation {
            animation.validate()?;
            (animation.blend_ticks == 0).require("model birth cannot blend a previous pose")?;
        }
        if let Some(model) = self.model {
            model
                .is_integer_choice(255.)
                .require("particle model requires discrete byte-sized choices")?;
        }
        for spread in [self.offset_spread, self.velocity_spread]
            .into_iter()
            .flatten()
        {
            spread.validate()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod quad_birth_tests {
    use super::*;

    #[test]
    fn four_corner_edits_round_trip() -> Result<()> {
        let mut birth = ParticleBirth::default();
        birth.vertices[0][0] = Some(ValueRange::fixed(2.).into());
        birth.vertices[3][2] = Some(ValueRange::fixed(7.).into());
        birth.vertex_velocity[3][2] = Some(Parameter::Sum(vec![
            ValueRange::fixed(1.),
            ValueRange::fixed(2.),
        ]));
        let value = serde_json::to_value(&birth)?;
        let mut graph = symphonia_script::schema::Graph::default();
        let schema = graph.register::<ParticleBirth>();
        let decoded: ParticleBirth =
            serde_json::from_value(graph.normalize(schema, value).unwrap())?;
        assert_eq!(decoded, birth);
        decoded.validate()?;
        assert!(
            serde_json::from_str::<ParticleBirth>("{\"vertices\":[[null,null,null]]}").is_err()
        );
        Ok(())
    }

    #[test]
    fn quad_sum_coordinates_are_bounded() {
        use serde_json::json;
        let row = json!([null, null, null]);
        for invalid in [
            json!({"vertices":[row, row, row, row, [[1.,2.],null,null]]}),
            json!({"vertex_velocity":[[null,null,null,[1.,2.]], row, row, row]}),
        ] {
            crate::check::unreadable::<ParticleBirth>(&invalid);
        }
    }
}
