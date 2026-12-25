//! GPU-composited portrait canvases and bitmap text for the separate skit scene.
use super::*;
use anyhow::ensure;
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
use std::sync::Arc;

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
    mut copied: Local<
        bevy::platform::collections::HashMap<
            AssetId<Image>,
            (u64, bevy::render::render_resource::TextureId),
        >,
    >,
) {
    copied.retain(|target, _| compositions.iter().any(|c| c.target == *target));
    let mut encoder = None;
    for composition in &compositions {
        let current = images
            .get(composition.target)
            .map(|image| (composition.generation, image.texture.id()));
        if current.is_some() && copied.get(&composition.target) == current.as_ref() {
            continue;
        }
        // Wait until the canvas and every source are the textures this block
        // map was planned for; an image may be uploaded a frame later.
        let matches = |image: &GpuImage, size: Option<[u32; 2]>| {
            let descriptor = &image.texture_descriptor;
            descriptor.format == composition.format
                && size.is_none_or(|size| [descriptor.size.width, descriptor.size.height] == size)
        };
        let Some(target) = images
            .get(composition.target)
            .filter(|image| matches(image, Some(composition.size)))
        else {
            continue;
        };
        let Some(sources) = composition
            .sources
            .iter()
            .map(|source| images.get(*source).filter(|image| matches(image, None)))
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
        copied.insert(
            composition.target,
            (composition.generation, target.texture.id()),
        );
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
}

#[derive(Clone)]
pub(super) struct Artwork {
    images: BTreeMap<u32, BTreeMap<String, Handle<Image>>>,
    shown: Option<Vec<Selection>>,
    canvases: Vec<Canvas>,
    generation: u64,
    font: Handle<Surface>,
    pub layers: Vec<Layer>,
    pub warm: Vec<Layer>,
}
#[derive(Clone, PartialEq, Eq)]
enum PortraitImages {
    State(Handle<Image>),
    Tiles(Vec<Handle<Image>>, Vec<PortraitTile>),
}
#[derive(Clone, PartialEq, Eq)]
struct Selection {
    slot: u8,
    resource: u32,
    images: PortraitImages,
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
                source: image.clone(),
                sampling: image.clone(),
                frame_mask: image.clone(),
                color_mask: image.clone(),
                coverage: Coverage::default(),
                interpolation: UiInterpolation::Center,
                additive: false,
                texture_effect: TextureEffect::SkitPortrait,
                opaque: false,
            });
            canvases.push(Canvas {
                image,
                surface,
                layout: None,
            });
        }
        Self {
            images: BTreeMap::new(),
            shown: None,
            canvases,
            generation: 0,
            font: font.clone(),
            layers: Vec::new(),
            warm: Vec::new(),
        }
    }

    /// Keep images for each active resource resident as its expressions cycle.
    fn selection(
        &mut self,
        playback: &resonance_game::skit::Playback,
        images: &Assets<Image>,
        server: &AssetServer,
    ) -> Result<Option<Vec<Selection>>> {
        let scene = playback
            .events
            .world
            .skit
            .as_ref()
            .context("skit has no portrait scene")?;
        let catalog = portrait_catalog(playback)?;
        self.images.retain(|id, _| {
            scene
                .portraits
                .values()
                .any(|portrait| portrait.resource == *id)
        });
        let mut ready = true;
        let mut selected = Vec::with_capacity(scene.portraits.len());
        for (&slot, portrait) in &scene.portraits {
            let asset = catalog
                .portraits
                .get(&portrait.resource)
                .context("portrait is not prepared")?;
            let handles = self.images.entry(portrait.resource).or_default();
            let mut request =
                |source: &resonance_content::skit::PortraitImage| -> Result<Handle<Image>> {
                    let handle = handles
                        .entry(source.texture.clone())
                        .or_insert_with(|| load_image(server, &source.texture));
                    ready &= crate::field_view::image_ready(server, images, handle)?;
                    Ok(handle.clone())
                };
            let sources = if let Some(source) = portrait.selected_image(asset)? {
                PortraitImages::State(request(source)?)
            } else {
                ensure!(
                    !asset.images.is_empty(),
                    "portrait has no native/layered representation"
                );
                PortraitImages::Tiles(
                    asset.images.iter().map(request).collect::<Result<_>>()?,
                    portrait.tiles.clone(),
                )
            };
            selected.push(Selection {
                slot,
                resource: portrait.resource,
                images: sources,
            });
        }
        Ok(ready.then_some(selected))
    }

    pub fn ready_for_update(
        &mut self,
        playback: Option<&resonance_game::skit::Playback>,
        images: &Assets<Image>,
        server: &AssetServer,
    ) -> Result<bool> {
        let Some(playback) = playback else {
            self.images.clear();
            self.shown = None;
            return Ok(true);
        };
        // A newly loaded one-tick state must be drawn before its script can advance.
        Ok(self
            .selection(playback, images, server)?
            .is_some_and(|next| self.shown.as_ref() == Some(&next)))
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
                .push(allocate(canvas.surface.clone(), 5. + index as f32 * 0.1));
            self.warm.push(allocate(canvas.surface.clone(), 4.));
        }
    }
    #[allow(clippy::too_many_arguments)] // Scene, layout and the drawing resources it updates.
    pub fn render(
        &mut self,
        playback: Option<&resonance_game::skit::Playback>,
        future: Option<(&resonance_game::skit::Playback, f32)>,
        font: &BitmapFont,
        resolution: crate::Resolution,
        commands: &mut Commands,
        images: &mut Assets<Image>,
        materials: &mut Assets<Surface>,
        server: &AssetServer,
    ) -> Result<bool> {
        let Some(playback) = playback else {
            self.images.clear();
            self.shown = None;
            for canvas in &mut self.canvases {
                bind_image(materials, &canvas.surface, &canvas.image)?;
            }
            for layer in &mut self.layers {
                commands.entity(layer.entity).remove::<Composition>();
                layer.show(false, commands);
            }
            return Ok(true);
        };
        let Some(selected) = self.selection(playback, images, server)? else {
            return Ok(false);
        };
        ensure!(
            self.layers.len() == MAX_PORTRAITS + 2,
            "skit rendering was not prepared"
        );
        let scene = playback
            .events
            .world
            .skit
            .as_ref()
            .context("skit has no portrait scene")?;
        let catalog = portrait_catalog(playback)?;
        ensure!(
            scene.portraits.len() <= MAX_PORTRAITS,
            "too many skit portraits to render"
        );
        let tick = playback.events.tick();
        let future = future.filter(|(p, _)| p.key == playback.key);
        let next_scene = future.and_then(|(p, a)| {
            p.events
                .world
                .skit
                .as_ref()
                .map(|s| (s, p.events.tick(), a))
        });
        let fade = |start: u32, rate: u32, cap: u32| {
            let value = ((tick.saturating_sub(start) + 1) * rate).min(cap) as f32;
            next_scene.map_or(value, |(_, t, a)| {
                value + (((t.saturating_sub(start) + 1) * rate).min(cap) as f32 - value) * a
            }) / 255.
        };
        let rect @ [left, _, right, _] = resolution.ui_rect();
        let mut background = Batch::default();
        background.quad(rect, [0.5; 4], [0., 0., 0., 0.5]);
        self.layers[0].update(background, [font.width, font.height]);
        self.layers[0].show(true, commands);
        let mut text = Batch::default();
        if let Some(start) = scene.panel_started {
            let opacity = fade(start, 4, 144);
            text.quad([left, 384., right, 468.], [0.5; 4], [0., 0., 0., opacity]);
        }
        centered(
            &mut text,
            font,
            &playback.title,
            34.,
            25.,
            fade(0, 4, 255),
            false,
        )?;
        let lines: Vec<_> = scene.subtitle.split('\n').collect();
        let top = if lines.len() == 1 { 402. } else { 392. };
        let alpha = fade(scene.subtitle_started, 8, 255);
        for (i, line) in lines.iter().enumerate() {
            let first = text.positions.len();
            centered(
                &mut text,
                font,
                line,
                top + i as f32 * 21.,
                21.,
                alpha,
                true,
            )?;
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
        self.layers[1].update(text, [font.width, font.height]);
        self.layers[1].show(true, commands);
        for (index, layer) in self.layers[2..].iter_mut().enumerate() {
            let Some(portrait) = scene.portraits.values().nth(index) else {
                let canvas = &mut self.canvases[index];
                bind_image(materials, &canvas.surface, &canvas.image)?;
                commands.entity(layer.entity).remove::<Composition>();
                layer.show(false, commands);
                continue;
            };
            let selection = &selected[index];
            let canvas = &mut self.canvases[index];
            match &selection.images {
                PortraitImages::State(handle) => {
                    bind_image(materials, &canvas.surface, handle)?;
                    commands.entity(layer.entity).remove::<Composition>();
                }
                PortraitImages::Tiles(sources, _)
                    if self.shown.as_ref().and_then(|shown| shown.get(index))
                        != Some(selection) =>
                {
                    let asset = &catalog.portraits[&portrait.resource];
                    let format = source_format(asset, sources, images)?;
                    let size = std::array::from_fn(|axis| asset.size[axis] * asset.scale[axis]);
                    let runs = tile_runs(asset, &portrait.tiles, format)?;
                    if canvas.layout != Some((size, format)) {
                        // A new image, not a resized one: the material can then
                        // never keep the previous texture bound.
                        canvas.image = images.add(canvas_image(size, format));
                        canvas.layout = Some((size, format));
                    }
                    bind_image(materials, &canvas.surface, &canvas.image)?;
                    self.generation += 1;
                    commands.entity(layer.entity).insert(Composition {
                        target: canvas.image.id(),
                        generation: self.generation,
                        size,
                        format,
                        sources: sources.iter().map(Handle::id).collect(),
                        runs: runs.into(),
                    });
                }
                PortraitImages::Tiles(..) => {}
            }
            let next = next_scene.and_then(|(s, _, a)| {
                let id = scene.portraits.keys().nth(index)?;
                s.portraits
                    .get(id)
                    .filter(|p| p.resource == portrait.resource)
                    .map(|p| (p, a))
            });
            let smooth = |v: f32, target: &dyn Fn(&resonance_events::skit::Portrait) -> f32| {
                next.map_or(v, |(p, a)| v + (target(p) - v) * a)
            };
            let [x, y] = std::array::from_fn(|i| {
                smooth(portrait.drawn_position[i], &|p| p.drawn_position[i])
            });
            let [w, h] = std::array::from_fn(|i| {
                smooth(portrait.size[i] * portrait.scale, &|p| p.size[i] * p.scale)
            });
            let mut batch = Batch::default();
            let mut color = std::array::from_fn(|i| smooth(portrait.color[i], &|p| p.color[i]));
            color[3] = smooth(portrait.opacity, &|p| p.opacity);
            batch.quad(
                [x - w / 2., y - h / 2., x + w / 2., y + h / 2.],
                [0., 0., 1., 1.],
                color,
            );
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
            layer.update(batch, [1, 1]);
            layer.show(true, commands);
        }
        self.shown = Some(selected);
        Ok(true)
    }
}

