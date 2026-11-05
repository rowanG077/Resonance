//! Prepared credit pages scroll against the music clock while the field waits.
use super::*;
use crate::audio_output::{Player, Sink};
use resonance_audio::playback::{ChannelCount, Decodable, SOURCE_RATE, SampleRate, Source};
use resonance_content::{
    HEIGHT, WIDTH,
    credits::{Manifest, Operation},
    library::StreamReader,
};
use resonance_events::session_screen::{Request, Target};
use resonance_game::clock::UPDATE_HZ;
use resonance_media::{Mpeg1, VideoFrame, VideoStream};
use std::{collections::VecDeque, sync::Arc};

const UI_DEPTH: f32 = 500.;

#[cfg(test)]
#[path = "credits_named_tests.rs"]
mod named_tests;
#[cfg(test)]
#[path = "credits_tests.rs"]
mod tests;

struct Draw {
    batch: Batch,
    size: [u32; 2],
    material: Handle<Surface>,
}

fn surface(image: &Handle<Image>, opaque: bool) -> Surface {
    Surface {
        source: image.clone(),
        sampling: image.clone(),
        frame_mask: image.clone(),
        color_mask: image.clone(),
        coverage: default(),
        interpolation: UiInterpolation::Center,
        opaque,
        additive: false,
        texture_effect: default(),
    }
}

pub(super) struct Artwork {
    manifest: Manifest,
    images: Vec<Handle<Image>>,
    draws: Vec<Draw>,
    audio: Audio,
    background: Option<StreamReader>,
    pub layers: Vec<Layer>,
}

/// Finish all fallible work against one field capture, before changing live canvases.
pub(super) struct Prepared {
    manifest: Manifest,
    batches: Vec<Batch>,
    pictures: Vec<Image>,
    audio: Audio,
    background: Option<StreamReader>,
}

impl Prepared {
    pub(super) fn load(
        files: &resonance_content::prepared::Files,
        font: &BitmapFont,
        widths: &std::collections::BTreeMap<char, u16>,
        formats: bevy::image::CompressedImageFormats,
    ) -> Result<Option<Self>> {
        if !Manifest::captured(files) {
            return Ok(None);
        }
        let manifest = Manifest::load(files)?;
        let background = manifest
            .background
            .as_deref()
            .map(|path| {
                let source = files.stream(path)?;
                // Check the header now. The decoder only runs during playback.
                Mpeg1::new(source.clone()).with_context(|| format!("credits background {path}"))?;
                Ok::<_, anyhow::Error>(source)
            })
            .transpose()?;
        let audio = Audio {
            clip: Arc::new(crate::field_audio::Clip::prepare(
                files.read(&manifest.music.path)?,
                &manifest.music,
            )?),
            rate: manifest.music.sample_rate,
            gain: 1.,
            mono: false,
        };
        let batches = layout(&manifest, font, widths)?;
        let pictures = manifest
            .pictures
            .iter()
            .map(|picture| {
                let path = &picture.path;
                crate::texture::decode(path, &default(), formats, files.read(path)?.to_vec())
                    .with_context(|| format!("credits picture {path}"))
            })
            .collect::<Result<_>>()?;
        Ok(Some(Self {
            manifest,
            batches,
            pictures,
            audio,
            background,
        }))
    }

    pub(super) fn install(
        self,
        field: &super::Artwork,
        materials: &mut Assets<Surface>,
        image_assets: &mut Assets<Image>,
    ) -> Artwork {
        let Self {
            manifest,
            batches,
            pictures,
            audio,
            background,
        } = self;
        let font = &field.font;
        let mut images = Vec::new();
        let mut surfaces = Vec::new();
        for picture in pictures {
            let image = image_assets.add(picture);
            surfaces.push(materials.add(surface(&image, false)));
            images.push(image);
        }
        let black = materials.add(surface(field.font_image(), true));
        let draws = batches
            .into_iter()
            .enumerate()
            .map(|(i, batch)| Draw {
                batch,
                size: if i < 2 {
                    [font.width, font.height]
                } else {
                    let picture = &manifest.pictures[i - 2];
                    [picture.width, picture.height]
                },
                material: match i {
                    0 => black.clone(),
                    1 => field.dialogue.surfaces[FONT_ATLAS].clone(),
                    _ => surfaces[i - 2].clone(),
                },
            })
            .filter(|draw| !draw.batch.is_empty())
            .collect();
        Artwork {
            manifest,
            images,
            draws,
            audio,
            background,
            layers: Vec::new(),
        }
    }
}

