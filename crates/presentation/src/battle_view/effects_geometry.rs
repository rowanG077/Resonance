//! Draw-only particle geometry. Motion, palette selection and lifetime come from
//! the authoritative frame; drawing never advances a particle or consumes RNG.
pub(super) use crate::weapon_geometry::Vertices;
use anyhow::{Result, bail};
use bevy::prelude::*;
use resonance_battle::{ParticleFrame, ParticleGeometry, ParticleState};
use resonance_content::Required;
use resonance_content::battle_effect::{
    ParticleTemplate,
    declaration::Declaration,
    visual::{Orientation, ParticleShape, ParticleVisual, UvLayout},
};

const DEGREES: f32 = std::f32::consts::PI / 180.;

const SHADOW_SEGMENTS: usize = 16;
const SPHERE_LATITUDE_BANDS: u8 = 10;

pub(super) fn wing_sparkles<'a>(
    vertices: &mut Vertices,
    sparkles: impl Iterator<Item = &'a super::super::accessories::Sparkle>,
    camera: Mat3,
) {
    let uv = Uv::new([193, 385, 62, 62], [512; 2]);
    for sparkle in sparkles {
        let rotation = camera * Mat3::from_rotation_z(sparkle.roll.to_radians());
        let points =
            quad(Vec3::splat(20.), Vec3::ZERO).map(|point| sparkle.position + rotation * point);
        vertices.strip(points, [[1., 1., 1., sparkle.alpha()]; 2], uv);
    }
}

// Spatial variation is fixed across draws and independent of gameplay RNG.
const RIBBON_NOISE: [i16; 256] = {
    let mut samples = [0; 256];
    let mut state = 12345_u32;
    let mut index = 0;
    while index < samples.len() {
        state = state.wrapping_mul(0x41c6_4e6d).wrapping_add(0x12_d687);
        samples[index] = ((state as i32 >> 16) % 1024) as i16;
        index += 1;
    }
    samples
};

/// Batch ground footprints as soft discs, without a texture or a draw per shadow.
pub(super) fn shadows(
    vertices: &mut Vertices,
    shadows: impl IntoIterator<Item = ([f32; 3], f32, [u8; 4])>,
) {
    for (position, radius, rgba) in shadows {
        let center = Vec3::from_array(position);
        let color = rgba.map(|v| f32::from(v) / 255.);
        let mut edge = color;
        edge[3] = 0.;
        let point = |index: usize| {
            let angle =
                (index % SHADOW_SEGMENTS) as f32 * std::f32::consts::TAU / SHADOW_SEGMENTS as f32;
            let (sin, cos) = angle.sin_cos();
            center + Vec3::new(radius * cos, 0., -radius * sin)
        };
        for segment in 0..SHADOW_SEGMENTS {
            vertices.triangle(
                [point(segment), point(segment + 1), center],
                [edge, edge, color],
                [[0.; 2]; 3],
            );
        }
    }
}

/// Keep the actor's contact core and feather its penumbra in the existing
/// shadow batch. Each annulus abuts the next, so alpha is applied only once.
pub(super) fn contact_shadow(
    vertices: &mut Vertices,
    position: [f32; 3],
    radius: f32,
    rgba: [u8; 4],
    lift: f32,
) {
    let center = Vec3::from_array(position);
    let strength = crate::lighting::contact_strength(lift, radius);
    // At ground level these radii and weights preserve the integrated
    // opacity of the original linear fan. The game already reduces the
    // authored radius in flight, so cap the additional spread.
    let outer = radius * (1.12 + 0.4 * (1. - strength));
    let mut core = rgba.map(|v| f32::from(v) / 255.);
    core[3] *= strength;
    let colors = [0.85, 0.24, 0.].map(|weight| {
        let mut color = core;
        color[3] *= weight;
        color
    });
    let spoke = |i: usize| {
        let angle = (i % SHADOW_SEGMENTS) as f32 * std::f32::consts::TAU / SHADOW_SEGMENTS as f32;
        let (sin, cos) = angle.sin_cos();
        let radial = Vec3::new(cos, 0., -sin) * outer;
        [0.25, 0.58, 1.].map(|fraction| center + radial * fraction)
    };
    let mut a = spoke(0);
    for i in 1..=SHADOW_SEGMENTS {
        let b = spoke(i);
        vertices.triangle(
            [a[0], b[0], center],
            [colors[0], colors[0], core],
            [[0.; 2]; 3],
        );
        for j in 1..a.len() {
            vertices.quad(
                [a[j], b[j], a[j - 1], b[j - 1]],
                [[0.; 2]; 4],
                [colors[j], colors[j], colors[j - 1], colors[j - 1]],
            );
        }
        a = b;
    }
}

pub(super) fn validate(declaration: &Declaration) -> Result<()> {
    if matches!(declaration, Declaration::ModelParticle { .. }) {
        return Ok(());
    }
    validate_shape(
        declaration.particle_visual()?,
        &declaration.template()?.state,
    )
}

fn validate_shape(visual: &ParticleVisual, state: &ParticleState) -> Result<()> {
    use ParticleShape::*;
    let segmented = state.geometry_count > 0;
    let single = visual.copies == 0;
    let segments = |count| (count > 0).require("particle has no geometry segments");
    match visual.geometry {
        Unsupported { ref reason } => bail!("{reason}"),
        Ring {
            segments: n,
            uv_layout,
            ..
        }
        | Shell {
            segments: n,
            uv_layout,
            ..
        } => {
            segments(n)?;
            uv_layout.validate()?;
        }
        Disc { segments: n, .. } => segments(n)?,
        Sphere { columns } | Hemisphere { columns } => {
            (columns > 0).require("sphere has no columns")?
        }
        VertexQuad { copy_axis, .. } => (copy_axis < 3).require("invalid particle copy axis")?,
        Ribbon { depth } => {
            let valid = match state.geometry {
                ParticleGeometry::Ribbon { jitter, .. } => jitter >= 0.,
                ParticleGeometry::MotionTrail { .. } => !depth && !visual.ground_relative,
                _ => false,
            };
            (valid && single).require("invalid ribbon geometry")?;
            segments(state.geometry_count)?;
        }
        TriangleBand | SquareBand => {
            let sized = matches!(state.geometry, ParticleGeometry::Size { .. });
            (sized && single).require("invalid polygon band geometry")?;
        }
        RadialQuads { uv_layout, .. } => {
            (segmented && single).require("invalid radial quad geometry")?;
            uv_layout.validate()?;
        }
        Spiral {
            radius_step,
            segment_offset,
            steps_per_segment,
            uv_layout,
        } => {
            let finite = radius_step.is_finite() && segment_offset.iter().all(|v| v.is_finite());
            (steps_per_segment > 0 && finite).require("invalid spiral geometry")?;
            uv_layout.validate()?;
            segments(state.geometry_count)?;
        }
        Orbit | BillboardTrail => segments(state.geometry_count)?,
        Quad | NoDraw => {}
    }
    Ok(())
}

