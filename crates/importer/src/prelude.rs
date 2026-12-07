//! Vocabulary shared by the native table decoders and library writers.
//! Import individual content types in their own converters.
#[cfg(test)]
pub(crate) use crate::battle_fixtures::native_row;
pub(crate) use crate::{
    Language, authoring,
    authoring::read_json,
    dol,
    le::{self, float, half, signed, word},
    native::{native, terminated},
    output::{self, Stage},
    package::Package,
    pe,
    pe::{Image as PeImage, instruction},
    source::{Source, extension},
    text::{Menu, captions},
};
pub(crate) use anyhow::{Context, Result, bail, ensure};
pub(crate) use resonance_content::requirements;
pub(crate) use resonance_content::resources::{NativeBindings, Resource};
#[cfg(test)]
pub(crate) use resonance_content::{observe, scenarios};
pub(crate) use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

/// Read every component of a fixed native vector or table directory in
/// order. Unlike collecting a Vec, the expected width is part of the type.
pub(crate) fn read_array<T: Copy + Default, const N: usize>(
    mut read: impl FnMut(usize) -> Result<T>,
) -> Result<[T; N]> {
    let mut values = [T::default(); N];
    for (i, value) in values.iter_mut().enumerate() {
        *value = read(i)?;
    }
    Ok(values)
}

/// Convert a native sequence in-order, stopping at the first unreadable record.
pub(crate) fn read_table<I: IntoIterator, T, C: FromIterator<T>>(
    rows: I,
    read: impl FnMut(I::Item) -> Result<T>,
) -> Result<C> {
    rows.into_iter().map(read).collect()
}

/// Project validated rows into a dense buffer, preserving source order.
pub(crate) fn map_rows<I: IntoIterator, T>(rows: I, read: impl FnMut(I::Item) -> T) -> Vec<T> {
    rows.into_iter().map(read).collect()
}

pub(crate) fn read_rows<I: IntoIterator, T>(
    rows: I,
    read: impl FnMut(I::Item) -> Result<T>,
) -> Result<Vec<T>> {
    read_table(rows, read)
}

/// The source may contain duplicate IDs even when the target document cannot.
/// Keep the first owner and diagnose the second at its declaration.
macro_rules! declare {
    ($map:expr, $id:expr => $owner:expr, $($message:tt)+) => {{
        let (id, owner) = ($id, $owner);
        match $map.entry(id) {
            std::collections::btree_map::Entry::Vacant(slot) => { slot.insert(owner); }
            _ => anyhow::bail!($($message)+),
        }
    }};
}
pub(crate) use declare;

/// Native offsets and resource keys are untrusted. A required lookup always
/// names the missing data and constructs a diagnostic only on the error path.
macro_rules! lookup {
    (mut $source:ident $(.$field:ident)* [$index:expr] => $($message:tt)+) => {
        $source$(.$field)*.get_mut($index).ok_or_else(|| anyhow::anyhow!($($message)+))
    };
    ($source:ident $(.$field:ident)* [$index:expr] => $($message:tt)+) => {
        $source$(.$field)*.get($index).ok_or_else(|| anyhow::anyhow!($($message)+))
    };
}
pub(crate) use lookup;
