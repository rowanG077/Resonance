//! Saturate edited integer amounts before narrowing to their storage types.
//! References deliberately use ordinary serde decoding, never saturation.
use serde::{Deserialize, Deserializer};
use std::collections::BTreeMap;

pub(in super::super) trait Integer: Sized {
    fn clamp(value: i128) -> Self;
}
macro_rules! integers {
    ($($ty:ty),*) => {$(
        impl Integer for $ty {
            fn clamp(value: i128) -> Self {
                value.clamp(<$ty>::MIN as i128, <$ty>::MAX as i128) as Self
            }
        }
    )*};
}
integers!(u8, u16, u32, i8, i32);

pub(in super::super) fn number<'de, D: Deserializer<'de>, T: Integer>(
    deserializer: D,
) -> Result<T, D::Error> {
    i128::deserialize(deserializer).map(T::clamp)
}

pub(in super::super) fn array<'de, D: Deserializer<'de>, T: Integer, const N: usize>(
    deserializer: D,
) -> Result<[T; N], D::Error>
where
    [i128; N]: Deserialize<'de>,
{
    <[i128; N]>::deserialize(deserializer).map(|values| values.map(T::clamp))
}

pub(in super::super) fn counts<'de, D: Deserializer<'de>, T: Integer, K: Ord + Deserialize<'de>>(
    deserializer: D,
) -> Result<BTreeMap<K, T>, D::Error> {
    let values = BTreeMap::<K, i128>::deserialize(deserializer)?;
    Ok(values
        .into_iter()
        .map(|(key, n)| (key, T::clamp(n)))
        .collect())
}
