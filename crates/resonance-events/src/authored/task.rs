//! The event VM is shared, but each scene drives different services to completion.
use crate::FieldTask;
use crate::prelude::*;
use resonance_content::field::document::{EntryTask, EntryWhen, Interaction};
use symphonia_script::vm::{NativeValue, Vm};
use symphonia_script::{
    Op, Program,
    authored::{Function, NativeDeclaration, Type, ValueLayout},
};

#[derive(Clone, Copy, PartialEq)]
enum Scene {
    Field,
    Landmark,
    Skit,
}

impl Scene {
    fn supports(self, native: &NativeDeclaration) -> bool {
        use Scene::*;
        let Some(name) = native.name.strip_prefix("game::") else {
            return true; // VM standard library
        };
        match name.split_once("::") {
            Some(("portraits", _) | ("skits", "subtitle")) => self == Skit,
            Some(("field", "notice" | "instant_notice" | "choose")) => self != Landmark,
            Some(("field", "wait_ticks" | "next_update" | "random_below" | "is_current"))
            | Some(("audio" | "clock" | "party" | "story" | "text", _)) => true,
            Some(("battle" | "skits", _)) => !native.suspends || self != Skit,
            Some(("ui", "open" | "main_menu") | ("field" | "world", _)) => self != Skit,
            _ => self == Field,
        }
    }

    fn task<'a>(self, program: &'a Arc<Program>, task: &str) -> Result<(FieldTask, &'a Function)> {
        let (bound, function) = FieldTask::resolve(program, task)?;
        let module = program.authored().context("expected an authored program")?;
        (function.public && function.is_task && function.results == 0).require_with(|| {
            format!("event entry {task} must be a public task without a return value")
        })?;
        // A shared module can contain helpers for other scenes. Follow both
        // branches, including calls and spawned children, from this entry only.
        let mut pending = vec![function.entry];
        let mut seen = vec![false; module.code.len()];
        while let Some(pc) = pending.pop() {
            if std::mem::replace(&mut seen[pc as usize], true) {
                continue;
            }
            match module.code[pc as usize] {
                Op::End | Op::ReturnValues(_) => continue,
                Op::Jump(target) => {
                    pending.push(target);
                    continue;
                }
                Op::BranchFalseStack(target) => pending.push(target),
                Op::CallFunction(index) | Op::SpawnFunction(index) => {
                    pending.push(module.functions[usize::from(index)].entry);
                }
                Op::AuthoredNative(opcode) | Op::CallScreen { opcode, .. } => {
                    let native = module
                        .natives
                        .iter()
                        .find(|n| n.opcode == opcode)
                        .context("missing native declaration")?;
                    if !self.supports(native) {
                        let scene = match self {
                            Self::Field => "field event",
                            Self::Landmark => "landmark task",
                            Self::Skit => "skit",
                        };
                        let at = module.locations.get(pc as usize).map_or_else(
                            || format!("instruction {pc}"),
                            |loc| format!("{}:{}:{}", loc.file, loc.line, loc.column),
                        );
                        anyhow::bail!("{at}: {} is unavailable in {scene} {task}", native.name);
                    }
                }
                _ => {}
            }
            pending.push(pc + 1);
        }
        Ok((bound, function))
    }
}

pub fn bind_entry(
    program: &Arc<Program>,
    task: &str,
    arguments: &[NativeValue],
    mut asset: impl FnMut(&str, &str) -> Result<super::AssetReference>,
) -> Result<FieldTask> {
    let (bound, function) = Scene::Field.task(program, task)?;
    Vm::validate_values(program, function.entry, arguments, |ty, value| {
        let Type::Asset(kind) = ty else {
            return Err(format!(
                "field metadata cannot supply a live or module-local {ty:?}"
            ));
        };
        if kind == symphonia_script::authored::SCREEN_KIND {
            return Err(
                "declare the screen asset in the script so its interface can be linked".into(),
            );
        }
        let reference = value.asset_ref().ok_or("expected an asset key")?;
        let resolved = asset(kind, &reference.key)
            .map_err(|error| format!("expected {kind} for {}: {error:#}", reference.key))?;
        if resolved != *reference {
            return Err(format!(
                "{} requires family {}, got {}",
                reference.key, resolved.family, reference.family
            ));
        }
        Ok(())
    })
    .with_context(|| format!("invalid arguments for event entry {task}"))?;
    Ok(bound)
}

