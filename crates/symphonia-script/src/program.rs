use crate::{authored, message::TextEncoding, scenario};
use std::{collections::BTreeMap, sync::Arc};
use thiserror::Error;

/// The saved width is the number of bytes occupied in scenario memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub enum Width {
    S8 = 1,
    S16 = 2,
    S32 = 4,
}
impl TryFrom<u8> for Width {
    type Error = String;
    fn try_from(bytes: u8) -> Result<Self, String> {
        match bytes {
            1 => Ok(Self::S8),
            2 => Ok(Self::S16),
            4 => Ok(Self::S32),
            _ => Err(format!("invalid script resource cell width {bytes}")),
        }
    }
}
impl From<Width> for u8 {
    fn from(width: Width) -> Self {
        width as u8
    }
}
impl Width {
    pub const fn bytes(self) -> usize {
        self as usize
    }
    /// Indexed event addresses count signed elements, not bytes.
    pub(crate) fn indexed(self, base: u16, index: i32) -> Option<u16> {
        u16::try_from(i64::from(base) + i64::from(index) * self.bytes() as i64).ok()
    }
}

/// Address an entire authored value. Indices are evaluated once, before the
/// right-hand side, and remain live across nested calls or suspension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    Local,
    State,
    /// The local holds the already scaled displacement inside the array.
    Indexed {
        offset: u16,
        bound: u16,
        state: bool,
    },
    Path(Arc<[crate::managed::PathStep]>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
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
    AuthoredNative(u16),
    CallScreen {
        opcode: u16,
        interface: Arc<authored::ScreenInterface>,
    },
    End,
    /// Storage, base slot and flattened width.
    Read(Place, u16, u16),
    Write(Place, u16, u16),
    Pop,
    ArgumentValues(u16),
    BranchFalseStack(u32),
    CallFunction(u16),
    SpawnFunction(u16),
    JoinTask {
        results: u16,
    },
    ReturnValues(u16),
    Unary(authored::UnaryOp),
    Binary(authored::BinaryOp),
    Convert(authored::Conversion),
}

/// Adjacent scenario operations at a native call. Matching observes the
/// original linked program, even when several calls are specialized together.
pub struct NativeSite<'a> {
    program: &'a Program,
    call: &'a scenario::Instruction,
}
impl NativeSite<'_> {
    pub fn follows(&self, ops: &[Op]) -> bool {
        let mut pc = self.call.pc;
        for op in ops.iter().rev() {
            let Some(i) = self.program.code.previous(pc) else {
                return false;
            };
            if i.executable() != *op {
                return false;
            }
            pc = i.pc;
        }
        true
    }
    pub fn precedes(&self, ops: &[Op]) -> bool {
        self.program.code.after(self.call.end_pc(), ops).is_some()
    }
}

/// Immutable, validated code shared by all instances of an event resource.
#[derive(Debug, Clone)]
pub struct Program {
    entry: u32,
    events: BTreeMap<(u32, u32), u32>,
    code: Arc<scenario::Words<scenario::Instruction>>,
    authored: Option<Arc<authored::Module>>,
    scenario_assets: Vec<authored::AssetDeclaration>,
    messages: Arc<[crate::message::Message]>,
}

#[derive(Debug, Error)]
pub enum ProgramError {
    #[error(transparent)]
    Decode(#[from] scenario::Error),
    #[error("invalid SymphoniaScript: {0}")]
    Invalid(String),
}

type Link<T = ()> = Result<T, ProgramError>;

fn invalid<T>(message: impl Into<String>) -> Link<T> {
    Err(ProgramError::Invalid(message.into()))
}

impl scenario::Analysis {
    /// Admit the same executable instructions as the VM without materializing a Program.
    pub fn decode(bytes: &[u8]) -> Link<Self> {
        // Header/code PCs are 16-bit word offsets; bound analysis allocations.
        if bytes.len() > scenario::BINARY_LIMIT {
            return invalid("resource exceeds 4 MiB");
        }
        let analysis = scenario::analyze(bytes)?;
        analysis.check_instructions()?;
        Ok(analysis)
    }

    pub(crate) fn check_instructions(&self) -> Link {
        if self.has_errors() {
            return invalid(
                self.diagnostics
                    .iter()
                    .filter(|d| d.severity == scenario::Severity::Error)
                    .map(|d| d.message.as_str())
                    .collect::<Vec<_>>()
                    .join("; "),
            );
        }
        let header = self.header;
        // The registry is an overlay, not a prefix defining code boundaries.
        // Some valid resources use code_base=0 and execute words in that view.
        if header.auxiliary_words != 0
            && (header.auxiliary_offset() < header.code_base()
                || header.auxiliary_offset() > self.data.len())
        {
            return invalid("invalid auxiliary offset");
        }
        for instruction in self.instructions() {
            let pc = instruction.pc;
            instruction.operation()?;
            if instruction
                .successors()
                .any(|target| self.instruction(target).is_none())
            {
                return invalid(format!("instruction at PC {pc:#x} targets operand data"));
            }
        }
        for record in self.records.iter().filter(|r| r.active()) {
            if self.instruction(record.pc).is_none() {
                return invalid("invalid event entry");
            }
        }
        if self.instruction(u32::from(header.default_pc)).is_none() {
            return invalid("invalid default entry");
        }
        Ok(())
    }
}

impl Program {
    pub fn decode(bytes: &[u8]) -> Link<Self> {
        Self::decode_with_analysis(bytes).map(|(program, _)| program)
    }

