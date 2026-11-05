use std::{collections::BTreeMap, fs, sync::LazyLock};
use symphonia_script::{Program, scenario as binary};
use symphonia_script_compiler::{
    SourceResolver,
    scenario::{self, Context, Decompilation, Definitions},
};

use Context::*;

mod readable {
    mod domains;
    mod flags;
    mod flow;
    mod layout;
    mod native;
    mod storage;
}

static STANDARD_MODULES: LazyLock<BTreeMap<String, String>> =
    LazyLock::new(resonance_script_content::modules);

fn definitions() -> &'static Definitions {
    static STANDARD: LazyLock<Definitions> =
        LazyLock::new(|| Definitions::from_sources(&*STANDARD_MODULES).unwrap());
    &STANDARD
}

/// Only edited modules need a private copy of their source.
#[derive(Default)]
struct ModuleEdits(BTreeMap<&'static str, Option<String>>);

impl SourceResolver for ModuleEdits {
    fn source(&self, name: &str) -> Option<&str> {
        match self.0.get(name) {
            Some(source) => source.as_deref(),
            None => STANDARD_MODULES.source(name),
        }
    }
}

impl ModuleEdits {
    fn edit(&mut self, name: &'static str) -> &mut String {
        self.0
            .entry(name)
            .or_insert_with(|| Some(STANDARD_MODULES[name].clone()))
            .as_mut()
            .expect("module was removed")
    }

    fn replace_members(&mut self, name: &'static str, edits: &[(&str, &str)]) -> Definitions {
        let source = self.edit(name);
        for &(old, new) in edits {
            assert!(source.contains(old), "missing {old} in {name}");
            *source = source.replace(old, new);
        }
        self.definitions()
    }

    /// Apply successive edits to the same module, so later removals refer to
    /// the mod's renamed members.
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
        Definitions::from_sources(self).unwrap()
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
    scenario::compile("readable", &source(body), definitions()).unwrap()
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
fn render_body(context: Context, source: &str) -> Rendering {
    render(context, &compile_body(source))
}

#[track_caller]
fn render(context: Context, bytes: &[u8]) -> Rendering {
    render_with(context, bytes, definitions())
}

#[track_caller]
fn render_with(context: Context, bytes: &[u8], definitions: &Definitions) -> Rendering {
    let result = scenario::decompile_with_context(bytes, definitions, context).unwrap();
    let formatted = symphonia_script_compiler::format("readable", &result.source).unwrap();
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
            assert!(
                !self.source.contains(text),
                "{:?}: unexpected {text:?} in {}",
                self.context,
                self.source
            );
        }
        self
    }

    #[track_caller]
    fn occurrences(&self, needle: &str, expected: usize) {
        assert_eq!(
            self.source.matches(needle).count(),
            expected,
            "{:?}: {needle:?} in {}",
            self.context,
            self.source
        );
    }

    fn ids(&self) -> impl Iterator<Item = &scenario::IdentityUse> {
        self.identities.iter()
    }

    fn origin<'a>(&'a self, native: &'a str) -> impl Iterator<Item = &'a scenario::IdentityUse> {
        self.ids().filter(move |id| id.native == native)
    }

    #[track_caller]
    fn identity(&self, domain: &str, value: i32, symbolic: bool) {
        assert!(
            self.domain(domain)
                .any(|id| id.value == value && id.symbolic == symbolic),
            "{:?}: missing {domain} {value} (symbolic {symbolic}) in {:?}",
            self.context,
            self.identities
        );
    }

    fn domain<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a scenario::IdentityUse> {
        self.ids().filter(move |id| id.domain == name)
    }

    #[track_caller]
    fn count(&self, domain: &str, expected: usize) {
        assert_eq!(
            self.domain(domain).count(),
            expected,
            "{:?}: {domain} in {}",
            self.context,
            self.source
        );
    }

    #[track_caller]
    fn numeric(&self, expected: usize) {
        assert_eq!(
            self.identities.iter().filter(|id| !id.symbolic).count(),
            expected,
            "{:?}: {}",
            self.context,
            self.source
        );
    }
}

#[track_caller]
fn assert_diagnostic<T>(result: Result<T, symphonia_script_compiler::Diagnostic>, expected: &str) {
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
