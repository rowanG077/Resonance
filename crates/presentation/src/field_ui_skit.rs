//! GPU-composited portrait canvases and bitmap text for the separate skit scene.
use super::*;
use anyhow::ensure;
use bevy::image::ToExtents;
use bevy::render::render_resource::TextureId;
use bevy::render::{
    Render, RenderApp,
    extract_component::{ExtractComponent, ExtractComponentPlugin},
    render_asset::RenderAssets,
    render_resource::{Origin3d, TextureDimension, TextureFormat},
    renderer::{RenderDevice, RenderQueue},
    texture::GpuImage,
};
use resonance_content::requirements;
use resonance_content::skit::document::portraits::{PixelRun as Run, pixel_runs};
use resonance_content::skit::{MAX_PORTRAITS, PortraitTile, SkitCatalog};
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
#[derive(Component, Clone, ExtractComponent, Deref)]
#[extract_app(RenderApp)]
struct Composition(Arc<PortraitMap>);

struct PortraitMap {
    slot: u8,
    resource: u32,
    tiles: Vec<PortraitTile>,
    sources: Arc<[Handle<Image>]>,
    target: AssetId<Image>,
    size: [u32; 2],
    format: TextureFormat,
    runs: Vec<Run>,
    // Extraction shares this exact block map. A replacement map starts
    // unpainted, and a replacement GPU texture needs the same map again.
    copied: std::sync::Mutex<Option<TextureId>>,
}
impl PortraitMap {
    fn shows(&self, slot: u8, portrait: &Portrait, sources: &[Handle<Image>]) -> bool {
        self.slot == slot
            && self.resource == portrait.resource
            && self.sources.as_ref() == sources
            && self.tiles == portrait.tiles
    }
}

fn composite(
    compositions: Query<&Composition>,
    images: Res<RenderAssets<GpuImage>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let mut encoder = None;
    for composition in &compositions {
        let Some(target) = images.get(composition.target) else {
            continue;
        };
        let mut copied = composition.copied.lock().unwrap();
        let texture = target.texture.id();
        if *copied == Some(texture) {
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
            .map(|source| images.get(source.id()).filter(|image| matches(image)))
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
            encoder.copy_texture_to_texture(from, to, UVec2::from(run.size).to_extents());
        }
        *copied = Some(texture);
    }
    if let Some(encoder) = encoder {
        queue.submit([encoder.finish()]);
    }
}

#[derive(Clone)]
pub(super) struct Artwork {
    images: BTreeMap<u32, Arc<[Handle<Image>]>>,
    shown: Option<Vec<Composition>>,
    canvases: [Handle<Surface>; MAX_PORTRAITS],
    font: Handle<Surface>,
    pub layers: Vec<Layer>,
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
        let canvases = from_fn(|_| {
            let image = image_assets.add(canvas_image([4; 2], TextureFormat::Rgba8Unorm));
            materials.add(Surface {
                texture_effect: TextureEffect::SkitPortrait,
                ..Surface::plain(image)
            })
        });
        Self {
            images: default(),
            shown: None,
            canvases,
            font: font.clone(),
            layers: default(),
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
                .portrait(portrait.resource)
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
    }

