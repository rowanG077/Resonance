//! GameCube portrait extraction for media tools and exact tile composition.
use crate::{dol, world_texture};
use anyhow::{Context, Result, ensure};
use resonance_asset_writer::texture::Pixels;
use resonance_content::skit::{PortraitTile, document::portraits};

/// Original pixels and CMPR blocks from one native source image.
pub struct PortraitSource {
    pub levels: Vec<Pixels>,
    pub cmpr: Option<Vec<u8>>,
}

pub fn decode_portrait_sources(archive: &[u8], index: u16) -> Result<Vec<PortraitSource>> {
    let tpl = crate::native_archive::group_member(archive, usize::from(index))?
        .context("portrait archive member is absent")?;
    let count = dol::u32(tpl, 4)? as usize;
    ensure!((1..=256).contains(&count), "invalid portrait source count");
    (0..count)
        .map(|image| {
            let levels = world_texture::tpl_pixels(tpl, image, 0, false, true)?;
            let descriptor = dol::u32(tpl, dol::u32(tpl, 8)? as usize + image * 8)? as usize;
            let cmpr = if dol::u32(tpl, descriptor + 4)? == 14 {
                let start = dol::u32(tpl, descriptor + 8)? as usize;
                let count =
                    (levels[0].width.div_ceil(8) * levels[0].height.div_ceil(8)) as usize * 32;
                Some(
                    tpl.get(start..start + count)
                        .context("truncated portrait CMPR blocks")?
                        .to_vec(),
                )
            } else {
                None
            };
            Ok(PortraitSource { levels, cmpr })
        })
        .collect()
}

/// Compose exact native tile pixels, including transparent RGB; never blend or rescale.
pub fn compose_portrait(
    size: [u32; 2],
    tiles: &[PortraitTile],
    sources: &[PortraitSource],
) -> Result<Pixels> {
    let images = sources
        .iter()
        .map(|source| {
            source
                .levels
                .first()
                .context("portrait source has no pixels")
        })
        .collect::<Result<Vec<_>>>()?;
    compose_scaled(size, tiles, &images, 1)
}

/// Tile coordinates stay in logical units at any source texel density.
pub fn compose_scaled(
    size: [u32; 2],
    tiles: &[PortraitTile],
    sources: &[&Pixels],
    scale: u32,
) -> Result<Pixels> {
    let runs = portraits::pixel_runs(
        size,
        tiles,
        |i| {
            let source = sources.get(i)?;
            Some([source.width / scale, source.height / scale])
        },
        [scale; 2],
        [1; 2],
    )?;
    let [width, height] = size.map(|n| n * scale);
    let mut rgba = vec![0; (width * height * 4) as usize];
    for run in runs {
        let source = sources[run.image];
        for y in 0..run.size[1] {
            let length = run.size[0] as usize * 4;
            let from = (((run.from[1] + y) * source.width + run.from[0]) * 4) as usize;
            let to = (((run.to[1] + y) * width + run.to[0]) * 4) as usize;
            rgba[to..to + length].copy_from_slice(
                source
                    .rgba
                    .get(from..from + length)
                    .context("portrait source tile exceeds image")?,
            );
        }
    }
    Ok(Pixels {
        width,
        height,
        rgba,
    })
}

#[test]
fn double_density_tiles_preserve_every_stored_pixel() -> Result<()> {
    // Four logical 8x8 tiles in a 32x32 source. Reverse tile order without
    // reversing pixels within each tile, including the RGB of clear pixels.
    let source = Pixels {
        width: 32,
        height: 32,
        rgba: (0..32)
            .flat_map(|y| (0..32).flat_map(move |x| [x, y, 255, 0]))
            .collect(),
    };
    let tiles = [3, 2, 1, 0].map(|block| PortraitTile { image: 0, block });
    let pixels = compose_scaled([16, 16], &tiles, &[&source], 2)?;
    assert_eq!([pixels.width, pixels.height], [32, 32]);
    for (i, pixel) in pixels.rgba.chunks_exact(4).enumerate() {
        assert_eq!(pixel, [(i % 32) as u8 ^ 16, (i / 32) as u8 ^ 16, 255, 0]);
    }
    Ok(())
}
