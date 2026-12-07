//! Scenario assembly and checkpoints shared by event unit and integration tests.
pub mod bytecode;
pub mod commands;
pub mod fixture;
pub mod formation;
#[path = "../../../game/tests/common/menu_party.rs"]
pub mod menu_fixture;
pub mod model;
mod timeline;

pub use commands::Operand;
pub(crate) use commands::commands;
pub use timeline::Timeline;
pub(crate) use timeline::checkpoints;

use resonance_events::{EventRuntime, GameWorld, ResourceLibrary};
use std::sync::Arc;
use symphonia_script::Program;

/// Compile the actual event registry. Dialogue scenarios additionally need
/// their text table in the program image before it is decoded.
#[track_caller]
pub fn program(
    main: &[u16],
    registry: &[(u16, u32, &[u16])],
    dialogue: Option<&str>,
) -> Arc<Program> {
    let words = bytecode::scenario(main, registry);
    match dialogue {
        None => bytecode::decode(words).unwrap(),
        Some(lines) => Arc::new(resonance_content::test_support::dialogue_program(
            &words, lines,
        )),
    }
}

#[track_caller]
pub fn runtime(
    program: Arc<Program>,
    resources: impl Into<Arc<ResourceLibrary>>,
    world: GameWorld,
) -> EventRuntime {
    EventRuntime::with_state(program, resources.into(), world, Default::default()).unwrap()
}

// Most native cases use a single line event (2, 42) triggered by confirm.
// To start without that callback or use multiple entries, provide the exact registry.
// Spawn through the normal instance registry, or use raw for
// actors staged directly in a particular frame before the registry sees them.
// Ordinary tests can also launch this scene and drive the runtime themselves.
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
        $(dialogue: $lines:expr;)?
        $(main: $($call:ident $args:tt),+;)?
        $(registry: $registry:expr;)?
        $(event $(($kind:expr, $key:expr))?: $($child:ident $params:tt),*;)?
        $(=> $($rows:tt)+)?
    ) => {{
        $(let $pat = $init;)*
        $($($setup)*)?
        use $crate::scene::commands;
        let main = commands![$($($call $args),+)?];
        let program = $crate::scene::program(
            &main,
            scene!(@registry $(registry $registry;)? $(event $(($kind, $key))?; $($child $params),*)?),
            scene!(@default None $(, Some($lines))?),
        );
        let world = scene!(@default resonance_events::GameWorld::default() $(, $world)?);
        $(let mut world = world; $(world.$field = $value;)+)?
        $(let mut world = world; $(world.insert_actor($id, $actor);)+)?
        $(let mut world = world; $(world.actors.insert($slot, $placed);)+)?
        let resources = scene!(@default resonance_events::ResourceLibrary::default() $(, $resources)?);
        $(let resources = resonance_events::ResourceLibrary { $($asset: $entry,)+ ..resources };)?
        scene!(@observe $crate::scene::runtime(program, resources, world) $(=> $events)? $(; $($rows)+)?)
    }};
    (@registry registry $records:expr;) => { $records };
    (@registry) => { &[(2, 42, &[0x20ff])] };
    (@registry event; $($calls:tt)*) => { &[(2, 42, &commands![$($calls)*])] };
    (@registry event ($kind:expr, $key:expr); $($calls:tt)*) => {
        &[($kind, $key, &commands![$($calls)*])]
    };
    (@default $default:expr) => { $default };
    (@default $default:expr, $value:expr) => { $value };
    (@observe $start:expr) => { $start };
    (@observe $start:expr => $e:ident; $($rows:tt)+) => {
        scene!(@run $e; start $start; $($rows)+)
    };
}
pub(crate) use scene;

// Use the same named cases, fixture isolation, ignores and row diagnostics as
// the other gameplay suites. Only launching and stepping a scene are specific
// to the event runtime.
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
