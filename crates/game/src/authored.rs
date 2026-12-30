//! Explicit source-event preparation, followed by activation in the field's
//! existing scheduler. Preparing an event never advances gameplay or changes it.
use anyhow::{Context, Result, ensure};
use resonance_content::field::document::Interaction;
use resonance_events::EventRuntime;
use std::{collections::BTreeMap, sync::Arc};
use symphonia_script::Program;
use symphonia_script::authored::{Function, MessagePart, Type, ValueLayout};
pub use symphonia_script_compiler::AssetReference;
pub use symphonia_script_compiler::{ScriptKind, script_kind};
use symphonia_script_compiler::{SourceResolver, compile};
mod field;
pub use field::FieldEvent;

pub struct Entry<'a> {
    pub module: &'a str,
    /// Unqualified function name in the entry module.
    pub task: &'a str,
    pub arguments: &'a [symphonia_script_vm::NativeValue],
}

/// The scene owner resolves every static asset and message before activation.
/// Message validation must check the scene's available glyphs, including text
/// resources that are not reached along the current execution branch.
pub trait Resources {
    fn asset(&mut self, reference: &AssetReference) -> Result<()>;
    fn message(&mut self, text: &str) -> Result<()>;
    /// Validate every possible label/number glyph for a typed substitution.
    fn substitution(&mut self, ty: Type) -> Result<()>;
}

pub struct PreparedEvent {
    program: Arc<Program>,
    task: String,
    arguments: Vec<symphonia_script_vm::NativeValue>,
}

impl PreparedEvent {
    /// Compile outside gameplay, then validate all resource requirements. A
    /// failed edit or unavailable glyph never returns a stale prepared event.
    pub fn prepare(
        sources: &impl SourceResolver,
        entry: Entry<'_>,
        resources: &mut impl Resources,
    ) -> Result<Self> {
        let program = prepare_field(entry.module, sources, resources)?;
        for argument in entry.arguments {
            if let symphonia_script_vm::NativeValue::Asset(reference) = argument {
                resources.asset(&AssetReference {
                    index: 0,
                    kind: reference.family.clone(),
                    path: reference.key.clone(),
                })?;
            }
        }
        Self::bind(
            program,
            format!("{}::{}", entry.module, entry.task),
            entry.arguments,
        )
    }

    fn task<'a>(program: &'a Program, task: &str) -> Result<&'a Function> {
        let authored = program.authored().context("expected an authored program")?;
        let function = authored
            .functions
            .iter()
            .find(|function| function.name == task)
            .with_context(|| format!("event entry {task} was not found"))?;
        ensure!(
            function.is_task && function.results == 0,
            "event entry {task} must be a task without a return value"
        );
        Ok(function)
    }

    fn bind(
        program: Arc<Program>,
        task: String,
        arguments: &[symphonia_script_vm::NativeValue],
    ) -> Result<Self> {
        let function = Self::task(&program, &task)?;
        symphonia_script_vm::Vm::validate_values(&program, function.entry, arguments)
            .with_context(|| format!("invalid arguments for event entry {task}"))?;
        Ok(Self {
            program,
            task,
            arguments: arguments.to_vec(),
        })
    }

    pub fn program(&self) -> &Arc<Program> {
        &self.program
    }

    /// Activation performs no source reads, compilation, or asset loading.
    pub fn start(&self, events: &mut EventRuntime) -> Result<i32> {
        self.start_with_arguments(events, &self.arguments)
    }
    /// Activate a prepared reusable event with checked scene-local handles.
    pub fn start_with_arguments(
        &self,
        events: &mut EventRuntime,
        arguments: &[symphonia_script_vm::NativeValue],
    ) -> Result<i32> {
        events.start_authored(self.program.clone(), &self.task, arguments)
    }
}

fn prepare_field(
    module: &str,
    sources: &impl SourceResolver,
    resources: &mut impl Resources,
) -> Result<Arc<Program>> {
    let program = compile_field(module, sources)?;
    prepare_resources(&program, resources)?;
    Ok(program)
}

pub(crate) fn compile_field(module: &str, sources: &impl SourceResolver) -> Result<Arc<Program>> {
    let compiled = compile(
        module,
        sources,
        &resonance_events::authored::native_declarations(),
    )?;
    ensure!(
        compiled.kind == ScriptKind::Field,
        "event entry must declare script field"
    );
    Ok(Arc::new(compiled.program))
}

/// Compile a selected scene with the same declarations and resource checks as field events.
pub fn prepare_program(
    module: &str,
    sources: &impl SourceResolver,
    resources: &mut impl Resources,
) -> Result<Arc<symphonia_script::Program>> {
    let prepared = compile(
        module,
        sources,
        &resonance_events::authored::native_declarations(),
    )?;
    if prepared.program.authored().is_some() {
        prepare_resources(&prepared.program, resources)?;
    }
    Ok(Arc::new(prepared.program))
}

pub fn prepare_resources(program: &Program, resources: &mut impl Resources) -> Result<()> {
    for asset in program.assets() {
        resources.asset(asset)?;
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

/// Field tasks prepared together with the scene's cooked resources.
pub struct FieldServices {
    pub treasure: Arc<PreparedEvent>,
    pub memory_tutorial: Arc<PreparedEvent>,
    pub memory_unlock: Arc<PreparedEvent>,
    pub station: Arc<PreparedEvent>,
    pub interactions: Vec<(Interaction, Arc<Program>)>,
}
impl FieldServices {
    pub fn prepare(
        sources: &impl SourceResolver,
        resources: &mut impl Resources,
        bindings: &[Interaction],
    ) -> Result<Self> {
        let treasure = prepare_field("field::treasure", sources, resources)?;
        let memory = prepare_field("field::memory", sources, resources)?;
        let station = prepare_field("field::station", sources, resources)?;
        let mut modules = BTreeMap::new();
        let mut interactions = Vec::with_capacity(bindings.len());
        for binding in bindings {
            use std::collections::btree_map::Entry::{Occupied, Vacant};
            let (module, _) = binding
                .task
                .rsplit_once("::")
                .context("missing interaction task module")?;
            let program = match modules.entry(module) {
                Occupied(entry) => entry.into_mut(),
                Vacant(entry) => entry.insert(prepare_field(module, sources, resources)?),
            };
            let task = PreparedEvent::task(program, &binding.task)?;
            ensure!(
                task.parameter_layout
                    == ValueLayout::Sequence(vec![ValueLayout::Scalar(Type::Handle(
                        "game::actors::Actor"
                    ))]),
                "field interaction {} must take one actors::Actor",
                binding.task
            );
            interactions.push((binding.clone(), program.clone()));
        }
        let bind = |program, task: &str, args: &[symphonia_script_vm::NativeValue]| {
            PreparedEvent::bind(program, task.into(), args).map(Arc::new)
        };
        Ok(Self {
            treasure: bind(treasure, "field::treasure::open", &[0.into()])?,
            memory_tutorial: bind(memory.clone(), "field::memory::tutorial", &[])?,
            memory_unlock: bind(memory, "field::memory::unlock", &[0.into()])?,
            station: bind(station, "field::station::interact", &[0.into()])?,
            interactions,
        })
    }
}
