// SPDX-License-Identifier: BSD-3-Clause

// MPEG-1 video decoder.
//
// Ported to Rust from PL_MPEG (https://github.com/phoboslab/pl_mpeg) by Dominic
// Szablewski, originally MIT licensed; itself inspired by Zoltan Korandi's Java
// MPEG-1 decoder. Decodes an MPEG-1 video elementary stream into YCrCb frames.

// These narrowly scoped allowances cover literal fixed-point codec arithmetic
// and table-driven control flow inherited from PL_MPEG. Keeping them here,
// rather than crate-wide, leaves the public wrapper and future code under the
// workspace's full Clippy policy.
#![allow(
    clippy::cast_lossless,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::comparison_chain,
    clippy::many_single_char_names,
    clippy::needless_range_loop,
    clippy::similar_names,
    clippy::struct_excessive_bools,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::unreadable_literal
)]

use super::{buffer::Buffer, vlc::*};
use alloc::vec;
use alloc::vec::Vec;
use core::error::Error;
use core::fmt;

const PICTURE_TYPE_INTRA: i32 = 1;
const PICTURE_TYPE_PREDICTIVE: i32 = 2;
const PICTURE_TYPE_B: i32 = 3;

const START_SEQUENCE: i32 = 0xB3;
const SLICES: core::ops::RangeInclusive<i32> = 0x01..=0xAF;
const START_PICTURE: i32 = 0x00;
const START_EXTENSION: i32 = 0xB5;
const START_USER_DATA: i32 = 0xB2;

const MAX_DIMENSION: usize = 4096;
const MAX_PIXELS: usize = 16 * 1024 * 1024;

// TMPGEnc signals up to three extra intra DC bits in sequence user data.
// A CRI prefix can precede the TMPGEnc record in Steam movies.
fn dc_precision(bytes: &[u8]) -> Option<u8> {
    let end = bytes.windows(3).position(|b| b == [0, 0, 1])?;
    let data = &bytes[..end];
    let start = data.windows(8).position(|b| b == b"TMPGEXS\0")?;
    // Each record starts with an eight-byte tag and an ASCII payload size.
    let entry = data[start..]
        .windows(24)
        .find(|b| &b[..8] == b"IDCPREC\0" && &b[8..16] == b"00000008")?;
    core::str::from_utf8(&entry[16..])
        .ok()?
        .parse::<u8>()
        .ok()
        .filter(|&bits| bits <= 3)
}

const PIXEL_ASPECT_RATIO: [f64; 14] = [
    1.0000, 0.6735, 0.7031, 0.7615, 0.8055, 0.8437, 0.8935, 0.9157, 0.9815, 1.0255, 1.0695, 1.0950,
    1.1575, 1.2051,
];

// Picture-rate codes 1..=8, excluding the reserved codes.
const PICTURE_RATE: [(u32, u32); 8] = [
    (24_000, 1_001),
    (24, 1),
    (25, 1),
    (30_000, 1_001),
    (30, 1),
    (50, 1),
    (60_000, 1_001),
    (60, 1),
];

const ZIG_ZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

const INTRA_QUANT_MATRIX: [u8; 64] = [
    8, 16, 19, 22, 26, 27, 29, 34, 16, 16, 22, 24, 27, 29, 34, 37, 19, 22, 26, 27, 29, 34, 34, 38,
    22, 22, 26, 27, 29, 34, 37, 40, 22, 26, 27, 29, 32, 35, 40, 48, 26, 27, 29, 32, 35, 40, 48, 58,
    26, 27, 29, 34, 38, 46, 56, 69, 27, 29, 35, 38, 46, 56, 69, 83,
];

const NON_INTRA_QUANT_MATRIX: [u8; 64] = [16; 64];

