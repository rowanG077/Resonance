//! Readable SymphoniaScript authoring. Parsing and checking never require a game
//! world; native signatures are supplied by the same declarations used by hosts.
mod compile;
mod format;
pub mod scenario;
mod syntax;

use std::collections::BTreeMap;
use symphonia_script::{Program, authored::NativeDeclaration};

pub use compile::selected_sources;
pub use format::{format, format_modules};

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
pub fn validate_messages(file: &str, source: &str) -> Result<(), Diagnostic> {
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
            Self::Model => "model",
            Self::Library => "library",
            Self::Scenario => "scenario",
        })
    }
}

/// Read the required leading `script field|model|library|scenario;` header.
pub fn script_kind(module: &str, source: &str) -> Result<ScriptKind, Diagnostic> {
    let tokens = syntax::lex(module, source)?;
    Ok(syntax::Cursor::new(&tokens)
        .authored_entry()?
        .map_or(ScriptKind::Scenario, |module| module.kind))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub file: String,
    pub line: u32,
    pub column: u32,
}
impl Location {
    pub(crate) fn error(&self, message: impl Into<String>) -> Diagnostic {
        Diagnostic {
            location: self.clone(),
            message: message.into(),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{}:{}:{}: {message}", .location.file, .location.line, .location.column)]
pub struct Diagnostic {
    pub location: Location,
    pub message: String,
}

/// Logical module IDs use `::`; callers choose their own filesystem or archive.
pub trait SourceResolver {
    fn source(&self, module: &str) -> Option<&str>;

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

pub use symphonia_script::authored::AssetDeclaration as AssetReference;
#[derive(Debug)]
pub struct Compilation {
    pub kind: ScriptKind,
    pub program: Program,
    pub assets: Vec<AssetReference>,
    /// Original-VM binary for a scenario module; authored modules use their IR.
    pub scenario_bytes: Option<std::sync::Arc<[u8]>>,
}

/// Resolve a source graph, type-check it and produce an immutable VM program.
/// Native modules are imports too, but need no source file in the resolver.
pub fn compile(
    entry_module: &str,
    sources: &impl SourceResolver,
    natives: &[NativeDeclaration],
) -> Result<Compilation, Diagnostic> {
    let Some(source) = sources.source(entry_module) else {
        return compile::compile(entry_module, sources, natives, None);
    };
    let tokens = syntax::lex(entry_module, source)?;
    let mut input = syntax::Cursor::new(&tokens);
    if let Some(module) = input.authored_entry()? {
        drop(tokens);
        return compile::compile(entry_module, sources, natives, Some(module));
    }
    let definitions = scenario::Definitions::from_sources(sources)?;
    let scenario = scenario::Source::from_modules(entry_module, tokens, sources, |_| {})?;
    let (program, analysis) = scenario.compile_program(&definitions)?;
    Ok(Compilation {
        kind: ScriptKind::Scenario,
        assets: program.assets().to_vec(),
        scenario_bytes: program.assets().is_empty().then_some(analysis.data),
        program,
    })
}

/// Compile a pure transformation using the same grammar, checker and VM as authored scripts.
pub fn compile_assets(
    module: &str,
    sources: &impl SourceResolver,
    graph: &symphonia_script::schema::Graph,
    root: symphonia_script::schema::TypeId,
) -> Result<Compilation, Diagnostic> {
    compile::compile_assets(module, sources, graph, root)
}

/// Check performs the same validation as compilation, without retaining output.
pub fn check(
    entry_module: &str,
    sources: &impl SourceResolver,
    natives: &[NativeDeclaration],
) -> Result<(), Diagnostic> {
    compile(entry_module, sources, natives).map(|_| ())
}

/// The native API comes directly from host declarations, never a parallel file.
pub fn native_reference(natives: &[NativeDeclaration]) -> String {
    let mut natives = natives.to_vec();
    natives.sort_by_key(|native| native.name);
    let mut text = String::new();
    for native in natives {
        if native.suspends {
            text.push_str("await ");
        }
        text.push_str(native.name);
        text.push('(');
        text.push_str(
            &native
                .parameters
                .iter()
                .map(|ty| format!("{ty:?}"))
                .collect::<Vec<_>>()
                .join(", "),
        );
        text.push(')');
        if let Some(result) = native.result {
            text.push_str(&format!(" -> {result:?}"));
        }
        text.push('\n');
    }
    text
}
