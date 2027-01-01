// SPDX-License-Identifier: BSD-3-Clause

// MSB-first bit reader for MPEG streams.
//
// Ported to Rust from PL_MPEG (https://github.com/phoboslab/pl_mpeg) by
// Dominic Szablewski, originally MIT licensed. Adapted here into an
// appendable, bounded streaming buffer for fragmented elementary streams.

use super::vlc::{Edge, Tree};
use alloc::vec::Vec;

/// A bit reader over an owned byte buffer.
#[derive(Default)]
pub struct Buffer {
    bytes: Vec<u8>,
    /// Current read position, in bits.
    bit_index: usize,
    /// Bytes discarded from the front of the stream.
    stream_offset: u64,
    /// No more input will be appended.
    pub(super) finished: bool,
    /// A bit/VLC read encountered malformed or truncated picture data.
    pub(super) failed: bool,
    /// Resume point for a non-consuming start-code probe. Incremental callers
    /// commonly ask the same question after each input fragment; remembering
    /// the already-searched prefix keeps that operation linear in the stream
    /// size instead of rescanning the whole buffered picture each time.
    picture_probe: usize,
}

impl Buffer {
    pub fn append(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    pub fn buffered_bytes(&self) -> usize {
        self.bytes.len()
    }

    pub fn remaining(&self) -> &[u8] {
        &self.bytes[self.bit_index.div_ceil(8)..]
    }

    pub fn stream_position(&self) -> u64 {
        self.stream_offset + (self.bit_index >> 3) as u64
    }

    /// Read `count` bits (0..=32) MSB-first as an unsigned integer.
    /// Returns 0 and poisons the current picture if insufficient data remains.
    pub fn read(&mut self, count: usize) -> u32 {
        if let Some(value) = self.peek(count) {
            self.bit_index += count;
            value
        } else {
            self.failed = true;
            0
        }
    }

    /// Any 32-bit field touches at most five bytes, even at a bit offset.
    fn peek(&self, count: usize) -> Option<u32> {
        if count > 32 {
            return None;
        }
        let end = self.bit_index + count;
        let bytes = self.bytes.get(self.bit_index / 8..end.div_ceil(8))?;
        let word = bytes.iter().fold(0u64, |v, &b| (v << 8) | u64::from(b));
        let shift = (8 - end % 8) % 8;
        Some(((word >> shift) & ((1 << count) - 1)) as u32)
    }

    /// Align, then scan forward for the next `00 00 01 xx` start code.
    /// Consumes up to and including the 4 marker bytes and returns `xx`,
    /// or -1 if none is found.
    pub fn next_start_code(&mut self) -> i32 {
        let start = self.bit_index.div_ceil(8);
        let bytes = &self.bytes[start..];
        if let Some(at) = bytes.windows(4).position(|w| w[..3] == [0, 0, 1]) {
            self.bit_index = (start + at + 4) * 8;
            i32::from(bytes[at + 3])
        } else {
            self.bit_index = (start + bytes.len().saturating_sub(3)) * 8;
            -1
        }
    }

    /// The only non-consuming probe looks for a complete picture marker.
    /// Reads advance monotonically between discards. Retain the last three
    /// bytes across appends in case a marker spans fragments.
    pub fn has_picture(&mut self) -> bool {
        let start = self.picture_probe.max(self.bit_index.div_ceil(8));
        let bytes = &self.bytes[start..];
        let found = bytes.windows(4).position(|w| w == [0, 0, 1, 0]);
        self.picture_probe = start + found.unwrap_or_else(|| bytes.len().saturating_sub(3));
        found.is_some()
    }

    /// The compile-time tree bounds the number of bits for every code.
    pub fn read_vlc(&mut self, tree: &Tree) -> i32 {
        let mut node = 0;
        while let Some(&byte) = self.bytes.get(self.bit_index / 8) {
            let bit = (byte >> (7 - self.bit_index % 8)) & 1;
            self.bit_index += 1;
            match tree[node][bit as usize] {
                Edge::Branch(next) => node = next,
                Edge::Symbol(value) => return value,
                Edge::Invalid => break,
            }
        }
        self.failed = true;
        0
    }

    /// Peek `bit_count` bits without consuming them; return whether non-zero.
    pub fn peek_non_zero(&self, bit_count: usize) -> bool {
        self.peek(bit_count).is_some_and(|bits| bits != 0)
    }

    /// Drop byte-aligned data already consumed while retaining any partial
    /// byte and the unconsumed tail. Decoder reference pictures carry every
    /// dependency needed after a picture boundary, so compressed bytes do
    /// not need to grow for the lifetime of a stream.
    pub fn discard_read_bytes(&mut self) {
        let consumed = self.bit_index >> 3;
        if consumed == 0 {
            return;
        }
        self.bytes.drain(..consumed);
        self.bit_index &= 7;
        self.stream_offset += consumed as u64;
        self.picture_probe = 0;
    }
}