pub fn bind_landmark(program: &Arc<Program>, task: &str) -> Result<FieldTask> {
    let (bound, function) = Scene::Landmark.task(program, task)?;
    (function.parameter_layout
        == ValueLayout::sequence(vec![
            ValueLayout::Scalar(Type::Asset("game::world::Location")),
            ValueLayout::Scalar(Type::I32),
        ]))
    .require_with(|| {
        format!("landmark task {task} must take a world::Location and an i32 direction")
    })?;
    Ok(bound)
}

pub fn check_skit(program: &Arc<Program>) -> Result<()> {
    if let Some(module) = program.authored() {
        let entry = module.functions.first().context("missing skit entry")?;
        Scene::Skit.task(program, &entry.name)?;
        (entry.parameters == 0)
            .require_with(|| format!("skit entry {} must take no arguments", entry.name))?;
    }
    Ok(())
}

/// Installed atomically with the field's other resources.
pub struct FieldScripts {
    pub entry: Option<Arc<PreparedEvent>>,
    pub station: FieldTask,
    pub treasure: FieldTask,
    pub memory_tutorial: FieldTask,
    pub memory_unlock: FieldTask,
    pub interactions: Vec<(Interaction, FieldTask)>,
}

const ACTOR: &str = "game::actors::Actor";

fn bind_task(
    program: &Arc<Program>,
    task: &str,
    handle: Option<&'static str>,
) -> Result<FieldTask> {
    let (bound, entry) = Scene::Field.task(program, task)?;
    let parameters = handle
        .into_iter()
        .map(|name| ValueLayout::Scalar(Type::Handle(name)))
        .collect();
    (entry.parameter_layout == ValueLayout::sequence(parameters))
        .require_with(|| format!("{task} must take {}", handle.unwrap_or("no arguments")))?;
    Ok(bound)
}

impl FieldScripts {
    pub fn bind_interactions(
        bindings: &[Interaction],
        mut load: impl FnMut(&str) -> Result<Arc<Program>>,
    ) -> Result<Vec<(Interaction, FieldTask)>> {
        bindings
            .iter()
            .map(|binding| {
                let task = bind_task(&load(&binding.task)?, &binding.task, Some(ACTOR))?;
                Ok((binding.clone(), task))
            })
            .collect()
    }

    /// The resolver receives a qualified task name. A capture can share the
    /// immutable program across every entry that refers to its module.
    pub fn bind(
        bindings: &[Interaction],
        mut load: impl FnMut(&str) -> Result<Arc<Program>>,
    ) -> Result<Self> {
        let interactions = Self::bind_interactions(bindings, &mut load)?;
        let mut bind = |task: &str, handle| bind_task(&load(task)?, task, handle);
        Ok(Self {
            entry: None,
            treasure: bind("field::treasure::open", Some("game::treasure::Chest"))?,
            memory_tutorial: bind("field::memory::tutorial", None)?,
            memory_unlock: bind("field::memory::unlock", Some("game::memory::Circle"))?,
            station: bind("field::station::interact", Some(ACTOR))?,
            interactions,
        })
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    #[default]
    Arrival,
    /// Rebuild the saved scene before resolving its final camera view.
    Restore,
}

pub struct PreparedEvent {
    task: FieldTask,
    arguments: Vec<NativeValue>,
    on: EntryWhen,
}

impl PreparedEvent {
    pub fn bind(
        binding: &EntryTask,
        program: &Arc<Program>,
        asset: impl FnMut(&str, &str) -> Result<super::AssetReference>,
    ) -> Result<Arc<Self>> {
        let task = bind_entry(program, &binding.task, &binding.arguments, asset)?;
        Ok(Arc::new(Self {
            task,
            arguments: binding.arguments.clone(),
            on: binding.on,
        }))
    }

    pub fn for_entry(self: &Arc<Self>, kind: EntryKind) -> Option<Arc<Self>> {
        (self.on == EntryWhen::Entry || kind == EntryKind::Arrival).then(|| self.clone())
    }

    pub fn program(&self) -> &Program {
        self.task.program()
    }

    /// Activation performs no source reads, compilation, or asset loading.
    pub fn start(&self, events: &mut crate::EventRuntime) -> Result<i32> {
        self.task.start(events, &self.arguments)
    }
}
