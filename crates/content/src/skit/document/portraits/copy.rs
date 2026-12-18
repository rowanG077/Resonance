//! The native persistent tile copy, shared by cooking, playback and review.
use super::*;
use std::collections::{BTreeSet, VecDeque};

#[derive(symphonia_script::AssetSchema, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TileRun {
    pub image: u16,
    pub block: u32,
    pub count: u32,
}

#[derive(symphonia_script::AssetSchema, Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeCopy {
    pub images: Vec<[u32; 2]>,
    pub states: BTreeMap<String, Vec<TileRun>>,
}

pub fn initial_tiles(size: [u32; 2]) -> Vec<PortraitTile> {
    (0..size[0].div_ceil(TILE_SIZE) * size[1].div_ceil(TILE_SIZE))
        .map(|block| PortraitTile { image: 0, block })
        .collect()
}

/// Preserve the original signed division, linear addressing and forward
/// overlapping self-copy. Transparent pixels are copied, never alpha blended.
pub fn copy_tiles(
    size: [u32; 2],
    images: &[[u32; 2]],
    tiles: &mut [PortraitTile],
    frame: &PortraitFrame,
) -> Result<()> {
    copy(size, images, tiles, frame, true)
}

/// Named layers select actual artwork; selecting the base restores that source,
/// whereas native image zero deliberately copies the current canvas.
pub fn copy_named_tiles(
    size: [u32; 2],
    images: &[[u32; 2]],
    tiles: &mut [PortraitTile],
    frame: &PortraitFrame,
) -> Result<()> {
    copy(size, images, tiles, frame, false)
}
fn copy(
    size: [u32; 2],
    images: &[[u32; 2]],
    tiles: &mut [PortraitTile],
    frame: &PortraitFrame,
    native: bool,
) -> Result<()> {
    let Some(image) = frame.image else {
        return Ok(());
    };
    let shape = images
        .get(usize::from(image))
        .context("portrait patch image is absent")?;
    if !native {
        for axis in 0..2 {
            let start = i64::from(frame.position[axis]);
            ensure!(
                start >= 0
                    && start % i64::from(TILE_SIZE) == 0
                    && start + i64::from(shape[axis]) <= i64::from(size[axis]),
                "portrait layer must fit inside the canvas on the tile grid"
            );
        }
    }
    let [x, y] = frame
        .position
        .map(|value| i32::from(value) / TILE_SIZE as i32);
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
    ensure!(
        !scale.contains(&0) && !block.contains(&0),
        "empty portrait scale or block"
    );
    let stored_size =
        |[w, h]: [u32; 2]| w.checked_mul(scale[0]).is_some() && h.checked_mul(scale[1]).is_some();
    ensure!(stored_size(size), "portrait canvas size overflow");
    let [columns, rows] = size.map(|v| v.div_ceil(TILE_SIZE));
    ensure!(
        columns > 0 && rows > 0 && u64::from(columns) * u64::from(rows) == tiles.len() as u64,
        "incomplete portrait block map"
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
        ensure!(
            w <= source_width - sx && h <= source_height - sy,
            "portrait block requests uncooked source padding"
        );
        let run = PixelRun {
            image,
            from: [sx * scale[0], sy * scale[1]],
            to: [dx * scale[0], dy * scale[1]],
            size: [w * scale[0], h * scale[1]],
        };
        ensure!(
            [run.from, run.to, run.size]
                .iter()
                .all(|v| v[0] % block[0] == 0 && v[1] % block[1] == 0),
            "portrait tiles must cover whole texture blocks"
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

impl NativeCopy {
    /// Union the separate native request closures, without comparing media
    /// bytes or inferring a representative recipe. Callers must establish the
    /// portrait/recipe relationship from native requests; fitting its rectangles
    /// inside a canvas does not establish that relationship.
    pub fn build<'a>(
        size: [u32; 2],
        images: Vec<[u32; 2]>,
        recipes: impl IntoIterator<Item = &'a PortraitRecipe>,
    ) -> Result<Self> {
        ensure!(
            images.first() == Some(&size),
            "portrait base shape differs from canvas"
        );
        ensure!(
            size.iter().all(|&v| v > 0 && v <= 1024),
            "invalid portrait canvas size"
        );
        ensure!(
            images.len() <= u16::MAX as usize,
            "too many portrait source images"
        );
        ensure!(
            images.iter().flatten().all(|&v| v > 0 && v <= 1024),
            "invalid portrait source shape"
        );
        let initial = initial_tiles(size);
        let mut all = BTreeSet::from([initial.clone()]);
        let mut states = BTreeMap::from([("resting".into(), Self::runs(&initial))]);
        // Every creation starts a fresh canvas. Separate evidenced timelines do
        // not prove that their frame operations can occur in one instance.
        for recipe in recipes {
            let operations: BTreeSet<_> = recipe
                .tracks
                .iter()
                .flatten()
                .filter_map(|frame| frame.image.map(|image| (image, frame.position)))
                .collect();
            let mut seen = BTreeSet::from([initial.clone()]);
            let mut pending = VecDeque::from([initial.clone()]);
            while let Some(tiles) = pending.pop_front() {
                for &(image, position) in &operations {
                    let mut next = tiles.clone();
                    copy_tiles(
                        size,
                        &images,
                        &mut next,
                        &PortraitFrame {
                            image: Some(image),
                            position,
                            ticks: 0,
                        },
                    )?;
                    if all.insert(next.clone()) {
                        ensure!(
                            all.len() <= 4096,
                            "portrait native copy closure exceeds 4096 states"
                        );
                        states.insert(format!("state-{:04}", states.len()), Self::runs(&next));
                    }
                    if seen.insert(next.clone()) {
                        pending.push_back(next);
                    }
                }
            }
        }
        Ok(Self { images, states })
    }

    pub fn runs(tiles: &[PortraitTile]) -> Vec<TileRun> {
        let mut result = Vec::<TileRun>::new();
        for tile in tiles {
            if let Some(run) = result.last_mut()
                && run.image == tile.image
                && run.block.checked_add(run.count) == Some(tile.block)
            {
                run.count += 1;
            } else {
                result.push(TileRun {
                    image: tile.image,
                    block: tile.block,
                    count: 1,
                });
            }
        }
        result
    }

    pub fn tiles(&self, state: &str) -> Result<Vec<PortraitTile>> {
        let mut result = Vec::new();
        for run in self
            .states
            .get(state)
            .with_context(|| format!("missing portrait state {state}"))?
        {
            ensure!(
                run.count > 0 && run.count <= 16384,
                "invalid portrait tile run length"
            );
            let end = run
                .block
                .checked_add(run.count)
                .context("portrait tile run overflow")?;
            result.extend((run.block..end).map(|block| PortraitTile {
                image: run.image,
                block,
            }));
            ensure!(
                result.len() <= 16384,
                "portrait tile map exceeds canvas limit"
            );
        }
        Ok(result)
    }

    /// Expand and validate every distinct full state once, ready for lookup during playback.
    pub fn tile_states(&self, size: [u32; 2]) -> Result<BTreeMap<Vec<PortraitTile>, String>> {
        ensure!(
            self.images.len() <= u16::MAX as usize
                && self.images.iter().flatten().all(|&v| v > 0 && v <= 1024),
            "invalid native portrait source shapes"
        );
        ensure!(
            self.states.len() <= 4096,
            "too many named native portrait states"
        );
        ensure!(
            self.images.first() == Some(&size),
            "portrait copy base shape differs"
        );
        let initial = initial_tiles(size);
        let mut states = BTreeMap::new();
        for name in self.states.keys() {
            let tiles = self.tiles(name)?;
            ensure!(
                tiles.len() == initial.len(),
                "invalid or duplicate portrait state {name}"
            );
            for tile in &tiles {
                let shape = self
                    .images
                    .get(usize::from(tile.image))
                    .context("portrait tile image is absent")?;
                ensure!(
                    tile.block < shape[0].div_ceil(TILE_SIZE) * shape[1].div_ceil(TILE_SIZE),
                    "portrait source block exceeds image"
                );
            }
            ensure!(
                states.insert(tiles, name.clone()).is_none(),
                "duplicate portrait state {name}"
            );
        }
        ensure!(
            states.get(&initial).is_some_and(|name| name == "resting"),
            "portrait resting copy map differs from its base"
        );
        Ok(states)
    }
}
