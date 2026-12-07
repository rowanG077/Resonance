/// Compare a state projection. Bare expressions must be true. Use `=>` for
/// equality so failures show both the actual and expected values.
#[macro_export]
macro_rules! observe {
    (@one $value:expr => $expected:expr) => {
        assert_eq!($value, $expected, "{}", stringify!($value))
    };
    (@one $predicate:expr) => {
        assert!($predicate)
    };
    (@at $at:expr; $actual:expr => $expected:expr $(, $reason:literal)?) => {
        assert_eq!($actual, $expected, "{} checking {}{}", $at,
            stringify!($actual), concat!($(" - ", $reason)?));
    };
    (@at $at:expr; $actual:expr $(, $reason:literal)?) => {
        assert!($actual, "{} checking {}{}", $at,
            stringify!($actual), concat!($(" - ", $reason)?));
    };
    ($context:expr; $($actual:expr $(=> $expected:expr)? $(, $reason:literal)?;)+) => {{
        $($crate::observe!(@at $context; $actual $(=> $expected)? $(, $reason)?);)+
    }};
    ($($value:expr $(=> $expected:expr)?),+ $(,)?) => {
        $($crate::observe!(@one $value $(=> $expected)?);)+
    };
}
