//! Persistent portrait canvas shared by native and authored animation.
use super::*;

pub fn initial_tiles(size: [u32; 2]) -> Vec<PortraitTile> {
    (0..size[0].div_ceil(TILE_SIZE) * size[1].div_ceil(TILE_SIZE))
        .map(|block| PortraitTile { image: 0, block })
        .collect()
}

pub(super) fn check_position(size: [u32; 2], shape: [u32; 2], position: [i16; 2]) -> Result<()> {
    for axis in 0..2 {
        let start = i64::from(position[axis]);
        requirements!("portrait layer must fit inside the canvas on the tile grid" =>
            start >= 0, start % i64::from(TILE_SIZE) == 0,
            start + i64::from(shape[axis]) <= i64::from(size[axis])
        );
    }
    Ok(())
}

impl Document {
    /// Native image zero copies the current canvas in forward order. A named
    /// base layer restores the original artwork, like any other named layer.
    pub fn copy_frame(&self, tiles: &mut [PortraitTile], frame: &PortraitFrame) -> Result<()> {
        if let Some(image) = frame.image {
            self.copy(tiles, image, frame.position, true)?;
        }
        Ok(())
    }

    pub fn copy_layer(
        &self,
        tiles: &mut [PortraitTile],
        name: &str,
        position: [i16; 2],
    ) -> Result<()> {
        let image = self
            .images
            .iter()
            .position(|cutout| cutout.name == name)
            .with_context(|| format!("portrait layer {name} is absent"))?;
        self.copy(tiles, u16::try_from(image)?, position, false)
    }

    /// Keep signed division and linear addressing for native patches.
    fn copy(
        &self,
        tiles: &mut [PortraitTile],
        image: u16,
        position: [i16; 2],
        native: bool,
    ) -> Result<()> {
        let shape = self
            .images
            .get(usize::from(image))
            .context("portrait patch image is absent")?
            .size;
        let size = self.size();
        if !native {
            check_position(size, shape, position)?;
        }
        let [x, y] = position.map(|value| i32::from(value) / TILE_SIZE as i32);
        let stride = (size[0] / TILE_SIZE) as i32;
        let mut source = 0;
        for row in 0..shape[1] / TILE_SIZE {
            for column in 0..shape[0] / TILE_SIZE {
                let destination = usize::try_from(x + stride * (y + row as i32) + column as i32)
                    .context("portrait patch precedes canvas")?;
                let tile = if image == 0 && native {
                    *tiles
                        .get(source as usize)
                        .context("portrait self-copy outside canvas")?
                } else {
                    PortraitTile {
                        image,
                        block: source,
                    }
                };
                *tiles
                    .get_mut(destination)
                    .context("portrait patch exceeds canvas")? = tile;
                source += 1;
            }
        }
        Ok(())
    }
}

/// Adjacent tiles of one source row, in stored pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PixelRun {
    pub image: usize,
    pub from: [u32; 2],
    pub to: [u32; 2],
    pub size: [u32; 2],
}

/// Plan the persistent block map as texture copies, in stored pixels. Drawing
/// patches as separate alpha-blended quads would change transparent pixels and
/// filter across unrelated neighbours in their source images.
pub fn pixel_runs(
    size: [u32; 2],
    tiles: &[PortraitTile],
    source_size: impl Fn(usize) -> Option<[u32; 2]>,
    scale: [u32; 2],
    block: [u32; 2],
) -> Result<Vec<PixelRun>> {
    requirements!("empty portrait scale or block" => !scale.contains(&0), !block.contains(&0));
    let stored_size =
        |[w, h]: [u32; 2]| w.checked_mul(scale[0]).is_some() && h.checked_mul(scale[1]).is_some();
    ensure!(stored_size(size), "portrait canvas size overflow");
    let [columns, rows] = size.map(|v| v.div_ceil(TILE_SIZE));
    requirements!("incomplete portrait block map" =>
        columns > 0, rows > 0, u64::from(columns) * u64::from(rows) == tiles.len() as u64
    );
    let mut runs = Vec::<PixelRun>::new();
    for (index, tile) in tiles.iter().enumerate() {
        let image = usize::from(tile.image);
        let [source_width, source_height] =
            source_size(image).context("portrait block image is absent")?;
        ensure!(
            stored_size([source_width, source_height]),
            "portrait source size overflow"
        );
        let source_columns = source_width.div_ceil(TILE_SIZE);
        ensure!(
            u64::from(tile.block)
                < u64::from(source_columns) * u64::from(source_height.div_ceil(TILE_SIZE)),
            "portrait block exceeds source image"
        );
        let sx = tile.block % source_columns * TILE_SIZE;
        let sy = tile.block / source_columns * TILE_SIZE;
        let dx = index as u32 % columns * TILE_SIZE;
        let dy = index as u32 / columns * TILE_SIZE;
        let w = TILE_SIZE.min(size[0] - dx);
        let h = TILE_SIZE.min(size[1] - dy);
        requirements!("portrait block requests uncooked source padding" =>
            w <= source_width - sx, h <= source_height - sy
        );
        let run = PixelRun {
            image,
            from: [sx * scale[0], sy * scale[1]],
            to: [dx * scale[0], dy * scale[1]],
            size: [w * scale[0], h * scale[1]],
        };
        requirements!("portrait tiles must cover whole texture blocks" =>
            [run.from, run.to, run.size]
                .iter()
                .all(|v| v[0] % block[0] == 0 && v[1] % block[1] == 0)
        );
        match runs.last_mut() {
            Some(last)
                if last.image == image
                    && last.from[1] == run.from[1]
                    && last.to[1] == run.to[1]
                    && last.from[0] + last.size[0] == run.from[0]
                    && last.to[0] + last.size[0] == run.to[0] =>
            {
                last.size[0] += run.size[0];
            }
            _ => runs.push(run),
        }
    }
    Ok(runs)
}
