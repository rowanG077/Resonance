//! Typed, staged gameplay checks. Each stage runs normal Rust against one live
//! fixture and must declare at least one observation before the next stage.
//! Equality pairs report both values. Bare predicates preserve negative checks.
//! Append a row pattern and cases after the fixture to exercise a matrix,
//! constructing a fresh fixture for each row.
/// Run every named scenario as a separate test. Each stage has at least one
/// assertion. Bindings carry over between stages. The fixture is borrowed
/// mutably by default. Write `case_name(@owned mut state = setup()?)` to move
/// a fixture into a transaction, such as a staged battle entry or save commit.
///
/// Cases that share construction can start with one `setup { ... }` block.
/// Its bindings are local to each named case and each input row. A case
/// can declare final observations with `=> [actual => expected, predicate];`
/// or delegate checks to an existing driver in the body.
#[macro_export]
macro_rules! scenarios {
    ($reason:literal; setup $setup:tt $(
        $case:ident $(($row:pat in $rows:expr))? { $($action:tt)* } $(=> $checks:tt;)?
    )+) => {
        $crate::scenarios! {
            setup $setup
            $(#[ignore = $reason]
              $case $(($row in $rows))? { $($action)* } $(=> $checks;)?)+
        }
    };
    (@setup { $($setup:tt)* }) => { $($setup)* };
    (setup $setup:tt $(
        $(#[$attr:meta])*
        $case:ident $(($row:pat in $rows:expr))? { $($action:tt)* }
        $(=> [$($check:expr $(=> $expected:expr)?),+ $(,)?];)?
    )+) => {
        $(
            #[test]
            $(#[$attr])*
            fn $case() -> anyhow::Result<()> {
                $(for $row in ($rows).into_iter().inspect(|row| eprintln!("case {row:?}")))? {
                    $crate::scenarios!(@setup $setup);
                    $($action)*
                    $($crate::observe!(stringify!($case); $($check $(=> $expected)?;)+);)?
                }
                Ok(())
            }
        )+
    };
    (@fixture owned $fixture:expr) => { $fixture };
    (@fixture $fixture:expr) => { &mut ($fixture) };
    ($reason:literal; $($case:ident $state:tt $body:tt)+) => {
        $crate::scenarios! {
            $(#[ignore = $reason] $case $state $body)+
        }
    };
    ($(
        $(#[$attr:meta])*
        $case:ident($(@$ownership:ident)? $state:pat = $fixture:expr $(; $row:pat in $rows:expr)?) {
            $({$($action:tt)*} => [$($check:expr $(=> $expected:expr)?),+ $(,)?];)+
        }
    )+) => {
        $(
            #[test]
            $(#[$attr])*
            fn $case() -> anyhow::Result<()> {
                $(for $row in ($rows).into_iter().inspect(|row| eprintln!("case {row:?}")))? {
                    let $state = $crate::scenarios!(@fixture $($ownership)? $fixture);
                    let mut stage = 0;
                    $(
                        stage += 1;
                        $($action)*
                        $crate::observe!(format_args!("{} stage {stage}", stringify!($case));
                            $($check $(=> $expected)?;)+
                        );
                    )+
                }
                Ok(())
            }
        )+
    };
}

/// Match a pattern on a borrowed collection, preserving declaration order.
#[macro_export]
macro_rules! matching_values {
    ($rows:expr, $pattern:pat $(if $guard:expr)? => $value:expr $(,)?) => {
        $rows.iter().filter_map(|row| match row {
            $pattern $(if $guard)? => Some($value),
            _ => None,
        })
    };
}

/// Count matching rows without cloning their payloads.
#[macro_export]
macro_rules! count_matches {
    ($rows:expr, $pattern:pat $(if $guard:expr)? $(,)?) => {
        $crate::matching_values!($rows, $pattern $(if $guard)? => ()).count()
    };
}

/// Require a match (or its absence) and include the actual rows on failure.
#[macro_export]
macro_rules! assert_member {
    (not $rows:expr, $pattern:pat $(if $guard:expr)? $(,)?) => {
        $crate::assert_member!(@check false, $rows, $pattern $(if $guard)?)
    };
    ($rows:expr, $pattern:pat $(if $guard:expr)? $(,)?) => {
        $crate::assert_member!(@check true, $rows, $pattern $(if $guard)?)
    };
    (@check $expected:literal, $rows:expr, $pattern:pat $(if $guard:expr)?) => {{
        let rows = &$rows;
        assert_eq!(
            rows.iter().any(|row| matches!(row, $pattern $(if $guard)?)),
            $expected,
            "matching {} in {rows:?}",
            stringify!($pattern $(if $guard)?)
        );
    }};
}