fn portrait_catalog(playback: &resonance_game::skit::Playback) -> Result<&SkitCatalog> {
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
fn bind_image(
    materials: &mut Assets<Surface>,
    surface: &Handle<Surface>,
    image: &Handle<Image>,
) -> Result<()> {
    let current = materials
        .get(surface)
        .context("portrait material is absent")?;
    if [
        &current.source,
        &current.sampling,
        &current.frame_mask,
        &current.color_mask,
    ]
    .into_iter()
    .all(|handle| handle.id() == image.id())
    {
        return Ok(());
    }
    let mut surface = materials
        .get_mut(surface)
        .context("portrait material is absent")?;
    surface.source = image.clone();
    surface.sampling = image.clone();
    surface.frame_mask = image.clone();
    surface.color_mask = image.clone();
    Ok(())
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
                == std::array::from_fn(|axis| source.size[axis] * asset.scale[axis])
                && *format.get_or_insert(descriptor.format) == descriptor.format,
            "portrait image {} differs from its portrait's resolution or texture format",
            source.texture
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
    let mut min = f32::INFINITY;
    let mut max = f32::NEG_INFINITY;
    for &[x, ..] in positions.iter() {
        min = min.min(x);
        max = max.max(x);
    }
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
    let glyphs = text
        .chars()
        .map(|c| {
            Ok((
                c,
                font.glyphs
                    .get(&c)
                    .with_context(|| format!("uncooked skit glyph {c:?}"))?,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    // Single-byte text measurement looks ahead one character, including the
    // trailing blank. Drawing still advances by the current glyph's width.
    let width: f32 = glyphs
        .iter()
        .enumerate()
        .map(|(i, (c, glyph))| {
            let narrow = resonance_content::font::is_single_byte(*c);
            let glyph = if narrow {
                glyphs
                    .get(i + 1)
                    .map(|(_, g)| *g)
                    .unwrap_or(&font.glyphs[&' '])
            } else {
                *glyph
            };
            if subtitle {
                (glyph.advance as f32 * if narrow { 13. / 21. } else { height / 25. }).trunc()
                    + f32::from(narrow)
            } else {
                (glyph.advance as f32 * if narrow { 13. / 17. } else { height / 25. }).trunc() - 1.
            }
        })
        .sum();
    let mut x = 320. - (width / 2.).trunc();
    for (c, glyph) in glyphs {
        let narrow = resonance_content::font::is_single_byte(c);
        let [u, v, w, h] = glyph.rect.map(|v| v as f32);
        let glyph_width = if narrow { 13. } else { height };
        batch.quad(
            [x, y, x + glyph_width, y + height],
            [u, v, u + w, v + h],
            [1., 1., 1., alpha],
        );
        x += (glyph.advance as f32 * if narrow { 13. / 17. } else { height / 25. }).trunc() - 1.;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::skit::PortraitImage;

    #[test]
    fn block_maps_become_block_aligned_copies_of_adjacent_tiles() -> Result<()> {
        let image = |size| PortraitImage {
            texture: String::new(),
            size,
        };
        let asset = PortraitAsset {
            size: [24, 16],
            scale: [2; 2],
            images: vec![image([24, 16]), image([8, 8])],
            states: Default::default(),
            native_states: Default::default(),
            initial: String::new(),
            tracks: Default::default(),
            layers: Default::default(),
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
        use bevy::render::render_resource::{
            BufferDescriptor, BufferUsages, MapMode, TexelCopyBufferInfo, TexelCopyBufferLayout,
        };
        let mut app = App::new();
        app.add_plugins(crate::test_support::render_plugins_with_features(
            wgpu::Features::TEXTURE_COMPRESSION_BC,
        ));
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
        let buffer = device.create_buffer(&BufferDescriptor {
            label: None,
            size: 256,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            render
                .resource::<RenderAssets<GpuImage>>()
                .get(canvas.id())
                .context("canvas was not uploaded")?
                .texture
                .as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &buffer,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256),
                    rows_per_image: Some(1),
                },
            },
            Extent3d {
                width: 8,
                height: 4,
                depth_or_array_layers: 1,
            },
        );
        render.resource::<RenderQueue>().submit([encoder.finish()]);
        buffer
            .slice(..)
            .map_async(MapMode::Read, |result| result.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely())?;
        assert_eq!(
            buffer.slice(..).get_mapped_range()?[..32],
            [[1; 16], [9; 16]].concat()
        );
        Ok(())
    }
}