const PREMULTIPLIER_MATRIX: [i32; 64] = [
    32, 44, 42, 38, 32, 25, 17, 9, 44, 62, 58, 52, 44, 35, 24, 12, 42, 58, 55, 49, 42, 33, 23, 12,
    38, 52, 49, 44, 38, 30, 20, 10, 32, 44, 42, 38, 32, 25, 17, 9, 25, 35, 33, 30, 25, 20, 14, 7,
    17, 24, 23, 20, 17, 14, 9, 5, 9, 12, 12, 10, 9, 7, 5, 2,
];

/// Exact MPEG-1 picture rate as a rational number of frames per second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameRate {
    pub numerator: u32,
    pub denominator: u32,
}

impl FrameRate {
    /// One frame in the MPEG system clock's 27 MHz ticks.
    #[must_use]
    pub fn period_27mhz(self) -> u32 {
        ((27_000_000u64 * u64::from(self.denominator)) / u64::from(self.numerator)) as u32
    }

    /// Frames per second as a floating-point value.
    #[must_use]
    pub fn as_f64(self) -> f64 {
        f64::from(self.numerator) / f64::from(self.denominator)
    }
}

/// Sequence-level geometry and timing parsed from the elementary stream.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sequence {
    pub width: usize,
    pub height: usize,
    pub frame_rate: FrameRate,
    pub pixel_aspect_ratio: f64,
}

/// Result of asking the decoder to advance by one display-order frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeStatus {
    FrameReady,
    NeedMoreData,
    EndOfStream,
}

/// Fatal stream or API error. A decoder reporting an error remains poisoned
/// until [`Decoder::reset`] is called.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    InputAfterEnd,
    MissingSequenceHeader,
    InvalidSequence(SequenceError),
    InvalidPicture(PictureError),
}

macro_rules! reasons {
    ($(#[$doc:meta] $name:ident { $($error:ident => $text:literal),+ $(,)? })+) => {$(
        #[$doc]
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name { $($error),+ }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(match self { $(Self::$error => $text),+ })
            }
        }
    )+};
}

reasons! {
    /// Reason an MPEG-1 sequence header could not be accepted.
    SequenceError {
        TruncatedHeader => "truncated sequence header",
        InvalidDimensions => "dimensions are zero or exceed decoder limits",
        ReservedPictureRate => "reserved picture-rate code",
        FormatChange => "picture dimensions or frame rate changed",
    }
    /// Reason an MPEG-1 picture could not be decoded.
    PictureError {
        InvalidVariableLengthCode => "truncated or invalid variable-length code",
        UnsupportedCodingType => "unsupported picture coding type",
        ZeroForwardFCode => "zero forward f_code",
        ZeroBackwardFCode => "zero backward f_code",
        MacroblockAddressOverflow => "macroblock address exceeds frame",
        NegativeMacroblockAddress => "negative macroblock address",
        MacroblockOutsideFrame => "macroblock lies outside frame",
        MotionVectorOutsideFrame => "motion vector references outside frame",
        CoefficientRunOverflow => "coefficient run exceeds block",
    }
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InputAfterEnd => f.write_str("input appended after end of stream"),
            Self::MissingSequenceHeader => f.write_str("no MPEG-1 sequence header found"),
            Self::InvalidSequence(reason) => write!(f, "invalid MPEG-1 sequence: {reason}"),
            Self::InvalidPicture(reason) => write!(f, "invalid MPEG-1 picture: {reason}"),
        }
    }
}

impl Error for DecodeError {}

/// A decoded image plane (Y, Cr or Cb). Size is rounded up to whole macroblocks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plane {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

/// A decoded `YCrCb` frame. `width`/`height` are the display size; the planes may
/// be larger (rounded up to the nearest macroblock).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub y: Plane,
    pub cr: Plane,
    pub cb: Plane,
}

impl Frame {
    fn new(width: usize, height: usize) -> Self {
        let plane = |scale| {
            let width = width.div_ceil(16) * scale;
            let height = height.div_ceil(16) * scale;
            Plane {
                width,
                height,
                data: vec![0; width * height],
            }
        };
        Self {
            width,
            height,
            y: plane(16),
            cr: plane(8),
            cb: plane(8),
        }
    }

