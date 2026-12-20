//! Readable SymphoniaScript authoring. Parsing and checking never require a game
//! world; native signatures are supplied by the same declarations used by hosts.
mod compile;
mod format;
mod native;
mod reference;
pub mod scenario;
mod syntax;
#[cfg(test)]
mod tests;

use crate::Program;
use std::collections::BTreeMap;

pub use compile::{Exports, Hook, SlotType, Target, compile, compile_functions, selected_sources};
pub use format::{format, format_modules};
pub use reference::native_reference;

type Checked<T = ()> = Result<T, Diagnostic>;

/// A source ending in this line takes its messages from a separate language file.
pub const MESSAGE_MARKER: &str = "// localized messages\n";

/// Return the separator to insert before the translation. A marker at EOF
/// needs a newline so its comment does not swallow the first declaration.
pub fn message_separator(source: &[u8]) -> Option<&'static str> {
    let (body, separator) = match source.strip_suffix(b"\n") {
        Some(body) => (body.strip_suffix(b"\r").unwrap_or(body), ""),
        None => (source, "\n"),
    };
    (body.rsplit(|&b| b == b'\n').next() == Some(MESSAGE_MARKER.trim_end().as_bytes()))
        .then_some(separator)
}

/// Check the translation before joining it to a module or included scenario part.
/// The complete script resolves imports, type-checks templates and links references.
pub fn validate_messages(file: &str, source: &str) -> Checked {
    let tokens = syntax::lex(file, source)?;
    let mut input = syntax::Cursor::new(&tokens);
    if input.token().is("message") || input.token().is("pub") {
        input.message_declarations()
    } else {
        scenario::validate_messages(input)
    }
}

/// A source module's execution host, declared before its imports and definitions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptKind {
    Assets,
    Field,
    Menu,
    Model,
    Library,
    /// Readable scenario bytecode with the original memory and native ABI.
    Scenario,
}

impl std::fmt::Display for ScriptKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Assets => "assets",
            Self::Field => "field",
            Self::Menu => "menu",
            Self::Model => "model",
            Self::Library => "library",
            Self::Scenario => "scenario",
        })
    }
}

/// Read the required leading `script` declaration.
pub fn script_kind(module: &str, source: &str) -> Checked<ScriptKind> {
    let tokens = syntax::lex(module, source)?;
    Ok(syntax::Cursor::new(&tokens)
        .authored_entry()?
        .map_or(ScriptKind::Scenario, |module| module.kind))
}

pub use crate::authored::{Diagnostic, SourceLocation as Location};

/// Syntax only. Host capabilities and emitted programs are always entry-specific.
#[derive(Default)]
pub struct Import(std::sync::OnceLock<Checked<std::sync::Arc<syntax::Module>>>);

/// Logical module IDs use `::`; callers choose their own filesystem or archive.
pub trait SourceResolver {
    fn source(&self, module: &str) -> Option<&str>;

    /// Immutable snapshots may keep a distinct import slot per module.
    fn import(&self, _module: &str) -> Option<&Import> {
        None
    }

    /// The editable file, before any separately stored translations were joined.
    fn original_source(&self, module: &str) -> Option<&str> {
        self.source(module)
    }
}
impl SourceResolver for BTreeMap<String, String> {
    fn source(&self, module: &str) -> Option<&str> {
        self.get(module).map(String::as_str)
    }
}

/// Prefer the first selection, e.g. a scene entry layered over shared modules.
impl<A: SourceResolver, B: SourceResolver> SourceResolver for (&A, &B) {
    fn source(&self, name: &str) -> Option<&str> {
        self.0.source(name).or_else(|| self.1.source(name))
    }
    fn original_source(&self, name: &str) -> Option<&str> {
        self.0
            .original_source(name)
            .or_else(|| self.1.original_source(name))
    }
}

/// Small in-memory projects need no map or owned copy of each file.
/// As with collecting into a map, a later definition replaces an earlier one.
impl<T: AsRef<str>, const N: usize> SourceResolver for [(&str, T); N] {
    fn source(&self, module: &str) -> Option<&str> {
        self.iter()
            .rev()
            .find_map(|(name, source)| (*name == module).then(|| source.as_ref()))
    }
}

#[derive(Debug)]
pub struct Compilation {
    pub kind: ScriptKind,
    pub program: Program,
    /// Original-VM binary for a scenario module; authored modules use their IR.
    pub scenario_bytes: Option<std::sync::Arc<[u8]>>,
}
