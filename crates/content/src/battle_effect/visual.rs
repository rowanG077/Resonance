//! Render choices resolved while importing an effect.

#[symphonia_script::asset(snake_case, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ParticleBlend {
    Alpha,
    Additive,
    Subtractive,
}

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
    #[required]
    pub blend: ParticleBlend,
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

impl UvLayout {
    pub fn validate(self) -> anyhow::Result<()> {
        anyhow::ensure!(
            !matches!(self, Self::AlternatingHalves { panels_per_half: 0 }),
            "particle UV layout has no panels per half"
        );
        Ok(())
    }

    /// The atlas packer and live renderer must select the same signed
    /// texel rectangle, including half-width panels and unsigned cycles.
    pub fn panel(self, mut rect: [i32; 4], panel: u16, columns: u8) -> [i32; 4] {
        let column = match self {
            Self::Repeat => 0,
            Self::Advance => panel,
            Self::Cycle if columns == 0 => panel,
            Self::Cycle => panel % u16::from(columns),
            Self::HalfWidthCycle => {
                rect[2] >>= 1;
                panel % (u16::from(columns.max(1)) * 2)
            }
            Self::AlternatingHalves { panels_per_half } => {
                rect[2] >>= 1;
                (panel / u16::from(panels_per_half)) % 2
            }
        };
        rect[0] += rect[2] * i32::from(column);
        rect
    }
}

#[symphonia_script::asset(
    kind,
    sparse(
        flared,
        hidden,
        flat,
        depth,
        radius_step,
        segment_offset,
        fade_edge,
        elliptical,
        copy_axis,
        local_copies
    ),
    Default,
    PartialEq
)]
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
        flared: bool,
        hidden: bool,
        uv_layout: UvLayout,
    },
    Orbit,
    RadialQuads {
        flat: bool,
        uv_layout: UvLayout,
    },
    BillboardTrail,
    Ribbon {
        depth: bool,
    },
    Spiral {
        radius_step: f32,
        segment_offset: [f32; 3],
        steps_per_segment: u8,
        uv_layout: UvLayout,
    },
    Disc {
        segments: u8,
        /// Preserve the rim's hue while fading to transparent at its radius.
        fade_edge: bool,
    },
    Shell {
        segments: u8,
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
        copy_axis: u8,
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
    #[required]
    pub blend: ParticleBlend,
    pub lit: bool,
    #[initial(true)]
    pub depth_test: bool,
    pub cull_back: bool,
    pub before_actor: bool,
}
