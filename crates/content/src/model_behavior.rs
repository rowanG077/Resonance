//! Instance-local script bindings; shared meshes and clips carry no behavior.
use crate::model_preview::ModelPreview;
use anyhow::{Context, Result, ensure};
use std::{collections::BTreeMap, sync::Arc};
use symphonia_script::Program;
use symphonia_script::authored::{NativeDeclaration, Type};
use symphonia_script::compiler::{ScriptKind, SourceResolver};
use symphonia_script::vm::{AuthoredBindings, Host, Memory, NativeResult, RunEvent, Vm};

#[symphonia_script::asset(strict, PartialEq)]
pub struct ModelBehaviorBinding {
    pub module: String,
    pub function: String,
}

#[symphonia_script::asset(Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Node {
    pub part: u16,
    pub bone: u16,
}

impl ModelBehaviorBinding {
    pub fn validate(&self) -> Result<()> {
        requirements!("invalid model behavior entry" =>
            self.module.split("::").all(crate::script_identifier),
            crate::script_identifier(&self.function)
        );
        Ok(())
    }
}

const NODE: Type = Type::Handle("model::Node");
const INSTRUCTION_BUDGET: u32 = 10_000;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct PoseOverrides {
    pub translation: Option<[f32; 3]>,
    pub scales: BTreeMap<Node, [f32; 3]>,
}

struct ModelHost<'a> {
    behavior: &'a PreparedBehavior,
    names: &'a [String],
    flags: &'a dyn Fn(u16) -> bool,
    pose: PoseOverrides,
}

fn vector(arguments: &[i32]) -> [f32; 3] {
    // Registered native signatures guarantee three finite float arguments.
    std::array::from_fn(|i| f32::from_bits(arguments[i] as u32))
}

// These functions are synchronous and each returns at most one word.
// The declaration order supplies the script opcodes, starting at zero.
macro_rules! model_api {
    ($($name:literal($($ty:expr),*) -> $result:expr => |$host:ident, $args:ident| $body:expr;)+) => {
        AuthoredBindings::<Self>::new()
            $(.function($name, &[$($ty),*], $result, false, |$host, $args, _| {
                Ok(NativeResult::Continue($body))
            }))+
    };
}

impl Host for ModelHost<'_> {
    const AUTHORED_NATIVES: AuthoredBindings<Self> = model_api! {
        "model::set_translation"(Type::F32, Type::F32, Type::F32) -> None => |host, args| {
            host.pose.translation = Some(vector(args));
            None
        };
        "model::set_scale"(NODE, Type::F32, Type::F32, Type::F32) -> None => |host, args| {
            let targets = host.behavior.nodes.get(args[0] as usize).ok_or("invalid model node handle")?;
            let scale = vector(&args[1..]);
            for &node in targets {
                host.pose.scales.insert(node, scale);
            }
            None
        };
        "model::node"(Type::String) -> Some(NODE) => |host, args| {
            // The VM validates this string index against the same interned table.
            let index = args[0] as usize;
            if host.behavior.nodes[index].is_empty() {
                return Err(format!("unknown or ambiguous model node {:?}", host.names[index]));
            }
            Some(args[0])
        };
        "model::elevation"() -> Some(Type::F32) => |host, _args| {
            Some(host.behavior.elevation.to_bits() as i32)
        };
        "game::story::flag"(Type::I32) -> Some(Type::Bool) => |host, args| {
            let flag = u16::try_from(args[0]).map_err(|_| "invalid story flag")?;
            Some(i32::from((host.flags)(flag)))
        };
    };
}

pub fn native_declarations() -> Vec<NativeDeclaration> {
    ModelHost::AUTHORED_NATIVES.declarations().collect()
}

/// Names remain verbatim except `#` escaping and occurrence suffixes for duplicates.
/// Both cooking and preparation use these keys; ambiguous bare names never resolve.
pub fn node_names(bones: &[String]) -> Vec<String> {
    let mut names = Vec::with_capacity(bones.len());
    let mut counts = BTreeMap::new();
    for bone in bones {
        *counts.entry(bone).or_insert(0) += 1;
    }
    for (bone, index) in occurrences(bones) {
        let name = bone.replace('#', "##");
        names.push(if counts[bone] == 1 {
            name
        } else {
            format!("{name}#{index}")
        });
    }
    names
}

