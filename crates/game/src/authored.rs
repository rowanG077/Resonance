//! Explicit source-event preparation, followed by activation in the field's
//! existing scheduler. Preparing an event never advances gameplay or changes it.
use anyhow::{Context, Result, ensure};
use resonance_content::field::document::Interaction;
use resonance_content::requirements;
use resonance_events::EventRuntime;
use std::{collections::BTreeMap, sync::Arc};
use symphonia_script::authored::AssetReference;
use symphonia_script::authored::{MessagePart, Type, ValueLayout};
pub use symphonia_script::compiler::{ScriptKind, script_kind};
use symphonia_script::compiler::{SourceResolver, compile};
use symphonia_script::{Program, vm::NativeValue};
mod field;
mod scene;
pub use field::FieldEvent;
pub(crate) use scene::{check_field_entry, check_landmark_task, check_skit};

pub struct Entry<'a> {
    pub module: &'a str,
    /// Unqualified function name in the entry module.
    pub task: &'a str,
    pub arguments: &'a [NativeValue],
}

/// The scene owner resolves every static asset and message before activation.
/// Message validation must check the scene's available glyphs, including text
/// resources that are not reached along the current execution branch.
pub trait Resources {
    fn asset(&mut self, kind: &str, path: &str) -> Result<AssetReference>;
    fn message(&mut self, text: &str) -> Result<()>;
    /// Validate every possible label/number glyph for a typed substitution.
    fn substitution(&mut self, ty: Type) -> Result<()>;
}

pub struct PreparedEvent {
    program: Arc<Program>,
    task: String,
    arguments: Vec<NativeValue>,
}

impl PreparedEvent {
    /// Compile outside gameplay, then validate all resource requirements. A
    /// failed edit or unavailable glyph never returns a stale prepared event.
    pub fn prepare(
        sources: &impl SourceResolver,
        entry: Entry<'_>,
        resources: &mut impl Resources,
    ) -> Result<Self> {
        let program = prepare_program(entry.module, sources, resources)?;
        let task = format!("{}::{}", entry.module, entry.task);
        check_field_entry(&program, &task, entry.arguments, |kind, path| {
            resources.asset(kind, path)
        })?;
        Ok(Self {
            program,
            task,
            arguments: entry.arguments.to_vec(),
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
        arguments: &[NativeValue],
    ) -> Result<i32> {
        events.start_authored(self.program.clone(), &self.task, arguments)
    }
}

/// Field events and authored skits share the field language and resource checks.
/// The scene owner checks the selected entry against its own services.
pub(crate) fn prepare_program(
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
    scripts: &BTreeMap<String, String>,
    resources: &mut impl Resources,
) -> Result<Arc<Program>> {
    use std::fmt::Write;
    struct Sources<'a>(&'a str, &'a str, &'a BTreeMap<String, String>);
    impl SourceResolver for Sources<'_> {
        fn source(&self, name: &str) -> Option<&str> {
            if name == self.0 {
                Some(self.1)
            } else {
                self.2.source(name)
            }
        }
    }
    // Identifier escaping keeps each skit's persistent namespace distinct.
    let mut module = String::from("scene");
    for byte in path.bytes() {
        write!(module, "_{byte:02x}")?;
    }
    prepare_program(&module, &Sources(&module, source, scripts), resources)
}

pub(crate) fn compile_field(module: &str, sources: &impl SourceResolver) -> Result<Arc<Program>> {
    let compiled = compile(
        module,
        sources,
        &resonance_events::authored::native_declarations(),
    )?;
    requirements!("event entry must declare script field" => compiled.kind == ScriptKind::Field);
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

/// Both field and world dispatch link many tasks to one prepared module.
/// The owning scene still validates each individual entry point.
pub(crate) fn task_module<'a>(
    modules: &'a mut BTreeMap<String, Arc<Program>>,
    task: &str,
    kind: &str,
    load: impl FnOnce(&str) -> Result<Arc<Program>>,
) -> Result<&'a Arc<Program>> {
    use std::collections::btree_map::Entry::*;
    let (module, _) = task
        .rsplit_once("::")
        .with_context(|| format!("missing {kind} task module"))?;
    Ok(match modules.entry(module.into()) {
        Occupied(e) => e.into_mut(),
        Vacant(e) => e.insert(load(module)?),
    })
}

/// Field tasks prepared together with the scene's cooked resources.
pub struct FieldServices {
    pub treasure: Arc<PreparedEvent>,
    pub memory_tutorial: Arc<PreparedEvent>,
    pub memory_unlock: Arc<PreparedEvent>,
    pub station: Arc<PreparedEvent>,
    pub interactions: Vec<(Interaction, Arc<Program>)>,
}
const ACTOR: &str = "game::actors::Actor";

// Host-supplied handles share a scalar representation, but their identities
// are not interchangeable. Check the signature before any live handle exists.
fn check_service(program: &Program, task: &str, handle: Option<&'static str>) -> Result<()> {
    let entry = scene::Scene::Field.task(program, task)?;
    let parameters = handle
        .into_iter()
        .map(|name| ValueLayout::Scalar(Type::Handle(name)))
        .collect();
    ensure!(
        entry.parameter_layout == ValueLayout::Sequence(parameters),
        "{task} must take {}",
        handle.unwrap_or("no arguments"),
    );
    Ok(())
}

impl FieldServices {
    pub fn prepare(
        sources: &impl SourceResolver,
        resources: &mut impl Resources,
        bindings: &[Interaction],
    ) -> Result<Self> {
        let mut load = |module: &str| prepare_program(module, sources, resources);
        let interactions = Self::bind_interactions(bindings, &mut load)?;
        Self::bind_services(load, interactions)
    }

    pub(crate) fn bind_services(
        mut load: impl FnMut(&str) -> Result<Arc<Program>>,
        interactions: Vec<(Interaction, Arc<Program>)>,
    ) -> Result<Self> {
        let treasure = load("field::treasure")?;
        let memory = load("field::memory")?;
        let station = load("field::station")?;
        let bind = |program: Arc<Program>, task: &str, handle| -> Result<_> {
            check_service(&program, task, handle)?;
            Ok(Arc::new(PreparedEvent {
                program,
                task: task.into(),
                arguments: Vec::new(),
            }))
        };
        Ok(Self {
            treasure: bind(
                treasure,
                "field::treasure::open",
                Some("game::treasure::Chest"),
            )?,
            memory_tutorial: bind(memory.clone(), "field::memory::tutorial", None)?,
            memory_unlock: bind(
                memory,
                "field::memory::unlock",
                Some("game::memory::Circle"),
            )?,
            station: bind(station, "field::station::interact", Some(ACTOR))?,
            interactions,
        })
    }

    pub(crate) fn bind_interactions(
        bindings: &[Interaction],
        mut load: impl FnMut(&str) -> Result<Arc<Program>>,
    ) -> Result<Vec<(Interaction, Arc<Program>)>> {
        let mut modules = BTreeMap::new();
        bindings
            .iter()
            .map(|binding| {
                let program = task_module(&mut modules, &binding.task, "interaction", &mut load)?;
                check_service(program, &binding.task, Some(ACTOR))?;
                Ok((binding.clone(), program.clone()))
            })
            .collect()
    }
}