/// Immutable inputs shared by ordinary sprites and every copy of a bone group.
#[derive(Clone, Copy)]
pub(super) struct Draw<'a> {
    state: &'a ParticleState,
    visual: &'a ParticleVisual,
    gradient: bool,
    heading: f32,
    uv: Uv,
    camera: Mat3,
}

impl<'a> Draw<'a> {
    pub(super) fn new(
        p: &'a ParticleFrame,
        visual: &'a ParticleVisual,
        template: &ParticleTemplate,
        size: [u32; 2],
        camera: Mat3,
    ) -> Self {
        Self {
            state: &p.state,
            visual,
            gradient: template.gradient,
            heading: p.heading,
            uv: Uv {
                offset: p.uv_offset,
                ..Uv::new(p.state.uv, size)
            },
            camera,
        }
    }
    pub(super) fn particle(
        mut self,
        data: &mut Vertices,
        origin: [f32; 3],
        bone_world: Option<Mat4>,
    ) -> Result<()> {
        if bone_world.is_some() {
            self.heading = 0.;
        }
        self.fill(data)?;
        if data.is_empty() {
            return Ok(());
        }
        let offset = Vec3::from_array(self.state.offset);
        let visual = self.visual;
        let origin = if let Some(matrix) = bone_world {
            if !matches!(visual.geometry, ParticleShape::Quad)
                || !matches!(visual.orientation, Orientation::Billboard)
            {
                return transform_bone(data, matrix, offset);
            }
            // Place the billboard at the animated joint while keeping its axes camera-facing.
            let origin = matrix.transform_point3(offset);
            origin.is_finite().require("invalid billboard attachment")?;
            origin
        } else {
            let mut origin = Vec3::from_array(origin) + offset;
            // Ground-relative sprites ignore emitter height.
            if visual.ground_relative {
                origin.y = 0.1 + offset.y;
            }
            origin
        };
        for v in data.iter_mut() {
            v.position = (Vec3::from_slice(&v.position) + origin)
                .extend(1.)
                .to_array();
        }
        Ok(())
    }

    pub(super) fn group(
        self,
        out: &mut Vertices,
        mut points: impl Iterator<Item = Result<Vec3>>,
    ) -> Result<()> {
        matches!(self.visual.geometry, ParticleShape::Quad)
            .require("effect group requires billboard geometry")?;
        let Some(first) = points.next().transpose()? else {
            return Ok(());
        };
        first
            .is_finite()
            .require("invalid particle group position")?;
        self.fill(out)?;
        let base_len = out.len();
        let offset = Vec3::from_array(self.state.offset);
        let place = |v: &mut crate::materials::GeometryVertex, point: Vec3| {
            v.position = (Vec3::from_slice(&v.position) + point + offset)
                .extend(1.)
                .to_array();
        };
        for point in points {
            let point = point?;
            point
                .is_finite()
                .require("invalid particle group position")?;
            // Keep the first quad local until all copies have been appended.
            let start = out.len();
            out.extend_from_within(..base_len);
            for v in &mut out[start..] {
                place(v, point);
            }
        }
        for v in &mut out[..base_len] {
            place(v, first);
        }
        Ok(())
    }

    fn fill(self, out: &mut Vertices) -> Result<()> {
        let Self {
            state,
            visual: p,
            heading,
            gradient,
            uv,
            camera,
        } = self;
        use ParticleShape::*;
        (uv.size.iter().all(|&v| v > 0) && camera.is_finite() && heading.is_finite())
            .require("invalid particle texture size or orientation")?;
        let size = dimensions(state);
        let anchor = Vec3::Y * if p.anchored { size.x * 0.5 } else { 0. };
        let colors = particle_colors(state);
        let offset = Vec3::from_array(state.orbit);
        let mut angles = Vec3::from_array(state.angles);
        // Full spheres and shells stay world-oriented. Domes may face the camera.
        let basis = match p.geometry {
            Sphere { .. } | Shell { .. } => world_orientation(angles, heading),
            _ => orientation(p, angles, heading, camera),
        };
        match &p.geometry {
            NoDraw | Ring { hidden: true, .. } => return Ok(()),
            Quad | VertexQuad { .. } => {
                let (points, shift, axis) = if let VertexQuad {
                    copy_axis,
                    local_copies,
                } = p.geometry
                {
                    let ParticleGeometry::Quad { vertices, .. } = state.geometry else {
                        bail!("vertex particle has incompatible state")
                    };
                    let shift = if p.orientation == Orientation::Billboard {
                        camera * offset
                    } else {
                        Vec3::ZERO
                    };
                    let axis = (!local_copies).then_some(usize::from(copy_axis));
                    (vertices.map(Vec3::from_array), shift, axis)
                } else {
                    (quad(size, offset), anchor, Some(2))
                };
                let increment = f32::from(p.copy_rotation);
                for copy in 0..=p.copies {
                    let rotation = if copy == 0 {
                        basis
                    } else if let Some(axis) = axis {
                        angles[axis] += increment;
                        orientation(p, angles, heading, camera)
                    } else {
                        basis * Mat3::from_rotation_z(f32::from(copy) * increment * DEGREES)
                    };
                    out.strip(points.map(|v| rotation * v + shift), colors, uv);
                }
            }
            RadialQuads { flat, uv_layout } => {
                let count = state.geometry_count;
                (count > 0).require("radial particle has no segments")?;
                let mut points = quad(size, Vec3::ZERO);
                if !*flat {
                    points = points.map(|point| Vec3::new(0., point.x, point.y));
                }
                for segment in 0..count {
                    let orbit = Mat3::from_rotation_z(
                        360. * f32::from(segment) / f32::from(count) * DEGREES,
                    );
                    out.strip(
                        points.map(|point| basis * (orbit * (point + Vec3::X * size.z)) + anchor),
                        colors,
                        uv.panel(*uv_layout, u16::from(segment), count),
                    );
                }
            }
            Disc {
                segments,
                fade_edge,
            } => {
                let mut edge = colors[1];
                if *fade_edge {
                    edge[3] = 0.;
                }
                let count = *segments;
                let z = if p.anchored { -size.z * 0.5 } else { 0. };
                let point = |i| (circle(f32::from(i) * 360. / f32::from(count)) * size.z).extend(z);
                for segment in 0..count {
                    out.triangle(
                        [point(segment + 1), point(segment), Vec3::new(0., 0., z)]
                            .map(|v| basis * v),
                        [edge, edge, colors[0]],
                        [uv.at(0), uv.at(1), uv.at(2)],
                    );
                }
            }
            Ribbon { depth } => ribbon(out, state, *depth, gradient, basis, camera, uv)?,
            Spiral { .. } | Orbit | BillboardTrail => {
                orbiting(out, state, p, gradient, heading, camera, uv)?;
            }
            TriangleBand | SquareBand | Ring { .. } | Shell { .. } => {
                band(out, state, p, basis, uv);
            }
            Sphere { columns } | Hemisphere { columns } => {
                let hemisphere = matches!(p.geometry, Hemisphere { .. });
                let first_row = u8::from(hemisphere) * (SPHERE_LATITUDE_BANDS / 2);
                let row_count = SPHERE_LATITUDE_BANDS - first_row;
                for row in 0..row_count {
                    let colors =
                        [row, row + 1].map(|r| segment_color(state, gradient, r, row_count));
                    let latitudes = [row, row + 1].map(|r| {
                        let bands = f32::from(SPHERE_LATITUDE_BANDS);
                        circle((f32::from(first_row + r) - bands * 0.5) * (180. / bands))
                    });
                    let edge = |column: u8| {
                        let longitude = circle(f32::from(column) * 360. / f32::from(*columns));
                        latitudes.map(|latitude| {
                            // Apply radial scale to X and Y, and depth scale to Z.
                            basis * (longitude * latitude.x * size.z).extend(latitude.y * size.x)
                        })
                    };
                    for (_, points) in panels(*columns, edge) {
                        out.strip(points, colors, uv);
                    }
                }
            }
            Unsupported { reason } => bail!("{reason}"),
        }
        out.iter()
            .all(|v| Vec3::from_slice(&v.position).is_finite())
            .require("particle geometry overflow")
    }
}

