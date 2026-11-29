//! Small dependency-free lettering for development overlays.
use bevy::{
    asset::RenderAssetUsages,
    image::Image,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

/// CPU canvas for panels that must work before any game assets are loaded.
pub(crate) struct Bitmap<const W: usize, const H: usize>(Vec<[u8; 4]>);

impl<const W: usize, const H: usize> Bitmap<W, H> {
    pub fn new(background: [u8; 4]) -> Self {
        Self(vec![background; W * H])
    }

    pub fn put(&mut self, x: usize, y: usize, color: [u8; 4]) {
        if x < W && y < H {
            self.0[y * W + x] = color;
        }
    }

    pub fn text(
        &mut self,
        [x, y]: [usize; 2],
        text: &str,
        color: [u8; 4],
        scale: usize,
        pitch: usize,
    ) {
        for (index, c) in text.chars().enumerate() {
            for (column, bits) in glyph(c).into_iter().enumerate() {
                let left = x + index * pitch + column * scale;
                for row in 0..7 {
                    if bits & (1 << row) == 0 {
                        continue;
                    }
                    for dy in 0..scale {
                        for dx in 0..scale {
                            self.put(left + dx, y + row * scale + dy, color);
                        }
                    }
                }
            }
        }
    }

    pub fn image(self, usage: RenderAssetUsages) -> Image {
        let size = Extent3d {
            width: W as u32,
            height: H as u32,
            depth_or_array_layers: 1,
        };
        Image::new(
            size,
            TextureDimension::D2,
            self.0.into_flattened(),
            TextureFormat::Rgba8UnormSrgb,
            usage,
        )
    }
}

fn glyph(c: char) -> [u8; 5] {
    match c {
        'A' => [126, 17, 17, 17, 126],
        'B' => [127, 73, 73, 73, 54],
        'C' => [62, 65, 65, 65, 34],
        'D' => [127, 65, 65, 34, 28],
        'E' => [127, 73, 73, 73, 65],
        'F' => [127, 9, 9, 9, 1],
        'G' => [62, 65, 73, 73, 122],
        'H' => [127, 8, 8, 8, 127],
        'I' => [0, 65, 127, 65, 0],
        'J' => [32, 64, 65, 63, 1],
        'K' => [127, 8, 20, 34, 65],
        'L' => [127, 64, 64, 64, 64],
        'M' => [127, 2, 12, 2, 127],
        'N' => [127, 4, 8, 16, 127],
        'O' => [62, 65, 65, 65, 62],
        'P' => [127, 9, 9, 9, 6],
        'Q' => [62, 65, 81, 33, 94],
        'R' => [127, 9, 25, 41, 70],
        'S' => [38, 73, 73, 73, 50],
        'T' => [1, 1, 127, 1, 1],
        'U' => [63, 64, 64, 64, 63],
        'V' => [31, 32, 64, 32, 31],
        'W' => [63, 64, 56, 64, 63],
        'X' => [99, 20, 8, 20, 99],
        'Y' => [7, 8, 112, 8, 7],
        'Z' => [97, 81, 73, 69, 67],
        '0' => [62, 81, 73, 69, 62],
        '1' => [0, 66, 127, 64, 0],
        '2' => [66, 97, 81, 73, 70],
        '3' => [33, 65, 69, 75, 49],
        '4' => [24, 20, 18, 127, 16],
        '5' => [39, 69, 69, 69, 57],
        '6' => [60, 74, 73, 73, 48],
        '7' => [1, 113, 9, 5, 3],
        '8' => [54, 73, 73, 73, 54],
        '9' => [6, 73, 73, 41, 30],
        '.' => [0, 96, 96, 0, 0],
        '/' => [64, 48, 8, 6, 1],
        '%' => [99, 19, 8, 100, 99],
        '-' => [8; 5],
        '>' => [0, 65, 34, 20, 8],
        _ => [0; 5],
    }
}
