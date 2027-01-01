//! Exercise the event runtime through its public API in a single test target.
#[path = "../common/scene.rs"]
pub mod scene;
use scene::{bytecode, commands};

use std::sync::Arc;
use symphonia_script::Program;

fn compile(
    module: &str,
    sources: &impl symphonia_script::compiler::SourceResolver,
) -> Result<Arc<Program>, String> {
    let natives = resonance_events::authored::native_declarations();
    symphonia_script::compiler::compile(module, sources, &natives)
        .map(|module| Arc::new(module.program))
        .map_err(|error| error.to_string())
}

#[track_caller]
fn bundled_field(module: &str) -> Arc<Program> {
    compile(module, &resonance_script_content::modules()).unwrap()
}

fn compile_field(source: &str) -> Result<Arc<Program>, String> {
    compile("test", &[("test", format!("script field;\n{source}"))])
}

// Explicit game imports keep each fixture's capabilities visible. A task
// fragment runs in a public main entry. Full modules can supply other entries.
macro_rules! field_script {
    ($($module:path),*; main $body:expr) => {
        $crate::compile_field(&format!(concat!($("use game::", stringify!($module), ";\n",)*
            "pub task main() {{\n{}\n}}"), $body)).unwrap()
    };
    ($($module:path),*; $source:literal) => {
        $crate::compile_field(concat!($("use game::", stringify!($module), ";\n",)* $source)).unwrap()
    };
}

mod authored;
mod battle;
mod battle_luck;
mod event_observation;
mod installed;
mod native;