/// Cofactors remain defined when an authored bone collapses to zero scale.
/// For an invertible matrix this is |determinant| times inverse-transpose;
/// the existing unit-normal conversion removes that positive factor.
fn transform_bone(data: &mut Vertices, matrix: Mat4, offset: Vec3) -> Result<()> {
    let linear = Mat3::from_mat4(matrix);
    let mut normal_matrix = Mat3::from_cols(
        linear.y_axis.cross(linear.z_axis),
        linear.z_axis.cross(linear.x_axis),
        linear.x_axis.cross(linear.y_axis),
    );
    if linear.determinant() < 0. {
        normal_matrix = -normal_matrix;
    }
    (matrix.is_finite() && normal_matrix.is_finite()).require("invalid particle bone matrix")?;
    for v in data.iter_mut() {
        v.position = matrix
            .transform_point3(Vec3::from_slice(&v.position) + offset)
            .extend(1.)
            .to_array();
        v.normal = (normal_matrix * Vec3::from_slice(&v.normal))
            .normalize_or(Vec3::Z)
            .extend(0.)
            .to_array();
    }
    Ok(())
}

fn dimensions(state: &ParticleState) -> Vec3 {
    match state.geometry {
        ParticleGeometry::Size { value, .. } | ParticleGeometry::Spiral { value, .. } => {
            Vec3::from_array(value)
        }
        ParticleGeometry::BillboardTrail { size, radius, .. } => {
            Vec3::new(size[0], size[1], radius)
        }
        _ => Vec3::ZERO,
    }
}

fn particle_colors(state: &ParticleState) -> [[f32; 4]; 2] {
    state.colors.map(|c| c.map(|v| f32::from(v as u8) / 255.))
}

fn ribbon(
    out: &mut Vertices,
    state: &ParticleState,
    depth: bool,
    gradient: bool,
    basis: Mat3,
    camera: Mat3,
    uv: Uv,
) -> Result<()> {
    let count = state.geometry_count;
    let colors = |i: u8| [i, i.wrapping_add(1)].map(|j| segment_color(state, gradient, j, count));
    if let ParticleGeometry::MotionTrail { width, ref points } = state.geometry {
        // Particle placement adds the head position after tessellation.
        // Stationary steps still age the remaining tail through the gradient.
        let mut edge = None;
        for (i, pair) in points.windows(2).enumerate() {
            let [a, b] =
                [pair[0], pair[1]].map(|p| Vec3::from_array(p) - Vec3::from_array(points[0]));
            let Some(side) = (b - a).cross(camera.z_axis).try_normalize() else {
                continue;
            };
            let half = side * (0.5 * width);
            let [left, right] = edge.unwrap_or([a - half, a + half]);
            let next = [b - half, b + half];
            out.strip([left, right, next[0], next[1]], colors(i as u8), uv);
            edge = Some(next);
        }
        return Ok(());
    }
    let ParticleGeometry::Ribbon {
        length,
        width,
        jitter,
        phase,
        ..
    } = state.geometry
    else {
        bail!("ribbon particle has no ribbon dimensions")
    };
    (count > 0 && jitter >= 0.).require("invalid ribbon dimensions")?;
    let span = ((jitter * 0.5) as i32).max(1);
    let half = width * 0.5;
    let mut edge = [-half, half].map(|x| Vec3::new(x, length, 0.));
    let side = if depth || state.ribbon_depth {
        Vec3::Z
    } else {
        Vec3::X
    };
    for segment in 0..count {
        let last = segment == count - 1;
        let sample = RIBBON_NOISE[usize::from(phase.wrapping_add(segment))];
        let x = if last {
            0.
        } else {
            (i32::from(sample) * 2 % span) as f32
        };
        let y = length * (1. - f32::from(segment + 1) / f32::from(count));
        let next = [-half, half].map(|w| Vec3::new(x, y, 0.) + side * w);
        let mut panel = uv;
        panel.rect[1] += panel.rect[3] * (i32::from(segment > 0) + i32::from(last));
        out.strip(
            [edge[0], edge[1], next[0], next[1]].map(|point| basis * point),
            colors(segment),
            panel,
        );
        edge = next;
    }
    Ok(())
}

fn band(out: &mut Vertices, state: &ParticleState, p: &ParticleVisual, basis: Mat3, uv: Uv) {
    use ParticleShape::*;
    let size = dimensions(state);
    let colors = particle_colors(state);
    if matches!(p.geometry, TriangleBand | SquareBand) {
        let (segments, phase) = if p.geometry == TriangleBand {
            (3, -30.)
        } else {
            (4, -45.)
        };
        let depth = size.x * if p.anchored { 1. } else { 0.5 };
        let edge = |corner: u8| {
            let angle = phase + 360. / f32::from(segments) * f32::from(corner % segments);
            [size.z, size.z + size.y].map(|r| basis * (circle(angle) * r).extend(depth))
        };
        for (_, points) in panels(segments, edge) {
            out.strip(points, colors, uv);
        }
        return;
    }
    let (segments, layout, shell, elliptical, flared) = match p.geometry {
        Ring {
            segments,
            uv_layout,
            flared,
            ..
        } => (segments, uv_layout, false, false, flared),
        Shell {
            segments,
            uv_layout,
            elliptical,
            ..
        } => (segments, uv_layout, true, elliptical, false),
        _ => unreachable!("only polygon bands, rings, and shells use band geometry"),
    };
    let [height, width, radius] = size.to_array();
    let sweep = if shell { 180. } else { 360. };
    let inner = Vec2::new(radius, if flared { height } else { radius });
    let outer = inner + Vec2::new(if elliptical { 0. } else { width }, width);
    let height = if flared { 0. } else { height };
    let bias = if p.anchored { 0. } else { height * 0.5 };
    let edge = |index: u8| {
        let c = circle(f32::from(index) * sweep / f32::from(segments));
        let top = if elliptical { height * c.y } else { height };
        [(c * outer).extend(top - bias), (c * inner).extend(-bias)].map(|v| basis * v)
    };
    for (segment, points) in panels(segments, edge) {
        // Non-elliptical shells duplicate each pair, producing degenerate panels.
        let [a, _, c, _] = points;
        let points = if shell && !elliptical {
            [a, a, c, c]
        } else {
            points
        };
        out.strip(
            points,
            colors,
            uv.panel(layout, u16::from(segment), state.geometry_count),
        );
    }
}

