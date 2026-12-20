//! World materials retain their exact upload row, texture leases and pipeline key.
use super::*;

const MOTION: u32 = 1 << 4;
const SHADOW: u32 = 1 << 5;

#[derive(Asset, TypePath, Debug, Clone)]
pub(crate) struct WorldSurface {
    pub color: Option<Handle<Image>>,
    pub multiply: Option<Handle<Image>>,
    pub row: Option<u32>,
    pub key: SurfaceKey,
    pub uniform: WorldUniform,
}

impl Default for WorldSurface {
    fn default() -> Self {
        Self::new(TitleSurface::default(), false, false)
    }
}

impl WorldSurface {
    pub fn new(surface: TitleSurface, receives_shadow: bool, view_fog: bool) -> Self {
        debug_assert!(
            surface.toon_ramp.is_none()
                && surface.scenery_lighting == SceneryLighting::default()
                && surface.ambient_color.w == 0.
                && !surface.clip_below_floor
                && surface.fog_range.z == 0.,
            "world surface requires native unlit color and linear fog"
        );
        Self {
            key: SurfaceKey {
                world_surface: true,
                ..SurfaceKey::from(&surface)
            },
            // Sampler views share source pixels, so a single handle binds both.
            color: surface.sampling.or(surface.color),
            multiply: surface.multiply,
            row: None,
            uniform: WorldUniform {
                uv_offsets: surface.uv_offsets,
                uv_motion: Vec4::ZERO,
                uv_scales: surface.uv_scales,
                tint: surface.tint,
                tint_motion: Vec4::ZERO,
                ambient_color: surface.ambient_color,
                fog_color: surface.fog_color,
                fog_range: surface
                    .fog_range
                    .truncate()
                    .extend(if view_fog { 2. } else { 0. }),
                alpha_cutoff: f32::from(surface.alpha_cutoff) / 255.,
                padding: [0; 2],
                flags: u32::from(surface.red_channel)
                    | (u32::from(surface.vertex_color) << 2)
                    | if receives_shadow { SHADOW } else { 0 },
            },
        }
    }

    pub fn receives_shadow(&self) -> bool {
        self.uniform.flags & SHADOW != 0
    }

    pub fn blend(&self) -> Option<Blend> {
        self.key.blend
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct WorldUniform {
    pub uv_offsets: Vec4,
    pub uv_motion: Vec4,
    uv_scales: Vec4,
    pub tint: Vec4,
    pub tint_motion: Vec4,
    ambient_color: Vec4,
    pub fog_color: Vec4,
    pub fog_range: Vec4,
    alpha_cutoff: f32,
    flags: u32,
    padding: [u32; 2],
}

impl WorldUniform {
    pub fn moving(&self) -> bool {
        self.uv_motion != Vec4::ZERO || self.tint_motion != Vec4::ZERO
    }
}

/// World endpoints change only when a simulation endpoint changes. Queue
/// compact rows directly rather than emitting events for immutable bindings.
impl SurfaceRecords {
    pub(crate) fn add_world(
        &mut self,
        mut surface: WorldSurface,
        assets: &mut Assets<WorldSurface>,
    ) -> Handle<WorldSurface> {
        let row = self.world.allocate(surface.uniform);
        surface.row = row;
        let handle = assets.add(surface);
        if let Some(row) = row {
            self.owners.insert(handle.id(), row);
        }
        handle
    }

    pub(crate) fn update_world(
        &self,
        surface: &mut WorldSurface,
        blend: Option<Option<Blend>>,
        edit: impl FnOnce(&mut WorldUniform),
    ) {
        if let Some(blend) = blend {
            surface.key.blend = blend;
        }
        let mut next = surface.uniform;
        edit(&mut next);
        next.flags = (next.flags & !MOTION) | if next.moving() { MOTION } else { 0 };
        if surface.uniform != next {
            surface.uniform = next;
            if let Some(row) = surface.row {
                self.world.pending.lock().unwrap().insert(row, next);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn world_records_are_compact_and_preserve_the_field_battle_uniform_abi() {
        assert_eq!(SurfaceUniform::min_size().get(), 256);
        assert_eq!(WorldUniform::min_size().get(), 144);
        assert_eq!(UVec4::min_size().get(), 16);
        assert_eq!(size_of::<SurfaceUniform>(), 256);
        assert_eq!(size_of::<WorldUniform>(), 144);
    }
}