    /// The common canvases outlive this scene. A hidden composition would
    /// otherwise retain the departed skit's source images indefinitely.
    pub(super) fn retire(&mut self, world: &mut World) {
        self.reset();
        for layer in self.layers.drain(..) {
            if let Ok(mut canvas) = world.get_entity_mut(layer.entity) {
                canvas.remove::<Composition>();
                resident::retire(world, layer.entity);
            }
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
        Ok(self.shown.as_ref().is_some_and(|shown| {
            shown.len() == scene.portraits.len()
                && shown
                    .iter()
                    .zip(&scene.portraits)
                    .all(|(c, (&slot, p))| c.shows(slot, p, &self.images[&p.resource]))
        }))
    }
    pub fn prepare(&mut self, commands: &mut Commands) {
        if !self.layers.is_empty() {
            return;
        }
        self.shown = None;
        let mut allocate = |material, depth| Layer::new(material, depth, commands);
        self.layers.push(allocate(self.font.clone(), 4.));
        self.layers.push(allocate(self.font.clone(), 9.));
        for (index, canvas) in self.canvases.iter().enumerate() {
            self.layers
                .push(allocate(canvas.clone(), 5. + index as f32 * 0.1));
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
        requirements! {
            "skit rendering was not prepared" => self.layers.len() == MAX_PORTRAITS + 2;
            "too many skit portraits to render" => scene.portraits.len() <= MAX_PORTRAITS;
        }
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
            let first = text.len();
            let y = top + i as f32 * 21.;
            centered(&mut text, font, line, y, 21., alpha, true)?;
            let line = &mut text[first..];
            // A line break occupies one blank glyph before the following text.
            if i > 0 {
                let advance = (font.glyphs[&' '].advance as f32 * 13. / 17.).trunc() - 1.;
                for position in positions_mut(line) {
                    position[0] += advance;
                }
            }
            fit_subtitle_line(line, left - 320., right - 320.);
        }
        self.layers[1].publish_ref(&text, [font.width, font.height], commands);
        let shown = self
            .shown
            .get_or_insert_with(|| Vec::with_capacity(MAX_PORTRAITS));
        for (i, (&slot, portrait)) in scene.portraits.iter().enumerate() {
            let layer = &mut self.layers[2 + i];
            let resource = portrait.resource;
            let sources = &self.images[&resource];
            if !shown
                .get(i)
                .is_some_and(|c| c.shows(slot, portrait, sources))
            {
                let asset = catalog
                    .portrait(resource)
                    .context("portrait is not prepared")?;
                let mut handles = sources.iter();
                let (scale, format) = asset.layout(|_| {
                    let handle = handles.next().context("missing portrait source")?;
                    let image = images.get(handle).context("portrait image not loaded")?;
                    Ok((image.size().to_array(), image.texture_descriptor.format))
                })?;
                requirements!("portrait {resource} differs from its prepared layout" =>
                    handles.len() == 0, scale == catalog.portrait_scales[&resource]
                );
                let size = from_fn(|axis| asset.size()[axis] * scale[axis]);
                let runs = tile_runs(
                    asset.size(),
                    scale,
                    |i| asset.images.get(i).map(|p| p.size),
                    &portrait.tiles,
                    format,
                )?;
                let surface = materials
                    .get(&layer.material)
                    .context("portrait material is absent")?;
                let target = if images.get(&surface.source).is_some_and(|img| {
                    img.size().to_array() == size && img.texture_descriptor.format == format
                }) {
                    surface.source.id()
                } else {
                    // A new layout needs a new binding, even at the same slot.
                    let image = images.add(canvas_image(size, format));
                    materials
                        .get_mut(&layer.material)
                        .unwrap()
                        .rebind(&image, &image);
                    image.id()
                };
                let map = Composition(Arc::new(PortraitMap {
                    slot,
                    resource,
                    tiles: portrait.tiles.clone(),
                    sources: sources.clone(),
                    target,
                    size,
                    format,
                    runs,
                    copied: default(),
                }));
                commands.entity(layer.entity).insert(map.clone());
                if i < shown.len() {
                    shown[i] = map;
                } else {
                    shown.push(map);
                }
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
            for p in &mut batch[0].positions {
                let dx = p[0] - (x - 320.);
                let dy = p[1] - (240. - y);
                p[0] = x - 320. + dx * cos + dy * sin;
                p[1] = 240. - y - dx * sin + dy * cos;
            }
            layer.publish_ref(&batch, [1, 1], commands);
        }
        shown.truncate(scene.portraits.len());
        for layer in &mut self.layers[2 + shown.len()..] {
            commands.entity(layer.entity).remove::<Composition>();
            layer.show(false, commands);
        }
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
        UVec2::from(size).to_extents(),
        TextureDimension::D2,
        format,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::linear();
    image
}

fn tile_runs(
    size: [u32; 2],
    scale: [u32; 2],
    source: impl Fn(usize) -> Option<[u32; 2]>,
    tiles: &[PortraitTile],
    format: TextureFormat,
) -> Result<Vec<Run>> {
    let (w, h) = format.block_dimensions();
    pixel_runs(size, tiles, source, scale, [w, h])
}

// The centering pass and the glyph quads use different advances. Keep the
// original placement when it fits, and squeeze only lines wider than the view.
fn fit_subtitle_line(line: &mut [UiQuad], left: f32, right: f32) {
    let (min, max) = horizontal_extent(line);
    if min >= left && max <= right {
        return;
    }
    let width = max - min;
    let start = min.min(right - width).max(left);
    let scale = ((right - left) / width).min(1.);
    for position in positions_mut(line) {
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
    use crate::test_support::TestApp;

    #[test]
    fn block_maps_become_block_aligned_copies_of_adjacent_tiles() -> Result<()> {
        fn canvas(
            size: [u32; 2],
            scale: [u32; 2],
            images: &[[u32; 2]],
        ) -> impl Fn(&[PortraitTile], TextureFormat) -> Result<Vec<Run>> {
            move |tiles, format| tile_runs(size, scale, |i| images.get(i).copied(), tiles, format)
        }
        let asset = canvas([24, 16], [2; 2], &[[24, 16], [8, 8]]);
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
            asset(&tiles, TextureFormat::Bc7RgbaUnorm)?,
            [
                run(0, [0, 0], [0, 0], [16, 16]),
                run(1, [0, 0], [16, 0], [16, 16]),
                run(0, [32, 0], [32, 0], [16, 16]),
                run(0, [0, 16], [0, 16], [48, 16]),
            ]
        );
        // A patch has no second block, and an incomplete map is not drawn.
        tiles[1].block = 1;
        assert!(asset(&tiles, TextureFormat::Bc7RgbaUnorm).is_err());
        assert!(asset(&tiles[1..], TextureFormat::Bc7RgbaUnorm).is_err());
        // Compressed blocks cannot be split.
        let odd = canvas([6, 6], [1; 2], &[[6, 6]]);
        assert!(odd(&[tile(0, 0)], TextureFormat::Rgba8Unorm).is_ok());
        assert!(odd(&[tile(0, 0)], TextureFormat::Bc7RgbaUnorm).is_err());
        // Only the first column of the second tile is stored in this nine-pixel source.
        let edge = canvas([9, 8], [2, 3], &[[9, 16]]);
        let format = TextureFormat::Rgba8Unorm;
        resonance_content::observe!(
            edge(&[tile(0, 1), tile(0, 0)], format).is_err(),
            edge(&[tile(0, 0), tile(0, 1)], format)? => [run(0, [0, 0], [0, 0], [18, 24])],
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
        let mut images = app.edit_resource::<Assets<Image>>();
        let base = images.add(blocks([8, 4], &[1, 2]));
        let patch = images.add(blocks([4, 4], &[9]));
        let canvas = images.add(canvas_image([8, 4], format));
        let run = |image, to| Run {
            image,
            from: [0, 0],
            to,
            size: [8 - image as u32 * 4, 4],
        };
        app.world_mut().spawn(Composition(Arc::new(PortraitMap {
            slot: 0,
            resource: 1,
            tiles: default(),
            copied: default(),
            target: canvas.id(),
            size: [8, 4],
            format,
            sources: [base, patch].into(),
            runs: vec![run(0, [0, 0]), run(1, [4, 0])],
        })));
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
