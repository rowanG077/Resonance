use std::{collections::BTreeMap, fs, sync::LazyLock};
use symphonia_script::{Program, scenario as binary};
use symphonia_script_compiler::{
    SourceResolver,
    scenario::{self, Context, Decompilation, Definitions},
};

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
    fn check_scenario(
        &mut self,
        bytes: &[u8],
        edits: &[(&str, &str)],
        expected: &[&str],
        absent: &[&str],
    ) -> Decompilation {
        let definitions = self.replace_members("std::scenario", edits);
        assert_rendering_with(bytes, &definitions, Context::Unspecified, expected, absent)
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

fn compile_body(body: &str) -> Vec<u8> {
    scenario::compile("readable", &source(body), definitions()).unwrap()
}

#[track_caller]
fn check_body(body: &str, context: Context, expected: &[&str], absent: &[&str]) -> Decompilation {
    assert_rendering(&compile_body(body), context, expected, absent)
}

#[track_caller]
fn assert_rendering(
    bytes: &[u8],
    context: Context,
    expected: &[&str],
    absent: &[&str],
) -> Decompilation {
    assert_rendering_with(bytes, definitions(), context, expected, absent)
}

/// Check the names readers see and the exact bytes the formatted program will run.
#[track_caller]
fn assert_rendering_with(
    bytes: &[u8],
    definitions: &Definitions,
    context: Context,
    expected: &[&str],
    absent: &[&str],
) -> Decompilation {
    formatted_rendering(bytes, definitions, context, expected, absent).0
}

#[track_caller]
fn formatted_rendering(
    bytes: &[u8],
    definitions: &Definitions,
    context: Context,
    expected: &[&str],
    absent: &[&str],
) -> (Decompilation, String) {
    let result = scenario::decompile_with_context(bytes, definitions, context).unwrap();
    assert_contains_all(&result.source, expected);
    for &text in absent {
        assert!(
            !result.source.contains(text),
            "unexpected {text:?} in {}",
            result.source
        );
    }
    let formatted = symphonia_script_compiler::format("readable", &result.source).unwrap();
    // Decompilation already assembled and byte-checked the unformatted source.
    assert_eq!(
        scenario::compile("readable", &formatted, definitions).unwrap(),
        bytes
    );
    (result, formatted)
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

fn identities_in<'a>(
    result: &'a Decompilation,
    domain: &'a str,
) -> impl Iterator<Item = &'a scenario::IdentityUse> {
    result
        .identities
        .iter()
        .filter(move |id| id.domain == domain)
}