impl Artwork {
    pub fn ready(&self, images: &Assets<Image>) -> bool {
        self.images.iter().all(|image| images.contains(image.id()))
    }

    pub fn prepare(&mut self, commands: &mut Commands) {
        if !self.layers.is_empty() {
            return;
        }
        for (i, draw) in self.draws.drain(..).enumerate() {
            self.layers.push(Layer::with_batch(
                draw.material,
                UI_DEPTH + i as f32,
                draw.batch,
                draw.size,
                commands,
            ));
        }
    }

    pub fn render(
        &mut self,
        request: Option<&Request>,
        playback: Option<&mut Playback>,
        resolution: crate::Resolution,
        alpha: f32,
        commands: &mut Commands,
    ) {
        let progress = request
            .filter(|r| r.target == Target::Credits)
            .map(|r| r.operation.progress());
        let scroll = &self.manifest.program.scroll;
        let offset = progress.map_or(0., |p| {
            ((p.position as f64
                + if p.ready && p.outcome.is_none() {
                    f64::from(alpha)
                } else {
                    0.
                })
                * f64::from(scroll.height_pixels)
                / f64::from(scroll.speed_divisor_ticks))
            .min(f64::from(
                scroll.height_pixels - i32::from(scroll.stop_margin_pixels),
            )) as f32
        });
        let visible = progress.is_some_and(|p| p.ready);
        let mut roll = Transform::from_xyz(0., offset, UI_DEPTH);
        let mut black = Transform::from_xyz(0., 0., UI_DEPTH);
        if let Some(video) = playback.and_then(|p| p.background.as_mut()) {
            black.scale =
                (resolution.ui_size() / Vec2::new(WIDTH as f32, HEIGHT as f32)).extend(1.);
            roll = video.render(
                resolution,
                offset,
                self.manifest.program.style.movie_column_x,
                visible,
                commands,
            );
        }
        for (i, layer) in self.layers.iter_mut().enumerate() {
            layer.show(visible, commands);
            roll.translation.z = UI_DEPTH + i as f32;
            commands
                .entity(layer.entity)
                .insert(if i == 0 { black } else { roll });
        }
    }
}

/// Keep the animated backdrop stationary while the text scrolls over it.
struct Background {
    size: [u32; 2],
    texture: Handle<Image>,
    movie: Layer,
    trim: Layer,
    stream: VideoStream,
    frames: VecDeque<VideoFrame>,
}

impl Background {
    fn new(world: &mut World, source: StreamReader) -> Result<Self> {
        let video = Mpeg1::new(source)?;
        let [w, h] = video.dimensions();
        let stream = video.stream()?;
        let texture = world
            .resource_mut::<Assets<Image>>()
            .add(crate::movie::surface_image(w, h));
        let material = world
            .resource_mut::<Assets<Surface>>()
            .add(surface(&texture, true));
        let mut batch = Batch::default();
        batch.quad(
            [0., 0., WIDTH as f32, HEIGHT as f32],
            [0., 0., w as f32, h as f32],
            [1.; 4],
        );
        let mut commands = world.commands();
        let movie = Layer::with_batch(
            material.clone(),
            UI_DEPTH + 0.5,
            batch,
            [w, h],
            &mut commands,
        );
        // Draw above the text and all (u8-indexed) picture layers.
        let trim = Layer::new(material, UI_DEPTH + 258., &mut commands);
        Ok(Self {
            size: [w, h],
            texture,
            movie,
            trim,
            stream,
            frames: default(),
        })
    }

