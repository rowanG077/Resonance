//! Little-endian fixture records use the operand's type to determine its width.
//! Write to a fresh fixed-size row or patch selected fields in an existing bank.
macro_rules! native_row {
    (mut $row:expr; $($offset:expr => $value:expr),+ $(,)?) => {{
        let row: &mut [u8] = &mut $row[..];
        $(
            let bytes = ($value).to_le_bytes();
            row[$offset..][..bytes.len()].copy_from_slice(&bytes);
        )+
    }};
    ($size:expr; $($fields:tt)+) => {{
        let mut row = [0u8; $size];
        $crate::battle_fixtures::native_row!(mut row; $($fields)+);
        row
    }};
}
pub(crate) use native_row;

/// A packed atlas preserves the source rectangle and palette separately.
pub(crate) fn remaps<const N: usize>(
    palette: u16,
    cells: [([f32; 4], [f32; 4]); N],
) -> crate::effect_atlas::Table {
    use crate::effect_atlas::{Remap, Table};
    let rows = cells.map(|(source, packed)| Remap {
        palette,
        source,
        packed,
    });
    Table { rows: rows.into() }
}
