//! Typed scenario observations shared by the field, menu and battle tests.
//! Each assertion reports the case or input row and the exact expression that differed.
macro_rules! observe {
    ($context:expr; $($actual:expr $(=> $expected:expr)? $(, $reason:literal)?;)+) => {{
        $(observe!(@check $context, $actual $(=> $expected)? $(, $reason)?);)+
    }};
    (@check $context:expr, $actual:expr => $expected:expr $(, $reason:literal)?) => {
        assert_eq!($actual, $expected, "{} checking {}{}", $context,
            stringify!($actual), concat!($(" - ", $reason)?));
    };
    (@check $context:expr, $actual:expr $(, $reason:literal)?) => {
        assert!($actual, "{} checking {}{}", $context,
            stringify!($actual), concat!($(" - ", $reason)?));
    };
}

// A row drives zero or more inputs, checks any requested return values inline,
// then observes the state. The supplied driver owns the update rate, button
// release and transitions. Expand each input separately to release its borrow.
macro_rules! run_steps {
    ($drive:expr; $(
        [$($input:expr $(=> $cue:expr)?),* $(,)?]
        $($actual:expr $(=> $expected:expr)? $(, $reason:literal)?)?;
    )+) => {{
        let mut step = 0;
        $(
            step += 1;
            let _keys = stringify!($($input),*);
            $(
                let _result = ($drive)($input);
                $(assert_eq!(_result, $cue, "step {step}, return from {}", stringify!($input));)?
            )*
            $(
                observe!(format_args!("step {step} [{_keys}]"); $actual $(=> $expected)? $(, $reason)?;);
            )?
        )+
        let _ = step;
    }};
}
