// SPDX-License-Identifier: BSD-3-Clause
//! MPEG-1 variable-length codes, derived from PL_MPEG's binary trees.
//! Each row lists the first bit pattern and the symbols in consecutive
//! code order. Leading zeroes count. Gaps are invalid stream prefixes.

#[derive(Clone, Copy)]
pub(super) enum Edge {
    Invalid,
    Branch(usize),
    Symbol(i32),
}
pub(super) type Tree = [[Edge; 2]];

/// Build one decision per bit at compile time. Reject overlapping codes here
/// so malformed input can only reach a known symbol or an invalid edge.
const fn tree<const N: usize>(rows: &[(&str, &[i32])]) -> [[Edge; 2]; N] {
    let mut nodes = [[Edge::Invalid; 2]; N];
    let mut used = 1;
    let mut row = 0;
    while row < rows.len() {
        let (bits, symbols) = rows[row];
        let width = bits.len();
        let mut first = 0usize;
        let mut digit = 0;
        while digit < width {
            let bit = bits.as_bytes()[digit];
            assert!(bit == b'0' || bit == b'1');
            first = 2 * first + (bit - b'0') as usize;
            digit += 1;
        }
        let mut i = 0;
        while i < symbols.len() {
            let code = first + i;
            assert!(width > 0 && code < (1 << width));
            let mut node = 0;
            let mut shift = width - 1;
            while shift > 0 {
                let edge = &mut nodes[node][(code >> shift) & 1];
                node = match *edge {
                    Edge::Branch(next) => next,
                    Edge::Invalid => {
                        *edge = Edge::Branch(used);
                        used += 1;
                        used - 1
                    }
                    Edge::Symbol(_) => panic!("VLC extends a shorter code"),
                };
                shift -= 1;
            }
            let leaf = &mut nodes[node][code & 1];
            assert!(matches!(leaf, Edge::Invalid));
            *leaf = Edge::Symbol(symbols[i]);
            i += 1;
        }
        row += 1;
    }
    assert!(used == N);
    nodes
}

// Keep leading zeroes as part of the prefix instead of repeating a length.
// The node count bounds static storage and is verified by the tree builder.
macro_rules! codebooks {
    ($( $(#[$meta:meta])* $name:ident [$nodes:literal] { $($bits:literal => $values:expr),+ $(,)? })+) => {$(
        $(#[$meta])*
        pub(super) const $name: &Tree = &tree::<$nodes>(&[$(($bits, &$values)),+]);
    )+};
}

codebooks! {
    MACROBLOCK_ADDRESS_INCREMENT [40] {
        "1" => [1],
        "010" => [3, 2],
        "0010" => [5, 4],
        "00010" => [7, 6],
        "0000110" => [9, 8],
        "00000110" => [15, 14, 13, 12, 11, 10],
        "0000010010" => [21, 20, 19, 18, 17, 16],
        "00000001000" => [35],
        "00000001111" => [34],
        "00000011000" => [33, 32, 31, 30, 29, 28, 27, 26, 25, 24, 23, 22],
    }
    MACROBLOCK_TYPE_INTRA [2] {
        "1" => [0x01],
        "01" => [0x11],
    }
    MACROBLOCK_TYPE_PREDICTIVE [7] {
        "1" => [0x0a],
        "01" => [0x02],
        "001" => [0x08],
        "00001" => [0x12, 0x1a, 0x01],
        "000001" => [0x11],
    }
    MACROBLOCK_TYPE_B [11] {
        "10" => [0x0c, 0x0e],
        "010" => [0x04, 0x06],
        "0010" => [0x08, 0x0a],
        "00010" => [0x1e, 0x01],
        "000001" => [0x11, 0x16, 0x1a],
    }
    CODE_BLOCK_PATTERN [63] {
        "111" => [60],
        "1010" => [32, 16, 8, 4],
        "01000" => [62, 2, 61, 1, 56, 52, 44, 28, 40, 20, 48, 12],
        "001100" => [63, 3, 36, 24],
        "0010000" => [34, 18, 10, 6, 33, 17, 9, 5],
        "00000100" => [
            58, 54, 46, 30, 57, 53, 45, 29, 38, 26, 37, 25, 43, 23,
            51, 15, 42, 22, 50, 14, 41, 21, 49, 13, 35, 19, 11, 7,
        ],
        "000000010" => [39, 27, 59, 55, 47, 31],
    }
    MOTION [34] {
        "1" => [0],
        "010" => [1, -1],
        "0010" => [2, -2],
        "00010" => [3, -3],
        "0000110" => [4, -4],
        "00000110" => [7, -7, 6, -6, 5, -5],
        "0000010010" => [10, -10, 9, -9, 8, -8],
        "00000011000" => [16, -16, 15, -15, 14, -14, 13, -13, 12, -12, 11, -11],
    }
    DCT_SIZE_LUMINANCE [11] {
        "00" => [1, 2],
        "100" => [0, 3, 4],
        "1110" => [5],
        "11110" => [6],
        "111110" => [7],
        "1111110" => [8],
        "11111110" => [9],
        "111111110" => [10, 11],
    }
    DCT_SIZE_CHROMINANCE [11] {
        "00" => [0, 1, 2],
        "110" => [3],
        "1110" => [4],
        "11110" => [5],
        "111110" => [6],
        "1111110" => [7],
        "11111110" => [8],
        "111111110" => [9],
        "1111111110" => [10, 11],
    }
    // High byte is the run, low byte the level. The sign follows in the stream.
    // An escape (0xffff) supplies its own run and level.
    DCT_COEFF [112] {
        "1" => [0x0001],
        "011" => [0x0101],
        "0100" => [0x0002, 0x0201],
        "00101" => [0x0003, 0x0401, 0x0301],
        "000001" => [0xffff],
        "000100" => [0x0701, 0x0601, 0x0102, 0x0501],
        "0000100" => [0x0202, 0x0901, 0x0004, 0x0801],
        "00100000" => [0x0d01, 0x0006, 0x0c01, 0x0b01, 0x0302, 0x0103, 0x0005, 0x0a01],
        "0000001000" => [0x1001, 0x0502, 0x0007, 0x0203, 0x0104, 0x0f01, 0x0e01, 0x0402],
        "000000010000" => [
            0x000b, 0x0802, 0x0403, 0x000a, 0x0204, 0x0702, 0x1501, 0x1401,
            0x0009, 0x1301, 0x1201, 0x0105, 0x0303, 0x0008, 0x0602, 0x1101,
        ],
        "0000000010000" => [
            0x0a02, 0x0902, 0x0503, 0x0304, 0x0205, 0x0107, 0x0106, 0x000f,
            0x000e, 0x000d, 0x000c, 0x1a01, 0x1901, 0x1801, 0x1701, 0x1601,
        ],
        "00000000010000" => [
            0x001f, 0x001e, 0x001d, 0x001c, 0x001b, 0x001a, 0x0019, 0x0018,
            0x0017, 0x0016, 0x0015, 0x0014, 0x0013, 0x0012, 0x0011, 0x0010,
        ],
        "000000000010000" => [
            0x0028, 0x0027, 0x0026, 0x0025, 0x0024, 0x0023, 0x0022, 0x0021,
            0x0020, 0x010e, 0x010d, 0x010c, 0x010b, 0x010a, 0x0109, 0x0108,
        ],
        "0000000000010000" => [
            0x0112, 0x0111, 0x0110, 0x010f, 0x0603, 0x1002, 0x0f02, 0x0e02,
            0x0d02, 0x0c02, 0x0b02, 0x1f01, 0x1e01, 0x1d01, 0x1c01, 0x1b01,
        ],
    }
}
