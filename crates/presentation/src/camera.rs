use bevy::{
    camera::{CameraProjection, SubCameraView},
    math::Vec3A,
    prelude::*,
};

use resonance_content::{HEIGHT, SCENE_HEIGHT};

pub(super) const RASTER_SUBDIVISIONS: f32 = 12.;
pub(super) const FIELD_NEAR: f32 = 100.;
pub(super) const FIELD_FAR: f32 = 40_000.;

/// All 3D scenes share finite reverse depth and the game's raster sample point.
/// Battle tracks the target size. A preview keeps the authored field of view,
/// expanding into the margins of its menu canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Framing {
    Scene,
    Battle,
    Preview(Vec2),
}

#[derive(Debug, Clone)]
pub(super) struct SceneProjection(pub PerspectiveProjection, pub Framing);

pub(super) fn perspective(
    fov: f32,
    aspect_ratio: f32,
    near: f32,
    far: f32,
    framing: Framing,
) -> Projection {
    Projection::custom(SceneProjection(
        PerspectiveProjection {
            fov,
            aspect_ratio,
            near,
            far,
            ..default()
        },
        framing,
    ))
}

pub(super) fn field(fov: f32, aspect_ratio: f32) -> Projection {
    perspective(fov, aspect_ratio, FIELD_NEAR, FIELD_FAR, Framing::Scene)
}

impl CameraProjection for SceneProjection {
    fn get_clip_from_view(&self) -> Mat4 {
        let clip = self.finite(self.0.get_clip_from_view());
        match self.1 {
            Framing::Preview(canvas) => Mat4::from_scale(canvas.recip().extend(1.)) * clip,
            _ => clip,
        }
    }
    fn get_clip_from_view_for_sub(&self, view: &SubCameraView) -> Mat4 {
        if let Framing::Preview(_) = self.1 {
            let full = view.full_size.as_vec2();
            let size = view.size.as_vec2();
            let scale = full / size;
            let offset = (full - size - 2. * view.offset) / size * Vec2::new(1., -1.);
            Mat4::from_scale_rotation_translation(
                scale.extend(1.),
                Quat::IDENTITY,
                offset.extend(0.),
            ) * self.get_clip_from_view()
        } else {
            self.finite(self.0.get_clip_from_view_for_sub(view))
        }
    }
    fn update(&mut self, width: f32, height: f32) {
        if self.1 == Framing::Battle {
            // Targets retain 448 of the 480 display rows. The final output expands them.
            self.0.aspect_ratio = width / height * SCENE_HEIGHT as f32 / HEIGHT as f32;
        }
    }
    fn far(&self) -> f32 {
        self.0.far
    }
    fn get_frustum_corners(&self, near: f32, far: f32) -> [Vec3A; 8] {
        let corners = self.0.get_frustum_corners(near, far);
        if let Framing::Preview(canvas) = self.1 {
            corners.map(|corner| corner * Vec3A::new(canvas.x, canvas.y, 1.))
        } else {
            corners
        }
    }
}
impl SceneProjection {
    /// Clip the geometry itself, including tiles and particles whose combined
    /// bounds intersect the view. Preserve each lens's rounding at the far plane.
    fn finite(&self, mut matrix: Mat4) -> Mat4 {
        let p = &self.0;
        if self.1 == Framing::Battle {
            let range = 1. / (p.far - p.near);
            matrix.z_axis.z = p.near * range;
            matrix.w_axis.z = (p.far * p.near) * range;
        } else {
            let scale = p.near / (p.far - p.near);
            matrix.z_axis.z = scale;
            matrix.w_axis.z = p.far * scale;
        }
        aligned_projection(matrix, p.aspect_ratio)
    }
}

// The reference raster samples lie 1/12 pixel past a modern pixel center.
// Align the ordinary scene projection, retaining Bevy meshes and depth tests.
fn aligned_projection(projection: Mat4, aspect: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(
        -2. / (HEIGHT as f32 * aspect * RASTER_SUBDIVISIONS),
        2. / (SCENE_HEIGHT as f32 * RASTER_SUBDIVISIONS),
        0.,
    )) * projection
}

pub(super) fn overlay_alignment() -> Transform {
    Transform::from_xyz(1. / 12., -480. / (448. * 12.), 0.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_clips_distant_vertices_without_changing_screen_coordinates() {
        for aspect_ratio in [4. / 3., 16. / 9.] {
            let projection = SceneProjection(
                PerspectiveProjection {
                    near: 100.,
                    far: 12800.,
                    aspect_ratio,
                    ..default()
                },
                Framing::Scene,
            );
            let matrix = projection.get_clip_from_view();
            let base = aligned_projection(projection.0.get_clip_from_view(), aspect_ratio);
            for (distance, visible) in [(99., false), (101., true), (12799., true), (12801., false)]
            {
                let point = Vec4::new(25., -50., -distance, 1.);
                let clip = matrix * point;
                assert_eq!(clip.z >= 0. && clip.z <= clip.w, visible);
                assert_eq!(clip.xy(), (base * point).xy());
                assert_eq!(clip.w, (base * point).w);
            }
        }
    }
}
