//! The frozen scene is captured before menu overlays. Read it back only when
//! the player commits a save, then resize and encode on the save worker.
use anyhow::{Result, ensure};
use base64::prelude::*;
use bevy::{
    prelude::*,
    render::{
        gpu_readback::{ReadbackComplete, ReadbackOnce},
        renderer::RenderDevice,
    },
};
use image::{DynamicImage, ImageDecoder, ImageEncoder, codecs::png, imageops::FilterType};
use std::{
    io::Cursor,
    sync::{Arc, mpsc},
    time::Duration,
};

pub(crate) const SIZE: [u32; 2] = [512, 288];

pub(super) struct Capture {
    size: UVec2,
    receiver: mpsc::Receiver<Vec<u8>>,
}

pub(super) fn request(world: &mut World) -> Option<(Entity, Capture)> {
    let source = world
        .query::<&crate::menu_backdrop::Capture>()
        .iter(world)
        .find_map(|c| c.image())?;
    let size = world.resource::<Assets<Image>>().get(&source)?.size();
    let (sender, receiver) = mpsc::sync_channel(1);
    let entity = world
        .spawn(ReadbackOnce::texture(source))
        .observe(move |mut event: On<ReadbackComplete>| {
            let _ = sender.try_send(std::mem::take(&mut event.data));
        })
        .id();
    Some((entity, Capture { size, receiver }))
}

impl Capture {
    pub(super) fn png(self) -> Result<Vec<u8>> {
        // Device loss must never prevent the checkpoint itself from being saved.
        let pixels = self.receiver.recv_timeout(Duration::from_secs(2))?;
        encode(pixels, self.size)
    }
}

fn encode(mut pixels: Vec<u8>, size: UVec2) -> Result<Vec<u8>> {
    let row = size.x as usize * 4;
    let stride = RenderDevice::align_copy_bytes_per_row(row);
    ensure!(
        pixels.len() == stride * size.y as usize,
        "invalid scene capture"
    );
    // GPU readback pads each BGRA row to a multiple of 256 bytes.
    if stride != row {
        for y in 1..size.y as usize {
            pixels.copy_within(y * stride..y * stride + row, y * row);
        }
        pixels.truncate(row * size.y as usize);
    }
    let scene = image::RgbaImage::from_raw(size.x, size.y, pixels)
        .ok_or_else(|| anyhow::anyhow!("empty scene"))?;
    let [width, height] = SIZE;
    let mut image = DynamicImage::ImageRgba8(scene)
        .resize_to_fill(width, height, FilterType::Triangle)
        .into_rgb8();
    for pixel in image.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    let mut bytes = Vec::new();
    png::PngEncoder::new(&mut bytes).write_image(
        &image,
        width,
        height,
        image::ExtendedColorType::Rgb8,
    )?;
    Ok(bytes)
}

/// Keep the same snapshot as the party and location. Defer pixel decoding until drawn.
pub(super) fn preview(encoded: &str) -> Option<Arc<[u8]>> {
    let png = BASE64_STANDARD.decode(encoded).ok()?;
    decoder(&png).ok()?;
    Some(png.into())
}

fn decoder(bytes: &[u8]) -> Result<png::PngDecoder<Cursor<&[u8]>>> {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(SIZE[0]);
    limits.max_image_height = Some(SIZE[1]);
    limits.max_alloc = Some(2 * 1024 * 1024);
    let decoder = png::PngDecoder::with_limits(Cursor::new(bytes), limits)?;
    ensure!(
        decoder.dimensions() == SIZE.into() && decoder.color_type() == image::ColorType::Rgb8,
        "unexpected screenshot format"
    );
    Ok(decoder)
}

/// Decode only previews requested by the current display list.
pub(crate) fn decode(bytes: &[u8]) -> Result<Image> {
    let mut image = Image::from_dynamic(
        DynamicImage::from_decoder(decoder(bytes)?)?,
        false,
        default(),
    );
    image.sampler = bevy::image::ImageSampler::linear();
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padded_bgra_readback_round_trips_as_rgb_without_scene_alpha() -> Result<()> {
        let size = UVec2::new(80, 45);
        let mut pixels = vec![0; 512 * 45];
        for row in pixels.chunks_exact_mut(512) {
            for color in row[..320].chunks_exact_mut(4) {
                color.copy_from_slice(&[21, 64, 183, 0]);
            }
        }
        let image = decode(&encode(pixels, size)?)?;
        assert_eq!(image.size().to_array(), SIZE);
        assert!(
            image
                .data
                .unwrap()
                .chunks_exact(4)
                .all(|p| p == [183, 64, 21, 255])
        );
        assert!(decode(b"not an image").is_err());
        Ok(())
    }
}
