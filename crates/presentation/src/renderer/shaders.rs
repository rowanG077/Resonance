//! Install the whole WESL graph before the first pipeline can be queued.
use bevy::{prelude::*, render::render_resource::VertexState};

/// The frame's shader handles. The render smoke test can observe the exact
/// overlay and surface stages the pipeline cache uses.
#[derive(Resource)]
pub struct FrameShaders {
    // Keep imported modules alive for the lifetime of the renderer.
    _libraries: [Handle<Shader>; 6],
    pub surface_vertex: Handle<Shader>,
    pub surface_fragment: Handle<Shader>,
    pub flat: Handle<Shader>,
    pub(crate) ui: Handle<Shader>,
    pub(crate) scene_sample: Handle<Shader>,
    pub(crate) refraction: Handle<Shader>,
    pub(crate) dissolve: Handle<Shader>,
    pub(crate) flashback: Handle<Shader>,
    pub(crate) fullscreen: Handle<Shader>,
    pub(crate) smaa: Handle<Shader>,
    pub(crate) spatial_io: Handle<Shader>,
}

impl FrameShaders {
    pub(super) fn load(assets: &mut Assets<Shader>) -> Self {
        macro_rules! shader {
            ($name:literal) => {
                assets.add(Shader::from_wesl(
                    include_str!(concat!("../", $name, ".wesl")),
                    concat!("embedded://resonance_presentation/", $name, ".wesl"),
                ))
            };
        }
        Self {
            _libraries: [
                shader!("native_frame"),
                shader!("effect_color"),
                shader!("effect_depth"),
                shader!("surface_vertex"),
                shader!("surface_bindings"),
                shader!("surface_lighting"),
            ],
            fullscreen: shader!("fullscreen_vertex_shader"),
            surface_vertex: shader!("native_surface_vertex"),
            surface_fragment: shader!("title_surface"),
            flat: shader!("native_flat"),
            ui: shader!("field_ui"),
            scene_sample: shader!("native_scene_sample"),
            refraction: shader!("field_refraction"),
            dissolve: shader!("field_dissolve"),
            flashback: shader!("field_flashback"),
            smaa: shader!("anti_aliasing/smaa"),
            spatial_io: shader!("anti_aliasing/spatial_io"),
        }
    }

    pub(crate) fn fullscreen_vertex(&self) -> VertexState {
        VertexState {
            shader: self.fullscreen.clone(),
            entry_point: Some("fullscreen_vertex_shader".into()),
            ..default()
        }
    }

    #[cfg(test)]
    pub(crate) fn validation() -> (Self, bevy::shader::ShaderCache<(), ()>) {
        let mut assets = Assets::default();
        let shaders = Self::load(&mut assets);
        let mut cache = bevy::shader::ShaderCache::new((), crate::test_support::validate_shader);
        for (id, shader) in assets.iter() {
            cache.set_shader(id, shader.clone());
        }
        (shaders, cache)
    }
}
