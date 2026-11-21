//! Render choices resolved while importing an effect.

#[symphonia_script::asset(sparse, PartialEq)]
pub struct ParticleVisual {
    #[serde(default)]
    pub geometry: ParticleShape,
    #[serde(default)]
    pub orientation: Orientation,
    #[required]
    pub texture: ParticleTexture,
    /// Sample the completed scene through the texture's opacity mask.
    pub scene_sample: Option<[i8; 2]>,
    #[serde(with = "super::labels::blend")]
    pub blend: u8,
    #[initial(true)]
    pub depth_test: bool,
    pub depth_write: bool,
    pub ground_relative: bool,
    pub anchored: bool,
    pub copies: u8,
    pub copy_rotation: u8,
    pub after_actor: bool,
}

#[symphonia_script::asset(snake_case, Copy, Default, PartialEq, Eq)]
pub enum Orientation {
    World,
    FixedWorld,
    FollowMotion,
    #[default]
    Billboard,
    Camera,
}

/// Texture-panel layout, independent of the geometry's tessellation.
#[symphonia_script::asset(kind, Copy, PartialEq, Eq)]
pub enum UvLayout {
    Repeat,
    Advance,
    /// Wrap after the live column count; zero leaves the sequence unbounded.
    Cycle,
    /// Split each live column in half, using one full column when the count is zero.
    HalfWidthCycle,
    AlternatingHalves {
        panels_per_half: u8,
    },
}

#[symphonia_script::asset(kind, Default, PartialEq)]
pub enum ParticleShape {
    NoDraw,
    #[default]
    Quad,
    /// Three strips between concentric equilateral triangles.
    TriangleBand,
    /// Four strips between concentric squares, starting at -45 degrees.
    SquareBand,
    Ring {
        segments: u8,
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        flared: bool,
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        hidden: bool,
        uv_layout: UvLayout,
    },
    Orbit,
    RadialQuads {
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        flat: bool,
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        advance_u: bool,
    },
    BillboardTrail,
    Ribbon {
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        depth: bool,
    },
    Spiral {
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        radius_step: f32,
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        segment_offset: [f32; 3],
        steps_per_segment: u8,
        uv_layout: UvLayout,
    },
    Disc {
        segments: u8,
        /// Preserve the rim's hue while fading to transparent at its radius.
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        fade_edge: bool,
    },
    Shell {
        segments: u8,
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        elliptical: bool,
        uv_layout: UvLayout,
    },
    Sphere {
        columns: u8,
    },
    Hemisphere {
        columns: u8,
    },
    VertexQuad {
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        copy_axis: u8,
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        local_copies: bool,
    },
    Unsupported {
        reason: String,
    },
}

#[symphonia_script::asset(sparse, kind, Copy, PartialEq, Eq)]
pub enum ParticleTexture {
    Untextured,
    Atlas {
        #[serde(with = "super::labels::atlas")]
        slot: u8,
        dual: bool,
        palette_set: u8,
    },
}

impl ParticleTexture {
    pub fn slot(self) -> Option<u8> {
        match self {
            Self::Untextured => None,
            Self::Atlas { slot, .. } => Some(slot),
        }
    }

    pub fn dual(self) -> bool {
        matches!(self, Self::Atlas { dual: true, .. })
    }

    pub fn palette_set(self) -> u8 {
        match self {
            Self::Untextured => 0,
            Self::Atlas { palette_set, .. } => palette_set,
        }
    }
}

#[symphonia_script::asset(sparse, Copy, PartialEq, Eq)]
pub struct ModelVisual {
    #[serde(with = "super::labels::blend")]
    pub blend: u8,
    pub lit: bool,
    #[initial(true)]
    pub depth_test: bool,
    pub cull_back: bool,
    pub before_actor: bool,
}