fn orbiting(
    out: &mut Vertices,
    state: &ParticleState,
    p: &ParticleVisual,
    gradient: bool,
    heading: f32,
    camera: Mat3,
    uv: Uv,
) -> Result<()> {
    use ParticleShape::*;
    let angles = Vec3::from_array(state.angles);
    let offset = Vec3::from_array(state.orbit);
    let mut size = dimensions(state);
    let mut origin = Vec3::ZERO;
    let mut phase = angles.z;
    let count = state.geometry_count;
    let segment_step = |defaults: [f32; 3]| {
        let displacement = std::array::from_fn(|i| state.segment_offset[i].unwrap_or(defaults[i]));
        Mat3::from_rotation_y(heading * DEGREES) * Vec3::from_array(displacement)
    };
    let rotation = |turn: f32| {
        Mat3::from_rotation_y((angles.y + turn) * DEGREES)
            * Mat3::from_rotation_x(angles.x * DEGREES)
    };
    let billboard = p.orientation == Orientation::Billboard;
    let orbit = |turn| {
        let basis = rotation(turn);
        if billboard { camera * basis } else { basis }
    };
    if let Spiral {
        radius_step,
        segment_offset,
        steps_per_segment,
        uv_layout,
    } = p.geometry
    {
        let ParticleGeometry::Spiral {
            segment_angle_step, ..
        } = state.geometry
        else {
            bail!("spiral has incompatible particle state")
        };
        let basis = orbit(heading);
        let step = segment_step(segment_offset);
        let bias = if p.anchored { 0. } else { size.x * 0.5 };
        let edge = |_| {
            let c = circle(phase);
            let pair = [
                (c * size.z).extend(size.x - bias),
                (c * (size.z + size.y)).extend(-bias),
            ]
            .map(|v| basis * v + origin);
            for _ in 0..steps_per_segment {
                origin -= step;
                size.z -= radius_step;
                phase -= segment_angle_step;
            }
            pair
        };
        for (segment, points) in panels(count, edge) {
            let color = segment_color(state, gradient, segment, count);
            out.strip(
                points,
                [color; 2],
                uv.panel(uv_layout, u16::from(segment), count),
            );
        }
        return Ok(());
    }
    let trail = p.geometry == BillboardTrail;
    let (basis, step, growth, turn, steps) = if trail {
        let ParticleGeometry::BillboardTrail {
            segment_size_step,
            segment_offset,
            segment_angle_step,
            steps_per_segment,
            ..
        } = state.geometry
        else {
            bail!("billboard trail has incompatible particle state")
        };
        let basis = match p.orientation {
            Orientation::Billboard => camera,
            Orientation::Camera => {
                camera
                    * Mat3::from_rotation_y(angles.y * DEGREES)
                    * Mat3::from_rotation_x(angles.x * DEGREES)
            }
            _ => rotation(heading),
        };
        (
            basis,
            segment_step(segment_offset),
            Vec3::from_array(segment_size_step),
            segment_angle_step,
            steps_per_segment,
        )
    } else {
        (orbit(90. + heading), Vec3::ZERO, Vec3::ZERO, 0., 0)
    };
    let mut spin = offset.x;
    let spin_step = if trail { 0. } else { offset.z };
    let base_colors = particle_colors(state);
    for segment in 0..count {
        let center = basis * (circle(phase) * size.z).extend(0.) + origin;
        let lift = if trail { size.y } else { size.x * 0.5 };
        let anchor = Vec3::Y * if p.anchored { lift } else { 0. };
        let colors = if trail {
            [segment_color(state, gradient, segment, count); 2]
        } else {
            base_colors
        };
        let points = quad(size, Vec3::ZERO);
        for copy in 0..=p.copies {
            let roll = spin + f32::from(copy) * f32::from(p.copy_rotation);
            let roll = spin_step.mul_add(f32::from(segment), roll);
            let basis = camera * Mat3::from_rotation_z(roll * DEGREES);
            out.strip(points.map(|v| basis * v + center + anchor), colors, uv);
        }
        if !trail {
            phase += 360. / f32::from(count);
        }
        for _ in 0..steps {
            origin -= step;
            phase -= turn;
            size += growth;
            spin -= offset.z;
        }
    }
    Ok(())
}

fn world_orientation(angles: Vec3, heading: f32) -> Mat3 {
    Mat3::from_rotation_y((angles.y + heading) * DEGREES)
        * Mat3::from_rotation_z(angles.z * DEGREES)
        * Mat3::from_rotation_x(angles.x * DEGREES)
}

fn orientation(p: &ParticleVisual, angles: Vec3, heading: f32, camera: Mat3) -> Mat3 {
    use Orientation::*;
    let x = || Mat3::from_rotation_x(angles.x * DEGREES);
    let y = || Mat3::from_rotation_y(angles.y * DEGREES);
    let z = || Mat3::from_rotation_z(angles.z * DEGREES);
    match p.orientation {
        FixedWorld | FollowMotion => y() * x() * z(),
        Billboard => camera * z(),
        Camera => camera * y() * x() * z(),
        World => world_orientation(angles, heading),
    }
}

fn segment_color(state: &ParticleState, gradient: bool, segment: u8, count: u8) -> [f32; 4] {
    std::array::from_fn(|channel| {
        let [first, last] = state.colors.map(|c| i32::from(c[channel]));
        let step = if gradient {
            (first - last) / i32::from(count)
        } else {
            0
        };
        f32::from((first - step * i32::from(segment)) as u8) / 255.
    })
}
fn circle(degrees: f32) -> Vec2 {
    let (sin, cos) = degrees.to_radians().sin_cos();
    Vec2::new(cos, sin)
}

fn quad(size: Vec3, offset: Vec3) -> [Vec3; 4] {
    [
        Vec3::new(-0.5, 0.5, 0.),
        Vec3::new(0.5, 0.5, 0.),
        Vec3::new(-0.5, -0.5, 0.),
        Vec3::new(0.5, -0.5, 0.),
    ]
    .map(|p| p * Vec3::new(size.y, size.x, 0.) + offset)
}