    /// The four luma blocks are in raster order, followed by Cb and Cr.
    fn write(&mut self, [x, y]: [usize; 2], block: usize, pixels: &[i32; 64], intra: bool) {
        let (plane, x, y) = match block {
            4 => (&mut self.cb, x, y),
            5 => (&mut self.cr, x, y),
            _ => (&mut self.y, 2 * x + block % 2, 2 * y + block / 2),
        };
        let start = 8 * (y * plane.width + x);
        let rows = plane.data[start..].chunks_mut(plane.width);
        for (row, data) in rows.zip(pixels.as_chunks::<8>().0) {
            for (dst, &sample) in row.iter_mut().zip(data) {
                let base = if intra { 0 } else { i32::from(*dst) };
                *dst = (base + sample).clamp(0, 255) as u8;
            }
        }
    }

    fn predict(
        &mut self,
        reference: &Self,
        position: [usize; 2],
        motion: Motion,
        blend: bool,
    ) -> bool {
        let vector = motion
            .vector
            .map(|v| if motion.full_px { v * 2 } else { v });
        let chroma = vector.map(|v| v / 2);
        self.y.predict(&reference.y, position, 16, vector, blend)
            && self.cr.predict(&reference.cr, position, 8, chroma, blend)
            && self.cb.predict(&reference.cb, position, 8, chroma, blend)
    }
}

impl Plane {
    /// Predict one macroblock from a half-pel displacement. Round the spatial
    /// interpolation before averaging the two references of a B picture.
    fn predict(
        &mut self,
        reference: &Self,
        [x, y]: [usize; 2],
        size: usize,
        [h, v]: [i32; 2],
        blend: bool,
    ) -> bool {
        let stride = self.width;
        let dst = (y * stride + x) * size;
        let offset = (v >> 1) as isize * stride as isize + (h >> 1) as isize;
        let Some(src) = dst.checked_add_signed(offset) else {
            return false;
        };
        let dx = (h & 1) as usize;
        let dy = (v & 1) as usize * stride;
        let last = stride * (self.height - size + 1) - size;
        if dst > last || src + dx + dy > last {
            return false;
        }
        let data = &reference.data;
        for row in 0..size {
            let at = dst + row * stride;
            for (col, pixel) in self.data[at..at + size].iter_mut().enumerate() {
                let i = src + row * stride + col;
                let sample = |delta: usize| u16::from(data[i + delta]);
                let value = match (dx, dy) {
                    (0, 0) => sample(0),
                    (0, _) | (_, 0) => (sample(0) + sample(dx + dy) + 1) >> 1,
                    _ => (sample(0) + sample(dx) + sample(dy) + sample(dx + dy) + 2) >> 2,
                };
                *pixel = if blend {
                    ((u16::from(*pixel) + value + 1) >> 1) as u8
                } else {
                    value as u8
                };
            }
        }
        true
    }
}

#[derive(Clone, Copy, Default)]
struct Motion {
    full_px: bool,
    is_set: bool,
    r_size: u32,
    vector: [i32; 2],
}

impl Motion {
    fn update(&mut self, buffer: &mut Buffer) {
        let limit = 16 << self.r_size;
        for axis in &mut self.vector {
            let code = buffer.read_vlc(MOTION);
            if code != 0 {
                let residue = buffer.read(self.r_size as usize) as i32;
                let delta = ((code.abs() - 1) << self.r_size) + residue + 1;
                *axis += delta * code.signum();
            }
            if *axis >= limit {
                *axis -= limit * 2;
            } else if *axis < -limit {
                *axis += limit * 2;
            }
        }
    }
}

struct Matrices([[u8; 64]; 2]);
impl Default for Matrices {
    fn default() -> Self {
        Self([NON_INTRA_QUANT_MATRIX, INTRA_QUANT_MATRIX])
    }
}

