use super::*;
use bevy::render::render_resource::TextureFormat;
use resonance_asset_writer::{gpu, ktx2, texture};

#[test]
fn bc7_upload_keeps_the_declared_transfer_and_mip_sizes() -> Result<()> {
    for (width, height) in [(12, 8), (7, 5)] {
        let levels: Vec<_> = (0..=u32::ilog2(width.max(height)))
            .map(|mip| {
                let (width, height) = ((width >> mip).max(1), (height >> mip).max(1));
                texture::Pixels {
                    width,
                    height,
                    rgba: [143, 78, 25, 255].repeat((width * height) as usize),
                }
            })
            .collect();
        let bytes = gpu::encode(&levels)?;
        for srgb in [false, true] {
            let bytes = ktx2::with_transfer(bytes.clone(), srgb)?;
            for formats in [CompressedImageFormats::BC, CompressedImageFormats::NONE] {
                let image = decode(
                    "test.ktx2",
                    &ImageLoaderSettings {
                        is_srgb: !srgb,
                        ..default()
                    },
                    formats,
                    bytes.clone(),
                )?;
                let expected = match (
                    width == 12 && formats.contains(CompressedImageFormats::BC),
                    srgb,
                ) {
                    (true, false) => TextureFormat::Bc7RgbaUnorm,
                    (true, true) => TextureFormat::Bc7RgbaUnormSrgb,
                    (false, false) => TextureFormat::Rgba8Unorm,
                    (false, true) => TextureFormat::Rgba8UnormSrgb,
                };
                assert_eq!(image.texture_descriptor.format, expected);
                assert_eq!((image.width(), image.height()), (width, height));
                assert_eq!(
                    image.texture_descriptor.mip_level_count as usize,
                    levels.len()
                );
                if expected.block_dimensions() == (1, 1) {
                    let rgba: Vec<_> = texture::ktx2(&bytes)?
                        .into_iter()
                        .flat_map(|m| m.rgba)
                        .collect();
                    assert_eq!(image.data.as_deref(), Some(rgba.as_slice()));
                }
            }
        }
    }
    Ok(())
}
