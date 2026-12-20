//! SymphoniaScript: recovered scenario bytecode, inspection, and native-call metadata.
//! No game engine, filesystem, or emulator dependency.
extern crate self as symphonia_script;
pub mod authored;
#[cfg(feature = "compiler")]
pub mod compiler;
pub mod schema;
pub use asset_schema_derive::{AssetSchema, TryMap, asset};
pub mod message;
mod native;
pub use native::NativeCall;
mod program;
pub mod scenario;
#[cfg(any(test, feature = "test-support"))]
mod scenarios;
pub mod semantics;
pub mod stdlib;
pub use program::{NativeSite, Op, Place, Program, ProgramError, Width};

pub const GQSEAF_VM_CONSTANTS: &str = include_str!("../data/GQSEAF/vm_constants.json");

/// Importer-owned transient byte outside the script variable region.
/// Nested scripted scenes reset it when returning to their caller.
pub const COMPILER_TRANSIENT_BYTE: u16 = u16::MAX;

pub mod value;

pub mod managed;
pub mod vm;
