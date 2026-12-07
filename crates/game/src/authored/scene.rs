//! The event VM is shared, but each scene drives different services to completion.
use anyhow::{Context, Result, ensure};
use resonance_content::requirements;
use symphonia_script::vm::{NativeValue, Vm};
use symphonia_script::{
    Op, Program,
    authored::{Function, NativeDeclaration, Type, ValueLayout},
};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Scene {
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

    pub(super) fn task<'a>(self, program: &'a Program, task: &str) -> Result<&'a Function> {
        let module = program.authored().context("expected an authored program")?;
        let function = module
            .functions
            .iter()
            .find(|function| function.name == task)
            .with_context(|| format!("event entry {task} was not found"))?;
        requirements!("event entry {task} must be a public task without a return value" =>
            function.public, function.is_task, function.results == 0
        );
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
                        let at = module.locations.get(&pc).map_or_else(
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
        Ok(function)
    }
}

pub(crate) fn check_field_entry(
    program: &Program,
    task: &str,
    arguments: &[NativeValue],
    mut asset: impl FnMut(&str, &str) -> Result<super::AssetReference>,
) -> Result<()> {
    let function = Scene::Field.task(program, task)?;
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
    .with_context(|| format!("invalid arguments for event entry {task}"))
}

pub(crate) fn check_landmark_task(program: &Program, task: &str) -> Result<()> {
    let function = Scene::Landmark.task(program, task)?;
    requirements!("landmark task {task} must take a world::Location and an i32 direction" =>
        function.parameter_layout
        == ValueLayout::Sequence(vec![
            ValueLayout::Scalar(Type::Asset("game::world::Location")),
            ValueLayout::Scalar(Type::I32),
        ])
    );
    Ok(())
}

pub(crate) fn check_skit(program: &Program) -> Result<()> {
    if let Some(module) = program.authored() {
        let entry = module.functions.first().context("missing skit entry")?;
        Scene::Skit.task(program, &entry.name)?;
        ensure!(
            entry.parameters == 0,
            "skit entry {} must take no arguments",
            entry.name
        );
    }
    Ok(())
}
