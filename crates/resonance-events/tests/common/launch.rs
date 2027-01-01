//! Assemble real event programs and sample the owner responsible for each update.
//! Use `into session;` to wrap a fresh runtime before sending input or advancing time.

use std::sync::Arc;
use symphonia_script::Program;

/// Exercise each combination with its own setup and row diagnostics.
pub fn pairs<A: Copy, B: IntoIterator + Clone>(
    left: impl IntoIterator<Item = A>,
    right: B,
) -> impl Iterator<Item = (A, B::Item)> {
    left.into_iter()
        .flat_map(move |a| right.clone().into_iter().map(move |b| (a, b)))
}

/// Compile the actual event registry. Dialogue scenarios additionally need
/// their text table in the program image before it is decoded.
#[track_caller]
pub fn program(
    main: &[u16],
    registry: &[(u16, u32, &[u16])],
    dialogue: Option<&str>,
) -> Arc<Program> {
    let words = crate::bytecode::scenario(main, registry);
    match dialogue {
        None => crate::bytecode::decode(words).unwrap(),
        Some(lines) => Arc::new(resonance_content::test_support::dialogue_program(
            &words, lines,
        )),
    }
}

// Most native cases use a single line event (2, 42) triggered by confirm.
// To start without that callback or use multiple entries, provide the exact registry.
// Spawn through the normal instance registry, or use raw for
// actors staged directly in a particular frame before the registry sees them.
// Outside scenes!, the result is the live runtime. End with => error to
// require a startup failure, or => attempt to check both outcomes in a table.
macro_rules! scene {
    (@run $events:ident; $(setup { $($setup:tt)* })? start $runtime:expr; $($rows:tt)+) => {{
        $($($setup)*)?
        let $events = &mut $runtime;
        $crate::scene::checkpoints!($events; $($rows)+);
    }};
    (
        $(@run $events:ident;)?
        $(let $pat:pat = $init:expr;)*
        $(setup { $($setup:tt)* })?
        $(from $world:expr;)?
        $(state: $($field:ident = $value:expr),+;)?
        $(spawn: $($id:expr => $actor:expr),+;)?
        $(raw: $($slot:expr => $placed:expr),+;)?
        $(using $resources:expr;)?
        $(assets: $($asset:ident = $entry:expr),+;)?
        $(memory: $memory:expr;)?
        $(linked: $program:expr;)?
        $(dialogue: $lines:expr;)?
        $(main: $($call:ident $args:tt),+;)?
        $(registry: $registry:expr;)?
        $(event $(($kind:expr, $key:expr))?: $($child:ident $params:tt),*;)?
        $(into $owner:expr;)?
        $(=> $($rows:tt)+)?
    ) => {{
        $(let $pat = $init;)*
        $($($setup)*)?
        let program = scene!(@program
            $(linked: $program;)?
            $(dialogue: $lines;)?
            $(main: $($call $args),+;)?
            [$(registry $registry;)? $(event $(($kind, $key))?; $($child $params),*)?]
        );
        let world = scene!(@default resonance_events::GameWorld::default() $(, $world)?);
        $(let mut world = world; $(world.$field = $value;)+)?
        $(let mut world = world; $(world.insert_actor($id, $actor);)+)?
        $(let mut world = world; $(world.actors.insert($slot, $placed);)+)?
        let resources = scene!(@default resonance_events::ResourceLibrary::default() $(, $resources)?);
        $(let resources = resonance_events::ResourceLibrary { $($asset: $entry,)+ ..resources };)?
        let memory = scene!(@default Default::default() $(, $memory)?);
        let result = resonance_events::EventRuntime::with_state(program, resources.into(), world, memory);
        $(let result = result.map($owner);)?
        scene!(@observe result $(=> $events)? $(; $($rows)+)?)
    }};
    // A linked program has its own text table and callback registry.
    (@program linked: $linked:expr; []) => { $linked };
    (@program $(dialogue: $lines:expr;)? $(main: $($call:ident $args:tt),+;)? [$($registry:tt)*]) => {{
        use $crate::commands::commands;
        $crate::scene::program(
            &commands![$($($call $args),+)?], scene!(@registry $($registry)*),
            scene!(@default None $(, Some($lines))?),
        )
    }};
    (@registry registry $records:expr;) => { $records };
    (@registry) => { &[(2, 42, &[0x20ff])] };
    (@registry event; $($calls:tt)*) => { &[(2, 42, &commands![$($calls)*])] };
    (@registry event ($kind:expr, $key:expr); $($calls:tt)*) => {
        &[($kind, $key, &commands![$($calls)*])]
    };
    (@default $default:expr) => { $default };
    (@default $default:expr, $value:expr) => { $value };
    (@observe $start:expr; error) => {
        format!("{:#}", $start.err().expect("invalid event was accepted"))
    };
    (@observe $start:expr; attempt) => { $start };
    (@observe $start:expr) => { $start.unwrap() };
    (@observe $start:expr => $e:ident; $($rows:tt)+) => {
        scene!(@run $e; start $start.unwrap(); $($rows)+)
    };
}
pub(crate) use scene;

// Each case gets an isolated event runtime or map session. The owner
// supplies the update methods, so field scripts cannot bypass map input.
macro_rules! scenes {
    ($(
        $(#[$attr:meta])*
        $name:ident($events:ident $(; $row:pat in $cases:expr)?) { $($script:tt)+ }
    )+) => {
        resonance_content::scenarios! {
            setup {}
            $(
                $(#[$attr])*
                $name $(($row in $cases))? {
                    $crate::scene::scene!(@run $events; $($script)+);
                }
            )+
        }
    };
}
pub(crate) use scenes;

/// Advance a running scene and compare all observations at each boundary, in
/// order. A bare expression must be true. Times are relative owner updates.
/// `each(n)` samples every update, including the last, instead of skipping ahead.
/// Use run: to issue input or update a controller between observations.
macro_rules! checkpoints {
    ($runtime:ident;) => {};
    // A standalone command may be followed by a snapshot or another input.
    ($runtime:ident; $action:ident($($arg:expr),*); $($rows:tt)+) => {{
        $runtime.$action($($arg),*);
        checkpoints!($runtime; $($rows)+);
    }};
    // Bind observations once, in order, for comparisons across frames.
    ($runtime:ident; let $pat:pat = $value:expr; $($rows:tt)+) => {{
        let $pat = $value;
        checkpoints!($runtime; $($rows)+);
    }};
    ($runtime:ident; $phase:ident $(($($arg:expr),*))? :
        $($actual:expr $(=> $expected:expr)?),+; $($rows:tt)*
    ) => {{
        checkpoints!(@row $runtime, $phase $(($($arg),*))?;
            $($actual $(=> $expected)?),+);
        checkpoints!($runtime; $($rows)*);
    }};
    (@row $runtime:ident, run; $($action:expr),+) => {{ $($action;)+ }};
    (@row $runtime:ident, each($n:expr); $($checks:tt)+) => {
        for _ in 0..$n { checkpoints!(@row $runtime, after(1); $($checks)+); }
    };
    (@row $runtime:ident, $action:ident($($arg:expr),*); $($checks:tt)+) => {{
        $runtime.$action($($arg),*);
        checkpoints!(@row $runtime, now; $($checks)+);
    }};
    (@row $runtime:ident, now; $($actual:expr $(=> $expected:expr)?),+) => {{
        symphonia_script::observe!(format_args!("tick {}", $runtime.tick());
            $($actual $(=> $expected)?;)+
        );
    }};
}
pub(crate) use checkpoints;
