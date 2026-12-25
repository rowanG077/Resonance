//! Lossless decoder, assembler, disassembler, and verifier for scenario blobs.

// All narrowing conversions below follow explicit VM-width range checks.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::too_many_lines
)]

use crate::{Op, Width};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use thiserror::Error;
pub mod calls;

/// Maximum original-VM resource size admitted by the loader and source tools.
pub const BINARY_LIMIT: usize = 4 * 1024 * 1024;

/// The first sixteen VM words are temporaries. Story globals start after them
/// and end at the field-local memory boundary.
pub const STORY_GLOBALS: std::ops::Range<u16> = 0x40..0x400;
pub const STORY_GLOBAL_COUNT: u16 = (STORY_GLOBALS.end - STORY_GLOBALS.start) / 4;

/// Byte address of a known persistent script global in VM memory.
pub const fn known_global_address(id: symphonia_constants::GlobalId) -> u16 {
    assert!(id.raw() < STORY_GLOBAL_COUNT);
    STORY_GLOBALS.start + id.raw() * 4
}

pub fn global_address(index: i64) -> Option<u16> {
    let index = u16::try_from(index).ok()?;
    (index < STORY_GLOBAL_COUNT).then(|| STORY_GLOBALS.start + index * 4)
}

pub fn global_index(address: i32) -> Option<i32> {
    let address = u16::try_from(address).ok()?;
    (STORY_GLOBALS.contains(&address) && address.is_multiple_of(4))
        .then(|| i32::from((address - STORY_GLOBALS.start) / 4))
}

