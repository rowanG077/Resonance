//! GPU-composited portrait canvases and bitmap text for the separate skit scene.
use super::*;
use anyhow::ensure;
use bevy::platform::collections::HashMap;
use bevy::render::render_resource::TextureId;
use bevy::render::{
    Render, RenderApp,
    extract_component::{ExtractComponent, ExtractComponentPlugin},
    render_asset::RenderAssets,
    render_resource::{Extent3d, Origin3d, TextureDimension, TextureFormat},
    renderer::{RenderDevice, RenderQueue},
    texture::GpuImage,
};
use resonance_content::skit::document::portraits::{PixelRun as Run, pixel_runs};
use resonance_content::skit::{MAX_PORTRAITS, PortraitAsset, PortraitTile, SkitCatalog};
use resonance_events::skit::{Portrait, Scene};
use resonance_game::skit::Playback;
#[path = "field_ui_skit/preview.rs"]
mod preview;
pub use preview::preview_skit;

pub(super) fn install(app: &mut App) {
    app.add_plugins(ExtractComponentPlugin::<Composition>::default());
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render.add_systems(Render, composite.in_set(crate::renderer::FrameUploads));
    }
}

/// The block map one portrait canvas shows. Tiles are copied between textures
/// on the GPU, so compressed artwork is combined without decoding or filtering.
#[derive(Component, Clone, ExtractComponent)]
#[extract_app(RenderApp)]
struct Composition {
    target: AssetId<Image>,
    /// Distinguishes this block map from the one last copied into the canvas.
    generation: u64,
    size: [u32; 2],
    format: TextureFormat,
    sources: Arc<[AssetId<Image>]>,
    runs: Arc<[Run]>,
}

fn composite(
    compositions: Query<&Composition>,
    images: Res<RenderAssets<GpuImage>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    // The block map last copied into each canvas, and the texture it went to:
    // a canvas recreated by the renderer is painted again.
    mut copied: Local<HashMap<AssetId<Image>, (u64, TextureId)>>,
) {
    copied.retain(|target, _| compositions.iter().any(|c| c.target == *target));
    let mut encoder = None;
    for composition in &compositions {
        let Some(target) = images.get(composition.target) else {
            continue;
        };
        let current = (composition.generation, target.texture.id());
        if copied.get(&composition.target) == Some(&current) {
            continue;
        }
        // Wait until the canvas and every source are the textures this block
        // map was planned for; an image may be uploaded a frame later.
        let matches = |image: &GpuImage| image.texture_descriptor.format == composition.format;
        let size = target.texture_descriptor.size;
        if !matches(target) || [size.width, size.height] != composition.size {
            continue;
        }
        let Some(sources) = composition
            .sources
            .iter()
            .map(|source| images.get(*source).filter(|image| matches(image)))
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        let encoder =
            encoder.get_or_insert_with(|| device.create_command_encoder(&Default::default()));
        let origin = |[x, y]: [u32; 2]| Origin3d { x, y, z: 0 };
        for run in composition.runs.iter() {
            let mut from = sources[run.image].texture.as_image_copy();
            from.origin = origin(run.from);
            let mut to = target.texture.as_image_copy();
            to.origin = origin(run.to);
            encoder.copy_texture_to_texture(
                from,
                to,
                Extent3d {
                    width: run.size[0],
                    height: run.size[1],
                    depth_or_array_layers: 1,
                },
            );
        }
        copied.insert(composition.target, current);
    }
    if let Some(encoder) = encoder {
        queue.submit([encoder.finish()]);
    }
}

#[derive(Clone)]
struct Canvas {
    image: Handle<Image>,
    surface: Handle<Surface>,
    layout: Option<([u32; 2], TextureFormat)>,
    shown: Option<Selection>,
}