// Roles rotate only at reference pictures. B pictures use both references
// and are displayed directly from the current frame.
const CURRENT: usize = 0;
const FORWARD: usize = 1;
const BACKWARD: usize = 2;

/// Incremental MPEG-1 video elementary-stream decoder.
#[derive(Default)]
pub struct Decoder {
    buffer: Buffer,
    frame_rate: Option<FrameRate>,
    pixel_aspect_ratio: f64,
    last_frame_time: f64,
    frames_decoded: u64,
    width: usize,
    height: usize,
    mb_width: usize,
    mb_size: i32,
    start_code: i32,
    picture_type: i32,
    motion: [Motion; 2],
    quantizer_scale: i32,
    macroblock_address: i32,
    dc_precision: u8,
    dc_predictor: [i32; 3],
    frames: [Frame; 3],
    matrices: Matrices,
    has_reference_frame: bool,
    last_frame: Option<usize>,
    fatal_error: Option<DecodeError>,
}

impl Decoder {
    /// Create an empty decoder. Input may be appended in fragments of any
    /// size, including fragments that split a start-code prefix.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Append compressed elementary-stream bytes. Fragment boundaries carry
    /// no meaning and may split start codes, headers, slices, or VLC words.
    ///
    /// # Errors
    ///
    /// Returns [`DecodeError::InputAfterEnd`] after [`Self::finish`], or the
    /// decoder's prior fatal stream error until [`Self::reset`] is called.
    pub fn push(&mut self, bytes: &[u8]) -> Result<(), DecodeError> {
        if self.buffer.finished {
            return Err(DecodeError::InputAfterEnd);
        }
        if let Some(error) = self.fatal_error {
            return Err(error);
        }
        self.buffer.append(bytes);
        Ok(())
    }

    /// Signal that no more compressed bytes will arrive. Calling
    /// [`decode`](Self::decode) afterwards flushes the final reference frame.
    pub fn finish(&mut self) {
        self.buffer.finished = true;
    }

    /// Restore the decoder to its initial state, retaining no input or frames.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Parsed sequence metadata, once a complete sequence header has arrived.
    #[must_use]
    pub fn sequence(&self) -> Option<Sequence> {
        self.frame_rate.map(|frame_rate| Sequence {
            width: self.width,
            height: self.height,
            frame_rate,
            pixel_aspect_ratio: self.pixel_aspect_ratio,
        })
    }

    /// Most recently emitted display-order frame.
    #[must_use]
    pub fn frame(&self) -> Option<&Frame> {
        self.last_frame.map(|index| &self.frames[index])
    }

    /// Number of frames emitted in display order.
    #[must_use]
    pub fn frames_decoded(&self) -> u64 {
        self.frames_decoded
    }

    /// Absolute compressed-stream position at the current decoder boundary.
    #[must_use]
    pub fn stream_position(&self) -> u64 {
        self.buffer.stream_position()
    }

    /// Compressed bytes retained for the current/incoming picture.
    #[must_use]
    pub fn buffered_bytes(&self) -> usize {
        self.buffer.buffered_bytes()
    }

    /// Read sequence metadata without decoding any pictures. Returns None
    /// if more compressed bytes are needed to complete the header.
    pub fn read_header(&mut self) -> Result<Option<Sequence>, DecodeError> {
        if let Some(error) = self.fatal_error {
            return Err(error);
        }
        if self.frame_rate.is_none() {
            while self.start_code != START_SEQUENCE {
                self.start_code = self.buffer.next_start_code();
                if self.start_code == -1 {
                    if self.buffer.finished {
                        return Err(self.invalid(DecodeError::MissingSequenceHeader));
                    }
                    return Ok(None);
                }
            }
            self.decode_sequence_header()?;
        }
        Ok(self.sequence())
    }

    /// Display time (seconds) of the most recently returned frame.
    #[must_use]
    pub fn last_frame_time(&self) -> f64 {
        self.last_frame_time
    }