    fn render(
        &mut self,
        resolution: crate::Resolution,
        offset: f32,
        column_x: Option<u16>,
        visible: bool,
        commands: &mut Commands,
    ) -> Transform {
        let [width, height] = self.size;
        let movie = crate::movie::movie_scale(width, height, resolution);
        let canvas = Vec2::new(WIDTH as f32, HEIGHT as f32);
        self.movie.show(visible, commands);
        commands.entity(self.movie.entity).insert(
            Transform::from_xyz(0., 0., UI_DEPTH + 0.5).with_scale(movie / canvas.extend(1.)),
        );
        let (scale, center, page_height) = if let Some(x) = column_x {
            let scale = movie.x / width as f32;
            (scale, f32::from(x) * scale - movie.x * 0.5, movie.y)
        } else {
            let scale = (movie.x * 0.5 / canvas.x).min(movie.y / canvas.y);
            (scale, movie.x * 0.25, canvas.y * scale)
        };
        let half = canvas * 0.5;
        let [_, top, right, bottom] = resolution.ui_rect();
        let movie_top = half.y - movie.y * 0.5;
        let v = |y: f32| (y - movie_top) / movie.y * height as f32;
        // Cover the scrolled-off rows with the corresponding stationary
        // picture strips and letterbox. A replacement can fill the frame.
        let mut trim = Batch::default();
        for [y0, y1] in [
            [top, half.y - page_height * 0.5],
            [half.y + page_height * 0.5, bottom],
        ] {
            if y1 > y0 {
                trim.quad([half.x, y0, right, y1], [0.5; 4], [0., 0., 0., 1.]);
            }
            let (y0, y1) = (y0.max(movie_top), y1.min(movie_top + movie.y));
            if y1 > y0 {
                trim.quad(
                    [half.x, y0, half.x + movie.x * 0.5, y1],
                    [width as f32 * 0.5, v(y0), width as f32, v(y1)],
                    [1.; 4],
                );
            }
        }
        self.trim.update(trim, self.size);
        self.trim.show(visible, commands);
        let y = page_height * 0.5 + (offset - half.y) * scale;
        Transform::from_xyz(center, y, UI_DEPTH).with_scale(Vec3::new(scale, scale, 1.))
    }
}

/// Advances can be narrower than the last glyph. Fit the actual quad bounds
/// and preserve the original spacing and alignment of every row that fits.
fn fit_line(row: &mut [[f32; 3]]) {
    let (Some(first), Some(last)) = (row.first(), row.last_chunk::<4>()) else {
        return;
    };
    let (left, right) = (first[0], last[1][0]);
    let half = WIDTH as f32 * 0.5;
    if left < -half || right > half {
        let scale = (WIDTH as f32 / (right - left)).min(1.);
        for [x, _, _] in row {
            *x = (*x - (left + right) * 0.5) * scale;
        }
    }
}

