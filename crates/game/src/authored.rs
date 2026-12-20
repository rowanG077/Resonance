//! Explicit source-event preparation, followed by activation in the field's
//! existing scheduler. Preparing an event never advances gameplay or changes it.
use crate::prelude::*;
use resonance_content::field::document::{EntryTask, Interaction};
use resonance_events::{FieldScripts, authored::PreparedEvent};
use symphonia_script::Program;
use symphonia_script::authored::AssetReference;
use symphonia_script::authored::{MessagePart, Type};
pub use symphonia_script::compiler::{ScriptKind, script_kind};
use symphonia_script::compiler::{SourceResolver, compile};

/// The scene owner resolves every static asset and message before activation.
/// Message validation must check the scene's available glyphs, including text
/// resources that are not reached along the current execution branch.
pub trait Resources {
    fn asset(&mut self, kind: &str, path: &str) -> Result<AssetReference>;
    fn message(&mut self, text: &str) -> Result<()>;
    /// Validate every possible label/number glyph for a typed substitution.
    fn substitution(&mut self, ty: Type) -> Result<()>;
}

/// Character and item names must be drawable wherever the VM can substitute
/// them. The caller selects the font and spacing and owns any media reads.
pub fn check_substitution(
    library: &resonance_content::library::Library,
    ty: Type,
    mut check: impl FnMut(&str) -> Result<()>,
) -> Result<()> {
    use resonance_content::{characters, items, menu::Captioned};
    use symphonia_script::authored::TextReferenceKind::{Character, Item};
    match ty {
        Type::I32 => check("0123456789-"),
        Type::TextReference {
            kind: Character, ..
        } => library
            .catalogue::<characters::Entry>()?
            .values()
            .try_for_each(|row| check(&row.name)),
        Type::TextReference { kind: Item, .. } => library
            .catalogue::<items::Entry>()?
            .values()
            .filter_map(|row| row.display_name())
            .try_for_each(check),
        _ => anyhow::bail!("unsupported message substitution type {ty:?}"),
    }
}

/// Field events and authored skits share the field language and resource checks.
/// The scene owner checks the selected entry against its own services.
pub fn prepare_program(
    module: &str,
    sources: &impl SourceResolver,
    resources: &mut impl Resources,
) -> Result<Arc<Program>> {
    let program = compile_field(module, sources)?;
    prepare_resources(&program, resources)?;
    Ok(program)
}

/// Bind the selected skit file alongside the shared scripts without copying them.
pub fn prepare_skit(
    path: &str,
    source: &str,
    scripts: &impl SourceResolver,
    resources: &mut impl Resources,
) -> Result<Arc<Program>> {
    use std::fmt::Write;
    // Identifier escaping keeps each skit's persistent namespace distinct.
    let mut module = String::from("scene");
    for byte in path.bytes() {
        write!(module, "_{byte:02x}")?;
    }
    prepare_program(&module, &(&[(module.as_str(), source)], scripts), resources)
}

pub(crate) fn compile_field(module: &str, sources: &impl SourceResolver) -> Result<Arc<Program>> {
    let compiled = compile(
        module,
        sources,
        &resonance_events::authored::native_declarations(),
    )?;
    (compiled.kind == ScriptKind::Field).require("event entry must declare script field")?;
    Ok(Arc::new(compiled.program))
}

pub fn prepare_resources(program: &Program, resources: &mut impl Resources) -> Result<()> {
    for asset in program.assets() {
        resources.asset(&asset.kind, &asset.path)?;
    }
    let Some(authored) = program.authored() else {
        return Ok(());
    };
    for (index, text) in authored.texts.iter().enumerate() {
        if !authored.templates.contains_key(&(index as u32)) {
            resources.message(text)?;
        }
    }
    let mut substitutions = Vec::new();
    for template in authored.templates.values() {
        for part in &template.parts {
            if let MessagePart::Text(text) = part {
                resources.message(text)?;
            }
        }
        for parameter in &template.parameters {
            if !substitutions.contains(&parameter.ty) {
                resources.substitution(parameter.ty)?;
                substitutions.push(parameter.ty);
            }
        }
    }
    Ok(())
}

/// Only the owning scene retains this cache while preparing its tasks.
pub(crate) fn task_module(
    modules: &mut BTreeMap<String, Arc<Program>>,
    task: &str,
    load: impl FnOnce(&str) -> Result<Arc<Program>>,
) -> Result<Arc<Program>> {
    let name = resonance_content::script_module(task)?;
    if let Some(program) = modules.get(name) {
        return Ok(program.clone());
    }
    let program = load(name)?;
    modules.insert(name.to_owned(), program.clone());
    Ok(program)
}

/// A field compiles each selected module once for this snapshot. Only the
/// bound tasks survive preparation. New captures always examine the sources.
pub fn prepare_field(
    sources: &impl SourceResolver,
    resources: &mut impl Resources,
    bindings: &[Interaction],
    entry: Option<&EntryTask>,
) -> Result<Arc<FieldScripts>> {
    let mut modules = BTreeMap::new();
    let scripts = bind_field(bindings, entry, resources, |task, resources| {
        task_module(&mut modules, task, |name| {
            prepare_program(name, sources, resources)
        })
    })?;
    Ok(Arc::new(scripts))
}

/// Bind the same services, interactions and entry arguments whether preparing
/// one scene or checking every field against a precompiled set of modules.
pub(crate) fn bind_field<R: Resources>(
    bindings: &[Interaction],
    entry: Option<&EntryTask>,
    resources: &mut R,
    mut load: impl FnMut(&str, &mut R) -> Result<Arc<Program>>,
) -> Result<FieldScripts> {
    let mut scripts = FieldScripts::bind(bindings, |task| load(task, resources))?;
    if let Some(binding) = entry {
        let program = load(&binding.task, resources);
        scripts.entry = Some(
            program
                .and_then(|program| {
                    PreparedEvent::bind(binding, &program, |kind, path| resources.asset(kind, path))
                })
                .with_context(|| format!("prepare field entry {}", binding.task))?,
        );
    }
    Ok(scripts)
}
