//! Sparse native records. A layout declares the source once and keeps widths,
//! byte offsets and invariants together. Read fields in declaration order so a
//! malformed count cannot trigger a dependent lookup before its diagnostic.
//!
//! PE addresses use initialized virtual memory. LE and BE offsets are relative
//! to the supplied slice. An index occupies two bytes and an offset occupies
//! four. Narrowing a word uses a checked conversion, never truncation.
macro_rules! native {
    // Computed values and decoded directories carry the same admission
    // rule as scalar fields, including short-circuiting before dependent reads.
    ($name:ident = $value:expr => $test:expr, $err:literal $(, $arg:expr)*) => {
        let $name = $value;
        anyhow::ensure!($test, $err $(, $arg)*);
    };
    (check $test:expr, $err:literal $(, $arg:expr)*; $($rest:tt)+) => {
        anyhow::ensure!($test, $err $(, $arg)*);
        $crate::native::native!(@fields checks unused; $($rest)+);
    };
    (pe $input:expr; $($fields:tt)+) => {
        let record = &$input;
        $crate::native::native!(@fields pe record; $($fields)+);
    };
    (reader $input:expr; $($fields:tt)+) => {
        $crate::native::native!(pe $input; $($fields)+);
    };
    ($format:ident $input:expr; $($fields:tt)+) => {
        let record: &[u8] = &$input[..];
        $crate::native::native!(@fields $format record; $($fields)+);
    };
    (@fields $format:ident $row:ident;) => {};
    (@fields $format:ident $row:ident;
        check $test:expr, $err:literal $(, $arg:expr)*; $($rest:tt)*) => {
        anyhow::ensure!($test, $err $(, $arg)*);
        $crate::native::native!(@fields $format $row; $($rest)*);
    };
    (@fields $format:ident $row:ident; let $name:ident = $value:expr; $($rest:tt)*) => {
        let $name = $value;
        $crate::native::native!(@fields $format $row; $($rest)*);
    };
    (@fields $format:ident $row:ident; $kind:ident { $($name:ident: $at:expr),+ }
        $(; $($rest:tt)*)?) => {
        $(let $name = $crate::native::native!(@get $format $row $kind $at);)+
        $($crate::native::native!(@fields $format $row; $($rest)*);)?
    };
    (@fields $format:ident $row:ident; $name:tt: $kind:ident @ $at:expr
        $(=> $test:expr, $err:literal $(, $arg:expr)*)? $(; $($rest:tt)*)?) => {
        let $name = $crate::native::native!(@get $format $row $kind $at);
        $(anyhow::ensure!($test, $err $(, $arg)*);)?
        $($crate::native::native!(@fields $format $row; $($rest)*);)?
    };
    (@get $fmt:ident $r:ident size $at:expr) => {
        usize::from($crate::native::native!(@get $fmt $r u8 $at))
    };
    (@get $fmt:ident $r:ident wide $at:expr) => {
        u32::from($crate::native::native!(@get $fmt $r u16 $at))
    };
    (@get $fmt:ident $r:ident index $at:expr) => {
        usize::from($crate::native::native!(@get $fmt $r u16 $at))
    };
    (@get $fmt:ident $r:ident offset $at:expr) => {
        $crate::native::native!(@get $fmt $r u32 $at) as usize
    };
    (@get $fmt:ident $r:ident small $at:expr) => {
        u16::from($crate::native::native!(@get $fmt $r u8 $at))
    };
    (@get $fmt:ident $r:ident narrow $at:expr) => {
        u16::try_from($crate::native::native!(@get $fmt $r u32 $at))?
    };
    (@get $fmt:ident $r:ident i8 $at:expr) => {
        $crate::native::native!(@get $fmt $r u8 $at) as i8
    };
    (@get $fmt:ident $r:ident i16 $at:expr) => {
        $crate::native::native!(@get $fmt $r u16 $at) as i16
    };
    (@get $fmt:ident $r:ident i32 $at:expr) => {
        $crate::native::native!(@get $fmt $r u32 $at) as i32
    };
    (@get $fmt:ident $r:ident f32 $at:expr) => {
        f32::from_bits($crate::native::native!(@get $fmt $r u32 $at))
    };
    (@get pe $r:ident u8 $at:expr) => { $r.byte($at)? };
    (@get pe $r:ident u16 $at:expr) => { $r.half($at)? };
    (@get pe $r:ident u32 $at:expr) => { $r.word($at)? };
    (@get pe $r:ident double $at:expr) => { $r.double_as_float($at)? };
    (@get pe $r:ident $method:ident $at:expr) => { $r.$method($at)? };
    (@get le $r:ident u64 $at:expr) => { $crate::le::double_word($r, $at)? };
    (@get le $r:ident u16 $at:expr) => { $crate::le::half($r, $at)? };
    (@get le $r:ident u32 $at:expr) => { $crate::le::word($r, $at)? };
    (@get be $r:ident u16 $at:expr) => { $crate::dol::u16($r, $at)? };
    (@get be $r:ident u32 $at:expr) => { $crate::dol::u32($r, $at)? };
    (@get $fmt:ident $r:ident u8 $at:expr) => {
        *anyhow::Context::context($r.get($at), "truncated native byte")?
    };
}
pub(crate) use native;

/// Project named document fields directly from a native record. Each column
/// group shares its source, indexing convention and reader. Groups and fields
/// run in declaration order, so the first invalid reference stays observable.
macro_rules! columns {
    ($($record:ident)::+ from $format:ident $source:ident {
        $($name:ident : $kind:ident @ $at:expr),+ $(,)?
    } $(with { $($rest:tt)* })?) => {
        $($record)::+ { $($name: $crate::native::native!(@get $format $source $kind $at),)+
            $($($rest)*)? }
    };
    ($($record:ident)::+ { $($kind:ident $source:expr => { $($name:ident : $at:expr),+ $(,)? };)+ }
        $(with { $($rest:tt)* })?) => {
        $($record)::+ { $($( $name: $crate::native::columns!(@$kind $source, $at), )+)+
            $($($rest)*)? }
    };
    (@bits $source:expr, $mask:expr) => { $source & $mask != 0 };
    (@bytes $source:expr, $offset:expr) => { $source[$offset] };
    (@select $source:expr, $index:expr) => { ($source)($index) };
    (@read $source:expr, $index:expr) => { ($source)($index)? };
}
pub(crate) use columns;

/// Decode only within this field, even when the next record begins with zero.
pub(crate) fn terminated<'a>(bytes: &'a [u8], missing: &'static str) -> anyhow::Result<&'a [u8]> {
    let end = anyhow::Context::context(bytes.iter().position(|&b| b == 0), missing)?;
    Ok(&bytes[..end])
}