/// Compose each texture batch once; scrolling only changes their transforms.
fn layout(
    manifest: &Manifest,
    font: &BitmapFont,
    widths: &std::collections::BTreeMap<char, u16>,
) -> Result<Vec<Batch>> {
    let program = &manifest.program;
    let [width, height] = program.style.glyph_size.map(f32::from);
    let advance = |c: char| -> Result<f32> {
        if program.style.movie_column_x.is_some()
            && let Some(&advance) = widths.get(&c)
        {
            return Ok((f32::from(advance) * width / 48.).trunc());
        }
        Ok(font
            .glyphs
            .get(&c)
            .with_context(|| format!("uncooked credits glyph {c:?}"))?
            .advance as f32
            * width
            / height)
    };
    let mut batches = vec![Batch::default(); 2 + manifest.pictures.len()];
    batches[0].quad(
        [0., 0., WIDTH as f32, HEIGHT as f32],
        [0.5; 4],
        [0., 0., 0., 1.],
    );
    let (mut x, mut y) = (0., 0.);
    let mut line = 0;
    for (i, op) in program.operations.iter().enumerate() {
        match op {
            Operation::Text { text } => {
                for c in text.chars() {
                    let glyph = font
                        .glyphs
                        .get(&c)
                        .with_context(|| format!("uncooked credits glyph {c:?}"))?;
                    let step = advance(c)?;
                    let crop = program
                        .style
                        .movie_column_x
                        .and_then(|_| widths.get(&c).copied());
                    let cell = if crop.is_some() { step } else { width };
                    batches[1].quad(
                        [x, y, x + cell, y + height],
                        dialogue_uv(glyph.rect, crop),
                        program.style.color.map(|v| f32::from(v) / 255.),
                    );
                    x += step;
                }
            }
            Operation::CenterLine => {
                let mut length = 0.;
                for op in program.operations[i + 1..].iter().take_while(|op| {
                    !matches!(op, Operation::Newline | Operation::VerticalSpace { .. })
                }) {
                    match op {
                        Operation::Text { text } => {
                            for c in text.chars() {
                                length += advance(c)?;
                            }
                        }
                        Operation::Tab => length += f32::from(program.style.tab_width),
                        _ => {}
                    }
                }
                x = (WIDTH as f32 - length) / 2.;
            }
            Operation::Newline | Operation::VerticalSpace { .. } => {
                let positions = &mut batches[1].positions;
                fit_line(&mut positions[line..]);
                line = positions.len();
                x = 0.;
                y += if let Operation::VerticalSpace { pixels } = op {
                    *pixels as f32
                } else {
                    f32::from(program.style.line_height)
                };
            }
            Operation::Tab => x += f32::from(program.style.tab_width),
            Operation::PositionX { pixels } => x = *pixels,
            Operation::Picture { index } => {
                let picture = &manifest.pictures[usize::from(*index)];
                let (w, h) = (picture.width as f32, picture.height as f32);
                batches[2 + usize::from(*index)].quad(
                    [x, y, x + w, y + h],
                    [0., 0., w, h],
                    [1.; 4],
                );
            }
            Operation::IgnoredControl { .. } => {}
        }
    }
    Ok(batches)
}

#[derive(Asset, TypePath, Clone)]
pub(crate) struct Audio {
    clip: Arc<crate::field_audio::Clip>,
    rate: u32,
    gain: f32,
    mono: bool,
}

pub(crate) struct Frames {
    audio: Audio,
    frame: u64,
    right: Option<f32>,
}
impl Iterator for Frames {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if let Some(right) = self.right.take() {
            return Some(right);
        }
        let mut sample = self.audio.clip.sample(
            self.frame * u64::from(self.audio.rate),
            SOURCE_RATE,
            [self.audio.gain; 2],
        )?;
        self.frame += 1;
        if self.audio.mono {
            let mono = (sample[0] + sample[1]) / 2.;
            sample.fill(mono);
        }
        self.right = Some(sample[1]);
        Some(sample[0])
    }
}
impl Source for Frames {
    fn channels(&self) -> ChannelCount {
        ChannelCount::new(2).unwrap()
    }
    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(SOURCE_RATE).unwrap()
    }
}
impl Decodable for Audio {
    type Decoder = Frames;
    fn decoder(&self) -> Frames {
        Frames {
            audio: self.clone(),
            frame: 0,
            right: None,
        }
    }
}

#[derive(Resource)]
pub(crate) struct Playback {
    operation: resonance_events::Operation,
    audio: Entity,
    background: Option<Background>,
    ticks: u32,
    tail: Option<u32>,
    final_hold: u32,
}
impl Playback {
    pub fn brightness(&self, alpha: f32) -> f32 {
        self.tail
            .map_or(1., |age| {
                1. - (age as f32 + alpha) / self.final_hold.max(1) as f32
            })
            .clamp(0., 1.)
    }
}

pub(crate) fn install(app: &mut App) {
    app.init_asset::<Audio>().add_systems(
        FixedUpdate,
        advance
            .after(crate::timing::advance_clock)
            .before(crate::field_view::advance_live),
    );
}

