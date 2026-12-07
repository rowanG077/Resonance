//! Import both test macros together via the shared integration test module.
macro_rules! observe {
    ($($checks:tt)+) => {
        resonance_content::observe!($($checks)+)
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