    fn invalid(&mut self, error: DecodeError) -> DecodeError {
        self.fatal_error = Some(error);
        error
    }

    fn publish(&mut self, index: usize) -> DecodeStatus {
        self.last_frame = Some(index);
        let rate = self
            .frame_rate
            .expect("published frame has a sequence header");
        self.last_frame_time = self.frames_decoded as f64 / rate.as_f64();
        self.frames_decoded += 1;
        DecodeStatus::FrameReady
    }

    /// Decode at most one frame in display order.
    ///
    /// # Errors
    ///
    /// Returns a [`DecodeError`] when a sequence or picture is malformed. The
    /// decoder remains in that error state until [`Self::reset`] is called.
    pub fn decode(&mut self) -> Result<DecodeStatus, DecodeError> {
        self.last_frame = None;
        if self.read_header()?.is_none() {
            return Ok(DecodeStatus::NeedMoreData);
        }
        loop {
            if self.start_code != START_PICTURE {
                if !self.buffer.has_picture() {
                    if !self.buffer.finished {
                        return Ok(DecodeStatus::NeedMoreData);
                    }
                    // Flush the last reference frame at end of stream.
                    return Ok(if core::mem::take(&mut self.has_reference_frame) {
                        self.publish(BACKWARD)
                    } else {
                        DecodeStatus::EndOfStream
                    });
                }
                // All intervening user data is complete, even for split inputs.
                while self.start_code != START_PICTURE {
                    match self.start_code {
                        START_SEQUENCE => self.decode_sequence_header()?,
                        START_USER_DATA => {
                            if let Some(bits) = dc_precision(self.buffer.remaining()) {
                                self.dc_precision = bits;
                            }
                        }
                        _ => {}
                    }
                    self.start_code = self.buffer.next_start_code();
                    if self.start_code == -1 {
                        return Err(self.invalid(DecodeError::InvalidSequence(
                            SequenceError::TruncatedHeader,
                        )));
                    }
                }
            }

            // Need a full picture buffered before decoding it.
            if !self.buffer.has_picture() && !self.buffer.finished {
                return Ok(DecodeStatus::NeedMoreData);
            }

            self.decode_picture();
            if self.buffer.failed {
                self.picture_error(PictureError::InvalidVariableLengthCode);
            }
            if let Some(error) = self.fatal_error {
                return Err(error);
            }
            self.buffer.discard_read_bytes();

            if self.picture_type == PICTURE_TYPE_B {
                return Ok(self.publish(CURRENT));
            }
            if self.has_reference_frame {
                return Ok(self.publish(FORWARD));
            }
            self.has_reference_frame = true;
        }
    }

    fn decode_sequence_header(&mut self) -> Result<(), DecodeError> {
        self.read_sequence()
            .map_err(|reason| self.invalid(DecodeError::InvalidSequence(reason)))
    }

