mod support;
use std::{collections::BTreeMap, fs, sync::LazyLock};
use support::scenario_command;
use symphonia_script::compiler::{
    SourceResolver,
    scenario::{self, Context, Decompilation, Definitions},
};
use symphonia_script::{Program, message::TextEncoding::ShiftJis, scenario as binary};

use Context::*;

// A projection pairs an original argument with the spelling the decompiler
// must give it. Compile the sequence as a unit: an earlier operation may
// change the meaning of later operands. Check the reassembled bytes as well.
macro_rules! projections {
    ($context:expr, $statement:literal, $tail:literal; $($input:literal => $expected:literal;)+) => {{
        let mut body = String::new();
        $(body.push_str(&format!($statement, $input));)+
        body.push_str($tail);
        let bytes = compile_body(&body);
        let result = render($context, &bytes);
        let mut remaining = result.source.as_str();
        for (input, expected) in [$(($input, $expected)),+] {
            (_, remaining) = remaining.split_once(expected).unwrap_or_else(||
                panic!("missing {expected} for {input} in order in {}", result.source));
        }
        (bytes, result)
    }};
}

#[cfg(feature = "hosts")]
mod constants;
mod corpus;
mod domains;
mod flags;
mod flow;
mod layout;
mod native;
mod preparation;
mod roundtrip;
mod storage;

static STANDARD_MODULES: LazyLock<BTreeMap<String, String>> =
    LazyLock::new(resonance_script_content::modules);

fn definitions() -> &'static Definitions {
    static STANDARD: LazyLock<Definitions> =
        LazyLock::new(|| Definitions::from_sources(&*STANDARD_MODULES).unwrap());
    &STANDARD
}

