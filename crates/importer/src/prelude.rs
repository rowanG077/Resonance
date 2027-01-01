//! Vocabulary shared by the native table decoders and library writers.
//! Import individual content types in their own converters.
#[cfg(test)]
pub(crate) use crate::battle_fixtures::native_row;
pub(crate) use crate::{
    Language, authoring, dol,
    le::{self, float, half, signed, word},
    native::{columns, native, terminated},
    output::{self, ReadAssets, Stage},
    package::Package,
    pe,
    pe::{Image as PeImage, instruction},
    source::{Import, Source, extension},
    text::{Menu, captions},
};
pub(crate) use anyhow::{Context, Result, bail};
pub(crate) use resonance_content::resources::{NativeBindings, Resource};
pub(crate) use resonance_content::{Required, field_audio::document::Bindings as AudioBindings};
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

/// A trailing partial row is invalid unless the format explicitly allows padding.
pub(crate) fn aligned<'a, const N: usize>(
    data: &'a [u8],
    invalid: &'static str,
) -> Result<&'a [[u8; N]]> {
    let (rows, tail) = data.as_chunks();
    tail.is_empty().require(invalid)?;
    Ok(rows)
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

/// Different references can name the same native resource. Decode and
/// publish on the first successful visit, retaining the original slot.
pub(crate) fn intern<K: Ord, T>(
    cache: &mut BTreeMap<K, T>,
    key: K,
    read: impl FnOnce(&K) -> Result<T>,
) -> Result<&T> {
    use std::collections::btree_map::Entry;
    Ok(match cache.entry(key) {
        Entry::Occupied(slot) => slot.into_mut(),
        Entry::Vacant(slot) => {
            let item = read(slot.key())?;
            slot.insert(item)
        }
    })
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

/// Media jobs are expensive and independent. Claim one input per worker,
/// honoring both the memory bound of this pass and the thread quota.
pub(crate) fn parallel<T: Send, R: Send>(
    jobs: impl ExactSizeIterator<Item = T>,
    limit: usize,
    work: impl Fn(T) -> Result<R> + Sync,
) -> Result<Vec<R>> {
    let count = jobs.len();
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(limit)
        .min(count);
    eprintln!("  Using {workers} worker threads for {count} jobs");
    resonance_content::library::ordered(jobs, (2, workers, 1), "media worker panicked", work)
}