#[derive(Clone)]
pub(super) struct Artwork {
    images: BTreeMap<u32, Arc<[Handle<Image>]>>,
    shown: Option<usize>,
    canvases: Vec<Canvas>,
    generation: u64,
    font: Handle<Surface>,
    pub layers: Vec<Layer>,
}
#[derive(Clone)]
struct Selection {
    slot: u8,
    resource: u32,
    sources: Arc<[Handle<Image>]>,
    tiles: Vec<PortraitTile>,
}
impl Canvas {
    fn shows(&self, slot: u8, portrait: &Portrait, sources: &[Handle<Image>]) -> bool {
        self.shown.as_ref().is_some_and(|s| {
            s.slot == slot
                && s.resource == portrait.resource
                && s.sources.as_ref() == sources
                && s.tiles == portrait.tiles
        })
    }
}
impl Artwork {
    pub fn new(
        materials: &mut Assets<Surface>,
        font: &Handle<Surface>,
        image_assets: &mut Assets<Image>,
    ) -> Self {
        // Each slot keeps one canvas and material. A canvas takes the size and
        // format of the portrait it shows, so its sampler clamps at the portrait's
        // own edges and no other material pipeline appears during playback.
        let mut canvases = Vec::new();
        for _ in 0..MAX_PORTRAITS {
            let image = image_assets.add(canvas_image([4; 2], TextureFormat::Rgba8Unorm));
            let surface = materials.add(Surface {
                texture_effect: TextureEffect::SkitPortrait,
                ..Surface::plain(image.clone())
            });
            canvases.push(Canvas {
                image,
                surface,
                layout: None,
                shown: None,
            });
        }
        Self {
            images: BTreeMap::new(),
            shown: None,
            canvases,
            generation: 0,
            font: font.clone(),
            layers: Vec::new(),
        }
    }