/// Adjacent panels share an edge. Sample each edge once, retaining the strip's winding.
fn panels(
    count: u8,
    mut edge: impl FnMut(u8) -> [Vec3; 2],
) -> impl Iterator<Item = (u8, [Vec3; 4])> {
    let mut previous = edge(0);
    (0..count).map(move |segment| {
        let next = edge(segment + 1);
        let [a, c] = std::mem::replace(&mut previous, next);
        (segment, [a, next[0], c, next[1]])
    })
}

#[derive(Clone, Copy)]
struct Uv {
    rect: [i32; 4],
    offset: [f32; 2],
    size: [u32; 2],
}
impl Uv {
    fn new(rect: [i16; 4], size: [u32; 2]) -> Self {
        Self {
            rect: rect.map(i32::from),
            offset: [0.; 2],
            size,
        }
    }
    fn at(self, vertex: usize) -> [f32; 2] {
        std::array::from_fn(|axis| {
            let end = ((vertex >> axis) & 1) as i32;
            let texel = self.rect[axis] + end * self.rect[axis + 2];
            (texel as f32 + self.offset[axis]) / self.size[axis] as f32
        })
    }
    fn panel(mut self, layout: UvLayout, panel: u16, columns: u8) -> Self {
        self.rect = layout.panel(self.rect, panel, columns);
        self
    }
}