    /// Decode an imported scenario whose auxiliary text has already been normalized.
    pub fn decode_utf8(bytes: &[u8]) -> Link<Self> {
        Self::decode_with_analysis_utf8(bytes).map(|(program, _)| program)
    }

    pub fn decode_with_analysis_utf8(bytes: &[u8]) -> Link<(Self, scenario::Analysis)> {
        Self::link_scenario_with_encoding(bytes, Vec::new(), &[], TextEncoding::Utf8)
    }

    /// Decode a runtime program and retain the same instruction analysis for source tools.
    pub fn decode_with_analysis(bytes: &[u8]) -> Link<(Self, scenario::Analysis)> {
        Self::link_scenario_with_encoding(bytes, Vec::new(), &[], TextEncoding::ShiftJis)
    }

    /// Relocate asset operands before sharing the instruction graph with the VM
    /// and dependency analysis. An index is local to this program, never a selector.
    /// Resolve a source table's encoding once, while linking its dialogue and assets.
    pub fn link_scenario_with_encoding(
        bytes: &[u8],
        assets: Vec<authored::AssetDeclaration>,
        offsets: &[usize],
        encoding: TextEncoding,
    ) -> Link<(Self, scenario::Analysis)> {
        let mut analysis = scenario::Analysis::decode(bytes)?;
        analysis.text_encoding = encoding;
        for &offset in offsets {
            let instruction = analysis.at_offset(offset).copied().ok_or_else(|| {
                ProgramError::Invalid(format!("asset outside executable code at {offset:#x}"))
            })?;
            if instruction.encoding != scenario::Encoding::PushU16
                || !assets
                    .get(instruction.operand as usize)
                    .is_some_and(|a| a.index == instruction.operand as u32)
            {
                return invalid(format!("invalid asset operand at {offset:#x}"));
            }
            Arc::make_mut(&mut analysis.code)
                .slot(instruction.pc)
                .as_mut()
                .unwrap()
                .encoding = scenario::Encoding::Asset;
        }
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
            code: Arc::clone(&analysis.code),
            authored: None,
            scenario_assets: assets,
            messages: match analysis.messages() {
                Ok(messages) => messages.into(),
                // A raw auxiliary section may hold data other than a string table.
                Err(crate::message::MessageError::Table) => Arc::default(),
                Err(error) => return invalid(format!("message table: {error}")),
            },
        };
        Ok((program, analysis))
    }

    /// Only the compiler can publish authored programs. Its instruction
    /// indices start at zero and the entry function is always emitted first.
    #[cfg(feature = "compiler")]
    pub(crate) fn compiled(module: authored::Module) -> Self {
        Self {
            entry: 0,
            events: BTreeMap::new(),
            code: Arc::default(),
            authored: Some(Arc::new(module)),
            scenario_assets: Vec::new(),
            messages: Arc::default(),
        }
    }

    pub fn assets(&self) -> &[authored::AssetDeclaration] {
        self.authored
            .as_ref()
            .map_or(&self.scenario_assets, |m| &m.assets)
    }

    /// The scenario owns its dialogue and identifiers for its entire lifetime.
    pub fn messages(&self) -> &[crate::message::Message] {
        &self.messages
    }

    /// Suspended calls may keep their PCs and resource operands when only
    /// the scene's message table changes.
    pub fn same_scenario(&self, other: &Self) -> bool {
        self.authored.is_none()
            && other.authored.is_none()
            && self.entry == other.entry
            && self.events == other.events
            && self.code == other.code
            && self.scenario_assets == other.scenario_assets
            && self.messages.len() == other.messages.len()
    }

    pub fn authored(&self) -> Option<&authored::Module> {
        self.authored.as_deref()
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
            return module.code.get(pc as usize).cloned().map(|op| (op, pc + 1));
        }
        let i = self.code.get(pc)?;
        Some((i.executable(), i.end_pc()))
    }
    /// Change selected native calls, preserving all instruction addresses.
    pub fn specialize_natives(&mut self, select: impl Fn(u8, NativeSite<'_>) -> Option<u8>) {
        let changes: Vec<_> = self
            .code
            .iter()
            .filter_map(|call| {
                let Op::Native(id) = call.executable() else {
                    return None;
                };
                let new = select(
                    id,
                    NativeSite {
                        program: self,
                        call,
                    },
                )?;
                Some((call.pc, new))
            })
            .collect();
        for (pc, id) in changes {
            Arc::make_mut(&mut self.code)
                .slot(pc)
                .as_mut()
                .unwrap()
                .operand = id.into();
        }
    }
    /// Identifiers are decoded once when the program is linked.
    pub fn string(&self, index: u16) -> Option<std::borrow::Cow<'_, str>> {
        if let Some(module) = &self.authored {
            return module
                .strings
                .get(usize::from(index))
                .map(|s| s.as_str().into());
        }
        match self.messages.get(usize::from(index))?.tokens.as_slice() {
            [] => Some("".into()),
            [crate::message::Token::Text { text }] => Some(text.as_str().into()),
            _ => None,
        }
    }
}
