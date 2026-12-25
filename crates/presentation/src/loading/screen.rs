//! The loading screen must work before any game artwork or fonts arrive.
use crate::{debug_font::glyph, native::Panel};
use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    window::PrimaryWindow,
};

const LABEL: &str = "LOADING ASSETS";
const WIDTH: usize = LABEL.len() * 8 - 3;
const HEIGHT: usize = 50;
const DOTS: usize = 12;

#[derive(Component)]
struct Frames([Handle<Image>; DOTS]);

pub(crate) fn install(app: &mut App) {
    app.add_systems(Startup, setup)
        .add_systems(PostUpdate, update);
}

fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    // Bake the whole cycle once so even a long load needs no further uploads.
    let frames = Frames(std::array::from_fn(|step| images.add(frame(step))));
    let panel = Panel {
        image: frames.0[0].id(),
        rect: [0.; 4],
    };
    commands.spawn((frames, panel));
}

fn update(
    transitions: super::Transitions,
    time: Res<Time<Real>>,
    window: Single<&Window, With<PrimaryWindow>>,
    indicator: Single<(&Frames, &mut Panel)>,
) {
    let (frames, mut panel) = indicator.into_inner();
    if !transitions.loading_assets() {
        if panel.rect != [0.; 4] {
            panel.rect = [0.; 4];
        }
        return;
    }
    let window = window.resolution.physical_size().as_vec2();
    // Align the bitmap lettering to whole pixels, including on high-DPI displays.
    let size = Vec2::new(WIDTH as f32, HEIGHT as f32);
    let scale = (window.y / 540.)
        .round()
        .max(1.)
        .min((window / size).min_element());
    let size = size * scale;
    let origin = ((window - size) * 0.5).round();
    panel.rect = [origin.x, origin.y, size.x, size.y];
    let step = time.elapsed().as_millis() / 75;
    panel.image = frames.0[step as usize % DOTS].id();
}

fn frame(step: usize) -> Image {
    let mut pixels = vec![[0_u8; 4]; WIDTH * HEIGHT];
    let gold = [242, 222, 174, 255];
    for (index, c) in LABEL.chars().enumerate() {
        for (column, bits) in glyph(c).into_iter().enumerate() {
            for row in 0..7 {
                if bits & (1 << row) != 0 {
                    pixels[(HEIGHT - 7 + row) * WIDTH + index * 8 + column] = gold;
                }
            }
        }
    }
    for i in 0..DOTS {
        let angle = std::f32::consts::TAU * i as f32 / DOTS as f32;
        let center =
            Vec2::new((WIDTH / 2) as f32, 15.) + Vec2::new(angle.sin(), -angle.cos()) * 13.;
        let age = (step + DOTS - i) % DOTS;
        let brightness = 1. - age as f32 / DOTS as f32;
        let color = if age == 0 { gold } else { [125, 213, 207, 255] };
        let [cx, cy] = center.to_array().map(|v| v.round() as usize);
        for y in cy - 2..=cy + 2 {
            for x in cx - 2..=cx + 2 {
                let distance = center.distance(Vec2::new(x as f32, y as f32));
                let coverage = (1.5 + brightness - distance).clamp(0., 1.);
                let alpha = (255. * brightness * brightness * coverage) as u8;
                pixels[y * WIDTH + x] = [color[0], color[1], color[2], alpha];
            }
        }
    }
    Image::new(
        Extent3d {
            width: WIDTH as u32,
            height: HEIGHT as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels.into_flattened(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}