    fn read_sequence(&mut self) -> Result<(), SequenceError> {
        // Both quantization matrices are optional. Their flags are separated
        // by the 64-byte intra matrix when the first flag is set.
        let bytes = self.buffer.remaining();
        let mut size = 8;
        if bytes.get(7).is_some_and(|b| b & 2 != 0) {
            size += 64;
        }
        if bytes.get(size - 1).is_some_and(|b| b & 1 != 0) {
            size += 64;
        }
        if bytes.len() < size {
            return if self.frame_rate.is_some() || self.buffer.finished {
                Err(SequenceError::TruncatedHeader)
            } else {
                Ok(())
            };
        }

        let previous = self.sequence();
        self.start_code = -1;
        self.dc_precision = 0;
        self.width = self.buffer.read(12) as usize;
        self.height = self.buffer.read(12) as usize;
        if self.width == 0
            || self.height == 0
            || self.width > MAX_DIMENSION
            || self.height > MAX_DIMENSION
            || self.width.saturating_mul(self.height) > MAX_PIXELS
        {
            return Err(SequenceError::InvalidDimensions);
        }
        let aspect = self.buffer.read(4) as usize;
        self.pixel_aspect_ratio =
            PIXEL_ASPECT_RATIO[aspect.saturating_sub(1).min(PIXEL_ASPECT_RATIO.len() - 1)];
        let code = self.buffer.read(4) as usize;
        let &(numerator, denominator) = code
            .checked_sub(1)
            .and_then(|i| PICTURE_RATE.get(i))
            .ok_or(SequenceError::ReservedPictureRate)?;
        let frame_rate = FrameRate {
            numerator,
            denominator,
        };
        self.frame_rate = Some(frame_rate);

        // Skip bit_rate, marker, buffer_size and constrained bit.
        self.buffer.read(18 + 1 + 10 + 1);

        self.matrices = Matrices::default();
        for matrix in self.matrices.0.iter_mut().rev() {
            if self.buffer.read(1) != 0 {
                for i in ZIG_ZAG {
                    matrix[i] = self.buffer.read(8) as u8;
                }
            }
        }

        // Steam can change the quantization matrices at every GOP. Retain
        // the preceding reference pictures across these repeated headers.
        if let Some(previous) = previous {
            if previous.width != self.width
                || previous.height != self.height
                || previous.frame_rate != frame_rate
            {
                return Err(SequenceError::FormatChange);
            }
            return Ok(());
        }
        if self.buffer.failed {
            return Err(SequenceError::TruncatedHeader);
        }
        self.mb_width = self.width.div_ceil(16);
        self.mb_size = (self.mb_width * self.height.div_ceil(16)) as i32;
        self.frames = core::array::from_fn(|_| Frame::new(self.width, self.height));
        Ok(())
    }

    fn picture_error(&mut self, reason: PictureError) {
        self.invalid(DecodeError::InvalidPicture(reason));
    }

    fn decode_picture(&mut self) {
        self.buffer.read(10); // temporal_reference
        self.picture_type = self.buffer.read(3) as i32;
        self.buffer.read(16); // vbv_delay

        // I, P and B pictures have zero, one and two motion headers.
        if !(PICTURE_TYPE_INTRA..=PICTURE_TYPE_B).contains(&self.picture_type) {
            return self.picture_error(PictureError::UnsupportedCodingType);
        }
        let count = (self.picture_type - 1) as usize;
        let errors = [
            PictureError::ZeroForwardFCode,
            PictureError::ZeroBackwardFCode,
        ];
        for (motion, error) in self.motion[..count].iter_mut().zip(errors) {
            motion.full_px = self.buffer.read(1) != 0;
            let Some(size) = self.buffer.read(3).checked_sub(1) else {
                return self.picture_error(error);
            };
            motion.r_size = size;
        }
        if self.picture_type != PICTURE_TYPE_B {
            self.frames.swap(FORWARD, BACKWARD);
        }

        // Extension and user-data records are allowed before the first slice.
        self.start_code = self.buffer.next_start_code();
        while matches!(self.start_code, START_EXTENSION | START_USER_DATA) {
            self.start_code = self.buffer.next_start_code();
        }
        while SLICES.contains(&self.start_code) {
            self.decode_slice();
            if self.fatal_error.is_some() || self.buffer.failed {
                return;
            }
            if self.macroblock_address >= self.mb_size - 1 {
                break;
            }
            self.start_code = self.buffer.next_start_code();
        }

        if self.picture_type != PICTURE_TYPE_B {
            self.frames.swap(CURRENT, BACKWARD);
        }
    }

    fn reset_vectors(&mut self) {
        for motion in &mut self.motion {
            motion.vector = [0; 2];
        }
    }