const UNUSED_PROCEDURES: &[u8] = &[0x05, 0x06, 0x07, 0x08, 0x09, 0x5b, 0xef];

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum Error {
    #[error("scenario blob is shorter than its 8-byte header")]
    ShortHeader,
    #[error("line {line}: {message}")]
    Source { line: usize, message: String },
    #[error("source is missing .code_base")]
    MissingCodeBase,
    #[error(".code_base does not match the first serialized header word (0x{actual:04X})")]
    CodeBaseMismatch { actual: u16 },
    #[error("slice 0x{offset:X}:0x{end:X} exceeds input size 0x{length:X}")]
    SliceOutOfRange {
        offset: usize,
        end: usize,
        length: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Header {
    pub code_base_words: u16,
    pub default_pc: u16,
    pub auxiliary_words: u16,
    pub registry_count: u16,
}

impl Header {
    #[must_use]
    pub const fn code_base(self) -> usize {
        self.code_base_words as usize * 2
    }

    #[must_use]
    pub const fn auxiliary_offset(self) -> usize {
        self.auxiliary_words as usize * 2
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryRecord {
    pub index: usize,
    pub kind: u32,
    pub key: u32,
    pub pc: u32,
    pub offset: usize,
}

impl RegistryRecord {
    #[must_use]
    pub const fn active(self) -> bool {
        // Actor interactions, region triggers, and explicitly spawned events.
        self.kind <= 2
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<usize>,
}

impl Diagnostic {
    fn error(code: &'static str, message: impl Into<String>, offset: Option<usize>) -> Self {
        Self {
            severity: Severity::Error,
            code,
            message: message.into(),
            offset,
        }
    }

    fn warning(code: &'static str, message: impl Into<String>, offset: Option<usize>) -> Self {
        Self {
            severity: Severity::Warning,
            code,
            message: message.into(),
            offset,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Warning,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Fallthrough,
    Jump,
    Call,
    Branch,
    Return,
    Stop,
}

/// One decoded wordcode instruction. The encoding preserves literal widths
/// and distinguishes opaque retained words from executable operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Instruction {
    pub pc: u32,
    pub offset: usize,
    pub encoding: &'static Encoding,
    /// Zero for instructions whose encoding has no operand.
    pub operand: i32,
}

impl Instruction {
    pub const fn end_pc(&self) -> u32 {
        self.pc + (self.encoding.size() / 2) as u32
    }

    pub const fn end_offset(&self) -> usize {
        self.offset + self.encoding.size()
    }

    pub fn target(&self) -> Option<u32> {
        matches!(
            self.encoding.control,
            Control::Jump | Control::Call | Control::Branch
        )
        .then_some(self.operand as u32)
    }

    pub(crate) fn successors(&self) -> impl Iterator<Item = u32> + Clone {
        let next = matches!(
            self.encoding.control,
            Control::Fallthrough | Control::Call | Control::Branch
        )
        .then(|| self.end_pc());
        self.target().into_iter().chain(next)
    }

    pub fn operation(&self) -> Result<Op, crate::ProgramError> {
        if self.encoding.is_raw() {
            return Err(crate::ProgramError::Invalid(format!(
                "undecoded instruction at PC {:#x}",
                self.pc
            )));
        }
        if self.encoding.opcode == Opcode::Calculate && !known_calculator(self.operand as u8) {
            return Err(crate::ProgramError::Invalid(format!(
                "unsupported instruction at PC {:#x}",
                self.pc
            )));
        }
        Ok(self.executable())
    }

    /// Program admission has already rejected opaque words and unknown calculators.
    #[inline]
    pub(crate) fn executable(&self) -> Op {
        let n = self.operand;
        match self.encoding.opcode {
            Opcode::Push => Op::Push(n),
            Opcode::Asset => Op::Asset(n as u32),
            Opcode::Load(width) => Op::Load(n as u16, width),
            Opcode::Argument => Op::Argument,
            Opcode::Calculate => Op::Calculate(n as u8),
            Opcode::Native => Op::Native(n as u8),
            Opcode::Jump => Op::Jump(n as u32),
            Opcode::Call => Op::Call(n as u32),
            Opcode::Return => Op::Return,
            Opcode::BranchFalse => Op::BranchFalse(n as u32),
            Opcode::End => Op::End,
            Opcode::Raw(_) => unreachable!("opaque word in executable program"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BasicBlock {
    pub start_pc: u32,
    pub end_pc: u32,
    pub instruction_pcs: Vec<u32>,
    pub successors: Vec<u32>,
}

#[derive(Debug, Clone)]
pub struct Analysis {
    pub data: Arc<[u8]>,
    /// Encoding of text spans in this binary's auxiliary section.
    pub text_encoding: crate::message::TextEncoding,
    pub header: Header,
    pub records: Vec<RegistryRecord>,
    pub instructions: Arc<BTreeMap<u32, Instruction>>,
    pub roots: BTreeSet<u32>,
    pub labels: BTreeSet<u32>,
    pub diagnostics: Vec<Diagnostic>,
}

impl Analysis {
    #[must_use]
    pub fn code_end(&self) -> usize {
        let auxiliary = self.header.auxiliary_offset();
        if self.header.code_base() < auxiliary && auxiliary <= self.data.len() {
            auxiliary
        } else {
            self.data.len()
        }
    }

    /// Byte offsets may address data before code or the second byte of a word.
    pub fn at_offset(&self, offset: usize) -> Option<&Instruction> {
        let relative = offset.checked_sub(self.header.code_base())?;
        if !relative.is_multiple_of(2) {
            return None;
        }
        self.instructions.get(&u32::try_from(relative / 2).ok()?)
    }

    /// Test a byte range, including ranges beginning inside an instruction.
    pub fn overlaps_code(&self, range: std::ops::Range<usize>) -> bool {
        let Some(end) = range.end.checked_sub(self.header.code_base() + 1) else {
            return false;
        };
        let last = u32::try_from(end / 2).unwrap_or(u32::MAX);
        !range.is_empty()
            && self
                .instructions
                .range(..=last)
                .next_back()
                .is_some_and(|(_, i)| i.end_offset() > range.start)
    }

    /// Recover canonical disabled wordcode between live blocks for source tools.
    /// This edits the analysis view only, leaving a shared runtime program intact.
    pub fn recover_retained(&mut self) -> BTreeSet<u32> {
        let base = self.header.code_base();
        let end = self.code_end();
        let mut offset = base.max(8 + self.records.len() * 12);
        let code = Arc::make_mut(&mut self.instructions);
        let mut retained = BTreeSet::new();
        while offset + 2 <= end {
            let pc = ((offset - base) / 2) as u32;
            if let Some((_, i)) = code
                .range(..=pc)
                .next_back()
                .filter(|(_, i)| pc < i.end_pc())
            {
                offset = i.end_offset();
                continue;
            }
            let (i, diagnostics) = decode_instruction(&self.data, self.header, pc, end);
            if diagnostics.is_empty() && code.range(pc..i.end_pc()).next().is_none() {
                offset = i.end_offset();
                code.insert(pc, i);
                retained.insert(pc);
            } else {
                offset += 2;
            }
        }
        let invalid: Vec<_> = retained
            .iter()
            .copied()
            .filter(|pc| {
                code[pc]
                    .target()
                    .is_some_and(|target| !code.contains_key(&target))
            })
            .collect();
        for pc in invalid {
            code.remove(&pc);
            retained.remove(&pc);
        }
        retained
    }

    /// Native messages in this resource's auxiliary table.
    pub fn messages(&self) -> Result<Vec<crate::message::Message>, crate::message::MessageError> {
        if self.header.auxiliary_words == 0 {
            return Ok(Vec::new());
        }
        let region = self
            .data
            .get(self.header.auxiliary_offset()..)
            .ok_or(crate::message::MessageError::Table)?;
        crate::message::parse_with_encoding(region, self.text_encoding)
    }

    #[must_use]
    pub fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|item| item.severity == Severity::Error)
    }

    #[must_use]
    pub fn basic_blocks(&self) -> Vec<BasicBlock> {
        self.basic_blocks_with_starts([])
    }

    /// Additional block starts let source analysis retain disabled code as
    /// separate regions without adding any executable task or event.
    pub fn basic_blocks_with_starts(
        &self,
        starts: impl IntoIterator<Item = u32>,
    ) -> Vec<BasicBlock> {
        let mut leaders: BTreeSet<_> = self
            .roots
            .iter()
            .copied()
            .chain(starts)
            .filter(|pc| self.instructions.contains_key(pc))
            .collect();
        for instruction in self.instructions.values() {
            if instruction.encoding.control != Control::Fallthrough {
                leaders.extend(
                    instruction
                        .successors()
                        .filter(|pc| self.instructions.contains_key(pc)),
                );
            }
        }

        let mut blocks = Vec::with_capacity(leaders.len());
        let mut leaders = leaders.into_iter().peekable();
        while let Some(start_pc) = leaders.next() {
            let mut instruction_pcs = Vec::new();
            let mut end_pc = start_pc;
            for (&pc, instruction) in self.instructions.range(start_pc..) {
                if end_pc != pc || leaders.peek() == Some(&pc) {
                    break;
                }
                instruction_pcs.push(pc);
                end_pc = instruction.end_pc();
                if instruction.encoding.control != Control::Fallthrough {
                    break;
                }
            }
            let terminal =
                &self.instructions[instruction_pcs.last().expect("validated block start")];
            let successors = if terminal.encoding.control != Control::Fallthrough
                || self.instructions.contains_key(&end_pc)
            {
                terminal.successors().collect()
            } else {
                Vec::new()
            };
            blocks.push(BasicBlock {
                start_pc,
                end_pc,
                instruction_pcs,
                successors,
            });
        }
        blocks
    }

    #[must_use]
    pub fn summary(&self) -> AnalysisSummary<'_> {
        AnalysisSummary {
            size: self.data.len(),
            header: HeaderSummary {
                code_base_words: self.header.code_base_words,
                code_base: self.header.code_base(),
                default_pc: self.header.default_pc,
                auxiliary_words: self.header.auxiliary_words,
                auxiliary_offset: self.header.auxiliary_offset(),
                registry_count: self.header.registry_count,
            },
            active_records: self
                .records
                .iter()
                .filter(|record| record.active())
                .collect(),
            roots: self.roots.iter().copied().collect(),
            instruction_count: self.instructions.len(),
            cfg: self.basic_blocks(),
            diagnostics: &self.diagnostics,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct HeaderSummary {
    code_base_words: u16,
    code_base: usize,
    default_pc: u16,
    auxiliary_words: u16,
    auxiliary_offset: usize,
    registry_count: u16,
}

#[derive(Debug, Serialize)]
pub struct AnalysisSummary<'a> {
    size: usize,
    header: HeaderSummary,
    active_records: Vec<&'a RegistryRecord>,
    roots: Vec<u32>,
    instruction_count: usize,
    cfg: Vec<BasicBlock>,
    diagnostics: &'a [Diagnostic],
}

fn be_u16(data: &[u8], offset: usize) -> Option<u16> {
    data.get(offset..offset + 2)
        .map(|bytes| u16::from_be_bytes([bytes[0], bytes[1]]))
}

fn be_u32(data: &[u8], offset: usize) -> Option<u32> {
    data.get(offset..offset + 4)
        .map(|bytes| u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

pub fn parse_header(data: &[u8]) -> Result<Header, Error> {
    if data.len() < 8 {
        return Err(Error::ShortHeader);
    }
    Ok(Header {
        code_base_words: be_u16(data, 0).expect("checked length"),
        default_pc: be_u16(data, 2).expect("checked length"),
        auxiliary_words: be_u16(data, 4).expect("checked length"),
        registry_count: be_u16(data, 6).expect("checked length"),
    })
}

fn parse_records(data: &[u8], header: Header) -> (Vec<RegistryRecord>, Vec<Diagnostic>) {
    let mut records = Vec::new();
    let mut diagnostics = Vec::new();
    for index in 0..usize::from(header.registry_count) {
        let offset = 8 + index * 12;
        if offset + 12 > data.len() {
            diagnostics.push(Diagnostic::error(
                "truncated-registry",
                format!("registry record {index} extends beyond the blob"),
                Some(offset),
            ));
            break;
        }
        records.push(RegistryRecord {
            index,
            kind: be_u32(data, offset).expect("checked length"),
            key: be_u32(data, offset + 4).expect("checked length"),
            pc: be_u32(data, offset + 8).expect("checked length"),
            offset,
        });
    }
    (records, diagnostics)
}

fn known_procedure(opcode: u8) -> bool {
    (1..=0xf4).contains(&opcode) && !UNUSED_PROCEDURES.contains(&opcode)
}

fn known_calculator(opcode: u8) -> bool {
    crate::semantics::calculator(opcode).is_some()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Operand {
    None,
    I8,
    I16,
    I32,
    U8,
    U16,
    Raw8,
    Raw16,
}
impl Operand {
    fn domain(self) -> Option<(u32, bool)> {
        let bits = match self {
            Self::None => return None,
            Self::I8 | Self::U8 | Self::Raw8 => 8,
            Self::I16 | Self::U16 | Self::Raw16 => 16,
            Self::I32 => 32,
        };
        Some((bits, matches!(self, Self::I8 | Self::I16 | Self::I32)))
    }
    const fn size(self) -> usize {
        match self {
            Self::Raw8 => 1,
            Self::I16 | Self::U16 => 4,
            Self::I32 => 6,
            _ => 2,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Encoding {
    pub mnemonic: &'static str,
    word: u16,
    mask: u16,
    operand: Operand,
    opcode: Opcode,
    pub control: Control,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Opcode {
    Asset,
    Push,
    Load(Width),
    Argument,
    Calculate,
    Native,
    Jump,
    Call,
    Return,
    BranchFalse,
    End,
    Raw(Control),
}

const fn encoding(
    mnemonic: &'static str,
    word: u16,
    mask: u16,
    operand: Operand,
    opcode: Opcode,
) -> Encoding {
    let control = match opcode {
        Opcode::Jump => Control::Jump,
        Opcode::Call => Control::Call,
        Opcode::Return => Control::Return,
        Opcode::BranchFalse => Control::Branch,
        Opcode::End => Control::Stop,
        Opcode::Raw(control) => control,
        _ => Control::Fallthrough,
    };
    Encoding {
        mnemonic,
        word,
        mask,
        operand,
        opcode,
        control,
    }
}
// Only linked source programs have an asset bank. Never accept this as a retail opcode.
pub(crate) const ASSET: Encoding = encoding("asset", 0, 0, Operand::U16, Opcode::Asset);

const RAW_WORD: Encoding = encoding(
    ".word",
    0,
    0,
    Operand::Raw16,
    Opcode::Raw(Control::Fallthrough),
);
const MISSING_WORD: Encoding = encoding(".word", 0, 0, Operand::Raw16, Opcode::Raw(Control::Stop));
static ENCODINGS: &[Encoding] = {
    use Opcode::*;
    use Operand::*;
    &[
        encoding("push.s8", 0x0000, 0xff00, I8, Push),
        encoding("push.s16", 0x0100, 0xffff, I16, Push),
        encoding("push.s32", 0x0200, 0xffff, I32, Push),
        encoding("push.u16", 0x0300, 0xffff, U16, Push),
        encoding("load.s8", 0x1000, 0xffff, U16, Load(Width::S8)),
        encoding("load.s16", 0x1100, 0xffff, U16, Load(Width::S16)),
        encoding("load.s32", 0x1200, 0xffff, U16, Load(Width::S32)),
        encoding("jump", 0x2001, 0xffff, U16, Jump),
        encoding("call", 0x2002, 0xffff, U16, Call),
        encoding("ret", 0x2003, 0xffff, None, Return),
        encoding("branch_false", 0x2004, 0xffff, U16, BranchFalse),
        encoding("end", 0x20ff, 0xffff, None, End),
        // Fixed control instructions above take priority over the native-call family.
        encoding("proc", 0x2000, 0xff00, U8, Native),
        encoding("calc", 0x3000, 0xff00, U8, Calculate),
        encoding("arg", 0x4000, 0xffff, None, Argument),
        RAW_WORD,
        encoding(".byte", 0, 0, Raw8, Raw(Control::Fallthrough)),
    ]
};
impl Encoding {
    pub fn is_raw(&self) -> bool {
        matches!(self.opcode, Opcode::Raw(_))
    }

    pub fn named(mnemonic: &str) -> Option<&'static Self> {
        ENCODINGS
            .iter()
            .find(|encoding| encoding.mnemonic == mnemonic)
    }
    /// Size before relocation, including raw byte directives.
    pub const fn size(&self) -> usize {
        self.operand.size()
    }
    /// Emit the canonical wire encoding after checking its operand width/sign.
    pub fn write(&self, number: i64, line: usize, output: &mut Vec<u8>) -> Result<(), Error> {
        let value = if let Some((bits, signed_value)) = self.operand.domain() {
            let limit = 1_i64 << (bits - u32::from(signed_value));
            let minimum = if signed_value { -limit } else { 0 };
            if !(minimum..limit).contains(&number) {
                return Err(source_error(
                    line,
                    format!(
                        "value {number} does not fit {}{bits} bits",
                        if signed_value { "signed " } else { "" }
                    ),
                ));
            }
            (i128::from(number) & ((1_i128 << bits) - 1)) as u64
        } else {
            0
        };
        match self.operand {
            Operand::Raw8 => output.push(value as u8),
            Operand::Raw16 => output.extend_from_slice(&(value as u16).to_be_bytes()),
            Operand::None => output.extend_from_slice(&self.word.to_be_bytes()),
            Operand::I8 | Operand::U8 => {
                output.extend_from_slice(&(self.word | value as u16).to_be_bytes());
            }
            Operand::I16 | Operand::U16 | Operand::I32 => {
                output.extend_from_slice(&self.word.to_be_bytes());
                output.extend_from_slice(&(value as u16).to_be_bytes());
                if matches!(self.operand, Operand::I32) {
                    // Native 32-bit immediates store their low word first.
                    output.extend_from_slice(&((value >> 16) as u16).to_be_bytes());
                }
            }
        }
        Ok(())
    }
}

fn decode_instruction(
    data: &[u8],
    header: Header,
    pc: u32,
    code_end: usize,
) -> (Instruction, Vec<Diagnostic>) {
    let offset = header.code_base().saturating_add(pc as usize * 2);
    let raw_word = |word: u16, encoding| Instruction {
        pc,
        offset,
        encoding,
        operand: i32::from(word),
    };
    let Some(word) = be_u16(data, offset).filter(|_| offset + 2 <= code_end) else {
        return (
            raw_word(0, &MISSING_WORD),
            vec![Diagnostic::error(
                "truncated-word",
                format!("PC 0x{pc:X} has no complete word"),
                Some(offset),
            )],
        );
    };
    let Some(encoding) = ENCODINGS
        .iter()
        .find(|encoding| encoding.mask != 0 && word & encoding.mask == encoding.word)
    else {
        let (code, message) = match word & 0xf000 {
            0x0000 if word & 0xff != 0 => (
                "noncanonical-literal",
                format!("literal word 0x{word:04X} has nonzero low byte"),
            ),
            0x0000 => (
                "unknown-literal-mode",
                format!("literal word 0x{word:04X} uses unknown mode"),
            ),
            0x1000 => (
                "noncanonical-load",
                format!("load word 0x{word:04X} is noncanonical"),
            ),
            0x2000 => (
                "noncanonical-procedure",
                format!("procedure word 0x{word:04X} has mode bits"),
            ),
            0x3000 => (
                "noncanonical-calculator",
                format!("calculator word 0x{word:04X} has mode bits"),
            ),
            0x4000 => (
                "noncanonical-argument",
                format!("argument word 0x{word:04X} has ignored bits"),
            ),
            _ => (
                "unknown-group",
                format!("word 0x{word:04X} uses unknown instruction group"),
            ),
        };
        return (
            raw_word(word, &RAW_WORD),
            vec![Diagnostic::warning(code, message, Some(offset))],
        );
    };
    if offset + encoding.size() > code_end {
        let index = (code_end - offset - 2) / 2;
        return (
            raw_word(word, &RAW_WORD),
            vec![Diagnostic::error(
                "truncated-operand",
                format!("instruction at PC 0x{pc:X} lacks operand word {index}"),
                Some(offset),
            )],
        );
    }
    // The wire stores the low half of a 32-bit immediate first.
    let following = |at| be_u16(data, offset + at).expect("bounded by code view");
    let operand = match encoding.operand {
        Operand::None => 0,
        Operand::I8 => i32::from(word as i8),
        Operand::U8 => i32::from(word as u8),
        Operand::I16 => i32::from(following(2) as i16),
        Operand::U16 => i32::from(following(2)),
        Operand::I32 => i32::from(following(2)) | (i32::from(following(4)) << 16),
        Operand::Raw8 | Operand::Raw16 => unreachable!(),
    };
    let opcode = (word & 0xff) as u8;
    let warning = match encoding.mnemonic {
        "proc" if !known_procedure(opcode) => Some((
            "unknown-procedure",
            format!("procedure 0x{opcode:02X} is absent from the GQSEAF registry"),
        )),
        "calc" if !known_calculator(opcode) => Some((
            "unknown-calculator",
            format!("calculator opcode 0x{opcode:02X} is not supported"),
        )),
        _ => None,
    };
    (
        Instruction {
            pc,
            offset,
            encoding,
            operand,
        },
        warning
            .into_iter()
            .map(|(code, message)| Diagnostic::warning(code, message, Some(offset)))
            .collect(),
    )
}

/// Inspect a single wordcode location, including code unreachable from the
/// resource's current event registry. This does not add an executable entry.
pub fn decode_at(data: &[u8], pc: u32) -> Result<(Instruction, Vec<Diagnostic>), Error> {
    let header = parse_header(data)?;
    let auxiliary = header.auxiliary_offset();
    let end = if header.code_base() < auxiliary && auxiliary <= data.len() {
        auxiliary
    } else {
        data.len()
    };
    Ok(decode_instruction(data, header, pc, end))
}

fn stack_requirement(instruction: &Instruction) -> (i32, Option<i32>) {
    match instruction.encoding.opcode {
        Opcode::Push | Opcode::Asset | Opcode::Load(_) => (0, Some(1)),
        Opcode::BranchFalse => (1, Some(0)),
        Opcode::Calculate => crate::semantics::calculator(instruction.operand as u8)
            .map_or((0, None), |spec| {
                (i32::from(spec.inputs), Some(i32::from(spec.stack_delta)))
            }),
        Opcode::Native | Opcode::Raw(_) => (0, None),
        _ => (0, Some(0)),
    }
}

fn analyze_stack(analysis: &mut Analysis) {
    let mut seen: HashMap<u32, Option<i32>> = HashMap::new();
    let mut work: Vec<(u32, Option<i32>)> =
        analysis.roots.iter().map(|&root| (root, Some(0))).collect();
    let mut reported: HashSet<(&'static str, u32)> = HashSet::new();
    while let Some((pc, depth)) = work.pop() {
        let Some(current) = analysis.instructions.get(&pc) else {
            continue;
        };
        if let Some(previous) = seen.get(&pc) {
            if let (Some(previous), Some(depth)) = (*previous, depth)
                && previous != depth
                && reported.insert(("stack-merge", pc))
            {
                analysis.diagnostics.push(Diagnostic::warning(
                    "stack-merge",
                    format!("PC 0x{pc:X} is reached with stack depths {previous} and {depth}"),
                    Some(current.offset),
                ));
            }
            continue;
        }
        seen.insert(pc, depth);
        let (required, delta) = stack_requirement(current);
        let next_depth = match (depth, delta) {
            (Some(depth), _) if depth < required => {
                if reported.insert(("stack-underflow", pc)) {
                    analysis.diagnostics.push(Diagnostic::warning(
                        "stack-underflow",
                        format!("PC 0x{pc:X} requires {required} value(s), depth is {depth}"),
                        Some(current.offset),
                    ));
                }
                None
            }
            (Some(depth), Some(delta)) => Some(depth + delta),
            _ => None,
        };
        work.extend(
            current
                .successors()
                .map(|successor| (successor, next_depth)),
        );
    }
}

pub fn analyze(data: &[u8]) -> Result<Analysis, Error> {
    let header = parse_header(data)?;
    let (records, diagnostics) = parse_records(data, header);
    Ok(analyze_code(data, header, records, diagnostics))
}

/// Native message controls contain headerless wordcode with a single entry at PC zero.
pub fn analyze_message(data: &[u8]) -> Result<Analysis, String> {
    if data.len() > 4096 || !data.len().is_multiple_of(2) {
        return Err("invalid message expression length".into());
    }
    let header = Header {
        code_base_words: 0,
        default_pc: 0,
        auxiliary_words: 0,
        registry_count: 0,
    };
    let analysis = analyze_code(data, header, Vec::new(), Vec::new());
    analysis.check_instructions().map_err(|e| e.to_string())?;
    Ok(analysis)
}

fn analyze_code(
    data: &[u8],
    header: Header,
    records: Vec<RegistryRecord>,
    diagnostics: Vec<Diagnostic>,
) -> Analysis {
    let mut roots = BTreeSet::from([u32::from(header.default_pc)]);
    roots.extend(
        records
            .iter()
            .filter(|record| record.active())
            .map(|record| record.pc),
    );
    let mut analysis = Analysis {
        data: data.into(),
        text_encoding: crate::message::TextEncoding::ShiftJis,
        header,
        records,
        instructions: Arc::default(),
        labels: roots.clone(),
        roots,
        diagnostics,
    };
    if header.code_base() > data.len() {
        analysis.diagnostics.push(Diagnostic::error(
            "code-base-out-of-range",
            format!(
                "code base 0x{:X} exceeds blob size 0x{:X}",
                header.code_base(),
                data.len()
            ),
            Some(0),
        ));
        return analysis;
    }
    if header.auxiliary_offset() > data.len() {
        analysis.diagnostics.push(Diagnostic::warning(
            "auxiliary-out-of-range",
            format!(
                "auxiliary offset 0x{:X} exceeds blob size",
                header.auxiliary_offset()
            ),
            Some(4),
        ));
    }
    let code_end = analysis.code_end();
    let pc_valid = |pc: u32| {
        header
            .code_base()
            .checked_add(pc as usize * 2)
            .is_some_and(|offset| offset >= header.code_base() && offset + 2 <= code_end)
    };
    for &root in &analysis.roots {
        if !pc_valid(root) {
            analysis.diagnostics.push(Diagnostic::error(
                "entry-out-of-range",
                format!("entry PC 0x{root:X} lies outside the code view"),
                None,
            ));
        }
    }
    let mut work: Vec<u32> = analysis
        .roots
        .iter()
        .copied()
        .filter(|pc| pc_valid(*pc))
        .collect();
    let instructions = Arc::get_mut(&mut analysis.instructions).expect("new instruction map");
    while let Some(pc) = work.pop() {
        if instructions.contains_key(&pc) {
            continue;
        }
        if let Some((owner, _)) = instructions
            .range(..pc)
            .next_back()
            .filter(|(_, i)| i.end_pc() > pc)
        {
            analysis.diagnostics.push(Diagnostic::warning(
                "overlapping-entry",
                format!("PC 0x{pc:X} enters operand data owned by PC 0x{owner:X}"),
                Some(header.code_base() + pc as usize * 2),
            ));
            continue;
        }
        let (decoded, decoded_diagnostics) = decode_instruction(data, header, pc, code_end);
        if let Some((owner, _)) = instructions.range(pc..decoded.end_pc()).next() {
            analysis.diagnostics.push(Diagnostic::warning(
                "overlapping-instruction",
                format!("instruction at PC 0x{pc:X} overlaps instruction at PC 0x{owner:X}"),
                Some(decoded.offset),
            ));
            continue;
        }
        let next = decoded.successors();
        if matches!(
            decoded.encoding.control,
            Control::Jump | Control::Call | Control::Branch
        ) {
            analysis.labels.extend(next.clone());
        }
        for successor in next {
            if pc_valid(successor) {
                work.push(successor);
            } else {
                analysis.diagnostics.push(Diagnostic::error(
                    "target-out-of-range",
                    format!("PC 0x{pc:X} targets out-of-range PC 0x{successor:X}"),
                    Some(decoded.offset),
                ));
            }
        }
        analysis.diagnostics.extend(decoded_diagnostics);
        instructions.insert(pc, decoded);
    }
    analyze_stack(&mut analysis);
    analysis
}

fn format_number(value: i64, bits: u32, signed_value: bool) -> String {
    if signed_value && value < 0 {
        return value.to_string();
    }
    let mask = (1_i128 << bits) - 1;
    format!(
        "0x{:0width$X}",
        i128::from(value) & mask,
        width = bits as usize / 4
    )
}

fn format_instruction(instruction: &Instruction, analysis: &Analysis) -> String {
    let encoding = instruction.encoding;
    let Some((bits, signed)) = encoding.operand.domain() else {
        return encoding.mnemonic.to_owned();
    };
    let value = i64::from(instruction.operand);
    let operand = if matches!(
        encoding.control,
        Control::Jump | Control::Call | Control::Branch
    ) && analysis.labels.contains(&(value as u32))
        && analysis.instructions.contains_key(&(value as u32))
    {
        format!("L_{:04X}", value as u32)
    } else {
        format_number(value, bits, signed)
    };
    format!("{} {operand}", encoding.mnemonic)
}

pub fn disassemble(data: &[u8]) -> Result<(String, Analysis), Error> {
    let analysis = analyze(data)?;
    let header = analysis.header;
    let mut output = String::new();
    writeln!(output, ".scenario").unwrap();
    writeln!(
        output,
        ".code_base {}",
        format_number(i64::from(header.code_base_words), 16, false)
    )
    .unwrap();
    writeln!(
        output,
        "; header: code_base=0x{:X}, default_pc=0x{:X}, auxiliary=0x{:X}, registry_scan={}",
        header.code_base(),
        header.default_pc,
        header.auxiliary_offset(),
        header.registry_count
    )
    .unwrap();
    for record in analysis.records.iter().filter(|record| record.active()) {
        writeln!(
            output,
            "; registry[{}]: kind={}, key=0x{:08X}, pc=L_{:04X}",
            record.index, record.kind, record.key, record.pc
        )
        .unwrap();
    }
    output.push('\n');
    let mut offset = 0;
    while offset < data.len() {
        if let Some(item) = analysis.at_offset(offset) {
            if analysis.labels.contains(&item.pc) {
                writeln!(output, "L_{:04X}:", item.pc).unwrap();
            }
            let rendered = format_instruction(item, &analysis);
            let raw_words = (0..item.encoding.size() / 2)
                .filter_map(|index| be_u16(data, offset + index * 2))
                .map(|word| format!("{word:04X}"))
                .collect::<Vec<_>>()
                .join(" ");
            writeln!(output, "    {rendered:<28} ; +0x{offset:06X}  {raw_words}").unwrap();
            offset += item.encoding.size();
        } else if let Some(word) = be_u16(data, offset) {
            writeln!(
                output,
                "    .word 0x{word:04X}             ; +0x{offset:06X}"
            )
            .unwrap();
            offset += 2;
        } else {
            writeln!(
                output,
                "    .byte 0x{:02X}             ; +0x{offset:06X}",
                data[offset]
            )
            .unwrap();
            offset += 1;
        }
    }
    Ok((output, analysis))
}

fn source_error(line: usize, message: impl Into<String>) -> Error {
    Error::Source {
        line,
        message: message.into(),
    }
}

fn parse_int(token: &str, line: usize) -> Result<i64, Error> {
    let (negative, unsigned) = token
        .strip_prefix('-')
        .map_or((false, token), |rest| (true, rest));
    let parsed = if let Some(hex) = unsigned
        .strip_prefix("0x")
        .or_else(|| unsigned.strip_prefix("0X"))
    {
        i64::from_str_radix(hex, 16)
    } else if let Some(octal) = unsigned
        .strip_prefix("0o")
        .or_else(|| unsigned.strip_prefix("0O"))
    {
        i64::from_str_radix(octal, 8)
    } else if let Some(binary) = unsigned
        .strip_prefix("0b")
        .or_else(|| unsigned.strip_prefix("0B"))
    {
        i64::from_str_radix(binary, 2)
    } else {
        unsigned.parse()
    };
    parsed
        .map(|value| if negative { -value } else { value })
        .map_err(|_| source_error(line, format!("invalid integer {token:?}")))
}

fn valid_label(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first == '_' || first.is_ascii_alphabetic())
        && chars.all(|character| character == '_' || character.is_ascii_alphanumeric())
}

pub fn assemble(source: &str) -> Result<Vec<u8>, Error> {
    let mut labels = HashMap::new();
    let mut fixups = Vec::new();
    let mut bytes = Vec::new();
    let mut code_base = None;
    for (index, original) in source.lines().enumerate() {
        let line = index + 1;
        let text = original.split(';').next().unwrap_or("").trim();
        if text.is_empty() {
            continue;
        }
        if let Some(name) = text.strip_suffix(':').map(str::trim) {
            if !valid_label(name) {
                return Err(source_error(line, format!("invalid label {name:?}")));
            }
            if labels.insert(name, bytes.len()).is_some() {
                return Err(source_error(line, format!("duplicate label {name:?}")));
            }
            continue;
        }
        let mut parts = text
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|part| !part.is_empty());
        let mnemonic = parts
            .next()
            .ok_or_else(|| source_error(line, "expected instruction"))?
            .to_ascii_lowercase();
        let argument = parts.next();
        if mnemonic == ".scenario" {
            if argument.is_some() {
                return Err(source_error(line, ".scenario takes no operand"));
            }
            continue;
        }
        if mnemonic == ".code_base" {
            let token = argument
                .filter(|_| parts.next().is_none())
                .ok_or_else(|| source_error(line, ".code_base takes one operand"))?;
            if code_base.is_some() {
                return Err(source_error(line, "duplicate .code_base"));
            }
            code_base = Some(
                u16::try_from(parse_int(token, line)?)
                    .map_err(|_| source_error(line, "code base is out of range"))?,
            );
            continue;
        }
        let encoding = Encoding::named(&mnemonic).ok_or_else(|| {
            source_error(line, format!("unknown mnemonic or directive {mnemonic:?}"))
        })?;
        let needs_operand = encoding.operand.domain().is_some();
        if needs_operand != argument.is_some() || parts.next().is_some() {
            let expected = if needs_operand {
                "one operand"
            } else {
                "no operand"
            };
            return Err(source_error(line, format!("{mnemonic} takes {expected}")));
        }
        if let Some(label) = argument.filter(|name| valid_label(name)) {
            fixups.push((bytes.len(), encoding, label, line));
            bytes.resize(bytes.len() + encoding.size(), 0);
        } else {
            let value = argument
                .map(|s| parse_int(s, line))
                .transpose()?
                .unwrap_or(0);
            encoding.write(value, line, &mut bytes)?;
        }
    }
    let code_base = code_base.ok_or(Error::MissingCodeBase)?;
    // Only label operands need relocation. Preserve the original encoding's
    // width, including labels used as literal operands or raw data words.
    let mut encoded = Vec::new();
    for (at, encoding, name, line) in fixups {
        let target = labels.get(name).ok_or_else(|| {
            source_error(line, format!("invalid integer {name:?} (undefined label)"))
        })?;
        let delta = target
            .checked_sub(usize::from(code_base) * 2)
            .filter(|n| n.is_multiple_of(2))
            .ok_or_else(|| {
                source_error(line, format!("label {name:?} is outside the wordcode view"))
            })?;
        encoded.clear();
        encoding.write((delta / 2) as i64, line, &mut encoded)?;
        bytes[at..at + encoded.len()].copy_from_slice(&encoded);
    }
    check_code_base(&bytes, code_base)?;
    Ok(bytes)
}

/// Check the serialized header after instruction emission and before relocations.
pub fn check_code_base(output: &[u8], code_base_words: u16) -> Result<(), Error> {
    if let Some(actual) = be_u16(output, 0).filter(|actual| *actual != code_base_words) {
        return Err(Error::CodeBaseMismatch { actual });
    }
    Ok(())
}

pub fn read_slice(data: &[u8], offset: usize, size: Option<usize>) -> Result<&[u8], Error> {
    let end = size.map_or(data.len(), |size| offset.saturating_add(size));
    if offset > data.len() || end > data.len() {
        return Err(Error::SliceOutOfRange {
            offset,
            end,
            length: data.len(),
        });
    }
    Ok(&data[offset..end])
}
