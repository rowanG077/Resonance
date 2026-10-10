use crate::scenario;
use std::{collections::BTreeMap, sync::Arc};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Width {
    S8,
    S16,
    S32,
}
impl Width {
    pub const fn bytes(self) -> usize {
        match self {
            Self::S8 => 1,
            Self::S16 => 2,
            Self::S32 => 4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Managed(crate::managed::Instruction),
    Push(i32),
    Asset(u32),
    Load(u16, Width),
    Argument,
    Calculate(u8),
    Jump(u32),
    Call(u32),
    Return,
    BranchFalse(u32),
    Native(u8),
    End,
    LoadState(u16),
    StoreState(u16),
    LoadLocal(u16),
    StoreLocal(u16),
    LoadLocalIndexed { base: u16, len: u16 },
    StoreLocalIndexed { base: u16, len: u16 },
    Pop,
    ArgumentValues(u16),
    BranchFalseStack(u32),
    CallFunction(u16),
    SpawnFunction(u16),
    JoinTask { results: u16 },
    ReturnValues(u16),
    Unary(crate::authored::UnaryOp),
    Binary(crate::authored::BinaryOp),
    Convert(crate::authored::Conversion),
}

/// Immutable, validated code shared by all instances of an event resource.
#[derive(Debug, Clone)]
pub struct Program {
    entry: u32,
    events: BTreeMap<(u32, u32), u32>,
    code: Arc<BTreeMap<u32, scenario::Instruction>>,
    auxiliary: Vec<u8>,
    authored: Option<crate::authored::Module>,
}

#[derive(Debug, Error)]
pub enum ProgramError {
    #[error(transparent)]
    Decode(#[from] scenario::Error),
    #[error("invalid SymphoniaScript: {0}")]
    Invalid(String),
}

impl scenario::Analysis {
    /// Admit the same executable instructions as the VM without materializing a Program.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProgramError> {
        // Header/code PCs are 16-bit word offsets; bound analysis allocations.
        if bytes.len() > 4 * 1024 * 1024 {
            return Err(ProgramError::Invalid("resource exceeds 4 MiB".into()));
        }
        let analysis = scenario::analyze(bytes)?;
        analysis.check_instructions()?;
        Ok(analysis)
    }

    pub(crate) fn check_instructions(&self) -> Result<(), ProgramError> {
        let invalid = |message: String| ProgramError::Invalid(message);
        if self.has_errors() {
            return Err(invalid(
                self.diagnostics
                    .iter()
                    .filter(|d| d.severity == scenario::Severity::Error)
                    .map(|d| d.message.as_str())
                    .collect::<Vec<_>>()
                    .join("; "),
            ));
        }
        let header = self.header;
        // The registry is an overlay, not a prefix defining code boundaries.
        // Some valid resources use code_base=0 and execute words in that view.
        if header.auxiliary_words != 0
            && (header.auxiliary_offset() < header.code_base()
                || header.auxiliary_offset() > self.data.len())
        {
            return Err(invalid("invalid auxiliary offset".into()));
        }
        for (&pc, instruction) in self.instructions.iter() {
            instruction.operation()?;
            if instruction
                .successors()
                .any(|target| !self.instructions.contains_key(&target))
            {
                return Err(invalid(format!(
                    "instruction at PC {pc:#x} targets operand data"
                )));
            }
        }
        for record in self.records.iter().filter(|r| r.active()) {
            if !self.instructions.contains_key(&record.pc) {
                return Err(invalid("invalid event entry".into()));
            }
        }
        if !self
            .instructions
            .contains_key(&u32::from(header.default_pc))
        {
            return Err(invalid("invalid default entry".into()));
        }
        Ok(())
    }
}

impl Program {
    pub fn decode(bytes: &[u8]) -> Result<Self, ProgramError> {
        Self::decode_with_analysis(bytes).map(|(program, _)| program)
    }

    /// Decode a runtime program and retain the same instruction analysis for source tools.
    pub fn decode_with_analysis(bytes: &[u8]) -> Result<(Self, scenario::Analysis), ProgramError> {
        let analysis = scenario::Analysis::decode(bytes)?;
        let header = analysis.header;
        let mut events = BTreeMap::new();
        for record in analysis.records.iter().filter(|r| r.active()) {
            // Lookup scans the resource table in order. Retail skits contain
            // duplicate keys; the first entry remains the reachable one.
            events.entry((record.kind, record.key)).or_insert(record.pc);
        }
        let entry = u32::from(header.default_pc);
        let program = Self {
            entry,
            events,
            code: Arc::clone(&analysis.instructions),
            auxiliary: if header.auxiliary_words == 0 {
                vec![]
            } else {
                bytes[header.auxiliary_offset()..].to_vec()
            },
            authored: None,
        };
        Ok((program, analysis))
    }

    /// PCs in authored modules are instruction indices, independent of legacy bytes.
    pub fn from_authored(module: crate::authored::Module) -> Result<Self, ProgramError> {
        let invalid = |message: &str| ProgramError::Invalid(message.into());
        if module.functions.is_empty() && !module.code.is_empty() {
            return Err(invalid(
                "authored module has instructions without functions",
            ));
        }
        let entry = module.functions.first().map_or(0, |first| first.entry);
        if let Some(managed) = &module.managed {
            managed.graph.check().map_err(ProgramError::Invalid)?;
            if !managed.graph.contains(managed.result) {
                return Err(invalid("managed result references a missing type"));
            }
        }
        if module.assets.iter().enumerate().any(|(index, asset)| {
            asset.index as usize != index
                || asset.kind.is_empty()
                || asset.path.is_empty()
                || asset.path.starts_with('/')
                || asset
                    .path
                    .split('/')
                    .any(|part| part.is_empty() || matches!(part, "." | ".."))
        }) {
            return Err(invalid("invalid authored asset bank"));
        }
        if module.strings.len() > i32::MAX as usize
            || module
                .strings
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                != module.strings.len()
        {
            return Err(invalid(
                "authored strings must have unique, representable indices",
            ));
        }
        let mut state_names = std::collections::BTreeSet::new();
        for state in &module.states {
            if state.name.is_empty()
                || !state_names.insert(&state.name)
                || !state.accepts(state.initial)
            {
                return Err(invalid("invalid or duplicate persistent state declaration"));
            }
            if let crate::authored::ValueLayout::Scalar(crate::authored::Type::Asset(kind)) =
                state.layout
            {
                if !module
                    .assets
                    .get(state.initial as usize)
                    .is_some_and(|asset| asset.kind == kind)
                {
                    return Err(invalid(
                        "persistent asset default is absent from the program bank",
                    ));
                }
            }
        }
        let valid_pc = |pc: u32| (pc as usize) < module.code.len();
        let graph = module.managed.as_ref().map(|m| m.graph.as_ref());
        let mut entries = std::collections::BTreeSet::new();
        let mut names = std::collections::BTreeSet::new();
        for function in &module.functions {
            let slots = function
                .parameter_layout
                .validated_slots(graph)
                .map_err(ProgramError::Invalid)?;
            if !valid_pc(function.entry)
                || function.parameters > function.locals
                || slots != Some(usize::from(function.parameters))
                || usize::from(function.locals) > crate::authored::LOCAL_SLOT_LIMIT
                || usize::from(function.results) > crate::authored::VALUE_SLOT_LIMIT
                || function.parameters > 64
                || !entries.insert(function.entry)
                || !names.insert(&function.name)
            {
                return Err(invalid(
                    "invalid, duplicate, or oversized authored function",
                ));
            }
        }
        crate::authored::validate_natives(&module.natives).map_err(ProgramError::Invalid)?;
        let natives: std::collections::BTreeSet<_> =
            module.natives.iter().map(|native| native.opcode).collect();
        for (&index, template) in &module.templates {
            use crate::authored::{MAX_MESSAGE_ARGUMENTS, MessagePart, Type};
            let mut parameters = std::collections::BTreeSet::new();
            if index as usize >= module.texts.len()
                || template.parameters.len() > MAX_MESSAGE_ARGUMENTS
                || template.parameters.iter().any(|parameter| {
                    !matches!(parameter.ty, Type::I32 | Type::TextReference { .. })
                        || !parameters.insert(&parameter.name)
                })
                || template.parts.iter().any(|part| matches!(part, MessagePart::Argument(index) if usize::from(*index) >= template.parameters.len()))
            {
                return Err(invalid("invalid authored message template"));
            }
        }
        for (pc, op) in module.code.iter().enumerate() {
            match *op {
                Op::Asset(index) if (index as usize) >= module.assets.len() => {
                    return Err(invalid("authored asset references a missing declaration"));
                }
                Op::Managed(op) => {
                    use crate::managed::Instruction::*;
                    let managed = module
                        .managed
                        .as_ref()
                        .ok_or_else(|| invalid("managed instruction lacks its type graph"))?;
                    let valid = match op {
                        Literal(index) => (index as usize) < managed.literals.len(),
                        Record(index) => (index as usize) < managed.records.len(),
                        ReadPath { local, path } | WritePath { local, path } => {
                            usize::from(local) < crate::authored::LOCAL_SLOT_LIMIT
                                && managed.paths.get(path as usize).is_some_and(|path| {
                                    use crate::managed::{PathStep, Selector};
                                    path.iter().all(|step| match step {
                                        PathStep::Project(ty) => managed.graph.contains(*ty),
                                        PathStep::Member(Selector::Index(slot)) => {
                                            usize::from(*slot) < crate::authored::LOCAL_SLOT_LIMIT
                                        }
                                        PathStep::Member(Selector::Field(_)) => true,
                                    })
                                })
                        }
                        NumericUnary { ty, .. }
                        | NumericBinary { ty, .. }
                        | Project(ty)
                        | Construct(ty)
                        | Check(ty)
                        | Keys(ty)
                        | VariantTag(ty) => managed.graph.contains(ty),
                        _ => true,
                    };
                    if !valid {
                        return Err(invalid("managed instruction references missing metadata"));
                    }
                }
                Op::Jump(target) | Op::BranchFalseStack(target) if !valid_pc(target) => {
                    return Err(invalid("authored jump targets missing instruction"));
                }
                Op::CallFunction(index) | Op::SpawnFunction(index)
                    if usize::from(index) >= module.functions.len() =>
                {
                    return Err(invalid("authored call targets missing function"));
                }
                Op::SpawnFunction(index) if !module.functions[usize::from(index)].is_task => {
                    return Err(invalid("spawn targets a synchronous function"));
                }
                Op::LoadState(index) | Op::StoreState(index)
                    if usize::from(index) >= module.states.len() =>
                {
                    return Err(invalid(
                        "persistent state instruction targets missing declaration",
                    ));
                }
                Op::Native(opcode) if !natives.contains(&opcode) => {
                    return Err(invalid("authored native lacks declaration"));
                }
                Op::Load(..)
                | Op::Argument
                | Op::Calculate(_)
                | Op::Call(_)
                | Op::Return
                | Op::BranchFalse(_) => {
                    return Err(invalid("legacy instruction in authored module"));
                }
                _ => {}
            }
            if pc + 1 == module.code.len()
                && !matches!(op, Op::End | Op::ReturnValues(_) | Op::Jump(_))
            {
                return Err(invalid("authored code falls past module end"));
            }
        }
        if module.locations.keys().any(|pc| !valid_pc(*pc)) {
            return Err(invalid("source location targets missing instruction"));
        }
        Ok(Self {
            entry,
            events: BTreeMap::new(),
            code: Arc::default(),
            auxiliary: Vec::new(),
            authored: Some(module),
        })
    }

    pub fn authored(&self) -> Option<&crate::authored::Module> {
        self.authored.as_ref()
    }
    pub fn entry(&self) -> u32 {
        self.entry
    }
    pub fn event(&self, kind: u32, key: u32) -> Option<u32> {
        self.events.get(&(kind, key)).copied()
    }
    #[inline]
    pub fn instruction(&self, pc: u32) -> Option<(Op, u32)> {
        if let Some(module) = &self.authored {
            return module.code.get(pc as usize).copied().map(|op| (op, pc + 1));
        }
        let i = self.code.get(&pc)?;
        Some((i.executable(), i.end_pc()))
    }
    /// Specialize a native call with a known result consumer, preserving all PCs.
    pub fn specialize_native(&mut self, from: u8, to: u8, suffix: &[Op]) {
        let sites: Vec<_> = self
            .code
            .iter()
            .filter_map(|(&pc, i)| {
                if i.executable() != Op::Native(from) {
                    return None;
                }
                let mut next = i.end_pc();
                for expected in suffix {
                    let (actual, after) = self.instruction(next)?;
                    if actual != *expected {
                        return None;
                    }
                    next = after;
                }
                Some(pc)
            })
            .collect();
        for pc in sites {
            Arc::make_mut(&mut self.code).get_mut(&pc).unwrap().operand = i32::from(to);
        }
    }
    /// Decode identifiers from the resource's auxiliary table into host text.
    pub fn string(&self, index: u16) -> Option<std::borrow::Cow<'_, str>> {
        if let Some(module) = &self.authored {
            return module
                .strings
                .get(usize::from(index))
                .map(|s| s.as_str().into());
        }
        let offset = usize::from(index) * 4;
        let start =
            u32::from_be_bytes(self.auxiliary.get(offset..offset + 4)?.try_into().ok()?) as usize;
        let bytes = self.auxiliary.get(start..)?;
        let bytes = &bytes[..bytes.iter().position(|b| *b == 0)?];
        let (text, _, invalid) = encoding_rs::SHIFT_JIS.decode(bytes);
        (!invalid).then_some(text)
    }
}