    fn decode_slice(&mut self) {
        self.macroblock_address = (self.start_code - 1) * self.mb_width as i32 - 1;
        self.reset_vectors();
        self.dc_predictor = [128 << self.dc_precision; 3];
        self.quantizer_scale = self.buffer.read(5) as i32;

        // Skip extra slice information.
        while self.buffer.read(1) != 0 {
            self.buffer.read(8);
        }

        self.decode_macroblock(true);
        while self.fatal_error.is_none()
            && !self.buffer.failed
            && self.macroblock_address < self.mb_size - 1
            && self.buffer.peek_non_zero(23)
        {
            self.decode_macroblock(false);
        }
    }

    fn decode_macroblock(&mut self, first: bool) {
        // Stuffing precedes any escape codes, each extending the run by 33.
        let mut escaped = 0;
        let mut increment = loop {
            match self.buffer.read_vlc(MACROBLOCK_ADDRESS_INCREMENT) {
                34 if escaped == 0 => continue,
                35 => escaped += 33,
                code => break escaped + code,
            }
        };

        if !first {
            if self.macroblock_address + increment >= self.mb_size {
                return self.picture_error(PictureError::MacroblockAddressOverflow);
            }
            if increment > 1 {
                self.dc_predictor = [128 << self.dc_precision; 3];
                if self.picture_type == PICTURE_TYPE_PREDICTIVE {
                    self.motion[0].vector = [0; 2];
                }
                for _ in 1..increment {
                    self.macroblock_address += 1;
                    self.predict_macroblock();
                }
            }
            increment = 1;
        }
        self.macroblock_address += increment;
        if self.macroblock_address < 0 {
            return self.picture_error(PictureError::NegativeMacroblockAddress);
        }
        if self.macroblock_address >= self.mb_size {
            return self.picture_error(PictureError::MacroblockOutsideFrame);
        }

        let table = match self.picture_type {
            PICTURE_TYPE_INTRA => MACROBLOCK_TYPE_INTRA,
            PICTURE_TYPE_PREDICTIVE => MACROBLOCK_TYPE_PREDICTIVE,
            _ => MACROBLOCK_TYPE_B,
        };
        let flags = self.buffer.read_vlc(table);
        let intra = flags & 1 != 0;
        self.motion[0].is_set = flags & 8 != 0;
        self.motion[1].is_set = flags & 4 != 0;
        if flags & 16 != 0 {
            self.quantizer_scale = self.buffer.read(5) as i32;
        }
        if intra {
            self.reset_vectors();
        } else {
            self.dc_predictor = [128 << self.dc_precision; 3];
            if self.picture_type == PICTURE_TYPE_PREDICTIVE && !self.motion[0].is_set {
                self.motion[0].vector = [0; 2];
            }
            for motion in &mut self.motion {
                if motion.is_set {
                    motion.update(&mut self.buffer);
                }
            }
            self.predict_macroblock();
        }
        let pattern = if flags & 2 != 0 {
            self.buffer.read_vlc(CODE_BLOCK_PATTERN)
        } else if intra {
            0x3f
        } else {
            0
        };
        for block in 0..6 {
            if pattern & (0x20 >> block) != 0 {
                self.decode_block(block, intra);
            }
        }
    }

    fn position(&self) -> [usize; 2] {
        let address = self.macroblock_address as usize;
        [address % self.mb_width, address / self.mb_width]
    }

    fn predict_macroblock(&mut self) {
        let position = self.position();
        let [forward, backward] = self.motion;
        let [dst, previous, next] = &mut self.frames;
        let b = self.picture_type == PICTURE_TYPE_B;
        let predict_forward = !b || forward.is_set;
        let predict_backward = b && (!forward.is_set || backward.is_set);
        if (predict_forward && !dst.predict(previous, position, forward, false))
            || (predict_backward && !dst.predict(next, position, backward, predict_forward))
        {
            self.picture_error(PictureError::MotionVectorOutsideFrame);
        }
    }