    /// Keep images for each active resource resident as its expressions cycle.
    fn selection<'a>(
        &mut self,
        playback: &'a Playback,
        images: &Assets<Image>,
        server: &AssetServer,
    ) -> Result<Option<(&'a Scene, &'a SkitCatalog)>> {
        let scene = playback
            .events
            .world
            .skit
            .as_ref()
            .context("skit has no portrait scene")?;
        let catalog = portrait_catalog(playback)?;
        let mut ready = true;
        for portrait in scene.portraits.values() {
            let asset = catalog
                .portraits
                .get(&portrait.resource)
                .context("portrait is not prepared")?;
            let sources = self.images.entry(portrait.resource).or_insert_with(|| {
                asset
                    .images
                    .iter()
                    .map(|source| load_image(server, &source.image))
                    .collect()
            });
            for handle in sources.iter() {
                ready &= crate::field_view::image_ready(server, images, handle)?;
            }
        }
        Ok(ready.then_some((scene, catalog)))
    }

    fn reset(&mut self) {
        self.images.clear();
        self.shown = None;
        for canvas in &mut self.canvases {
            canvas.shown = None;
        }
    }

    pub fn ready_for_update(
        &mut self,
        playback: Option<&Playback>,
        images: &Assets<Image>,
        server: &AssetServer,
    ) -> Result<bool> {
        let Some(playback) = playback else {
            self.reset();
            return Ok(true);
        };
        let Some((scene, _)) = self.selection(playback, images, server)? else {
            return Ok(false);
        };
        // Live playback streams only active poses. The preview keeps the
        // selected skit's captured images resident for backwards stepping.
        self.images
            .retain(|id, _| scene.portraits.values().any(|p| p.resource == *id));
        // A newly loaded one-tick frame must be drawn before its script can advance.
        Ok(self.shown == Some(scene.portraits.len())
            && self
                .canvases
                .iter()
                .zip(&scene.portraits)
                .all(|(c, (&slot, p))| c.shows(slot, p, &self.images[&p.resource])))
    }
    pub fn prepare(&mut self, commands: &mut Commands) {
        if !self.layers.is_empty() {
            return;
        }
        self.shown = None;
        let mut allocate = |material, depth| Layer::new(material, depth, commands);
        self.layers.push(allocate(self.font.clone(), 4.));
        self.layers.push(allocate(self.font.clone(), 9.));
        for (index, canvas) in self.canvases.iter_mut().enumerate() {
            canvas.shown = None;
            self.layers
                .push(allocate(canvas.surface.clone(), 5. + index as f32 * 0.1));
        }
    }
    #[allow(clippy::too_many_arguments)] // Scene, layout and the drawing resources it updates.
    pub fn render(
        &mut self,
        playback: Option<&Playback>,
        future: Option<(&Playback, f32)>,
        font: &BitmapFont,
        resolution: crate::Resolution,
        commands: &mut Commands,
        images: &mut Assets<Image>,
        materials: &mut Assets<Surface>,
        server: &AssetServer,
    ) -> Result<bool> {
        let Some(playback) = playback else {
            self.reset();
            for layer in &mut self.layers {
                commands.entity(layer.entity).remove::<Composition>();
                layer.show(false, commands);
            }
            return Ok(true);
        };
        let Some((scene, catalog)) = self.selection(playback, images, server)? else {
            return Ok(false);
        };
        ensure!(
            self.layers.len() == MAX_PORTRAITS + 2,
            "skit rendering was not prepared"
        );
        ensure!(
            scene.portraits.len() <= MAX_PORTRAITS,
            "too many skit portraits to render"
        );
        let tick = playback.events.tick();
        let future = future.filter(|(p, _)| p.key == playback.key);
        let next_scene =
            future.and_then(|(p, a)| Some((p.events.world.skit.as_ref()?, p.events.tick(), a)));
        let fade = |start, rate: u32, cap| {
            let sample = |tick: u32| ((tick.saturating_sub(start) + 1) * rate).min(cap) as f32;
            let value = sample(tick);
            next_scene.map_or(value, |(_, t, a)| value + (sample(t) - value) * a) / 255.
        };
        let rect @ [left, _, right, _] = resolution.ui_rect();
        let background = Batch::single(rect, [0.5; 4], [0., 0., 0., 0.5]);
        self.layers[0].publish_ref(&background, [font.width, font.height], commands);
        let mut text = Batch::default();
        if let Some(start) = scene.panel_started {
            let opacity = fade(start, 4, 144);
            text.quad([left, 384., right, 468.], [0.5; 4], [0., 0., 0., opacity]);
        }
        let title = &playback.title;
        centered(&mut text, font, title, 34., 25., fade(0, 4, 255), false)?;
        let top = if scene.subtitle.contains('\n') {
            392.
        } else {
            402.
        };
        let alpha = fade(scene.subtitle_started, 8, 255);
        for (i, line) in scene.subtitle.split('\n').enumerate() {
            let first = text.positions.len();
            let y = top + i as f32 * 21.;
            centered(&mut text, font, line, y, 21., alpha, true)?;
            let positions = &mut text.positions[first..];
            // A line break occupies one blank glyph before the following text.
            if i > 0 {
                let advance = (font.glyphs[&' '].advance as f32 * 13. / 17.).trunc() - 1.;
                for position in positions.iter_mut() {
                    position[0] += advance;
                }
            }
            fit_subtitle_line(positions, left - 320., right - 320.);
        }
        self.layers[1].publish_ref(&text, [font.width, font.height], commands);
        let mut portraits = scene.portraits.iter();
        for (layer, canvas) in self.layers[2..].iter_mut().zip(&mut self.canvases) {
            let Some((&slot, portrait)) = portraits.next() else {
                canvas.shown = None;
                commands.entity(layer.entity).remove::<Composition>();
                layer.show(false, commands);
                continue;
            };
            let resource = portrait.resource;
            let sources = &self.images[&resource];
            if !canvas.shows(slot, portrait, sources) {
                let asset = &catalog.portraits[&resource];
                let format = source_format(asset, sources, images)?;
                let size = from_fn(|axis| asset.size[axis] * asset.scale[axis]);
                let runs = tile_runs(asset, &portrait.tiles, format)?;
                if canvas.layout != Some((size, format)) {
                    // Give the new layout its own image so the material cannot
                    // keep the previous texture bound.
                    canvas.image = images.add(canvas_image(size, format));
                    canvas.layout = Some((size, format));
                    let mut surface = materials
                        .get_mut(&canvas.surface)
                        .context("portrait material is absent")?;
                    surface.rebind(&canvas.image, &canvas.image);
                }
                self.generation += 1;
                commands.entity(layer.entity).insert(Composition {
                    target: canvas.image.id(),
                    generation: self.generation,
                    size,
                    format,
                    sources: sources.iter().map(Handle::id).collect(),
                    runs: runs.into(),
                });
                canvas.shown = Some(Selection {
                    slot,
                    resource,
                    sources: sources.clone(),
                    tiles: portrait.tiles.clone(),
                });
            }
            let next = next_scene.and_then(|(s, _, a)| {
                s.portraits
                    .get(&slot)
                    .filter(|p| p.resource == portrait.resource)
                    .map(|p| (p, a))
            });
            let smooth = |sample: &dyn Fn(&Portrait) -> f32| {
                let v = sample(portrait);
                next.map_or(v, |(p, a)| v + (sample(p) - v) * a)
            };
            let position @ [x, y] = from_fn(|i| smooth(&|p| p.drawn_position[i]));
            let size = from_fn(|i| smooth(&|p| p.size[i] * p.scale));
            let mut color = from_fn(|i| smooth(&|p| p.color[i]));
            color[3] = smooth(&|p| p.opacity);
            let mut batch = Batch::single(super::centered(position, size), [0., 0., 1., 1.], color);
            let angle = next.map_or(portrait.angle, |(p, a)| {
                portrait.angle + ((p.angle - portrait.angle + 180.).rem_euclid(360.) - 180.) * a
            });
            let (sin, cos) = angle.to_radians().sin_cos();
            for p in &mut batch.positions {
                let dx = p[0] - (x - 320.);
                let dy = p[1] - (240. - y);
                p[0] = x - 320. + dx * cos + dy * sin;
                p[1] = 240. - y - dx * sin + dy * cos;
            }
            layer.publish_ref(&batch, [1, 1], commands);
        }
        self.shown = Some(scene.portraits.len());
        Ok(true)
    }
}

