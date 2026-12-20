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

use crate::{
    Op, Width,
    semantics::{NativeProcedure, calculator},
};
use Severity::{Error as Invalid, Warning};
use std::collections::{BTreeMap, BTreeSet, HashMap};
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Header {
    pub code_base_words: u16,
    pub default_pc: u16,
    pub auxiliary_words: u16,
    pub registry_count: u16,
}

impl Header {
    fn code_end(self, size: usize) -> usize {
        let end = self.auxiliary_offset();
        if self.code_base() < end && end <= size {
            end
        } else {
            size
        }
    }

    #[must_use]
    pub const fn code_base(self) -> usize {
        self.code_base_words as usize * 2
    }

    /// Map a word PC to its resource byte offset, including registry overlays.
    #[must_use]
    pub const fn offset(self, pc: u32) -> usize {
        self.code_base()
            .saturating_add((pc as usize).saturating_mul(2))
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

impl Severity {
    fn at(
        self,
        code: &'static str,
        message: impl Into<String>,
        offset: Option<usize>,
    ) -> Diagnostic {
        Diagnostic {
            severity: self,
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

/// One decoded wordcode instruction. The encoding preserves literal widths
/// and distinguishes opaque retained words from executable operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Instruction {
    pub pc: u32,
    pub offset: usize,
    pub encoding: Encoding,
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
        use Encoding::*;
        matches!(self.encoding, Jump | Call | Branch).then_some(self.operand as u32)
    }
    fn continues(&self) -> bool {
        use Encoding::*;
        !matches!(self.encoding, Jump | Return | End | MissingWord)
    }
    pub fn falls_through(&self) -> bool {
        self.target().is_none() && self.continues()
    }
    pub(crate) fn successors(&self) -> impl Iterator<Item = u32> + Clone {
        self.target()
            .into_iter()
            .chain(self.continues().then(|| self.end_pc()))
    }

    fn record_target(&self, targets: &mut BTreeMap<u32, Vec<u32>>) {
        if let Some(target) = self.target() {
            targets.entry(target).or_default().push(self.pc);
            if self.continues() {
                targets.entry(self.end_pc()).or_default();
            }
        }
    }

    pub fn operation(&self) -> Result<Op, crate::ProgramError> {
        let why = match self.decoded() {
            Some(Op::Calculate(op)) if calculator(op).is_none() => "unsupported",
            None => "undecoded",
            Some(op) => return Ok(op),
        };
        Err(crate::ProgramError::Invalid(format!(
            "{why} instruction at PC {:#x}",
            self.pc
        )))
    }
    /// Program admission has already rejected opaque words and unknown calculators.
    #[inline]
    pub(crate) fn executable(&self) -> Op {
        self.decoded().expect("opaque word in executable program")
    }
}

// A PC counts words, including immediate operands and gaps. Allocate pages
// only for visited code. A registry can point far beyond the main routine.
const PAGE: usize = 64;
type Page<T> = Option<Box<[Option<T>; PAGE]>>;
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Words<T>(Vec<Page<T>>);

impl<T> Default for Words<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}
impl<T: Copy> Words<T> {
    pub(crate) fn get(&self, pc: u32) -> Option<&T> {
        let n = pc as usize;
        self.0.get(n / PAGE)?.as_ref()?[n % PAGE].as_ref()
    }
    pub(crate) fn slot(&mut self, pc: u32) -> &mut Option<T> {
        let n = pc as usize;
        if self.0.len() <= n / PAGE {
            self.0.resize(n / PAGE + 1, None);
        }
        &mut self.0[n / PAGE].get_or_insert_with(|| Box::new([None; PAGE]))[n % PAGE]
    }
    pub(crate) fn iter(&self) -> impl DoubleEndedIterator<Item = &T> {
        self.0
            .iter()
            .flatten()
            .flat_map(|page| page.iter().flatten())
    }
}
impl Words<Instruction> {
    // The longest instruction has two operand words. The range may
    // start inside either one, including across a page boundary.
    fn overlapping(&self, start: usize, end: usize) -> Option<&Instruction> {
        (start.saturating_sub(2)..end.min(self.0.len() * PAGE))
            .filter_map(|n| self.get(n as u32))
            .find(|i| i.end_pc() as usize > start)
    }
    pub(crate) fn after(&self, mut pc: u32, ops: &[Op]) -> Option<u32> {
        for op in ops {
            let i = self.get(pc)?;
            if i.decoded()? != *op {
                return None;
            }
            pc = i.end_pc();
        }
        Some(pc)
    }
    pub(crate) fn previous(&self, pc: u32) -> Option<&Instruction> {
        let end = pc as usize;
        self.overlapping(end.checked_sub(1)?, end)
            .filter(|i| i.end_pc() == pc)
    }
}

#[derive(Debug, Clone)]
pub struct Analysis {
    pub data: Arc<[u8]>,
    /// Encoding of text spans in this binary's auxiliary section.
    pub text_encoding: crate::message::TextEncoding,
    pub header: Header,
    pub records: Vec<RegistryRecord>,
    pub(crate) code: Arc<Words<Instruction>>,
    pub roots: BTreeSet<u32>,
    /// One entry per branch target and continuation. The list stores explicit
    /// incoming branches. A fall-through predecessor is always adjacent.
    pub(crate) targets: BTreeMap<u32, Vec<u32>>,
    pub diagnostics: Vec<Diagnostic>,
}

impl Analysis {
    #[must_use]
    pub fn code_end(&self) -> usize {
        self.header.code_end(self.data.len())
    }

    /// Only instruction starts have entries. Source tools can also admit
    /// disabled instructions here without changing the executable program.
    pub fn instruction(&self, pc: u32) -> Option<&Instruction> {
        self.code.get(pc)
    }
    pub fn operation(&self, pc: u32) -> Option<(Op, u32)> {
        let i = self.instruction(pc)?;
        Some((i.decoded()?, i.end_pc()))
    }

    pub fn instructions(&self) -> impl DoubleEndedIterator<Item = &Instruction> {
        self.code.iter()
    }

    /// Byte offsets may address data before code or the second byte of a word.
    pub fn at_offset(&self, offset: usize) -> Option<&Instruction> {
        let relative = offset.checked_sub(self.header.code_base())?;
        if !relative.is_multiple_of(2) {
            return None;
        }
        self.instruction(u32::try_from(relative / 2).ok()?)
    }

    /// Test a byte range, including ranges beginning inside an instruction.
    pub fn overlaps_code(&self, range: std::ops::Range<usize>) -> bool {
        let base = self.header.code_base();
        let start = range.start.saturating_sub(base) / 2;
        let end = range.end.saturating_sub(base).div_ceil(2);
        !range.is_empty() && self.code.overlapping(start, end).is_some()
    }

    /// Recover canonical disabled wordcode between live blocks for source tools.
    /// This edits the analysis view only, leaving a shared runtime program intact.
    pub fn recover_retained(&mut self) -> BTreeSet<u32> {
        let base = self.header.code_base();
        let end = self.code_end();
        let mut offset = base.max(8 + self.records.len() * 12);
        let code = Arc::make_mut(&mut self.code);
        let mut retained = BTreeSet::new();
        while offset + 2 <= end {
            let at = (offset - base) / 2;
            if let Some(i) = code.overlapping(at, at + 1) {
                offset = i.end_offset();
                continue;
            }
            let pc = at as u32;
            let (i, diagnostics) = decode_instruction(&self.data, self.header, pc, end);
            if diagnostics.is_none() && code.overlapping(at, i.end_pc() as usize).is_none() {
                offset = i.end_offset();
                *code.slot(pc) = Some(i);
                retained.insert(pc);
            } else {
                offset += 2;
            }
        }
        let invalid: Vec<_> = retained
            .iter()
            .copied()
            .filter(|&pc| {
                code.get(pc)
                    .unwrap()
                    .target()
                    .is_some_and(|t| code.get(t).is_none())
            })
            .collect();
        for pc in invalid {
            *code.slot(pc) = None;
            retained.remove(&pc);
        }
        // The source view has its own branch targets and continuation PCs.
        // Leave the executable roots alone.
        for &pc in &retained {
            code.get(pc).unwrap().record_target(&mut self.targets);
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

    fn is_head(&self, pc: u32) -> bool {
        self.targets.contains_key(&pc) || self.roots.contains(&pc)
    }

    /// Include task entries supplied by tools, even after initial admission.
    pub fn labels(&self) -> BTreeSet<u32> {
        self.roots
            .iter()
            .chain(self.targets.keys())
            .copied()
            .collect()
    }
    /// Stop at the next incoming edge or instruction with non-linear flow.
    /// A malformed label inside an operand is never an instruction boundary.
    pub fn block(&self, pc: u32) -> impl Iterator<Item = &Instruction> {
        std::iter::successors(self.instruction(pc), |i| {
            if !i.falls_through() || self.is_head(i.end_pc()) {
                return None;
            }
            self.instruction(i.end_pc())
        })
    }

    /// Retained runs can end at an undecoded gap without a fall-through edge.
    fn block_exits(&self, last: &Instruction) -> impl Iterator<Item = u32> {
        last.successors()
            .filter(|&pc| !last.falls_through() || self.instruction(pc).is_some())
    }

    /// Transfer functions are conservative. Once a path loses a fact, a
    /// later path cannot prove it for every predecessor. Intersect incoming
    /// states directly, visiting a block again only when facts were lost.
    pub(crate) fn memory_entries<T: Clone + Eq>(
        &self,
        mut transfer: impl FnMut(
            &mut dyn Iterator<Item = &Instruction>,
            BTreeMap<u16, T>,
        ) -> BTreeMap<u16, T>,
    ) -> BTreeMap<u32, BTreeMap<u16, T>> {
        let mut pending = self.roots.clone();
        let mut entries: BTreeMap<_, _> =
            self.roots.iter().map(|&pc| (pc, BTreeMap::new())).collect();
        while let Some(pc) = pending.pop_first() {
            let mut last = None;
            let output = transfer(
                &mut self.block(pc).inspect(|i| last = Some(*i)),
                entries[&pc].clone(),
            );
            let Some(last) = last else { continue };
            for next in self.block_exits(last) {
                if let Some(input) = entries.get_mut(&next) {
                    let before = input.len();
                    input.retain(|address, value| output.get(address) == Some(value));
                    if input.len() == before {
                        continue;
                    }
                } else {
                    entries.insert(next, output.clone());
                }
                pending.insert(next);
            }
        }
        entries
    }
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
            diagnostics.push(Invalid.at(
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

// One wire declaration defines the source operand domain, encoded length,
// disassembler spelling and VM operation. Fixed controls precede the native
// family because they reserve individual words inside its opcode range.
macro_rules! instructions {
    (@domain) => { None };
    (@domain $ty:ty) => { Some((<$ty>::BITS, <$ty>::MIN != 0)) };
    ($n:ident; $($kind:ident $mnemonic:literal $word:literal $($ty:ty)? => $op:expr;)+) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Encoding { $($kind,)+ Word, Byte, MissingWord, Asset }

        impl Encoding {
            pub fn named(name: &str) -> Option<Self> {
                match name {
                    $($mnemonic => Some(Self::$kind),)+
                    ".word" => Some(Self::Word),
                    ".byte" => Some(Self::Byte),
                    _ => None,
                }
            }
            pub const fn mnemonic(self) -> &'static str {
                match self {
                    $(Self::$kind => $mnemonic,)+
                    Self::Word | Self::MissingWord => ".word",
                    Self::Byte => ".byte",
                    Self::Asset => "asset",
                }
            }
            const fn wire(self) -> (u16, Option<(u32,bool)>) {
                match self {
                    $(Self::$kind => ($word,instructions!(@domain $($ty)?)),)+
                    Self::Byte => (0,instructions!(@domain u8)),
                    Self::Word | Self::MissingWord | Self::Asset => (0,instructions!(@domain u16)),
                }
            }
            fn decode(word: u16) -> Option<Self> {
                match word {
                    $(_ if word & Self::$kind.mask() == $word => Some(Self::$kind),)+
                    _ => None,
                }
            }
        }
        impl Instruction {
            #[inline]
            pub(crate) fn decoded(&self) -> Option<Op> {
                let $n = self.operand;
                Some(match self.encoding {
                    $(Encoding::$kind => $op,)+
                    Encoding::Asset => Op::Asset($n as u32),
                    _ => return None,
                })
            }
        }
    };
}

instructions! { n;
    Push8    "push.s8"      0x0000 i8  => Op::Push(n);
    Push16   "push.s16"     0x0100 i16 => Op::Push(n);
    Push32   "push.s32"     0x0200 i32 => Op::Push(n);
    PushU16  "push.u16"     0x0300 u16 => Op::Push(n);
    Load8    "load.s8"      0x1000 u16 => Op::Load(n as u16, Width::S8);
    Load16   "load.s16"     0x1100 u16 => Op::Load(n as u16, Width::S16);
    Load32   "load.s32"     0x1200 u16 => Op::Load(n as u16, Width::S32);
    Jump     "jump"         0x2001 u16 => Op::Jump(n as u32);
    Call     "call"         0x2002 u16 => Op::Call(n as u32);
    Return   "ret"          0x2003     => Op::Return;
    Branch   "branch_false" 0x2004 u16 => Op::BranchFalse(n as u32);
    End      "end"          0x20ff     => Op::End;
    Native   "proc"         0x2000 u8  => Op::Native(n as u8);
    Calc     "calc"         0x3000 u8  => Op::Calculate(n as u8);
    Argument "arg"          0x4000     => Op::Argument;
}

impl Encoding {
    pub fn is_raw(self) -> bool {
        matches!(self, Self::Byte | Self::Word | Self::MissingWord)
    }
    const fn mask(self) -> u16 {
        if matches!(self.wire().1, Some((8, _))) {
            0xff00
        } else {
            0xffff
        }
    }
    pub const fn size(self) -> usize {
        match (self, self.wire().1) {
            (Self::Byte, _) => 1,
            (Self::Word | Self::MissingWord, _) => 2,
            (_, Some((32, _))) => 6,
            (_, Some((16, _))) => 4,
            _ => 2,
        }
    }
    /// Emit the canonical wire encoding after checking its operand width/sign.
    pub fn write(self, number: i64, line: usize, output: &mut Vec<u8>) -> Result<(), Error> {
        let (opcode, domain) = self.wire();
        if let Some((bits, signed)) = domain {
            let limit = 1_i64 << (bits - u32::from(signed));
            let minimum = if signed { -limit } else { 0 };
            if !(minimum..limit).contains(&number) {
                let sign = if signed { "signed " } else { "" };
                return Err(source_error(
                    line,
                    format!("value {number} does not fit {sign}{bits} bits"),
                ));
            }
        }
        let mut word = |value: u16| output.extend(value.to_be_bytes());
        match (self, domain) {
            (Self::Byte, _) => output.push(number as u8),
            (Self::Word | Self::MissingWord, _) => word(number as u16),
            (_, Some((8, _))) => word(opcode | u16::from(number as u8)),
            (_, None) => word(opcode),
            (_, Some((bits, _))) => {
                word(opcode);
                word(number as u16);
                if bits == 32 {
                    word((number >> 16) as u16);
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
) -> (Instruction, Option<Diagnostic>) {
    let offset = header.offset(pc);
    let at = Some(offset);
    let instruction = |encoding, operand| Instruction {
        pc,
        offset,
        encoding,
        operand,
    };
    let Some(word) = be_u16(data, offset).filter(|_| offset + 2 <= code_end) else {
        let message = format!("PC 0x{pc:X} has no complete word");
        return (
            instruction(Encoding::MissingWord, 0),
            Some(Invalid.at("truncated-word", message, at)),
        );
    };
    let raw = || instruction(Encoding::Word, i32::from(word));
    let Some(encoding) = Encoding::decode(word) else {
        let (code, kind, reason) = match word & 0xf000 {
            0 if word & 0xff != 0 => ("noncanonical-literal", "literal ", "has nonzero low byte"),
            0 => ("unknown-literal-mode", "literal ", "uses unknown mode"),
            0x1000 => ("noncanonical-load", "load ", "is noncanonical"),
            0x2000 => ("noncanonical-procedure", "procedure ", "has mode bits"),
            0x3000 => ("noncanonical-calculator", "calculator ", "has mode bits"),
            0x4000 => ("noncanonical-argument", "argument ", "has ignored bits"),
            _ => ("unknown-group", "", "uses unknown instruction group"),
        };
        let message = format!("{kind}word 0x{word:04X} {reason}");
        return (raw(), Some(Warning.at(code, message, at)));
    };
    if offset + encoding.size() > code_end {
        let index = (code_end - offset - 2) / 2;
        let message = format!("instruction at PC 0x{pc:X} lacks operand word {index}");
        return (raw(), Some(Invalid.at("truncated-operand", message, at)));
    }
    // The wire stores the low half of a 32-bit immediate first.
    let following = |at| be_u16(data, offset + at).expect("bounded by code view");
    let operand = match encoding.wire().1 {
        None => 0,
        Some((8, true)) => i32::from(word as i8),
        Some((8, false)) => i32::from(word as u8),
        Some((16, true)) => i32::from(following(2) as i16),
        Some((16, false)) => i32::from(following(2)),
        Some((32, _)) => i32::from(following(2)) | (i32::from(following(4)) << 16),
        _ => unreachable!("unsupported instruction width"),
    };
    let decoded = instruction(encoding, operand);
    let warning = match decoded.executable() {
        Op::Native(op) if NativeProcedure::get(op).is_none() => Some(Warning.at(
            "unknown-procedure",
            format!("procedure 0x{op:02X} is absent from the GQSEAF registry"),
            at,
        )),
        Op::Calculate(op) if calculator(op).is_none() => Some(Warning.at(
            "unknown-calculator",
            format!("calculator opcode 0x{op:02X} is not supported"),
            at,
        )),
        _ => None,
    };
    (decoded, warning)
}

/// Inspect a single wordcode location, including code unreachable from the
/// resource's current event registry. This does not add an executable entry.
pub fn decode_at(data: &[u8], pc: u32) -> Result<(Instruction, Vec<Diagnostic>), Error> {
    let header = parse_header(data)?;
    let (instruction, diagnostic) =
        decode_instruction(data, header, pc, header.code_end(data.len()));
    Ok((instruction, diagnostic.into_iter().collect()))
}

fn stack_effect(instruction: &Instruction) -> Option<(i32, i32)> {
    Some(match instruction.decoded()? {
        Op::Push(_) | Op::Asset(_) | Op::Load(..) => (0, 1),
        Op::BranchFalse(_) => (1, 0),
        Op::Calculate(op) => {
            let spec = calculator(op)?;
            (spec.inputs.into(), spec.stack_delta.into())
        }
        Op::Native(_) => return None,
        _ => (0, 0),
    })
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
        code: Arc::default(),
        targets: BTreeMap::new(),
        roots,
        diagnostics,
    };
    let base = header.code_base();
    let auxiliary = header.auxiliary_offset();
    let size = data.len();
    let diagnostics = &mut analysis.diagnostics;
    if base > size {
        let message = format!("code base 0x{base:X} exceeds blob size 0x{size:X}");
        diagnostics.push(Invalid.at("code-base-out-of-range", message, Some(0)));
        return analysis;
    }
    if auxiliary > size {
        let message = format!("auxiliary offset 0x{auxiliary:X} exceeds blob size");
        diagnostics.push(Warning.at("auxiliary-out-of-range", message, Some(4)));
    }
    let code_end = header.code_end(size);
    let pc_valid = |pc: u32| (pc as usize) < (code_end - base) / 2;
    let mut work = Vec::new();
    for &pc in &analysis.roots {
        if pc_valid(pc) {
            work.push((pc, Some(0)));
        } else {
            let message = format!("entry PC 0x{pc:X} lies outside the code view");
            diagnostics.push(Invalid.at("entry-out-of-range", message, None));
        }
    }
    // Depth-first decode publishes stack warnings after structural diagnostics.
    // Once a merge disagrees its depth is unknown, preventing duplicate warnings.
    let mut depths = Words::default();
    let mut warnings = Vec::new();
    let instructions = Arc::make_mut(&mut analysis.code);
    while let Some((pc, depth)) = work.pop() {
        let at = Some(header.offset(pc));
        let index = pc as usize;
        if instructions.get(pc).is_some() {
            let known = depths.slot(pc);
            if let (Some(previous), Some(depth)) = (*known, depth)
                && previous != depth
            {
                *known = None;
                warnings.push(Warning.at(
                    "stack-merge",
                    format!("PC 0x{pc:X} is reached with stack depths {previous} and {depth}"),
                    at,
                ));
            }
            continue;
        }
        if let Some(i) = instructions.overlapping(index, index + 1) {
            let owner = i.pc;
            diagnostics.push(Warning.at(
                "overlapping-entry",
                format!("PC 0x{pc:X} enters operand data owned by PC 0x{owner:X}"),
                at,
            ));
            continue;
        }
        let (decoded, decoded_diagnostics) = decode_instruction(data, header, pc, code_end);
        if let Some(i) = instructions.overlapping(index, decoded.end_pc() as usize) {
            let owner = i.pc;
            diagnostics.push(Warning.at(
                "overlapping-instruction",
                format!("instruction at PC 0x{pc:X} overlaps instruction at PC 0x{owner:X}"),
                at,
            ));
            continue;
        }
        *depths.slot(pc) = depth;
        let depth = depth.and_then(|depth| {
            let (required, delta) = stack_effect(&decoded)?;
            if depth < required {
                warnings.push(Warning.at(
                    "stack-underflow",
                    format!("PC 0x{pc:X} requires {required} value(s), depth is {depth}"),
                    at,
                ));
                None
            } else {
                Some(depth + delta)
            }
        });
        let next = decoded.successors();
        decoded.record_target(&mut analysis.targets);
        for successor in next {
            if pc_valid(successor) {
                work.push((successor, depth));
            } else {
                diagnostics.push(Invalid.at(
                    "target-out-of-range",
                    format!("PC 0x{pc:X} targets out-of-range PC 0x{successor:X}"),
                    at,
                ));
            }
        }
        diagnostics.extend(decoded_diagnostics);
        *instructions.slot(pc) = Some(decoded);
    }
    diagnostics.extend(warnings);
    analysis
}

fn format_instruction(instruction: &Instruction, analysis: &Analysis) -> String {
    let encoding = instruction.encoding;
    let mnemonic = encoding.mnemonic();
    let Some((bits, signed)) = encoding.wire().1 else {
        return mnemonic.into();
    };
    let value = instruction.operand;
    if let Some(pc) = instruction.target()
        && analysis.is_head(pc)
        && analysis.instruction(pc).is_some()
    {
        format!("{mnemonic} L_{pc:04X}")
    } else if signed && value < 0 {
        format!("{mnemonic} {value}")
    } else {
        format!("{mnemonic} 0x{value:0width$X}", width = bits as usize / 4)
    }
}

pub fn disassemble(data: &[u8]) -> Result<(String, Analysis), Error> {
    let analysis = analyze(data)?;
    let header = analysis.header;
    let words = header.code_base_words;
    let base = header.code_base();
    let entry = header.default_pc;
    let auxiliary = header.auxiliary_offset();
    let count = header.registry_count;
    let mut output = format!(
        ".scenario\n.code_base 0x{words:04X}\n\
        ; header: code_base=0x{base:X}, default_pc=0x{entry:X}, auxiliary=0x{auxiliary:X}, registry_scan={count}\n"
    );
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
            if analysis.is_head(item.pc) {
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
        } else {
            let (directive, width) = if let Some(word) = be_u16(data, offset) {
                (format!(".word 0x{word:04X}"), 2)
            } else {
                (format!(".byte 0x{:02X}", data[offset]), 1)
            };
            writeln!(output, "    {directive}             ; +0x{offset:06X}").unwrap();
            offset += width;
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
    let unsigned = token.strip_prefix('-').unwrap_or(token);
    let radix = match unsigned.as_bytes() {
        [b'0', b'x' | b'X', ..] => 16,
        [b'0', b'o' | b'O', ..] => 8,
        [b'0', b'b' | b'B', ..] => 2,
        _ => 10,
    };
    let digits = if radix == 10 {
        unsigned
    } else {
        &unsigned[2..]
    };
    let n = i64::from_str_radix(digits, radix)
        .map_err(|_| source_error(line, format!("invalid integer {token:?}")))?;
    Ok(if token.starts_with('-') { -n } else { n })
}

pub fn assemble(source: &str) -> Result<Vec<u8>, Error> {
    use crate::authored::identifier;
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
            if !identifier(name) {
                return Err(source_error(line, format!("invalid label {name:?}")));
            }
            if labels.insert(name, bytes.len()).is_some() {
                return Err(source_error(line, format!("duplicate label {name:?}")));
            }
            continue;
        }
        let mut parts = text
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|p| !p.is_empty());
        let error = |message| source_error(line, message);
        let mnemonic = parts
            .next()
            .ok_or_else(|| error("expected instruction"))?
            .to_ascii_lowercase();
        let argument = parts.next();
        let extra = parts.next().is_some();
        let encoding = match mnemonic.as_str() {
            ".scenario" if argument.is_none() => continue,
            ".scenario" => return Err(error(".scenario takes no operand")),
            ".code_base" => {
                let token = argument
                    .filter(|_| !extra)
                    .ok_or_else(|| error(".code_base takes one operand"))?;
                if code_base.is_some() {
                    return Err(error("duplicate .code_base"));
                }
                code_base = Some(
                    u16::try_from(parse_int(token, line)?)
                        .map_err(|_| error("code base is out of range"))?,
                );
                continue;
            }
            name => Encoding::named(name).ok_or_else(|| {
                source_error(line, format!("unknown mnemonic or directive {name:?}"))
            })?,
        };
        let needs_operand = encoding.wire().1.is_some();
        if needs_operand != argument.is_some() || extra {
            let count = if needs_operand { "one" } else { "no" };
            return Err(source_error(
                line,
                format!("{mnemonic} takes {count} operand"),
            ));
        }
        if let Some(label) = argument.filter(|name| identifier(name)) {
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