    fn decode_block(&mut self, block: usize, intra: bool) {
        let mut data = [0; 64];
        let mut n = 0usize;

        if intra {
            // DC coefficient prediction.
            let plane_index = block.saturating_sub(3);
            let tables = [
                DCT_SIZE_LUMINANCE,
                DCT_SIZE_CHROMINANCE,
                DCT_SIZE_CHROMINANCE,
            ];
            let size = self.buffer.read_vlc(tables[plane_index]);
            let predictor = &mut self.dc_predictor[plane_index];
            if size > 0 {
                let bits = self.buffer.read(size as usize) as i32;
                *predictor += if bits < (1 << (size - 1)) {
                    bits + 1 - (1 << size)
                } else {
                    bits
                };
            }
            data[0] = *predictor << (8 - self.dc_precision);
            n = 1;
        }
        let quant_matrix = &self.matrices.0[usize::from(intra)];

        // AC coefficients (+DC for non-intra).
        loop {
            let coeff = self.buffer.read_vlc(DCT_COEFF);

            if coeff == 0x0001 && n > 0 && self.buffer.read(1) == 0 {
                break; // end_of_block
            }

            let (run, level) = if coeff == 0xffff {
                // Escape: the two sentinel levels select an extra byte.
                let run = self.buffer.read(6) as i32;
                let level = match self.buffer.read(8) {
                    0 => self.buffer.read(8) as i32,
                    128 => self.buffer.read(8) as i32 - 256,
                    n => i32::from(n as i8),
                };
                (run, level)
            } else {
                let sign = if self.buffer.read(1) == 0 { 1 } else { -1 };
                (coeff >> 8, sign * (coeff & 0xff))
            };
            n += run as usize;
            if n >= 64 {
                return self.picture_error(PictureError::CoefficientRunOverflow);
            }

            let de_zig_zagged = ZIG_ZAG[n];
            n += 1;

            // Dequantize the magnitude so signed coefficients round symmetrically.
            let magnitude = 2 * level.abs() + i32::from(!intra);
            let scaled = magnitude * self.quantizer_scale * quant_matrix[de_zig_zagged] as i32 / 16;
            let level = (((scaled - 1) | 1) * level.signum()).clamp(-2048, 2047);

            data[de_zig_zagged] = level * PREMULTIPLIER_MATRIX[de_zig_zagged];
        }

        if n == 1 {
            data = [(data[0] + 128) >> 8; 64];
        } else {
            idct(&mut data);
        }
        let position = self.position();
        self.frames[CURRENT].write(position, block, &data, intra);
    }
}

/// Separable fixed-point IDCT. Only the row pass rounds to pixel units.
fn idct(block: &mut [i32; 64]) {
    fn transform([a, b, c, d, e, f, g, h]: [i32; 8]) -> [i32; 8] {
        let b3 = c + g;
        let b4 = f - d;
        let tmp1 = b + h;
        let tmp2 = d + f;
        let b6 = b - h;
        let b7 = tmp1 + tmp2;
        let x4 = ((b6 * 473 - b4 * 196 + 128) >> 8) - b7;
        let x0 = x4 - (((tmp1 - tmp2) * 362 + 128) >> 8);
        let x1 = a - e;
        let x2 = (((c - g) * 362 + 128) >> 8) - b3;
        let x3 = a + e;
        let y3 = x1 + x2;
        let y4 = x3 + b3;
        let y5 = x1 - x2;
        let y6 = x3 - b3;
        let y7 = -x0 - ((b4 * 473 + b6 * 196 + 128) >> 8);
        [
            b7 + y4,
            x4 + y3,
            y5 - x0,
            y6 - y7,
            y6 + y7,
            x0 + y5,
            y3 - x4,
            y4 - b7,
        ]
    }
    for col in 0..8 {
        let values = transform(core::array::from_fn(|row| block[row * 8 + col]));
        for (row, value) in values.into_iter().enumerate() {
            block[row * 8 + col] = value;
        }
    }
    for row in block.as_chunks_mut::<8>().0 {
        *row = transform(*row).map(|value| (value + 128) >> 8);
    }
}
