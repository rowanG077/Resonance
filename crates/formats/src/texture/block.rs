//! Bit-exact RGB565 expansion and palette interpolation for Steam and GameCube.

fn expand5(value: u16) -> u8 {
    let bits = (value & 31) as u8;
    (bits << 3) | (bits >> 2)
}

pub fn rgb565(value: u16) -> [u8; 4] {
    let green = ((value >> 5) & 63) as u8;
    [
        expand5(value >> 11),
        (green << 2) | (green >> 4),
        expand5(value),
        255,
    ]
}

pub fn rgb5a3(value: u16) -> [u8; 4] {
    if value & 0x8000 != 0 {
        [
            expand5(value >> 10),
            expand5(value >> 5),
            expand5(value),
            255,
        ]
    } else {
        let alpha = (value >> 12) as u8;
        let four = |v: u16| (v & 15) as u8 * 17;
        [
            four(value >> 8),
            four(value >> 4),
            four(value),
            (alpha << 5) | (alpha << 2) | (alpha >> 1),
        ]
    }
}

/// CMPR retains the midpoint RGB at zero alpha and interpolates with 5:3
/// weights. Steam DXT1 uses transparent black. DXT3 and DXT5 always use
/// four colors, even for equal endpoints.
enum Palette {
    Cmpr,
    Bc1,
    Opaque,
}

impl Palette {
    fn colors(self, first: u16, second: u16) -> [[u8; 4]; 4] {
        let a = rgb565(first);
        let b = rgb565(second);
        let blend = |x: u16, y: u16, round: u16| {
            std::array::from_fn(|i| {
                ((x * u16::from(a[i]) + y * u16::from(b[i]) + round) / (x + y)) as u8
            })
        };
        let (low, high) = match (self, first <= second) {
            (Self::Cmpr, true) => {
                let mid = blend(1, 1, 0);
                (mid, [mid[0], mid[1], mid[2], 0])
            }
            (Self::Bc1, true) => (blend(1, 1, 0), [0; 4]),
            (Self::Cmpr, false) => (blend(5, 3, 0), blend(3, 5, 0)),
            _ => (blend(2, 1, 1), blend(1, 2, 1)),
        };
        [a, b, low, high]
    }
}

pub fn cmpr(first: u16, second: u16) -> [[u8; 4]; 4] {
    Palette::Cmpr.colors(first, second)
}

pub(super) fn bc1(bytes: &[u8], output: &mut [u8], _: usize) {
    let colors = bytes.last_chunk::<8>().unwrap();
    let first = u16::from_le_bytes(colors[..2].try_into().unwrap());
    let second = u16::from_le_bytes(colors[2..4].try_into().unwrap());
    let mode = if bytes.len() == 8 {
        Palette::Bc1
    } else {
        Palette::Opaque
    };
    let palette = mode.colors(first, second);
    let indices = u32::from_le_bytes(colors[4..].try_into().unwrap());
    for (i, pixel) in output.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        *pixel = palette[((indices >> (2 * i)) & 3) as usize];
    }
}

pub(super) fn bc2(bytes: &[u8], output: &mut [u8], pitch: usize) {
    bc1(bytes, output, pitch);
    let alpha = u64::from_le_bytes(bytes[..8].try_into().unwrap());
    for (i, pixel) in output.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        pixel[3] = ((alpha >> (4 * i)) & 15) as u8 * 17;
    }
}

pub(super) fn bc3(bytes: &[u8], output: &mut [u8], pitch: usize) {
    bc1(bytes, output, pitch);
    let a = u16::from(bytes[0]);
    let b = u16::from(bytes[1]);
    let mut alpha = [bytes[0], bytes[1], 0, 0, 0, 0, 0, 255];
    let denominator = if a > b { 7 } else { 5 };
    for i in 1..denominator {
        alpha[i as usize + 1] =
            (((denominator - i) * a + i * b + denominator / 2) / denominator) as u8;
    }
    let indices = u64::from_le_bytes(bytes[..8].try_into().unwrap()) >> 16;
    for (i, pixel) in output.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        pixel[3] = alpha[((indices >> (3 * i)) & 7) as usize];
    }
}