pub(crate) fn start(world: &mut World) -> Result<()> {
    if world.contains_resource::<Playback>() {
        return Ok(());
    }
    let art = world
        .resource::<super::Artwork>()
        .credits
        .as_ref()
        .context("credits were not prepared")?;
    begin(
        world,
        art.audio.clone(),
        art.manifest.final_hold_ticks,
        art.background.clone(),
    )
}

fn begin(
    world: &mut World,
    mut audio: Audio,
    final_hold: u32,
    background: Option<StreamReader>,
) -> Result<()> {
    let events = world.resource::<crate::new_game::Session>().events();
    let operation = events
        .world
        .screen_request
        .as_ref()
        .context("missing credits request")?
        .operation
        .clone();
    if let Some(party) = &events.world.party {
        audio.gain = f32::from(party.settings.preferences.volumes.music) / 127.;
        audio.mono = !party.settings.preferences.stereo;
    }
    if !crate::field_audio::leave_field(world)? {
        return Ok(());
    }
    let background = background
        .map(|source| Background::new(world, source))
        .transpose()?;
    let audio = world.resource_mut::<Assets<Audio>>().add(audio);
    let audio = world.spawn(Player(audio)).id();
    operation.advance(0).map_err(anyhow::Error::msg)?;
    world.insert_resource(Playback {
        operation,
        audio,
        background,
        ticks: 0,
        tail: None,
        final_hold,
    });
    Ok(())
}

pub(crate) fn retire(world: &mut World) {
    if let Some(playback) = world.remove_resource::<Playback>() {
        world.despawn(playback.audio);
        if let Some(video) = playback.background {
            world.despawn(video.movie.entity);
            world.despawn(video.trim.entity);
        }
    }
}

pub(crate) fn retire_cancelled(world: &mut World) {
    if world
        .get_resource::<Playback>()
        .is_some_and(|p| !p.operation.is_pending())
    {
        retire(world);
    }
}

fn advance(world: &mut World) {
    let Some(playback) = world.get_resource::<Playback>() else {
        return;
    };
    if !playback.operation.is_pending() {
        retire(world);
        return;
    }
    let Some(sink) = world.get::<Sink>(playback.audio) else {
        return;
    };
    let (position, ended) = (sink.position(), sink.empty());
    if playback.background.is_some() {
        let result = world.resource_scope(|world, mut playback: Mut<Playback>| -> Result<()> {
            let video = playback.background.as_mut().unwrap();
            if let Some(frame) = video
                .stream
                .advance_video(&mut video.frames, 1, Some(position))?
            {
                world
                    .resource_mut::<Assets<Image>>()
                    .get_mut(&video.texture)
                    .context("credits movie texture missing")?
                    .data = Some(frame.rgba);
            }
            Ok(())
        });
        if let Err(error) = result {
            retire(world);
            crate::diagnostics::fatal(world, "Credits background failed", error);
            return;
        }
    }
    let mut playback = world.resource_mut::<Playback>();
    if ended {
        playback.tail = Some(playback.tail.map_or(0, |age| age + 1));
    }
    let ticks = (position.as_secs_f64() * UPDATE_HZ) as u32 + playback.tail.unwrap_or(0);
    playback.ticks = playback.ticks.max(ticks);
    let complete = playback.tail.is_some_and(|age| age >= playback.final_hold);
    if let Err(error) = playback.operation.advance(playback.ticks) {
        crate::diagnostics::fatal(world, "Credits clock failed", anyhow::Error::msg(error));
        return;
    }
    let mut session = world.resource_mut::<crate::new_game::Session>();
    session.advance_play_time();
    session.events_mut().world.played_ticks = session.play_time().total();
    if complete {
        let request = session.events_mut().world.screen_request.take().unwrap();
        if let Err(error) = request.operation.complete(Some(0)) {
            crate::diagnostics::fatal(
                world,
                "Credits completion failed",
                anyhow::Error::msg(error),
            );
        }
        retire(world);
    }
}