fn occurrences(bones: &[String]) -> impl Iterator<Item = (&String, usize)> {
    let mut next = BTreeMap::new();
    bones.iter().map(move |bone| {
        let index = next.entry(bone).or_insert(0);
        *index += 1;
        (bone, *index - 1)
    })
}

#[derive(Debug, Clone)]
pub struct PreparedBehavior {
    program: Arc<Program>,
    entry: u32,
    nodes: Vec<Vec<Node>>,
    elevation: f32,
}
impl PreparedBehavior {
    /// Resolve interned node names once; native calls then use indexed handles.
    pub fn prepare(
        sources: &impl SourceResolver,
        binding: &ModelBehaviorBinding,
        preview: &ModelPreview,
    ) -> Result<Self> {
        binding.validate()?;
        preview.validate()?;
        let module =
            symphonia_script::compiler::compile(&binding.module, sources, &native_declarations())?;
        requirements! {
            "model behavior requires `script model;`" => module.kind == ScriptKind::Model;
            "model behavior has unsupported assets" => module.program.assets().is_empty();
        }
        let authored = module
            .program
            .authored()
            .context("expected an authored model behavior")?;
        ensure!(
            authored.texts.is_empty(),
            "model behavior cannot display messages"
        );
        let name = format!("{}::{}", binding.module, binding.function);
        let function = authored
            .functions
            .iter()
            .find(|f| f.name == name)
            .with_context(|| format!("missing model behavior function {name}"))?;
        ensure!(
            !function.is_task && function.results == 0 && function.parameters == 0,
            "model behavior must be a parameterless synchronous function without a result"
        );
        let primary = &preview.parts[0].scene.bone_names;
        let names = node_names(primary);
        let keys: BTreeMap<_, _> = occurrences(primary).zip(&names).collect();
        let mut named = BTreeMap::<_, Vec<Node>>::new();
        for (part, model) in preview.parts.iter().enumerate() {
            if model.attached_to.is_some() {
                continue;
            }
            for (bone, id) in occurrences(&model.scene.bone_names).enumerate() {
                if let Some(key) = keys.get(&id) {
                    named.entry(*key).or_default().push(Node {
                        part: part.try_into()?,
                        bone: bone.try_into()?,
                    });
                }
            }
        }
        let nodes = authored
            .strings
            .iter()
            .map(|name| named.remove(name).unwrap_or_default())
            .collect();
        let entry = function.entry;
        Ok(Self {
            program: Arc::new(module.program),
            entry,
            nodes,
            elevation: preview.elevation,
        })
    }

    /// Fresh output prevents prior conditions leaking between instances or ticks.
    pub fn evaluate(&self, flags: impl Fn(u16) -> bool) -> Result<PoseOverrides> {
        let mut host = ModelHost {
            behavior: self,
            names: &self
                .program
                .authored()
                .context("expected authored model behavior")?
                .strings,
            flags: &flags,
            pose: Default::default(),
        };
        let mut vm = Vm::new(self.program.clone(), self.entry)?;
        let outcome = vm
            .run(&mut host, &mut Memory::default(), INSTRUCTION_BUDGET)
            .map_err(|error| {
                let location = self.program.authored().and_then(|m| {
                    m.locations
                        .range(..=error.pc)
                        .next_back()
                        .map(|(_, location)| location)
                });
                match location {
                    Some(location) => anyhow::anyhow!(
                        "{}:{}:{}: {error}",
                        location.file,
                        location.line,
                        location.column
                    ),
                    None => anyhow::anyhow!(error),
                }
            })?;
        requirements!("model behavior unexpectedly suspended" =>
            matches!(outcome.event, RunEvent::Halted)
        );
        Ok(host.pose)
    }
}

#[cfg(test)]
mod tests;
