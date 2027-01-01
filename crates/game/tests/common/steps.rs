//! Import both test macros together via the shared integration test module.
macro_rules! observe {
    ($($checks:tt)+) => {
        resonance_content::observe!($($checks)+)
    };
}

// Each row checks the requested cues and observes the resulting state. Capture
// a value between rows with `let` to compare a later selection, commit or undo.
// The driver owns the clock and release. Expand each key separately to release
// its borrow before taking the next observation.
macro_rules! run_steps {
    ($drive:expr; $(
        $(let $binding:pat = $value:expr;)*
        [$($input:expr $(=> $cue:expr)?),* $(,)?]
        $($actual:expr $(=> $expected:expr)? $(, $reason:literal)?)?;
    )+) => {{
        let mut step = 0;
        $(
            $(let $binding = $value;)*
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
