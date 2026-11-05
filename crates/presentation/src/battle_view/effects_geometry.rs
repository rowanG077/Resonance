//! Draw-only particle geometry. Motion, palette selection and lifetime come from
//! the authoritative frame; drawing never advances a particle or consumes RNG.
pub(super) use crate::weapon_geometry::Vertices;
use anyhow::{Result, bail, ensure};
use bevy::prelude::*;
use resonance_battle::{ParticleFrame, ParticleGeometry, ParticleState};
use resonance_content::battle_effect::{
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
    vertices.clear();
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
    shadows: impl Iterator<Item = ([f32; 3], f32, [u8; 4])>,
) {
    vertices.clear();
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

pub(super) fn validate(declaration: &Declaration) -> Result<()> {
    if let Declaration::ModelParticle { visual, .. } = declaration {
        ensure!(
            visual.blend <= 2,
            "model particle blend {} is unsupported",
            visual.blend
        );
        return Ok(());
    }
    let visual = declaration.particle_visual()?;
    let template = declaration.template()?;
    ensure!(
        visual.blend <= 2,
        "particle blend {} is unsupported",
        visual.blend
    );
    match &visual.geometry {
        ParticleShape::Unsupported { reason } => bail!("{reason}"),
        ParticleShape::Ring { segments, .. }
        | ParticleShape::Disc { segments, .. }
        | ParticleShape::Shell { segments, .. } => {
            ensure!(*segments > 0, "particle has no geometry segments");
        }
        ParticleShape::Sphere { columns } | ParticleShape::Hemisphere { columns } => {
            ensure!(*columns > 0, "sphere has no columns")
        }
        ParticleShape::VertexQuad { copy_axis, .. } => {
            ensure!(*copy_axis < 3, "invalid particle copy axis")
        }
        ParticleShape::Ribbon { depth } => {
            let valid = match template.state.geometry {
                ParticleGeometry::Ribbon { jitter, .. } => jitter >= 0.,
                ParticleGeometry::MotionTrail { .. } => !depth && !visual.ground_relative,
                _ => false,
            };
            ensure!(valid && visual.copies == 0, "invalid ribbon geometry");
        }
        ParticleShape::TriangleBand | ParticleShape::SquareBand => {
            ensure!(
                matches!(template.state.geometry, ParticleGeometry::Size { .. })
                    && visual.copies == 0,
                "invalid polygon band geometry"
            );
        }
        ParticleShape::RadialQuads { .. } => {
            ensure!(
                template.state.geometry_count > 0 && visual.copies == 0,
                "invalid radial quad geometry"
            );
        }
        ParticleShape::Spiral {
            radius_step,
            segment_offset,
            steps_per_segment,
            ..
        } => {
            ensure!(
                *steps_per_segment > 0
                    && radius_step.is_finite()
                    && segment_offset.iter().all(|v| v.is_finite()),
                "invalid spiral geometry"
            );
        }
        _ => {}
    }
    if let ParticleShape::Ring { uv_layout, .. }
    | ParticleShape::Shell { uv_layout, .. }
    | ParticleShape::Spiral { uv_layout, .. } = &visual.geometry
        && let UvLayout::AlternatingHalves { panels_per_half } = uv_layout
    {
        ensure!(
            *panels_per_half > 0,
            "particle UV layout has no panels per half"
        );
    }
    if matches!(
        visual.geometry,
        ParticleShape::Orbit
            | ParticleShape::BillboardTrail
            | ParticleShape::Spiral { .. }
            | ParticleShape::Ribbon { .. }
    ) {
        ensure!(
            template.state.geometry_count > 0,
            "particle has no geometry segments"
        );
    }
    Ok(())
}

pub(super) fn particle(
    data: &mut Vertices,
    particle: &ParticleFrame,
    declaration: &Declaration,
    texture_size: [u32; 2],
    camera: Mat3,
    bone_world: Option<Mat4>,
) -> Result<()> {
    data.clear();
    ensure!(
        declaration.template()?.owner_bone.is_some() == bone_world.is_some(),
        "particle owner bone is not bound"
    );
    fill_geometry(
        data,
        &particle.state,
        declaration,
        if bone_world.is_some() {
            0.
        } else {
            particle.heading
        },
        Uv::particle(particle, texture_size),
        camera,
    )?;
    if data.is_empty() {
        return Ok(());
    }
    let offset = Vec3::from_array(particle.state.offset);
    let visual = declaration.particle_visual()?;
    let origin = if let Some(matrix) = bone_world {
        if !matches!(visual.geometry, ParticleShape::Quad)
            || !matches!(visual.orientation, Orientation::Billboard)
        {
            return transform_bone(data, matrix, offset);
        }
        // Place the billboard at the animated joint while keeping its axes camera-facing.
        let origin = matrix.transform_point3(offset);
        ensure!(origin.is_finite(), "invalid billboard attachment");
        origin
    } else {
        let mut origin = Vec3::from_array(particle.origin) + offset;
        // Ground-relative sprites ignore emitter height.
        if visual.ground_relative {
            origin.y = 0.1 + offset.y;
        }
        origin
    };
    for position in &mut data.positions {
        *position = (Vec3::from_array(*position) + origin).to_array();
    }
    Ok(())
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
    ensure!(
        matrix.is_finite() && normal_matrix.is_finite(),
        "invalid particle bone matrix"
    );
    for position in &mut data.positions {
        *position = matrix
            .transform_point3(Vec3::from_array(*position) + offset)
            .to_array();
    }
    for normal in &mut data.normals {
        *normal = (normal_matrix * Vec3::from_array(*normal))
            .normalize_or(Vec3::Z)
            .to_array();
    }
    Ok(())
}

pub(super) fn group(
    out: &mut Vertices,
    state: &ParticleState,
    heading: f32,
    declaration: &Declaration,
    uv: Uv,
    camera: Mat3,
    mut points: impl Iterator<Item = Result<Vec3>>,
) -> Result<()> {
    out.clear();
    ensure!(
        matches!(declaration.particle_visual()?.geometry, ParticleShape::Quad),
        "effect group requires billboard geometry"
    );
    let Some(first) = points.next().transpose()? else {
        return Ok(());
    };
    ensure!(first.is_finite(), "invalid particle group position");
    fill_geometry(out, state, declaration, heading, uv, camera)?;
    let base_len = out.positions.len();
    let offset = Vec3::from_array(state.offset);
    for point in points {
        let point = point?;
        ensure!(point.is_finite(), "invalid particle group position");
        // Keep the first quad local until all copies have been appended.
        for index in 0..base_len {
            let position = Vec3::from_array(out.positions[index]) + point + offset;
            out.positions.push(position.to_array());
        }
        out.normals.extend_from_within(..base_len);
        out.colors.extend_from_within(..base_len);
        out.uv.extend_from_within(..base_len);
    }
    for position in &mut out.positions[..base_len] {
        *position = (Vec3::from_array(*position) + first + offset).to_array();
    }
    Ok(())
}

fn fill_geometry(
    out: &mut Vertices,
    state: &ParticleState,
    declaration: &Declaration,
    heading: f32,
    uv: Uv,
    camera: Mat3,
) -> Result<()> {
    use ParticleShape::*;
    out.clear();
    ensure!(
        uv.size.iter().all(|&v| v > 0) && camera.is_finite() && heading.is_finite(),
        "invalid particle texture size or orientation"
    );
    if matches!(declaration, Declaration::ModelParticle { .. }) {
        return Ok(());
    }
    let p = declaration.particle_visual()?;
    let gradient = declaration.template()?.gradient;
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
        RadialQuads { flat, advance_u } => {
            let count = state.geometry_count;
            ensure!(count > 0, "radial particle has no segments");
            let mut points = quad(size, Vec3::ZERO);
            if !*flat {
                points = points.map(|point| Vec3::new(0., point.x, point.y));
            }
            let layout = if *advance_u {
                UvLayout::Advance
            } else {
                UvLayout::Repeat
            };
            for segment in 0..count {
                let orbit =
                    Mat3::from_rotation_z(360. * f32::from(segment) / f32::from(count) * DEGREES);
                out.strip(
                    points.map(|point| basis * (orbit * (point + Vec3::X * size.z)) + anchor),
                    colors,
                    uv.panel(layout, u16::from(segment), count),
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
                    [point(segment + 1), point(segment), Vec3::new(0., 0., z)].map(|v| basis * v),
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
            let first_row = if hemisphere {
                SPHERE_LATITUDE_BANDS / 2
            } else {
                0
            };
            let row_count = SPHERE_LATITUDE_BANDS - first_row;
            for row in 0..row_count {
                let colors = [row, row + 1].map(|r| segment_color(state, gradient, r, row_count));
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
    ensure!(
        out.positions.iter().flatten().all(|v| v.is_finite()),
        "particle geometry overflow"
    );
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
    ensure!(count > 0 && jitter >= 0., "invalid ribbon dimensions");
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
    let (segments, layout, flared, elliptical) = match p.geometry {
        TriangleBand | SquareBand => {
            let (segments, phase) = if p.geometry == TriangleBand {
                (3, -30.)
            } else {
                (4, -45.)
            };
            let depth = size.x * if p.anchored { 1. } else { 0.5 };
            let edge = |corner: u8| {
                let direction =
                    circle(phase + 360. / f32::from(segments) * f32::from(corner % segments));
                [size.z, size.z + size.y].map(|radius| basis * (direction * radius).extend(depth))
            };
            for (_, points) in panels(segments, edge) {
                out.strip(points, colors, uv);
            }
            return;
        }
        Ring {
            segments,
            uv_layout,
            flared,
            ..
        } => (segments, uv_layout, flared, false),
        Shell {
            segments,
            uv_layout,
            elliptical,
        } => (segments, uv_layout, false, elliptical),
        _ => unreachable!("only polygon bands, rings, and shells use band geometry"),
    };
    let [height, width, radius] = size.to_array();
    let shell = matches!(p.geometry, Shell { .. });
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
    if matches!(
        p.orientation,
        Orientation::FixedWorld | Orientation::FollowMotion
    ) {
        Mat3::from_rotation_y(angles.y * DEGREES)
            * Mat3::from_rotation_x(angles.x * DEGREES)
            * Mat3::from_rotation_z(angles.z * DEGREES)
    } else if p.orientation == Orientation::Billboard {
        camera * Mat3::from_rotation_z(angles.z * DEGREES)
    } else if p.orientation == Orientation::Camera {
        camera
            * Mat3::from_rotation_y(angles.y * DEGREES)
            * Mat3::from_rotation_x(angles.x * DEGREES)
            * Mat3::from_rotation_z(angles.z * DEGREES)
    } else {
        world_orientation(angles, heading)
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
pub(super) struct Uv {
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
    pub(super) fn particle(particle: &ParticleFrame, size: [u32; 2]) -> Self {
        Self {
            offset: particle.uv_offset,
            ..Self::new(particle.state.uv, size)
        }
    }
    fn at(self, vertex: usize) -> [f32; 2] {
        [
            ((self.rect[0] + (vertex & 1) as i32 * self.rect[2]) as f32 + self.offset[0])
                / self.size[0] as f32,
            ((self.rect[1] + (vertex / 2) as i32 * self.rect[3]) as f32 + self.offset[1])
                / self.size[1] as f32,
        ]
    }
    fn panel(mut self, layout: UvLayout, panel: u16, columns: u8) -> Self {
        let column = match layout {
            UvLayout::Repeat => 0,
            UvLayout::Advance => panel,
            UvLayout::Cycle if columns == 0 => panel,
            UvLayout::Cycle => panel % u16::from(columns),
            UvLayout::HalfWidthCycle => {
                self.rect[2] >>= 1;
                panel % (u16::from(columns.max(1)) * 2)
            }
            UvLayout::AlternatingHalves { panels_per_half } => {
                self.rect[2] >>= 1;
                (panel / u16::from(panels_per_half)) % 2
            }
        };
        self.rect[0] += self.rect[2] * i32::from(column);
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
        self.positions.extend(points.map(|p| p.to_array()));
        self.normals.extend([normal.to_array(); 3]);
        self.colors.extend(colors);
        self.uv.extend(uv);
    }
}

/// Stage geometry in reusable CPU buffers before publishing nonempty triangles.
/// Hidden and failed draws retain their last valid GPU geometry.
pub(super) fn update_geometry(
    data: &crate::materials::GeometryData,
    vertices: &mut Vertices,
    draw: impl FnOnce(&mut Vertices) -> Result<()>,
) -> Result<bool> {
    vertices.clear();
    draw(vertices)?;
    if vertices.is_empty() {
        return Ok(false);
    }
    data.replace(vertices.packed());
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geometry(
        state: &ParticleState,
        declaration: &Declaration,
        size: u32,
        camera: Mat3,
    ) -> Result<Vertices> {
        let mut vertices = Vertices::default();
        fill_geometry(
            &mut vertices,
            state,
            declaration,
            0.,
            Uv::new(state.uv, [size; 2]),
            camera,
        )?;
        assert!(!vertices.is_empty());
        Ok(vertices)
    }

    fn fixture_particle(text: &str, field: &str, member: &str) -> Declaration {
        let value: serde_json::Value = serde_json::from_str(text).unwrap();
        serde_json::from_value(value[field][member].clone()).unwrap()
    }

    fn guard_particle() -> Declaration {
        fixture_particle(
            include_str!("../../../content/tests/fixtures/special-guard-particles.json"),
            "actors",
            "34",
        )
    }

    use crate::battle_view::fixtures::visual;
    use ParticleShape::{Ring, Shell};

    /// Isolate the shape under test from the guard's authored camera rotation.
    fn shape(geometry: ParticleShape, orientation: Orientation) -> Declaration {
        let mut declaration = guard_particle();
        let visual = visual(&mut declaration);
        visual.geometry = geometry;
        visual.orientation = orientation;
        visual.anchored = false;
        visual.copies = 0;
        let state = &mut declaration.template_mut().unwrap().state;
        state.angles = [0.; 3];
        state.orbit = [0.; 3];
        declaration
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
            let mut data = Vertices {
                normals: input_normals.map(|normal| normal.to_array()).to_vec(),
                ..Default::default()
            };
            transform_bone(&mut data, Mat4::from_mat3(linear), Vec3::ZERO)?;
            for (actual, input) in data.normals.iter().zip(input_normals) {
                assert!(
                    Vec3::from_array(*actual).abs_diff_eq((expected * input).normalize(), 1e-6)
                );
            }
        }

        // Original Shadow be15_anm021_000 slot38 ends, and slot39 starts,
        // with exact zero scale on both ancestors of hand37/hand54. Retain
        // the draw and geometry; its transformed triangles have zero area.
        let mut declaration = guard_particle();
        visual(&mut declaration).geometry = ring(16, UvLayout::Repeat);
        let state = declaration.particle()?.state;
        let mut data = geometry(&state, &declaration, 512, Mat3::IDENTITY)?;
        let vertex_count = data.positions.len();
        let colors = data.colors.clone();
        let uv = data.uv.clone();
        let origin = Vec3::new(350., 110., 0.);
        let collapsed = Mat4::from_scale_rotation_translation(Vec3::ZERO, Quat::IDENTITY, origin);
        transform_bone(&mut data, collapsed, Vec3::new(1., 2., 3.))?;
        assert!(vertex_count > 0);
        assert_eq!(data.positions.len(), vertex_count);
        assert!(data.positions.iter().all(|p| *p == origin.to_array()));
        assert!(
            data.normals
                .iter()
                .all(|n| Vec3::from_array(*n).is_finite())
        );
        assert_eq!(data.colors, colors);
        assert_eq!(data.uv, uv);
        let invalid = Mat4::from_diagonal(Vec4::new(f32::NAN, 1., 1., 1.));
        assert!(transform_bone(&mut data, invalid, Vec3::ZERO).is_err());
        Ok(())
    }

    #[test]
    fn changing_particle_geometry_keeps_hidden_and_failed_draws_valid() -> Result<()> {
        let mut declaration = guard_particle();
        let state = declaration.particle()?.state;
        let data = crate::materials::GeometryData::default();
        data.replace(std::iter::repeat_n(
            crate::materials::GeometryVertex {
                position: [0.; 4],
                normal: [0.; 4],
                uv: [0.; 4],
                color: [1.; 4],
            },
            3,
        ));
        let mut vertices = Vertices::default();
        let snapshot = || {
            let mut stream = crate::materials::GeometryFrame::default();
            data.append_to(&mut stream);
            stream.finish();
            stream.vertices
        };
        for (shape, count) in [
            (ParticleShape::Sphere { columns: 16 }, 960),
            (ParticleShape::Quad, 6),
            (ParticleShape::NoDraw, 0),
            (ParticleShape::Sphere { columns: 16 }, 960),
        ] {
            visual(&mut declaration).geometry = shape;
            visual(&mut declaration).copies = 0;
            let previous = snapshot();
            let storage = data.storage();
            let visible = update_geometry(&data, &mut vertices, |vertices| {
                fill_geometry(
                    vertices,
                    &state,
                    &declaration,
                    0.,
                    Uv::new(state.uv, [512; 2]),
                    Mat3::IDENTITY,
                )
            })?;
            assert_eq!(visible, count > 0);
            let published = snapshot();
            assert!(
                !published.is_empty(),
                "empty geometry must never be published"
            );
            if !visible {
                assert_eq!(data.storage(), storage);
                assert_eq!(published, previous);
                continue;
            }
            assert_eq!(published.len(), count);
            let fresh = geometry(&state, &declaration, 512, Mat3::IDENTITY)?;
            for (index, vertex) in published.iter().enumerate() {
                assert_eq!(&vertex.position[..3], fresh.positions[index]);
                assert_eq!(&vertex.normal[..3], fresh.normals[index]);
                assert_eq!(vertex.color, fresh.colors[index]);
                assert_eq!(&vertex.uv[..2], fresh.uv[index]);
                assert_eq!(&vertex.uv[2..], fresh.uv[index]);
            }
        }
        // Failed generation must not publish partial or empty geometry either.
        let previous = snapshot();
        let storage = data.storage();
        assert!(
            update_geometry(&data, &mut vertices, |vertices| {
                vertices.positions.push([0.; 3]);
                bail!("failed particle geometry")
            })
            .is_err()
        );
        assert_eq!(storage, data.storage());
        assert_eq!(snapshot(), previous);
        Ok(())
    }

    #[test]
    fn radial_quads_keep_ring_centers_and_advance_texture_panels() -> Result<()> {
        let mut declaration = shape(
            ParticleShape::RadialQuads {
                flat: true,
                advance_u: true,
            },
            Orientation::Billboard,
        );
        let template = declaration.template_mut()?;
        template.state.geometry_count = 12;
        template.state.uv = [0, 0, 16, 16];
        template.state.geometry = size([40., 40., 128.]);
        let state = template.state.clone();
        validate(&declaration)?;
        let data = geometry(&state, &declaration, 256, Mat3::IDENTITY)?;
        assert_eq!(data.positions.len(), 72);
        for segment in 0..12 {
            let vertices = &data.positions[segment * 6..segment * 6 + 6];
            let center = vertices.iter().map(|&v| Vec3::from_array(v)).sum::<Vec3>() / 6.;
            assert!((center.truncate().length() - 128.).abs() < 0.001);
            assert_eq!(center.z, 0.);
            assert_eq!(data.uv[segment * 6][0], segment as f32 / 16.);
        }
        Ok(())
    }

    #[test]
    fn polygon_bands_close_with_consistent_winding_and_repeat_their_atlas_panel() -> Result<()> {
        for (polygon, segments) in [
            (ParticleShape::TriangleBand, 3),
            (ParticleShape::SquareBand, 4),
        ] {
            let mut declaration = shape(polygon, Orientation::World);
            let template = declaration.template_mut()?;
            template.state.uv = [384, 384, 64, 64];
            template.state.geometry = size([8., 96., 304.]);
            let state = template.state.clone();
            validate(&declaration)?;
            let data = geometry(&state, &declaration, 512, Mat3::IDENTITY)?;
            assert_eq!(data.positions.len(), segments * 6);
            for edge in 0..segments {
                let start = edge * 6;
                let next = (edge + 1) % segments * 6;
                assert_eq!(data.positions[start + 1], data.positions[next]);
                assert_eq!(data.positions[start + 5], data.positions[next + 2]);
                assert_eq!(data.uv[start..start + 6], data.uv[..6]);
                for (vertex, radius) in [304., 304., 400., 400., 304., 400.].into_iter().enumerate()
                {
                    let point = Vec3::from_array(data.positions[start + vertex]);
                    assert!((point.truncate().length() - radius).abs() < 0.001);
                    assert_eq!(point.z, 4.);
                }
            }
            assert_eq!(data.uv[0], [0.75, 0.75]);
            assert_eq!(data.uv[5], [0.875, 0.875]);
            for triangle in data.positions.as_chunks::<3>().0 {
                let [a, b, c] = std::array::from_fn(|i| Vec3::from_array(triangle[i]));
                assert!((b - a).cross(c - a).z < 0.);
            }
            visual(&mut declaration).copies = 1;
            assert!(validate(&declaration).is_err());
        }
        Ok(())
    }

    #[test]
    fn billboard_trails_use_constructor_displacement_before_template_displacement() -> Result<()> {
        let mut declaration = shape(ParticleShape::BillboardTrail, Orientation::Billboard);
        let template = declaration.template_mut()?;
        template.state.geometry_count = 2;
        template.state.segment_offset = [None, None, Some(14.)];
        template.state.geometry = ParticleGeometry::BillboardTrail {
            size: [2., 4.],
            radius: 0.,
            radius_velocity: 0.,
            segment_size_step: [0.; 3],
            segment_offset: [0., 0., 99.],
            segment_angle_step: 0.,
            steps_per_segment: 1,
        };
        let mut state = template.state.clone();
        validate(&declaration)?;
        for distance in [14., 99.] {
            let data = geometry(&state, &declaration, 512, Mat3::IDENTITY)?;
            assert_eq!(data.positions.len(), 12);
            let first = Vec3::from_array(data.positions[0]);
            let second = Vec3::from_array(data.positions[6]);
            assert_eq!(second - first, Vec3::new(0., 0., -distance));
            state.segment_offset = [None; 3];
        }
        Ok(())
    }

    #[test]
    fn group_billboards_use_live_bone_positions_and_empty_groups_draw_nothing() -> Result<()> {
        let mut declaration = shape(ParticleShape::Quad, Orientation::Billboard);
        let template = declaration.template_mut()?;
        template.owner_bone = None;
        template.state.effect_group = Some(9);
        template.state.offset = [0., 3., 0.];
        template.state.geometry = size([2., 4., 0.]);
        let state = template.state.clone();
        let mut data = Vertices::default();
        let render = |data: &mut Vertices, points: &[Vec3]| {
            group(
                data,
                &state,
                0.,
                &declaration,
                Uv::new(state.uv, [64; 2]),
                Mat3::IDENTITY,
                points.iter().copied().map(Ok),
            )
        };
        render(&mut data, &[])?;
        assert!(data.positions.is_empty());
        render(
            &mut data,
            &[Vec3::new(10., 20., 30.), Vec3::new(40., 50., 60.)],
        )?;
        let positions = &data.positions;
        assert_eq!(positions.len(), 12);
        for (first, second) in positions[..6].iter().zip(&positions[6..]) {
            assert_eq!(
                Vec3::from_array(*second) - Vec3::from_array(*first),
                Vec3::splat(30.)
            );
            assert!(first[0] < 20. && first[1] < 30. && first[2] < 40.);
        }
        Ok(())
    }

    #[test]
    fn motion_trail_joins_bends_and_fades_while_stopped() -> Result<()> {
        let declaration: Declaration = serde_json::from_value(serde_json::json!({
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
        }))?;
        validate(&declaration)?;
        let mut state = declaration.particle()?.state;
        let head = [6., 3., 5.];
        let ParticleGeometry::MotionTrail { points, .. } = &mut state.geometry else {
            panic!("expected motion trail")
        };
        points.extend([head, head, [2., 3., 5.], [2., 4., 5.]]);
        let output = geometry(&state, &declaration, 1, Mat3::IDENTITY)?;
        assert_eq!(output.positions.len(), 12);
        assert_eq!(output.positions[0], [0., -1., 0.]);
        assert_eq!(output.positions[1], [0., 1., 0.]);
        assert_eq!(output.positions[2], output.positions[6]);
        assert_eq!(output.positions[5], output.positions[7]);
        assert_eq!(output.colors[0], [160. / 255.; 4]);
        assert_eq!(output.colors[11], [0.; 4]);
        Ok(())
    }

    #[test]
    fn ribbon_connects_segments_uses_three_atlas_rows_and_preserves_state() -> Result<()> {
        let mut declaration = shape(
            ParticleShape::Ribbon { depth: false },
            Orientation::Billboard,
        );
        let template = declaration.template_mut()?;
        template.gradient = true;
        template.state.uv = [7, 11, 4, 6];
        template.state.colors = [[128; 4], [0; 4]];
        template.state.geometry_count = 4;
        template.state.geometry = ParticleGeometry::Ribbon {
            length: 8.,
            width: 4.,
            jitter: 104.,
            phase: 6,
            phase_period: 0,
        };
        validate(&declaration)?;
        let mut state = declaration.particle()?.state;
        let before = state.clone();
        let output = geometry(&state, &declaration, 64, Mat3::IDENTITY)?;
        assert_eq!(output.positions.len(), 24);
        assert_eq!(output.positions[0], [-2., 8., 0.]);
        assert_eq!(output.positions[2], [2., 6., 0.]);
        assert_eq!(output.positions[14], [36., 2., 0.]);
        assert_eq!(output.positions[23], [2., 0., 0.]);
        for pair in output.positions.as_chunks::<6>().0.windows(2) {
            let [a, b] = [pair[0], pair[1]];
            assert_eq!([a[3], a[5]], [b[0], b[1]]);
        }
        assert_eq!(
            [0, 1, 2, 3].map(|segment| output.uv[segment * 6][1]),
            [11., 17., 17., 23.].map(|v| v / 64.)
        );
        assert_eq!(output.colors[2], [96. / 255.; 4]);
        assert_eq!(state, before);
        assert_eq!(
            output.positions,
            geometry(&state, &declaration, 64, Mat3::IDENTITY)?.positions
        );
        if let ParticleGeometry::Ribbon { phase, .. } = &mut state.geometry {
            *phase = 255;
        }
        for count in [4, 5, 6] {
            state.geometry_count = count;
            let output = geometry(&state, &declaration, 64, Mat3::IDENTITY)?;
            assert_eq!(output.positions.len(), usize::from(count) * 6);
        }
        Ok(())
    }

    #[test]
    fn sphere_geometry_is_world_oriented_and_does_not_advance_state() -> Result<()> {
        let mut declaration = guard_particle();
        let mut state = declaration.particle()?.state;
        state.angles = [0.; 3];
        let ParticleGeometry::Size { value, .. } = &mut state.geometry else {
            panic!("sphere dimensions");
        };
        *value = [10., 777., 20.];
        let before = state.clone();
        let camera = Mat3::from_rotation_x(0.7) * Mat3::from_rotation_y(1.1);
        let output = geometry(&state, &declaration, 512, camera)?;
        let held = geometry(&state, &declaration, 512, Mat3::IDENTITY)?;
        assert_eq!(output.positions.len(), 960);
        assert_eq!(output.positions, held.positions);
        assert_eq!(state, before);
        assert!(
            output.positions.iter().all(|point| point[0].abs() <= 20.
                && point[1].abs() <= 20.
                && point[2].abs() <= 10.)
        );
        visual(&mut declaration).geometry = ParticleShape::Sphere { columns: 8 };
        validate(&declaration)?;
        let coarse = geometry(&state, &declaration, 512, camera)?;
        assert_eq!(coarse.positions.len(), output.positions.len() / 2);
        visual(&mut declaration).geometry = ParticleShape::Sphere { columns: 0 };
        assert!(validate(&declaration).is_err());
        Ok(())
    }

    #[test]
    fn spiral_vertices_follow_live_signed_segment_steps() -> Result<()> {
        let declaration = fixture_particle(
            include_str!("../../../game/tests/fixtures/sheena-normal-particles.json"),
            "declarations",
            "45",
        );
        validate(&declaration)?;
        let mut state = declaration.particle()?.state;
        state.angles = [0.; 3];
        let forward = geometry(&state, &declaration, 512, Mat3::IDENTITY)?;
        let ParticleGeometry::Spiral {
            segment_angle_step, ..
        } = &mut state.geometry
        else {
            panic!("spiral dimensions");
        };
        *segment_angle_step = -*segment_angle_step;
        let reverse = geometry(&state, &declaration, 512, Mat3::IDENTITY)?;
        assert_eq!(forward.positions.len(), 24);
        assert_eq!(reverse.positions.len(), 24);
        assert!(forward.positions.iter().any(|point| point[1] < -1.));
        for (forward, reverse) in forward.positions.iter().zip(&reverse.positions) {
            assert_eq!(forward[0], reverse[0]);
            assert_eq!(forward[1], -reverse[1]);
            assert_eq!(forward[2], reverse[2]);
        }
        Ok(())
    }

    #[test]
    fn orbit_billboards_keep_fractional_angles_and_radius() -> Result<()> {
        let declaration = shape(ParticleShape::Orbit, Orientation::World);
        let mut state = declaration.particle()?.state;
        state.geometry_count = 4;
        state.angles = [0., -90., 0.5];
        state.orbit = [0.; 3];
        let ParticleGeometry::Size { value, .. } = &mut state.geometry else {
            panic!("orbit size");
        };
        *value = [2., 2., 10.];
        let output = geometry(&state, &declaration, 512, Mat3::IDENTITY)?;
        assert_eq!(output.positions.len(), 24);
        for quad in output.positions.as_chunks::<6>().0 {
            let center = (Vec3::from_array(quad[0]) + Vec3::from_array(quad[5])) * 0.5;
            assert!((center.length() - 10.).abs() < 0.00001);
        }
        let first = (output.positions[0][1] + output.positions[5][1]) * 0.5;
        assert!(first > 0. && first < 0.1);
        Ok(())
    }

    #[test]
    fn shadow_batch_keeps_footprints_and_fades_at_edges() {
        let mut data = Vertices::default();
        shadows(&mut data, std::iter::empty());
        assert!(data.positions.is_empty());
        shadows(
            &mut data,
            [
                ([10., 1., 30.], 20., [0, 0, 0, 255]),
                ([90., 1., 30.], 10., [0, 0, 0, 128]),
            ]
            .into_iter(),
        );
        let points = &data.positions;
        assert!(points.iter().any(|p| p[0] < 10.));
        assert!(points.iter().any(|p| p[0] > 90.));
        assert!(points.iter().all(|p| p[1] == 1.
            && ((p[0] - 10.).hypot(p[2] - 30.) <= 20.001
                || (p[0] - 90.).hypot(p[2] - 30.) <= 10.001)));
        let normals = &data.normals;
        assert!(normals.iter().all(|n| n[1] > 0.99));
        let colors = &data.colors;
        assert!(colors.iter().any(|c| c[3] == 0.));
        assert!(colors.iter().any(|c| c[3] == 1.));
        assert!(colors.iter().any(|c| c[3] == 128. / 255.));
        assert!(colors.iter().all(|c| (0. ..=1.).contains(&c[3])));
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
        assert_eq!(vertices.positions.len(), 6);
        assert_eq!(vertices.uv, [[0.; 2]; 6]);
        let uv = Uv::new([2, 0, 8, 16], [1; 2]);
        assert_eq!(uv.panel(UvLayout::Cycle, 128, 0).at(0), [1026., 0.]);
        assert_eq!(uv.panel(UvLayout::HalfWidthCycle, 1, 0).at(0), [6., 0.]);
        assert_eq!(uv.panel(UvLayout::HalfWidthCycle, 2, 0).at(0), [2., 0.]);
    }

    const RECT: [i16; 4] = [2, 3, 8, 16];
    fn panel_uv(shape: ParticleShape, columns: u8) -> Result<Vec<[f32; 2]>> {
        let mut declaration = guard_particle();
        let mut state = declaration.particle()?.state;
        visual(&mut declaration).geometry = shape;
        state.uv = RECT;
        state.geometry_count = columns;
        Ok(geometry(&state, &declaration, 1, Mat3::IDENTITY)?.uv)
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
        visual(&mut invalid).geometry = shell(16, AlternatingHalves { panels_per_half: 0 });
        assert!(validate(&invalid).is_err());
        Ok(())
    }
}