fn portrait_catalog(playback: &Playback) -> Result<&SkitCatalog> {
    playback
        .events
        .resources()
        .skits
        .as_deref()
        .context("active skit has no selected portrait scope")
}

fn load_image(server: &AssetServer, path: &str) -> Handle<Image> {
    server
        .load_builder()
        .with_settings(|settings: &mut ImageLoaderSettings| {
            settings.asset_usage = RenderAssetUsages::RENDER_WORLD;
        })
        .load(path.to_owned())
}

fn canvas_image(size: [u32; 2], format: TextureFormat) -> Image {
    let mut image = Image::new_uninit(
        Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        format,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::linear();
    image
}

/// Tiles are copied as stored, so a portrait's images share one texture format
/// and the resolution scale its document was prepared with.
fn source_format(
    asset: &PortraitAsset,
    sources: &[Handle<Image>],
    images: &Assets<Image>,
) -> Result<TextureFormat> {
    ensure!(
        !sources.is_empty() && sources.len() == asset.images.len(),
        "invalid portrait images"
    );
    let mut format = None;
    for (handle, source) in sources.iter().zip(&asset.images) {
        let descriptor = &images
            .get(handle)
            .context("portrait image not loaded")?
            .texture_descriptor;
        ensure!(
            [descriptor.size.width, descriptor.size.height]
                == from_fn(|axis| source.size[axis] * asset.scale[axis])
                && *format.get_or_insert(descriptor.format) == descriptor.format,
            "portrait image {} differs from its portrait's resolution or texture format",
            source.image
        );
    }
    Ok(format.unwrap())
}

fn tile_runs(
    asset: &PortraitAsset,
    tiles: &[PortraitTile],
    format: TextureFormat,
) -> Result<Vec<Run>> {
    let (w, h) = format.block_dimensions();
    pixel_runs(
        asset.size,
        tiles,
        |i| asset.images.get(i).map(|image| image.size),
        asset.scale,
        [w, h],
    )
}

// The centering pass and the glyph quads use different advances. Keep the
// original placement when it fits, and squeeze only lines wider than the view.
fn fit_subtitle_line(positions: &mut [[f32; 3]], left: f32, right: f32) {
    let (min, max) = horizontal_extent(positions);
    if min >= left && max <= right {
        return;
    }
    let width = max - min;
    let start = min.min(right - width).max(left);
    let scale = ((right - left) / width).min(1.);
    for position in positions {
        position[0] = start + (position[0] - min) * scale;
    }
}

pub(super) fn centered(
    batch: &mut Batch,
    font: &BitmapFont,
    text: &str,
    y: f32,
    height: f32,
    alpha: f32,
    subtitle: bool,
) -> Result<()> {
    let printer = bitmap_text::Caption::Skit(font, subtitle);
    let x = 320. - (printer.width(text, height)? / 2.).trunc();
    printer.draw(batch, text, [x, y], height, alpha)
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::skit::document::portraits::Cutout;

    #[test]
    fn block_maps_become_block_aligned_copies_of_adjacent_tiles() -> Result<()> {
        let image = |size| Cutout {
            name: String::new(),
            image: String::new(),
            size,
        };
        let asset = PortraitAsset {
            size: [24, 16],
            scale: [2; 2],
            images: vec![image([24, 16]), image([8, 8])],
            tracks: Default::default(),
        };
        let tile = |image, block| PortraitTile { image, block };
        let mut tiles = vec![
            tile(0, 0),
            tile(1, 0),
            tile(0, 2),
            tile(0, 3),
            tile(0, 4),
            tile(0, 5),
        ];
        let run = |image, from, to, size| Run {
            image,
            from,
            to,
            size,
        };
        assert_eq!(
            tile_runs(&asset, &tiles, TextureFormat::Bc7RgbaUnorm)?,
            [
                run(0, [0, 0], [0, 0], [16, 16]),
                run(1, [0, 0], [16, 0], [16, 16]),
                run(0, [32, 0], [32, 0], [16, 16]),
                run(0, [0, 16], [0, 16], [48, 16]),
            ]
        );
        // A patch has no second block, and an incomplete map is not drawn.
        tiles[1].block = 1;
        assert!(tile_runs(&asset, &tiles, TextureFormat::Bc7RgbaUnorm).is_err());
        assert!(tile_runs(&asset, &tiles[1..], TextureFormat::Bc7RgbaUnorm).is_err());
        // Compressed blocks cannot be split.
        let odd = PortraitAsset {
            size: [6, 6],
            scale: [1; 2],
            images: vec![image([6, 6])],
            ..asset
        };
        assert!(tile_runs(&odd, &[tile(0, 0)], TextureFormat::Rgba8Unorm).is_ok());
        assert!(tile_runs(&odd, &[tile(0, 0)], TextureFormat::Bc7RgbaUnorm).is_err());
        // Only the first column of the second tile is stored in this nine-pixel source.
        let edge = PortraitAsset {
            size: [9, 8],
            scale: [2, 3],
            images: vec![image([9, 16])],
            ..odd
        };
        let format = TextureFormat::Rgba8Unorm;
        assert!(tile_runs(&edge, &[tile(0, 1), tile(0, 0)], format).is_err());
        assert_eq!(
            tile_runs(&edge, &[tile(0, 0), tile(0, 1)], format)?,
            [run(0, [0, 0], [0, 0], [18, 24])]
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires a GPU with BC texture support"]
    fn compressed_tiles_are_copied_into_the_canvas_on_the_gpu() -> Result<()> {
        use crate::test_support::gpu;
        let mut app = gpu::app(wgpu::Features::TEXTURE_COMPRESSION_BC);
        install(&mut app);
        crate::test_support::finish_app(&mut app)?;
        let format = TextureFormat::Bc7RgbaUnorm;
        let blocks = |size, values: &[u8]| {
            let mut image = canvas_image(size, format);
            image.data = Some(values.iter().flat_map(|value| [*value; 16]).collect());
            image
        };
        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        let base = images.add(blocks([8, 4], &[1, 2]));
        let patch = images.add(blocks([4, 4], &[9]));
        let canvas = images.add(canvas_image([8, 4], format));
        let run = |image, to| Run {
            image,
            from: [0, 0],
            to,
            size: [8 - image as u32 * 4, 4],
        };
        app.world_mut().spawn(Composition {
            target: canvas.id(),
            generation: 1,
            size: [8, 4],
            format,
            sources: [base.id(), patch.id()].into(),
            runs: [run(0, [0, 0]), run(1, [4, 0])].into(),
        });
        app.update();
        app.update();
        let render = app.sub_app(RenderApp).world();
        let device = render.resource::<RenderDevice>();
        let canvas = render
            .resource::<RenderAssets<GpuImage>>()
            .get(canvas.id())
            .context("canvas was not uploaded")?;
        let encoder = device.create_command_encoder(&Default::default());
        let bytes = gpu::read_rows(render, encoder, &canvas.texture)?;
        assert_eq!(bytes[..32], [[1; 16], [9; 16]].concat());
        Ok(())
    }
}