impl Vertices {
    fn strip(&mut self, points: [Vec3; 4], colors: [[f32; 4]; 2], uv: Uv) {
        for indices in [[0, 1, 2], [2, 1, 3]] {
            self.triangle(
                indices.map(|i| points[i]),
                indices.map(|i| colors[i / 2]),
                indices.map(|i| uv.at(i)),
            );
        }
    }
    fn triangle(&mut self, points: [Vec3; 3], colors: [[f32; 4]; 3], uv: [[f32; 2]; 3]) {
        let normal = (points[1] - points[0])
            .cross(points[2] - points[0])
            .normalize_or(Vec3::Z);
        for i in 0..3 {
            self.vertex(points[i], normal, uv[i], colors[i]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::materials::GeometryVertex;

    fn point(vertex: &GeometryVertex) -> Vec3 {
        Vec3::from_slice(&vertex.position)
    }

    struct Sample {
        visual: ParticleVisual,
        state: ParticleState,
        gradient: bool,
    }
    impl Sample {
        fn from(declaration: Declaration) -> Self {
            let Declaration::Particle { template, visual } = declaration else {
                unreachable!()
            };
            template.validate().unwrap();
            Self {
                visual,
                state: template.state,
                gradient: template.gradient,
            }
        }
        fn validate(&self) -> Result<()> {
            validate_shape(&self.visual, &self.state)
        }
        fn draw(&self, size: u32, camera: Mat3) -> Draw<'_> {
            Draw {
                state: &self.state,
                visual: &self.visual,
                gradient: self.gradient,
                heading: 0.,
                uv: Uv::new(self.state.uv, [size; 2]),
                camera,
            }
        }
        fn vertices(&self, size: u32) -> Result<Vertices> {
            self.draw(size, Mat3::IDENTITY).vertices()
        }
    }
    impl Draw<'_> {
        fn vertices(self) -> Result<Vertices> {
            let mut out = Vertices::default();
            self.fill(&mut out)?;
            assert!(!out.is_empty());
            Ok(out)
        }
    }

    fn fixture_particle(text: &str, field: &str, member: &str) -> Sample {
        let value: serde_json::Value = serde_json::from_str(text).unwrap();
        Sample::from(serde_json::from_value(value[field][member].clone()).unwrap())
    }
    fn guard_particle() -> Sample {
        fixture_particle(
            include_str!("../../../content/tests/fixtures/special-guard-particles.json"),
            "actors",
            "34",
        )
    }

    use ParticleShape::{Ring, Shell};

    /// Isolate the shape under test from the guard's authored camera rotation.
    fn shape(geometry: ParticleShape, orientation: Orientation) -> Sample {
        let mut sample = guard_particle();
        sample.visual.geometry = geometry;
        sample.visual.orientation = orientation;
        sample.visual.anchored = false;
        sample.visual.copies = 0;
        sample.state.angles = [0.; 3];
        sample.state.orbit = [0.; 3];
        sample
    }

    fn size(value: [f32; 3]) -> ParticleGeometry {
        ParticleGeometry::Size {
            value,
            velocity: [0.; 3],
            acceleration: [0.; 3],
        }
    }

    fn ring(segments: u8, uv_layout: UvLayout) -> ParticleShape {
        Ring {
            segments,
            uv_layout,
            flared: false,
            hidden: false,
        }
    }
    fn shell(segments: u8, uv_layout: UvLayout) -> ParticleShape {
        Shell {
            segments,
            uv_layout,
            elliptical: true,
        }
    }
    #[test]
    fn particle_bone_normals_keep_inverse_transpose_directions_and_native_collapse() -> Result<()> {
        let input_normals = [Vec3::X, Vec3::Y, Vec3::Z, Vec3::new(1., 2., 3.).normalize()];
        let shear = Mat3::from_cols(
            Vec3::new(2., 0.3, 0.),
            Vec3::new(0.7, 3., 0.2),
            Vec3::new(0., 0.4, 0.5),
        );
        for linear in [
            Mat3::from_diagonal(Vec3::new(2., 3., 0.5)),
            shear,
            shear * Mat3::from_diagonal(Vec3::new(-1., 1., 1.)),
        ] {
            let expected = linear.inverse().transpose();
            let mut data = Vertices::default();
            for normal in input_normals {
                data.vertex(Vec3::ZERO, normal, [0.; 2], [1.; 4]);
            }
            transform_bone(&mut data, Mat4::from_mat3(linear), Vec3::ZERO)?;
            for (v, input) in data.iter().zip(input_normals) {
                assert!(
                    Vec3::from_slice(&v.normal).abs_diff_eq((expected * input).normalize(), 1e-6)
                );
            }
        }

        // Original Shadow be15_anm021_000 slot38 ends, and slot39 starts,
        // with exact zero scale on both ancestors of hand37/hand54. Retain
        // the draw and geometry; its transformed triangles have zero area.
        let mut sample = guard_particle();
        sample.visual.geometry = ring(16, UvLayout::Repeat);

        let mut data = sample.vertices(512)?;
        let original = data.0.clone();
        let origin = Vec3::new(350., 110., 0.);
        let collapsed = Mat4::from_scale_rotation_translation(Vec3::ZERO, Quat::IDENTITY, origin);
        transform_bone(&mut data, collapsed, Vec3::new(1., 2., 3.))?;
        resonance_content::observe!(!data.is_empty(), data.len() => original.len());
        for (v, base) in data.iter().zip(original) {
            assert_eq!(v.position[..3], origin.to_array());
            assert!(Vec3::from_slice(&v.normal).is_finite());
            assert_eq!(v.color, base.color);
            assert_eq!(v.uv, base.uv);
        }
        let invalid = Mat4::from_diagonal(Vec4::new(f32::NAN, 1., 1., 1.));
        assert!(transform_bone(&mut data, invalid, Vec3::ZERO).is_err());
        Ok(())
    }

    #[test]
    fn changing_particle_geometry_keeps_hidden_and_failed_draws_valid() -> Result<()> {
        let mut sample = guard_particle();

        use super::super::{DrawOrder, GeometryStream, Layer};
        use crate::native::Stream;
        let mut world = World::new();
        let mut stream = GeometryStream::default();
        let order = DrawOrder(Layer::Effects, 0, 0);
        let mut publish = |draw: &mut dyn FnMut(&mut Vertices) -> Result<()>| -> Result<_> {
            let mut writer = stream.record();
            writer.publish(&default(), None, order, draw)?;
            writer.submit(&mut world.commands(), GlobalTransform::IDENTITY, ());
            world.flush();
            let root = world.entity(stream.root.unwrap());
            Ok((
                root.get::<Stream>().unwrap().clone(),
                *root.get::<Visibility>().unwrap() == Visibility::Inherited,
            ))
        };
        let (data, _) = publish(&mut |out| {
            out.extend(sample.vertices(512)?.0.into_iter().take(3));
            Ok(())
        })?;
        let storage = || {
            let v = &data.draws()[0].vertices;
            (v.as_ptr(), v.capacity())
        };
        let snapshot = || {
            let mut stream = crate::materials::GeometryFrame::default();
            data.draws()[0].append_to(&mut stream);
            stream.finish();
            stream.vertices
        };
        for (shape, count) in [
            (ParticleShape::Sphere { columns: 16 }, 960),
            (ParticleShape::Quad, 6),
            (ParticleShape::NoDraw, 0),
            (ParticleShape::Sphere { columns: 16 }, 960),
        ] {
            sample.visual.geometry = shape;
            sample.visual.copies = 0;
            let previous = snapshot();
            let original = storage();
            let (_, visible) =
                publish(&mut |vertices| sample.draw(512, Mat3::IDENTITY).fill(vertices))?;
            assert_eq!(visible, count > 0);
            let published = snapshot();
            assert!(
                !published.is_empty(),
                "empty geometry must never be published"
            );
            if !visible {
                resonance_content::observe!(storage() => original, published => previous);
                continue;
            }
            assert_eq!(published.len(), count);
            let fresh = sample.vertices(512)?;
            assert_eq!(published, fresh.0);
            for v in published {
                assert_eq!(v.position[3], 1.);
                assert_eq!(v.normal[3], 0.);
                assert_eq!(v.uv[2..], v.uv[..2]);
            }
        }
        // Failed generation must not publish partial or empty geometry either.
        let previous = snapshot();
        let original = storage();
        assert!(
            publish(&mut |vertices| {
                vertices.vertex(Vec3::ZERO, Vec3::Z, [0.; 2], [1.; 4]);
                bail!("failed particle geometry")
            })
            .is_err()
        );
        resonance_content::observe!(original => storage(), snapshot() => previous);
        Ok(())
    }

    #[test]
    fn radial_quads_keep_ring_centers_and_advance_texture_panels() -> Result<()> {
        let mut sample = shape(
            ParticleShape::RadialQuads {
                flat: true,
                uv_layout: UvLayout::Advance,
            },
            Orientation::Billboard,
        );
        sample.state.geometry_count = 12;
        sample.state.uv = [0, 0, 16, 16];
        sample.state.geometry = size([40., 40., 128.]);

        sample.validate()?;
        let data = sample.vertices(256)?;
        assert_eq!(data.len(), 72);
        for (segment, vertices) in data.chunks_exact(6).enumerate() {
            let center = vertices.iter().map(point).sum::<Vec3>() / 6.;
            assert!((center.truncate().length() - 128.).abs() < 0.001);
            assert_eq!(center.z, 0.);
            assert_eq!(vertices[0].uv[0], segment as f32 / 16.);
        }
        Ok(())
    }

    #[test]
    fn polygon_bands_close_with_consistent_winding_and_repeat_their_atlas_panel() -> Result<()> {
        for (polygon, segments) in [
            (ParticleShape::TriangleBand, 3),
            (ParticleShape::SquareBand, 4),
        ] {
            let mut sample = shape(polygon, Orientation::World);
            sample.state.uv = [384, 384, 64, 64];
            sample.state.geometry = size([8., 96., 304.]);

            sample.validate()?;
            let data = sample.vertices(512)?;
            assert_eq!(data.len(), segments * 6);
            for edge in 0..segments {
                let start = edge * 6;
                let next = (edge + 1) % segments * 6;
                assert_eq!(data[start + 1].position[..3], data[next].position[..3]);
                assert_eq!(data[start + 5].position[..3], data[next + 2].position[..3]);
                assert_eq!(
                    data.as_chunks::<6>().0[edge].map(|v| v.uv),
                    data.as_chunks::<6>().0[0].map(|v| v.uv)
                );
                for (vertex, radius) in [304., 304., 400., 400., 304., 400.].into_iter().enumerate()
                {
                    let point = point(&data[start + vertex]);
                    assert!((point.truncate().length() - radius).abs() < 0.001);
                    assert_eq!(point.z, 4.);
                }
            }
            assert_eq!(data[0].uv[..2], [0.75, 0.75]);
            assert_eq!(data[5].uv[..2], [0.875, 0.875]);
            for triangle in data.as_chunks::<3>().0 {
                let [a, b, c] = triangle.each_ref().map(point);
                assert!((b - a).cross(c - a).z < 0.);
            }
            sample.visual.copies = 1;
            assert!(sample.validate().is_err());
        }
        Ok(())
    }

    #[test]
    fn billboard_trails_use_constructor_displacement_before_template_displacement() -> Result<()> {
        let mut sample = shape(ParticleShape::BillboardTrail, Orientation::Billboard);
        sample.state.geometry_count = 2;
        sample.state.segment_offset = [None, None, Some(14.)];
        sample.state.geometry = ParticleGeometry::BillboardTrail {
            size: [2., 4.],
            radius: 0.,
            radius_velocity: 0.,
            segment_size_step: [0.; 3],
            segment_offset: [0., 0., 99.],
            segment_angle_step: 0.,
            steps_per_segment: 1,
        };

        sample.validate()?;
        for distance in [14., 99.] {
            let data = sample.vertices(512)?;
            assert_eq!(data.len(), 12);
            let first = point(&data[0]);
            let second = point(&data[6]);
            assert_eq!(second - first, Vec3::new(0., 0., -distance));
            sample.state.segment_offset = [None; 3];
        }
        Ok(())
    }

    #[test]
    fn group_billboards_use_live_bone_positions_and_empty_groups_draw_nothing() -> Result<()> {
        let mut sample = shape(ParticleShape::Quad, Orientation::Billboard);
        sample.state.effect_group = Some(9);
        sample.state.offset = [0., 3., 0.];
        sample.state.geometry = size([2., 4., 0.]);

        let mut data = Vertices::default();
        let render = |data: &mut Vertices, points: &[Vec3]| {
            sample
                .draw(64, Mat3::IDENTITY)
                .group(data, points.iter().copied().map(Ok))
        };
        render(&mut data, &[])?;
        assert!(data.is_empty());
        render(
            &mut data,
            &[Vec3::new(10., 20., 30.), Vec3::new(40., 50., 60.)],
        )?;
        let positions = data.iter().map(point).collect::<Vec<_>>();
        assert_eq!(positions.len(), 12);
        for (first, second) in positions[..6].iter().zip(&positions[6..]) {
            assert_eq!(*second - *first, Vec3::splat(30.));
            assert!(first[0] < 20. && first[1] < 30. && first[2] < 40.);
        }
        Ok(())
    }

    #[test]
    fn motion_trail_joins_bends_and_fades_while_stopped() -> Result<()> {
        let mut sample = Sample::from(serde_json::from_value(serde_json::json!({
            "kind": "particle",
            "template": {
                "follow_origin": true, "gradient": true,
                "state": {
                    "geometry": {"MotionTrail": {"width": 2}},
                    "geometry_count": 3,
                    "colors": [[240, 240, 240, 240], [0, 0, 0, 0]]
                }
            },
            "visual": {
                "geometry": {"kind": "ribbon"},
                "texture": {"kind": "untextured"},
                "blend": "additive"
            }
        }))?);
        sample.validate()?;

        let head = [6., 3., 5.];
        let ParticleGeometry::MotionTrail { points, .. } = &mut sample.state.geometry else {
            panic!("expected motion trail")
        };
        points.extend([head, head, [2., 3., 5.], [2., 4., 5.]]);
        let output = sample.vertices(1)?;
        assert_eq!(output.len(), 12);
        assert_eq!(output[0].position[..3], [0., -1., 0.]);
        assert_eq!(output[1].position[..3], [0., 1., 0.]);
        assert_eq!(output[2].position[..3], output[6].position[..3]);
        assert_eq!(output[5].position[..3], output[7].position[..3]);
        assert_eq!(output[0].color, [160. / 255.; 4]);
        assert_eq!(output[11].color, [0.; 4]);
        Ok(())
    }

    #[test]
    fn ribbon_connects_segments_uses_three_atlas_rows_and_preserves_state() -> Result<()> {
        let mut sample = shape(
            ParticleShape::Ribbon { depth: false },
            Orientation::Billboard,
        );
        sample.gradient = true;
        sample.state.uv = [7, 11, 4, 6];
        sample.state.colors = [[128; 4], [0; 4]];
        sample.state.geometry_count = 4;
        sample.state.geometry = ParticleGeometry::Ribbon {
            length: 8.,
            width: 4.,
            jitter: 104.,
            phase: 6,
            phase_period: 0,
        };
        sample.validate()?;

        let before = sample.state.clone();
        let output = sample.vertices(64)?;
        assert_eq!(output.len(), 24);
        assert_eq!(output[0].position[..3], [-2., 8., 0.]);
        assert_eq!(output[2].position[..3], [2., 6., 0.]);
        assert_eq!(output[14].position[..3], [36., 2., 0.]);
        assert_eq!(output[23].position[..3], [2., 0., 0.]);
        for pair in output.as_chunks::<6>().0.windows(2) {
            let [a, b] = [pair[0], pair[1]].map(|quad| quad.each_ref().map(point));
            assert_eq!([a[3], a[5]], [b[0], b[1]]);
        }
        assert_eq!(
            [0, 1, 2, 3].map(|segment| output[segment * 6].uv[1]),
            [11., 17., 17., 23.].map(|v| v / 64.)
        );
        assert_eq!(output[2].color, [96. / 255.; 4]);
        assert_eq!(sample.state, before);
        assert_eq!(output.0, sample.vertices(64)?.0);
        if let ParticleGeometry::Ribbon { phase, .. } = &mut sample.state.geometry {
            *phase = 255;
        }
        for count in [4, 5, 6] {
            sample.state.geometry_count = count;
            let output = sample.vertices(64)?;
            assert_eq!(output.len(), usize::from(count) * 6);
        }
        Ok(())
    }

    #[test]
    fn sphere_geometry_is_world_oriented_and_does_not_advance_state() -> Result<()> {
        let mut sample = guard_particle();

        sample.state.angles = [0.; 3];
        let ParticleGeometry::Size { value, .. } = &mut sample.state.geometry else {
            panic!("sphere dimensions");
        };
        *value = [10., 777., 20.];
        let before = sample.state.clone();
        let camera = Mat3::from_rotation_x(0.7) * Mat3::from_rotation_y(1.1);
        let output = sample.draw(512, camera).vertices()?;
        let held = sample.vertices(512)?;
        assert_eq!(output.len(), 960);
        assert_eq!(output.0, held.0);
        assert_eq!(sample.state, before);
        assert!(
            output.iter().map(point).all(|point| point[0].abs() <= 20.
                && point[1].abs() <= 20.
                && point[2].abs() <= 10.)
        );
        sample.visual.geometry = ParticleShape::Sphere { columns: 8 };
        sample.validate()?;
        let coarse = sample.draw(512, camera).vertices()?;
        assert_eq!(coarse.len(), output.len() / 2);
        sample.visual.geometry = ParticleShape::Sphere { columns: 0 };
        assert!(sample.validate().is_err());
        Ok(())
    }

    #[test]
    fn spiral_vertices_follow_live_signed_segment_steps() -> Result<()> {
        let mut sample = fixture_particle(
            include_str!("../../../game/tests/fixtures/sheena-normal-particles.json"),
            "declarations",
            "45",
        );
        sample.validate()?;

        sample.state.angles = [0.; 3];
        let forward = sample.vertices(512)?;
        let ParticleGeometry::Spiral {
            segment_angle_step, ..
        } = &mut sample.state.geometry
        else {
            panic!("spiral dimensions");
        };
        *segment_angle_step = -*segment_angle_step;
        let reverse = sample.vertices(512)?;
        assert_eq!(forward.len(), 24);
        assert_eq!(reverse.len(), 24);
        assert!(forward.iter().map(point).any(|point| point[1] < -1.));
        for (forward, reverse) in forward.iter().map(point).zip(reverse.iter().map(point)) {
            assert_eq!(forward[0], reverse[0]);
            assert_eq!(forward[1], -reverse[1]);
            assert_eq!(forward[2], reverse[2]);
        }
        Ok(())
    }

    #[test]
    fn orbit_billboards_keep_fractional_angles_and_radius() -> Result<()> {
        let mut sample = shape(ParticleShape::Orbit, Orientation::World);

        sample.state.geometry_count = 4;
        sample.state.angles = [0., -90., 0.5];
        sample.state.orbit = [0.; 3];
        let ParticleGeometry::Size { value, .. } = &mut sample.state.geometry else {
            panic!("orbit size");
        };
        *value = [2., 2., 10.];
        let output = sample.vertices(512)?;
        assert_eq!(output.len(), 24);
        for quad in output.as_chunks::<6>().0 {
            let center = (point(&quad[0]) + point(&quad[5])) * 0.5;
            assert!((center.length() - 10.).abs() < 0.00001);
        }
        let first = (output[0].position[1] + output[5].position[1]) * 0.5;
        assert!(first > 0. && first < 0.1);
        Ok(())
    }

    #[test]
    fn shadow_batch_keeps_footprints_and_fades_at_edges() {
        let mut data = Vertices::default();
        shadows(&mut data, []);
        assert!(data.is_empty());
        shadows(
            &mut data,
            [
                ([10., 1., 30.], 20., [0, 0, 0, 255]),
                ([90., 1., 30.], 10., [0, 0, 0, 128]),
            ],
        );
        let points = data.iter().map(point).collect::<Vec<_>>();
        assert!(points.iter().any(|p| p[0] < 10.));
        assert!(points.iter().any(|p| p[0] > 90.));
        assert!(points.iter().all(|p| p[1] == 1.
            && ((p[0] - 10.).hypot(p[2] - 30.) <= 20.001
                || (p[0] - 90.).hypot(p[2] - 30.) <= 10.001)));
        assert!(data.iter().all(|v| v.normal[1] > 0.99));
        let colors = data.iter().map(|v| v.color).collect::<Vec<_>>();
        assert!(colors.iter().any(|c| c[3] == 0.));
        assert!(colors.iter().any(|c| c[3] == 1.));
        assert!(colors.iter().any(|c| c[3] == 128. / 255.));
        assert!(colors.iter().all(|c| (0. ..=1.).contains(&c[3])));

        let footprint = |lift| {
            let mut disc = Vertices::default();
            contact_shadow(&mut disc, [0., 1., 0.], 20., [0, 0, 0, 128], lift);
            // The fan and both annuli must survive back-face culling.
            for triangle in disc.as_chunks::<3>().0 {
                let [a, b, c] = triangle.each_ref().map(point);
                assert!((b - a).cross(c - a).y > 0.);
            }
            let peak = disc.iter().map(|v| v.color[3]).fold(0., f32::max);
            let edge = disc.iter().map(|v| v.position[0]).fold(0., f32::max);
            assert!(disc.iter().any(|v| v.color[3] > 0. && v.color[3] < peak));
            (peak, edge)
        };
        let ground = footprint(0.);
        let airborne = footprint(60.);
        assert_eq!(ground.0, 128. / 255.);
        assert!(airborne.0 < ground.0 && airborne.1 > ground.1);
    }

    #[test]
    fn uv_coordinates_do_not_wrap_or_remove_zero_size_geometry() {
        let uv = Uv::new([32764, 0, 8, -16], [512, 256]).panel(UvLayout::Advance, 1, 0);
        assert_eq!(uv.at(0), [32772. / 512., 0.]);
        assert_eq!(uv.at(3), [32780. / 512., -16. / 256.]);
        let mut vertices = Vertices::default();
        vertices.strip(
            quad(Vec3::new(80., 40., 0.), Vec3::ZERO),
            [[1.; 4]; 2],
            Uv::new([0; 4], [512; 2]),
        );
        resonance_content::observe!(vertices.len() => 6, vertices.iter().all(|v| v.uv == [0.; 4]));
        let uv = Uv::new([2, 0, 8, 16], [1; 2]);
        assert_eq!(uv.panel(UvLayout::Cycle, 128, 0).at(0), [1026., 0.]);
        assert_eq!(uv.panel(UvLayout::HalfWidthCycle, 1, 0).at(0), [6., 0.]);
        assert_eq!(uv.panel(UvLayout::HalfWidthCycle, 2, 0).at(0), [2., 0.]);
    }

    const RECT: [i16; 4] = [2, 3, 8, 16];
    fn panel_uv(shape: ParticleShape, columns: u8) -> Result<Vec<[f32; 2]>> {
        let mut sample = guard_particle();

        sample.visual.geometry = shape;
        sample.state.uv = RECT;
        sample.state.geometry_count = columns;
        Ok(sample
            .vertices(1)?
            .iter()
            .map(|v| [v.uv[0], v.uv[1]])
            .collect())
    }

    #[test]
    fn particle_uv_cycles_keep_columns_127_and_128_unsigned() -> Result<()> {
        for columns in [127, 128] {
            for shape in [ring(130, UvLayout::Cycle), shell(130, UvLayout::Cycle)] {
                let uv = panel_uv(shape.clone(), columns)?;
                let i = usize::from(columns);
                for (column, x) in [(i - 1, 2. + 8. * (i - 1) as f32), (i, 2.), (i + 1, 10.)] {
                    assert_eq!(uv[column * 6], [x, 3.], "{shape:?} with {columns} columns");
                }
            }
            let halves = u16::from(columns) * 2;
            let half = |i| {
                Uv::new(RECT, [1; 2])
                    .panel(UvLayout::HalfWidthCycle, i, columns)
                    .at(0)
            };
            assert_eq!(half(halves - 1), [2. + 4. * f32::from(halves - 1), 3.]);
            assert_eq!(half(halves), [2., 3.]);
        }
        Ok(())
    }

    #[test]
    fn particle_uv_layout_is_independent_of_ring_and_shell_tessellation() -> Result<()> {
        use UvLayout::{AlternatingHalves, HalfWidthCycle, Repeat};
        for (make, segments, layout, starts) in [
            (
                ring as fn(u8, UvLayout) -> ParticleShape,
                16,
                HalfWidthCycle,
                [2., 6., 10., 14., 18., 22., 2., 6.],
            ),
            (
                shell,
                8,
                AlternatingHalves { panels_per_half: 4 },
                [2., 2., 2., 2., 6., 6., 6., 6.],
            ),
        ] {
            let draw = |count, layout| panel_uv(make(count, layout), 3);
            let coarse = draw(segments, layout)?;
            let fine = draw(segments * 2, layout)?;
            assert_eq!(coarse, fine[..coarse.len()], "{layout:?}");
            for (panel, start) in fine.as_chunks::<6>().0.iter().zip(starts) {
                assert_eq!(panel[..2], [[start, 3.], [start + 4., 3.]], "{layout:?}");
            }
            for panel in draw(segments * 2, Repeat)?.as_chunks::<6>().0 {
                assert_eq!(panel[..2], [[2., 3.], [10., 3.]], "{layout:?}");
            }
        }
        let mut invalid = guard_particle();
        invalid.visual.geometry = shell(16, AlternatingHalves { panels_per_half: 0 });
        assert!(invalid.validate().is_err());
        Ok(())
    }
}
