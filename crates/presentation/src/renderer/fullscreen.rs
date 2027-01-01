//! Shared operations for the scene post-processing passes.
use bevy::{
    prelude::*,
    render::{render_resource::*, renderer::RenderDevice},
};

macro_rules! layout {
    ($name:literal,$($entry:expr),+) => {
        BindGroupLayoutDescriptor::new($name,
            &BindGroupLayoutEntries::sequential(ShaderStages::FRAGMENT,($($entry,)+)))
    };
}
pub(crate) use layout;

pub(crate) fn linear(device: &RenderDevice) -> Sampler {
    device.create_sampler(&SamplerDescriptor {
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        ..default()
    })
}

/// Permit an sRGB view when the same target feeds linear-light reconstruction.
pub(crate) fn texture(
    device: &RenderDevice,
    label: &'static str,
    size: Extent3d,
    format: TextureFormat,
    samples: u32,
    usage: TextureUsages,
    srgb: bool,
) -> Texture {
    let alternate = format.add_srgb_suffix();
    device.create_texture(&TextureDescriptor {
        label: Some(label),
        size,
        mip_level_count: 1,
        sample_count: samples,
        dimension: TextureDimension::D2,
        format,
        usage,
        view_formats: if srgb && alternate != format {
            std::slice::from_ref(&alternate)
        } else {
            &[]
        },
    })
}
pub(crate) fn attachment(
    view: &TextureView,
    load: LoadOp<wgpu::Color>,
) -> Option<RenderPassColorAttachment<'_>> {
    Some(RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: Operations {
            load,
            store: StoreOp::Store,
        },
    })
}
pub(crate) fn draw<const N: usize>(
    encoder: &mut CommandEncoder,
    label: &'static str,
    pipeline: &RenderPipeline,
    targets: [&TextureView; N],
    load: LoadOp<wgpu::Color>,
    binding: Option<(&BindGroup, &[u32])>,
) {
    let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
        label: Some(label),
        color_attachments: &targets.map(|view| attachment(view, load)),
        ..default()
    });
    pass.set_pipeline(pipeline);
    if let Some((group, offsets)) = binding {
        pass.set_bind_group(0, group, offsets);
    }
    pass.draw(0..3, 0..1);
}