/// Keep the test's script fixed while substituting the standard library,
/// including a deliberately missing module. Each edit starts from the last.
#[derive(Default)]
struct ModuleEdits(BTreeMap<&'static str, Option<String>>);

impl ModuleEdits {
    fn edit(&mut self, name: &'static str) -> &mut String {
        self.0
            .entry(name)
            .or_default()
            .get_or_insert_with(|| STANDARD_MODULES[name].clone())
    }
    fn replace_members(&mut self, name: &'static str, edits: &[(&str, &str)]) -> Definitions {
        let source = self.edit(name);
        for &(old, new) in edits {
            assert!(source.contains(old), "missing {old} in {name}");
            *source = source.replace(old, new);
        }
        self.definitions()
    }

    #[track_caller]
    fn scenario(&mut self, bytes: &[u8], edits: &[(&str, &str)]) -> Rendering {
        let definitions = self.replace_members("std::scenario", edits);
        render_with(Unspecified, bytes, &definitions)
    }

    fn remove_enums(&mut self, module: &'static str, domains: &[&str]) {
        let source = self.edit(module);
        for domain in domains {
            source.replace_range(enum_declaration(source, domain), "");
        }
    }

    fn remove(&mut self, name: &'static str) {
        self.0.insert(name, None);
    }

    fn definitions(&self) -> Definitions {
        Definitions::from_resolver(|name| match self.0.get(name) {
            Some(source) => source.as_deref(),
            None => STANDARD_MODULES.source(name),
        })
        .unwrap()
    }
}

fn enum_declaration(source: &str, domain: &str) -> std::ops::Range<usize> {
    let start = source.find(&format!("pub enum {domain} {{")).unwrap();
    let end = start + source[start..].find('}').unwrap() + 1;
    start..end
}

fn source(body: &str) -> String {
    format!(
        "script scenario;\nuse std::story;\nuse std::items;\nuse std::characters;\nuse std::monsters;\ncode_base = 4;\ndata {{ word(4); pc(entry); offset(auxiliary); word(0); }}\npub task entry() {{ {body} end; }}\nauxiliary:\ndata {{ hex(\"00112233AB\"); }}\n"
    )
}

#[track_caller]
fn reject_body(name: &str, body: &str, expected: &str) {
    let error = scenario::compile(name, &source(body), definitions()).unwrap_err();
    assert!(error.to_string().contains(expected), "{body}: {error}");
}

fn reject_expressions(expressions: &[&str]) {
    for expression in expressions {
        let input = source(&format!("result = {expression};"));
        assert!(
            scenario::compile("invalid", &input, definitions()).is_err(),
            "accepted {expression}"
        );
    }
}

#[track_caller]
fn compile_body(body: &str) -> Vec<u8> {
    assemble("readable", &source(body))
}

#[track_caller]
fn assemble(name: &str, text: &str) -> Vec<u8> {
    scenario::compile(name, text, definitions()).unwrap()
}

/// Every rendering checks the same two paths. The decompiler verifies the
/// original source and this fixture verifies another assembly after formatting.
struct Rendering {
    context: Context,
    result: Decompilation,
    formatted: String,
}

impl std::ops::Deref for Rendering {
    type Target = Decompilation;
    fn deref(&self) -> &Self::Target {
        &self.result
    }
}

#[track_caller]
fn render_plain(source: &str) -> Rendering {
    render_body(Unspecified, source)
}

#[track_caller]
fn render_body(context: Context, source: &str) -> Rendering {
    render(context, &compile_body(source))
}

#[track_caller]
fn render(context: Context, bytes: &[u8]) -> Rendering {
    render_with(context, bytes, definitions())
}

#[track_caller]
fn render_with(context: Context, bytes: &[u8], definitions: &Definitions) -> Rendering {
    let result = scenario::decompile(bytes, definitions, context, ShiftJis).unwrap();
    let formatted = symphonia_script::compiler::format("readable", &result.source).unwrap();
    assert_eq!(
        scenario::compile("readable", &formatted, definitions).unwrap(),
        bytes,
        "{context:?}\n{formatted}"
    );
    Rendering {
        context,
        result,
        formatted,
    }
}

impl Rendering {
    #[track_caller]
    fn shows(self, expected: &[&str]) -> Self {
        assert_contains_all(&self.source, expected);
        self
    }

    #[track_caller]
    fn omits(self, absent: &[&str]) -> Self {
        for text in absent {
            self.occurrences(text, 0);
        }
        self
    }

    #[track_caller]
    fn prefixed(&self, prefix: &str, values: &[&str]) {
        for value in values {
            self.has(&format!("{prefix}{value}"));
        }
    }
    #[track_caller]
    fn has(&self, needle: &str) {
        self.contains(needle, true);
    }
    #[track_caller]
    fn contains(&self, needle: &str, present: bool) {
        let source = &self.source;
        assert_eq!(
            source.contains(needle),
            present,
            "{:?}, {needle:?} in {source}",
            self.context
        );
    }
    #[track_caller]
    fn occurrences(&self, needle: &str, n: usize) {
        self.expect(needle, self.source.matches(needle).count(), n)
    }
    #[track_caller]
    fn expect(&self, name: &str, actual: usize, n: usize) {
        assert_eq!(actual, n, "{:?}: {name} in {}", self.context, self.source)
    }
    #[track_caller]
    fn total(&self, n: usize) {
        self.expect("identities", self.identities.len(), n)
    }
    #[track_caller]
    fn all(&self, predicate: impl Fn(&scenario::IdentityUse) -> bool) {
        if let Some(id) = self.ids().find(|id| !predicate(id)) {
            panic!("{:?}: unexpected {id:?} in {}", self.context, self.source);
        }
    }
    #[track_caller]
    fn any(&self, predicate: impl Fn(&scenario::IdentityUse) -> bool) {
        assert!(
            self.ids().any(predicate),
            "{:?}: no matching identity in {:?}",
            self.context,
            self.identities
        );
    }
    #[track_caller]
    fn calls(&self, native: &str, n: usize) {
        self.expect(native, self.origin(native).count(), n)
    }
    #[track_caller]
    fn matching(&self, n: usize, check: impl Fn(&scenario::IdentityUse) -> bool) {
        let count = self.ids().filter(|id| check(id)).count();
        self.expect("matching identities", count, n)
    }
    fn ids(&self) -> impl Iterator<Item = &scenario::IdentityUse> {
        self.identities.iter()
    }

    fn origin<'a>(&'a self, native: &'a str) -> impl Iterator<Item = &'a scenario::IdentityUse> {
        self.ids().filter(move |id| id.native == native)
    }

    #[track_caller]
    fn identity(&self, domain: &str, value: i32, symbolic: bool) {
        self.any(|id| id.domain == domain && id.value == value && id.symbolic == symbolic)
    }

    fn domain<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a scenario::IdentityUse> {
        self.ids().filter(move |id| id.domain == name)
    }

    #[track_caller]
    fn count(&self, domain: &str, expected: usize) {
        self.expect(domain, self.domain(domain).count(), expected)
    }

    #[track_caller]
    fn numeric(&self, expected: usize) {
        self.matching(expected, |id| !id.symbolic)
    }
}

#[track_caller]
fn assert_diagnostic<T>(result: Result<T, symphonia_script::compiler::Diagnostic>, expected: &str) {
    let error = result.err().expect("expected a diagnostic");
    assert!(
        error.to_string().contains(expected),
        "expected {expected:?} in {error}"
    );
}

#[track_caller]
fn assert_contains_all(source: &str, expected: &[&str]) {
    for &text in expected {
        assert!(source.contains(text), "missing {text:?} in {source}");
    }
}
