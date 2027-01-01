use super::{
    Definitions, Encoding, POSTFIX_PRECEDENCE, PREFIX_PRECEDENCE, Source, literal_encoding,
};
use crate::compiler::{
    Checked, Location,
    syntax::{Cursor, Kind, Token, parse_integer},
};
use std::collections::{BTreeMap, BTreeSet};

use crate::{
    Program,
    authored::AssetDeclaration,
    message::TextEncoding,
    scenario,
    semantics::{self, NativeProcedure},
};

const ENCODINGS: &[&str] = &["flags", "bound_before", "voice_archive", "flag_slot"];
fn explicit_width(width: &str) -> Option<Encoding> {
    match width {
        "s8" => Some(Encoding::Push8),
        "s16" => Some(Encoding::Push16),
        "s32" => Some(Encoding::Push32),
        "u16" => Some(Encoding::PushU16),
        _ => None,
    }
}

/// Compile readable original-VM source into a self-contained scenario resource.
/// Labels relocate branches, event PCs and auxiliary offsets after source edits.
pub fn compile(file: &str, source: &str, definitions: &Definitions) -> Checked<Vec<u8>> {
    Source::single(file, source)?
        .compile(definitions)
        .map(|(bytes, _)| bytes)
}

impl Source {
    /// Assemble an original scenario binary, including all referenced parts.
    /// Retain the message literal encoding for tools that read the binary back.
    /// The original scenario header has no field for this information.
    pub fn compile(&self, definitions: &Definitions) -> Checked<(Vec<u8>, TextEncoding)> {
        let (bytes, at, encoding) = self.assemble(definitions)?;
        scenario::Analysis::decode(&bytes).map_err(|e| at.error(e.to_string()))?;
        Ok((bytes, encoding))
    }

    pub(super) fn assemble(
        &self,
        definitions: &Definitions,
    ) -> Checked<(Vec<u8>, Location, TextEncoding)> {
        let output = self.parse(definitions, false)?;
        output.at().require(
            output.assets.is_empty(),
            "original scenario binaries cannot encode named assets",
        )?;
        let encoding = output.encoding();
        let at = output.at().clone();
        Ok((output.bytes, at, encoding))
    }

    /// Link the executable and discover dependencies from the same graph.
    pub fn compile_program(
        &self,
        definitions: &Definitions,
    ) -> Checked<(Program, scenario::Analysis)> {
        let output = self.parse(definitions, false)?;
        let at = output.at();
        let encoding = output.encoding();
        Program::link_scenario_with_encoding(
            &output.bytes,
            output.assets,
            &output.offsets,
            encoding,
        )
        .map_err(|e| at.error(e.to_string()))
    }

    fn parse<'a>(&'a self, definitions: &'a Definitions, syntax_only: bool) -> Checked<Parser<'a>> {
        Parser::new(scenario_body(&self.0)?, definitions, syntax_only)?.module()
    }

    pub(crate) fn validate_syntax(&self) -> Checked {
        self.parse(&Definitions::default(), true).map(drop)
    }
}

pub(super) fn scenario_body(tokens: &[Token]) -> Checked<Cursor<'_>> {
    let mut input = Cursor::new(tokens);
    input.expect("script")?;
    input.expect("scenario")?;
    input.expect(";")?;
    Ok(input)
}

/// Compile an executable and its dependency analysis from the same instruction graph.
pub fn compile_program(
    file: &str,
    source: &str,
    definitions: &Definitions,
) -> Checked<(Program, scenario::Analysis)> {
    Source::single(file, source)?.compile_program(definitions)
}

struct Parser<'a> {
    assets: Vec<AssetDeclaration>,
    named: BTreeMap<&'a str, u32>,
    message_indices: BTreeMap<&'a str, u16>,
    // Body cursor, first offset diagnostic, exclusive end slot. Chained
    // names occupy distinct slots pointing at a single encoded body.
    messages: Vec<(Cursor<'a>, &'a Location, usize)>,
    message_offset: Option<usize>,
    message_encoding: Option<TextEncoding>,
    offsets: Vec<usize>,
    input: Cursor<'a>,
    definitions: &'a Definitions,
    bytes: Vec<u8>,
    code_base: Option<u16>,
    labels: BTreeMap<Label<'a>, usize>,
    fixups: Vec<(usize, Label<'a>, Fixup<'a>, &'a Location)>,
    // A standalone translation inherits its imports from the owning scenario.
    imports: Option<BTreeSet<String>>,
    exits: Vec<Label<'a>>,
    temporary: u32,
    syntax_only: bool,
    message_expressions: Vec<(usize, usize)>,
}
// Anonymous branch targets cannot collide with source labels.
#[derive(Clone, Copy, PartialOrd, Ord, PartialEq, Eq)]
enum Label<'a> {
    Name(&'a str),
    Flow(u32),
}
impl std::fmt::Display for Label<'_> {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Name(name) => out.write_str(name),
            Self::Flow(id) => write!(out, "$flow{id}"),
        }
    }
}

enum Fixup<'a> {
    Pc16,
    Pc32,
    Offset,
    Relative(usize, &'a str),
}

fn patch(output: &mut [u8], value: usize, subject: &str, at: &Location) -> Checked {
    if output.len() == 2 {
        let n = u16::try_from(value).map_err(|_| at.error(format!("{subject} exceeds u16")))?;
        output.copy_from_slice(&n.to_be_bytes());
    } else {
        let n = u32::try_from(value).map_err(|_| at.error(format!("{subject} exceeds u32")))?;
        output.copy_from_slice(&n.to_be_bytes());
    }
    Ok(())
}
impl Fixup<'_> {
    fn width(&self) -> usize {
        match self {
            Self::Pc16 | Self::Offset => 2,
            Self::Pc32 => 4,
            Self::Relative(width, _) => *width,
        }
    }
}
fn is_message_table(input: &Cursor<'_>) -> bool {
    (input.token().is("messages16") || input.token().is("messages32")) && input.ahead_is(1, "{")
}

impl Definitions {
    /// Assemble a fragment of a task with the same literal widths and native
    /// signatures as a complete scenario. Patches use qualified constants
    /// from this catalogue and cannot refer to labels or assets in another file.
    pub fn assemble_fragment(&self, file: &str, body: &str) -> Checked<Vec<u8>> {
        let tokens = crate::compiler::syntax::lex(file, body)?;
        let mut parser = Parser::new(Cursor::new(&tokens), self, false)?;
        parser.imports = None;
        while !parser.input.done() {
            parser.statement()?;
        }
        parser.at().require(
            parser.fixups.is_empty() && parser.offsets.is_empty(),
            "a scenario fragment cannot require relocation",
        )?;
        Ok(parser.bytes)
    }
}

/// A translation supplies one table and optional alignment. The complete
/// scenario resolves its constants against the shared imports during linking.
pub(crate) fn validate_messages(input: Cursor<'_>) -> Checked {
    assemble_messages(input, &Definitions::default(), None).map(drop)
}

pub(super) fn assemble_messages(
    input: Cursor<'_>,
    definitions: &Definitions,
    imports: Option<&BTreeSet<String>>,
) -> Checked<Vec<u8>> {
    let mut parser = Parser::new(input, definitions, imports.is_none())?;
    parser.imports = imports.cloned();
    parser.message_table()?;
    if parser.input.take("data") {
        parser.data(true)?;
    }
    parser
        .input
        .at()
        .require(parser.input.done(), "unexpected data after message table")?;
    Ok(parser.bytes)
}

impl<'a> Parser<'a> {
    fn new(input: Cursor<'a>, definitions: &'a Definitions, syntax_only: bool) -> Checked<Self> {
        let mut parser = Self {
            input,
            definitions,
            syntax_only,
            bytes: Vec::new(),
            named: BTreeMap::new(),
            message_indices: BTreeMap::new(),
            messages: Vec::new(),
            message_offset: None,
            message_encoding: None,
            assets: Vec::new(),
            offsets: Vec::new(),
            code_base: None,
            labels: BTreeMap::new(),
            fixups: Vec::new(),
            imports: Some(BTreeSet::new()),
            exits: Vec::new(),
            temporary: 0,
            message_expressions: Vec::new(),
        };
        parser.index_messages()?;
        Ok(parser)
    }
    /// Calls usually precede the auxiliary section. Resolve the names first so
    /// even an implicit-width push can be emitted in a single assembly pass.
    fn index_messages(&mut self) -> Checked {
        let mut input = self.input;
        let indices = &mut self.message_indices;
        while !input.done() {
            if !is_message_table(&input) {
                input.advance();
                continue;
            }
            input
                .at()
                .require(indices.is_empty(), "duplicate message table")?;
            input.advance();
            input.expect("{")?;
            while !input.take("}") {
                let mut first = None;
                loop {
                    let at = input.at();
                    let name = input.identifier()?;
                    input.expect("=")?;
                    first.get_or_insert(input.at());
                    let keywords = [
                        "true",
                        "false",
                        "result",
                        "stack_depth",
                        "encoded",
                        "globals",
                        "memory",
                        "native",
                    ];
                    if keywords.contains(&name)
                        || explicit_width(name).is_some()
                        || ENCODINGS.contains(&name)
                    {
                        return at.reject(format!("reserved message name '{name}'"));
                    }
                    let index =
                        u16::try_from(indices.len()).map_err(|_| at.error("too many messages"))?;
                    if indices.insert(name, index).is_some() {
                        return at.reject(format!("duplicate message '{name}'"));
                    }
                    if !input.ahead_is(1, "=") {
                        break;
                    }
                }
                self.messages.push((input, first.unwrap(), indices.len()));
                while !input.take(";") {
                    if input.done() || input.token().is("}") {
                        return input.at().reject("expected ';' after message");
                    }
                    input.advance();
                }
            }
            input
                .at()
                .require(!indices.is_empty(), "expected at least one message")?;
        }
        Ok(())
    }

    fn at(&self) -> &'a Location {
        self.input.at()
    }
    fn literal<T: TryFrom<i64>>(&mut self, message: &str) -> Checked<T> {
        T::try_from(self.integer()?).map_err(|_| self.at().error(message))
    }
    fn integer(&mut self) -> Checked<i64> {
        let negative = self.input.take("-");
        let at = self.at();
        let value = if let Some(op) = self.input.one_of(ENCODINGS) {
            self.input.expect("(")?;
            let mut base = self.integer()?;
            if op == "bound_before" {
                let anchor =
                    i32::try_from(base).map_err(|_| at.error("bound_before anchor exceeds i32"))?;
                self.input.expect(")")?;
                i64::from(
                    anchor
                        .checked_sub(1)
                        .ok_or_else(|| at.error("bound_before result is below i32::MIN"))?,
                )
            } else if op == "flags" {
                while self.input.take(",") {
                    base |= self.integer()?;
                }
                self.input.expect(")")?;
                base
            } else {
                self.input.expect(",")?;
                let slot = self.integer()?;
                self.input.expect(")")?;
                if op == "flag_slot" {
                    let value = base
                        .checked_add(slot)
                        .ok_or_else(|| at.error("flag_slot result exceeds i32"))?;
                    at.require(
                        base >= 0 && slot >= 0 && value <= i64::from(i32::MAX),
                        "flag_slot requires nonnegative constants whose sum fits i32",
                    )?;
                    value
                } else {
                    at.require(
                        u32::try_from(base).is_ok() && base & 0xffff == 0,
                        "voice_archive requires an aligned u32 archive base",
                    )?;
                    at.require(
                        u16::try_from(slot).is_ok(),
                        "voice_archive member must fit u16",
                    )?;
                    i64::from((base | slot) as i32)
                }
            }
        } else if let Kind::Number(n) = &self.input.token().kind {
            self.input.advance();
            parse_integer(&n.replace('_', ""))
                .and_then(|value| i64::try_from(value).ok())
                .ok_or_else(|| at.error("expected integer"))?
        } else if let Kind::Word(name) = &self.input.token().kind
            && let Some(&index) = self.message_indices.get(name.as_str())
            && !self.input.ahead_is(1, "::")
        {
            self.input.advance();
            i64::from(index)
        } else {
            let path = self.input.path()?;
            let domain = path
                .strip_prefix("std::")
                .unwrap_or(&path)
                .split("::")
                .next()
                .unwrap();
            if self
                .imports
                .as_ref()
                .is_some_and(|modules| !modules.contains(domain))
            {
                return at.reject(format!("constant '{path}' requires 'use std::{domain};'"));
            }
            i64::from(
                self.definitions
                    .value(&path)
                    .or(self.syntax_only.then_some(0))
                    .ok_or_else(|| at.error(format!("unknown constant '{path}'")))?,
            )
        };
        if negative {
            value
                .checked_neg()
                .ok_or_else(|| at.error("integer out of range"))
        } else {
            Ok(value)
        }
    }
    fn emit(&mut self, encoding: Encoding, operand: impl Into<i64>) -> Checked {
        encoding
            .write(operand.into(), self.at().line as usize, &mut self.bytes)
            .map_err(|error| {
                self.at().error(match error {
                    scenario::Error::Source { message, .. } => message,
                    other => other.to_string(),
                })
            })
    }
    fn label(&mut self, name: Label<'a>) -> Checked {
        if self.labels.insert(name, self.bytes.len()).is_some() {
            return self.at().reject(format!("duplicate label '{name}'"));
        }
        Ok(())
    }
    fn reference(&mut self, label: &'a str, kind: Fixup<'a>, at: &'a Location) {
        let pos = self.bytes.len();
        self.bytes.resize(pos + kind.width(), 0);
        self.fixups.push((pos, Label::Name(label), kind, at));
    }
    fn branch(&mut self, encoding: Encoding, label: Label<'a>) -> Checked {
        self.emit(encoding, 0)?;
        self.fixups
            .push((self.bytes.len() - 2, label, Fixup::Pc16, self.at()));
        Ok(())
    }
    fn forward(&mut self, encoding: Encoding) -> Checked<Label<'a>> {
        let target = self.temporary();
        self.branch(encoding, target)?;
        Ok(target)
    }
    fn temporary(&mut self) -> Label<'a> {
        self.temporary += 1;
        Label::Flow(self.temporary)
    }
    fn dword(&mut self, value: u32) {
        self.bytes.extend(value.to_be_bytes());
    }
    fn events(&mut self) -> Checked {
        let at = self.at();
        if !self.bytes.is_empty() || self.code_base.is_some() || !self.labels.is_empty() {
            return at.reject("events must precede resource data and replace code_base");
        }
        self.input.expect("{")?;
        let mut entry = None;
        let mut auxiliary = None;
        let mut records = Vec::new();
        while !self.input.take("}") {
            if let Some(key) = self.input.one_of(&["entry", "auxiliary"]) {
                let (slot, error) = if key == "entry" {
                    (&mut entry, "duplicate event entry")
                } else {
                    (&mut auxiliary, "duplicate auxiliary table")
                };
                if slot
                    .replace((self.input.at(), self.input.identifier()?))
                    .is_some()
                {
                    return at.reject(error);
                }
            } else {
                self.input.expect("on")?;
                let kind = self.literal::<u32>("event kind must fit u32")?;
                self.input.expect("(")?;
                let key = self.literal::<u32>("event key must fit u32")?;
                self.input.expect(")")?;
                self.input.expect("=>")?;
                records.push((kind, key, self.at(), self.input.identifier()?));
            }
            self.input.expect(";")?;
        }
        let (entry_at, entry) = entry.ok_or_else(|| at.error("events requires an entry label"))?;
        let base = u16::try_from(4 + records.len() * 6)
            .map_err(|_| at.error("event registry exceeds the code base limit"))?;
        self.code_base = Some(base);
        self.bytes.extend(base.to_be_bytes());
        self.reference(entry, Fixup::Pc16, entry_at);
        if let Some((at, auxiliary)) = auxiliary {
            self.reference(auxiliary, Fixup::Offset, at);
        } else {
            self.bytes.extend(0_u16.to_be_bytes());
        }
        self.bytes.extend((records.len() as u16).to_be_bytes());
        // Order and duplicate keys are significant: native lookup takes the
        // first matching record, even when later records name other tasks.
        for (kind, key, at, task) in records {
            self.dword(kind);
            self.dword(key);
            self.reference(task, Fixup::Pc32, at);
        }
        Ok(())
    }
    fn asset(&mut self, kind: &str) -> Checked<u32> {
        let Kind::Text(path) = self.input.token().kind.clone() else {
            return self.at().reject("expected resource path");
        };
        if path.contains(['\\', ':']) || path.split('/').any(|p| matches!(p, "" | "." | "..")) {
            return self.at().reject(format!("invalid resource path '{path}'"));
        }
        let index =
            u16::try_from(self.assets.len()).map_err(|_| self.at().error("too many assets"))?;
        self.assets.push(AssetDeclaration {
            index: index.into(),
            kind: kind.into(),
            path,
        });
        self.input.advance();
        Ok(index.into())
    }

    fn emit_asset(&mut self, index: u32) -> Checked {
        self.offsets.push(self.bytes.len());
        self.emit(Encoding::PushU16, index)
    }

    fn argument(&mut self, native: &semantics::NativeProcedure, i: usize) -> Checked {
        let kinds = native.arguments.get(i).map_or(&[][..], |arg| arg.families);
        let index = match &self.input.token().kind {
            Kind::Text(path) => {
                let roots = &self.definitions.asset_roots;
                let kind = kinds
                    .iter()
                    .filter_map(|kind| {
                        let root = *roots.get(*kind)?;
                        path.strip_prefix(root)
                            .filter(|suffix| suffix.starts_with('/'))
                            .map(|_| (root.len(), kind))
                    })
                    .max_by_key(|(len, _)| *len)
                    .map(|(_, kind)| kind)
                    .or_else(|| kinds.first())
                    .ok_or_else(|| {
                        self.at().error(format!(
                            "{} argument {} requires a scalar",
                            native.name,
                            i + 1
                        ))
                    })?;
                self.asset(kind)?
            }
            Kind::Word(name) if self.named.contains_key(name.as_str()) => {
                let index = self.named[name.as_str()];
                let kind = &self.assets[index as usize].kind;
                if !kinds.contains(&kind.as_str()) {
                    return self.at().reject(format!(
                        "{} argument {} does not accept {kind}",
                        native.name,
                        i + 1
                    ));
                }
                self.input.advance();
                index
            }
            _ => return self.evaluate(),
        };
        self.emit_asset(index)?;
        self.emit(Encoding::Calc, 0)
    }

    fn module(mut self) -> Checked<Self> {
        while !self.input.done() {
            if self.input.take("use") {
                let path = self.input.path()?;
                let Some(module) = path.strip_prefix("std::").filter(|m| !m.contains("::")) else {
                    return self
                        .at()
                        .reject("scenario imports must name a generated std module");
                };
                self.imports.get_or_insert_default().insert(module.into());
                self.input.expect(";")?;
            } else if self.input.take("asset") {
                let name = self.input.identifier()?;
                if self.message_indices.contains_key(name) {
                    return self.at().reject(format!("'{name}' is already a message"));
                }
                self.input.expect(":")?;
                let ty = self.input.identifier()?;
                let kind = NativeProcedure::iter()
                    .flat_map(|proc| proc.arguments)
                    .flat_map(|arg| arg.families)
                    .find(|kind| {
                        **kind == ty || kind.replace(['_', '-'], "").eq_ignore_ascii_case(ty)
                    })
                    .ok_or_else(|| {
                        self.at()
                            .error(format!("unknown scenario resource type '{ty}'"))
                    })?;
                self.input.expect("=")?;
                let index = self.asset(kind)?;
                if self.named.insert(name, index).is_some() {
                    return self.at().reject("duplicate asset declaration");
                }
                self.input.expect(";")?;
            } else if self.input.take("events") {
                self.events()?;
            } else if self.input.take("code_base") {
                self.input.expect("=")?;
                let base = self.literal("code_base must fit u16")?;
                if self.code_base.replace(base).is_some() {
                    return self.at().reject("duplicate code_base");
                }
                self.input.expect(";")?;
            } else if self.input.take("data") {
                self.data(false)?;
            } else if is_message_table(&self.input) {
                self.message_table()?;
            } else {
                let public = self.input.take("pub");
                if self.input.take("task") {
                    let name = self.input.identifier()?;
                    self.label(Label::Name(name))?;
                    self.input.expect("(")?;
                    self.input.expect(")")?;
                    self.block()?;
                } else if !public {
                    let label = self.input.identifier()?;
                    self.input.expect(":")?;
                    self.label(Label::Name(label))?;
                } else {
                    return self.at().reject("expected task");
                }
            }
        }
        self.finish()?;
        Ok(self)
    }
    fn finish(&mut self) -> Checked {
        let base = self
            .code_base
            .ok_or_else(|| self.at().error("missing code_base"))?;
        scenario::check_code_base(&self.bytes, base).map_err(|e| self.at().error(e.to_string()))?;
        let at = self.at();
        let label = |name: &Label<'a>, at: &Location| {
            self.labels
                .get(name)
                .copied()
                .ok_or_else(|| at.error(format!("undefined label '{name}'")))
        };
        for (pos, name, kind, at) in &self.fixups {
            let target = label(name, at)?;
            let (value, subject) = match kind {
                Fixup::Relative(_, origin) => {
                    let value = target
                        .checked_sub(label(&Label::Name(origin), at)?)
                        .ok_or_else(|| {
                            at.error(format!("relative target '{name}' precedes base '{origin}'"))
                        })?;
                    (value, "relative byte offset")
                }
                _ => {
                    let origin = if matches!(kind, Fixup::Offset) {
                        0
                    } else {
                        usize::from(base) * 2
                    };
                    let bytes = target
                        .checked_sub(origin)
                        .ok_or_else(|| at.error(format!("label '{name}' precedes code base")))?;
                    if !bytes.is_multiple_of(2) {
                        return at.reject(format!("label '{name}' is not word aligned"));
                    }
                    (
                        bytes / 2,
                        if matches!(kind, Fixup::Pc32) {
                            "PC"
                        } else {
                            "PC or offset"
                        },
                    )
                }
            };
            patch(
                &mut self.bytes[*pos..*pos + kind.width()],
                value,
                subject,
                at,
            )?;
        }
        if !self.syntax_only {
            if let Some(offset) = self.message_offset {
                let header =
                    scenario::parse_header(&self.bytes).map_err(|e| at.error(e.to_string()))?;
                if offset == 0 || header.auxiliary_offset() != offset {
                    return at.reject("message table must start at the scenario auxiliary label");
                }
            }
            for &(start, end) in &self.message_expressions {
                crate::message::Expression::from_native(&self.bytes[start..end]).map_err(|e| {
                    self.at()
                        .error(format!("invalid message control expression: {e}"))
                })?;
            }
        }
        Ok(())
    }
    fn encoding(&self) -> TextEncoding {
        self.message_encoding.unwrap_or(TextEncoding::ShiftJis)
    }
    fn message_table(&mut self) -> Checked {
        let width = if self.input.take("messages16") {
            2
        } else {
            self.input.expect("messages32")?;
            4
        };
        let origin = self.bytes.len();
        self.message_offset = Some(origin);
        self.bytes
            .resize(origin + self.message_indices.len() * width, 0);
        self.input.expect("{")?;
        let mut next = origin;
        for (body, at, end) in std::mem::take(&mut self.messages) {
            let start = self.bytes.len();
            for slot in self.bytes[next..origin + end * width].chunks_exact_mut(width) {
                patch(slot, start - origin, "relative byte offset", at)?;
            }
            next = origin + end * width;
            self.input = body;
            self.message_part(true)?;
            while self.input.take("+") {
                self.message_part(true)?;
            }
            self.at().require(
                self.bytes.len() != start,
                "empty message body requires a terminator",
            )?;
            self.input.expect(";")?;
        }
        self.input.expect("}")
    }

    fn message_part(&mut self, in_table: bool) -> Checked {
        if let Kind::Bytes(bytes, encoding) = &self.input.token().kind {
            if in_table && self.message_encoding.get_or_insert(*encoding) != encoding {
                return self
                    .at()
                    .reject("cannot mix UTF-8 and Shift-JIS literals in a message table");
            }
            self.bytes.extend_from_slice(bytes);
            self.input.advance();
            return Ok(());
        }
        self.input.expect("message_control")?;
        self.input.expect("(")?;
        let opcode = self.literal::<u8>("message control must fit u8")?;
        if !self.syntax_only && symphonia_constants::MessageControl::try_from(opcode).is_err() {
            return self.at().reject("unrecognized message control");
        }
        self.input.expect(",")?;
        self.bytes.push(opcode);
        let start = self.bytes.len();
        let assets = self.offsets.len();
        self.expression(0)?;
        self.at().require(
            self.offsets.len() == assets,
            "message controls cannot reference named assets",
        )?;
        self.emit(Encoding::Calc, 0)?;
        self.emit(Encoding::End, 0)?;
        self.message_expressions.push((start, self.bytes.len()));
        self.input.expect(")")
    }

    fn data(&mut self, padding_only: bool) -> Checked {
        self.input.expect("{")?;
        while !self.input.take("}") {
            if padding_only && !self.input.token().is("zeros") {
                return self
                    .at()
                    .reject("only zero padding may follow localized messages");
            }
            if matches!(self.input.token().kind, Kind::Bytes(..))
                || self.input.token().is("message_control")
            {
                self.message_part(false)?;
                self.input.expect(";")?;
                continue;
            }
            let kind = self.input.identifier()?;
            self.input.expect("(")?;
            let at = self.at();
            match kind {
                "pc" | "pc32" | "offset" | "relative16" | "relative32" => {
                    let label = self.input.identifier()?;
                    let fixup = match kind {
                        "pc" => Fixup::Pc16,
                        "pc32" => Fixup::Pc32,
                        "offset" => Fixup::Offset,
                        _ => {
                            self.input.expect(",")?;
                            let base = self.input.identifier()?;
                            Fixup::Relative(if kind == "relative16" { 2 } else { 4 }, base)
                        }
                    };
                    self.reference(label, fixup, at);
                }
                "word" | "byte" => {
                    let n = self.integer()?;
                    let directive = if kind == "word" {
                        Encoding::Word
                    } else {
                        Encoding::Byte
                    };
                    self.emit(directive, n)?;
                }
                "zeros" => {
                    let size = usize::try_from(self.integer()?)
                        .ok()
                        .and_then(|n| self.bytes.len().checked_add(n))
                        .filter(|&n| n <= scenario::BINARY_LIMIT)
                        .ok_or_else(|| self.at().error("invalid zero padding size"))?;
                    self.bytes.resize(size, 0);
                }
                "dword" => {
                    let n = self.literal::<u32>("dword must fit u32")?;
                    self.dword(n);
                }
                "hex" => {
                    let Kind::Text(text) = &self.input.token().kind else {
                        return self.at().reject("expected hex string");
                    };
                    self.input.advance();
                    let text: String = text.chars().filter(|c| !c.is_ascii_whitespace()).collect();
                    if !text.len().is_multiple_of(2) || !text.is_ascii() {
                        return self.at().reject("hex data requires pairs of ASCII digits");
                    }
                    for pair in text.as_bytes().chunks(2) {
                        let n = u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16)
                            .map_err(|_| self.at().error("invalid hex byte"))?;
                        self.bytes.push(n);
                    }
                }
                _ => {
                    return self.at().reject("expected word, dword, byte, pc, pc32, offset, relative16, relative32, Shift-JIS literal, message_control, zeros or hex");
                }
            }
            self.input.expect(")")?;
            self.input.expect(";")?;
        }
        Ok(())
    }
    fn block(&mut self) -> Checked {
        self.input.expect("{")?;
        while !self.input.take("}") {
            self.at().require(!self.input.done(), "unclosed block")?;
            self.statement()?;
        }
        Ok(())
    }
    fn condition(&mut self) -> Checked {
        self.input.expect("(")?;
        self.evaluate()?;
        self.input.expect(")")
    }

    fn evaluate(&mut self) -> Checked {
        // Branches and argument instructions can reuse the previous calculation
        // directly. There is no instruction to push it as part of an expression.
        if !self.input.take("result") {
            self.expression(0)?;
            self.emit(Encoding::Calc, 0)?;
        }
        Ok(())
    }
    fn switch_body(&mut self) -> Checked {
        self.input.expect("{")?;
        let mut fallthrough = None;
        loop {
            self.input.expect("case")?;
            let next = self.temporary();
            loop {
                self.condition()?;
                self.branch(Encoding::Branch, next)?;
                if !self.input.take("when") {
                    break;
                }
            }
            if let Some(label) = fallthrough {
                self.label(label)?;
            }
            self.block()?;
            // Fallthrough enters the following body without evaluating its
            // conditions. The jump exists even immediately after a break.
            if !self.input.token().is("case") {
                self.label(next)?;
                break;
            }
            fallthrough = Some(self.forward(Encoding::Jump)?);
            self.label(next)?;
        }
        if self.input.take("default") {
            self.block()?;
        }
        self.input.expect("}")
    }
    fn here(&mut self) -> Checked<Label<'a>> {
        let start = self.temporary();
        self.label(start)?;
        Ok(start)
    }

    fn breakable(&mut self, kind: &str) -> Checked {
        if kind == "for" {
            self.input.expect("(")?;
            self.evaluate()?;
            self.input.expect(";")?;
        }
        let start = self.here()?;
        if kind == "while" || (kind == "loop" && self.input.take("while")) {
            self.condition()?;
        } else if kind == "loop" {
            self.emit(Encoding::Push8, 1)?;
            self.emit(Encoding::Calc, 0)?;
        }
        let (exit, end) = if kind == "while" {
            let end = self.temporary();
            (end, end)
        } else {
            // Native loops and dispatch blocks jump over their shared exit.
            let body = self.forward(Encoding::Jump)?;
            let exit = self.here()?;
            let end = self.forward(Encoding::Jump)?;
            self.label(body)?;
            (exit, end)
        };
        let repeat = match kind {
            "while" | "loop" => {
                self.branch(Encoding::Branch, exit)?;
                Some(start)
            }
            "for" => {
                self.evaluate()?;
                self.input.expect(";")?;
                self.branch(Encoding::Branch, exit)?;
                let statements = self.forward(Encoding::Jump)?;
                let step = self.here()?;
                self.evaluate()?;
                self.input.expect(")")?;
                self.branch(Encoding::Jump, start)?;
                self.label(statements)?;
                Some(step)
            }
            _ => None,
        };
        self.exits.push(exit);
        if kind == "switch" {
            self.switch_body()?;
        } else {
            self.block()?;
        }
        self.exits.pop();
        if let Some(repeat) = repeat {
            self.branch(Encoding::Jump, repeat)?;
        }
        self.label(end)
    }

    fn statement(&mut self) -> Checked {
        if self.input.ahead_is(1, ":") {
            let name = self.input.identifier()?;
            self.input.expect(":")?;
            return self.label(Label::Name(name));
        }
        if self.input.take("if") {
            self.condition()?;
            let otherwise = self.forward(Encoding::Branch)?;
            self.block()?;
            if self.input.take("else") {
                let end = self.forward(Encoding::Jump)?;
                self.label(otherwise)?;
                self.block()?;
                self.label(end)?;
            } else {
                // A terminating semicolon preserves the original compiler's
                // jump over an empty else arm. Both paths meet at otherwise.
                if self.input.take(";") {
                    self.branch(Encoding::Jump, otherwise)?;
                }
                self.label(otherwise)?;
            }
            return Ok(());
        } else if self.input.take("break") {
            let levels = if self.input.token().is(";") {
                1
            } else {
                self.integer()?
            };
            let exit = usize::try_from(levels)
                .ok()
                .and_then(|levels| self.exits.len().checked_sub(levels))
                .and_then(|index| self.exits.get(index))
                .ok_or_else(|| {
                    self.at()
                        .error("break must name an enclosing loop or block")
                })?;
            self.branch(Encoding::Jump, *exit)?;
        } else if let Some(kind) = self
            .input
            .one_of(&["block", "loop", "switch", "for", "while"])
        {
            return self.breakable(kind);
        } else if let Some(keyword) = self.input.one_of(&["goto", "call", "if_false"]) {
            let encoding = match keyword {
                "if_false" => {
                    self.condition()?;
                    self.input.expect("goto")?;
                    Encoding::Branch
                }
                "goto" => Encoding::Jump,
                _ => Encoding::Call,
            };
            let label = self.input.identifier()?;
            self.branch(encoding, Label::Name(label))?;
        } else if let Some(keyword) = self.input.one_of(&["return", "end"]) {
            self.emit(
                if keyword == "return" {
                    Encoding::Return
                } else {
                    Encoding::End
                },
                0,
            )?;
        } else if self.input.take("push") {
            self.expression(0)?;
        } else if self.input.take("argument") {
            self.evaluate()?;
            self.emit(Encoding::Argument, 0)?;
        } else if self.input.take("result") {
            self.input.expect("=")?;
            self.evaluate()?;
        } else if self.input.take("vm") {
            self.input.expect("::")?;
            let op = self.input.identifier()?;
            self.input.expect("(")?;
            let (instruction, operand) = match (op, &self.input.token().kind) {
                ("argument", _) => (Encoding::Argument, 0),
                ("calculate", Kind::Word(_)) => {
                    let name = self.input.identifier()?;
                    let Some(calc) = semantics::calculator_by_name(name) else {
                        return self.at().reject("unknown calculator operation");
                    };
                    (Encoding::Calc, i64::from(calc.opcode))
                }
                ("calculate", _) => (Encoding::Calc, self.integer()?),
                ("native", Kind::Number(_)) => (Encoding::Native, self.integer()?),
                ("native", _) => {
                    let name = self.input.identifier()?;
                    let Some(native) = NativeProcedure::get_by_name(name) else {
                        return self.at().reject("unknown native");
                    };
                    (Encoding::Native, i64::from(native.opcode))
                }
                _ => return self.at().reject("unknown VM intrinsic"),
            };
            self.emit(instruction, operand)?;
            self.input.expect(")")?;
        } else {
            // A native statement leaves its VM result on the operand stack. An
            // ordinary expression statement ends the calculator expression.
            let native = self.input.token().is("native");
            self.parse_expression(0, true)?;
            if !native {
                self.emit(Encoding::Calc, 0)?;
            }
        }
        self.input.expect(";")
    }
    fn push_literal(&mut self) -> Checked<Option<i32>> {
        let n = if let Some(boolean) = self.input.one_of(&["true", "false"]) {
            i32::from(boolean == "true")
        } else {
            self.literal::<i32>("literal exceeds i32")?
        };
        self.emit(literal_encoding(n), n)?;
        Ok(Some(n))
    }
    fn expression(&mut self, minimum: u8) -> Checked<Option<i32>> {
        self.parse_expression(minimum, false)
    }
    fn parse_expression(&mut self, minimum: u8, statement: bool) -> Checked<Option<i32>> {
        // Track a proven constant alongside the bytes for encoded(name, expression).
        let mut value = if self.input.take("(") {
            let inner = self.expression(0)?;
            self.input.expect(")")?;
            inner
        } else if self.input.token().is("-") && self.input.ahead_number() {
            // Negative literals are single pushes, unlike -(expression).
            self.push_literal()?
        } else if let Some(op) = self.input.unary(false) {
            let inner = self.expression(PREFIX_PRECEDENCE)?;
            self.emit(Encoding::Calc, op.opcode)?;
            op.fold(inner, None)
        } else if self.input.take("stack_depth") {
            // Omit the push so the next expression reads the stack depth.
            self.input.expect("(")?;
            self.input.expect(")")?;
            None
        } else if self.input.take("encoded") {
            let at = self.at();
            self.input.expect("(")?;
            let expected = i32::try_from(self.integer()?)
                .map_err(|_| at.error("encoded identity exceeds i32"))?;
            self.input.expect(",")?;
            let actual = self.expression(0)?;
            self.input.expect(")")?;
            let actual = actual
                .ok_or_else(|| at.error("encoded identity requires a constant expression without calls or memory accesses"))?;
            if !self.syntax_only && expected != actual {
                return at.reject(format!(
                    "encoded identity is {expected}, but its expression evaluates to {actual}"
                ));
            }
            Some(actual)
        } else if let Kind::Word(name) = &self.input.token().kind
            && let Some(&index) = self.named.get(name.as_str())
        {
            self.input.advance();
            self.emit_asset(index)?;
            None
        } else if let Some(space) = self.input.one_of(&["globals", "memory"]) {
            let encoding = if space == "memory" {
                self.input.expect("::")?;
                match self.input.identifier()? {
                    "i8" => Encoding::Load8,
                    "i16" => Encoding::Load16,
                    "i32" => Encoding::Load32,
                    _ => return self.at().reject("memory width must be i8, i16 or i32"),
                }
            } else {
                Encoding::Load32
            };
            self.input.expect("[")?;
            let mut address = self.integer()?;
            self.input.expect("]")?;
            if space == "globals" {
                let limit = scenario::STORY_GLOBAL_COUNT;
                let offset = scenario::global_address(address).ok_or_else(|| {
                    self.at()
                        .error(format!("global index must be in 0..{limit}"))
                })?;
                address = i64::from(offset);
            }
            self.emit(encoding, address)?;
            None
        } else if self.input.take("native") {
            self.input.expect("::")?;
            let at = self.at();
            let name = self.input.identifier()?;
            let native = NativeProcedure::get_by_name(name)
                .ok_or_else(|| self.at().error(format!("unknown native '{name}'")))?;
            self.at().require(
                !native.control_flow,
                "control-flow opcode is not a native call",
            )?;
            self.input.expect("(")?;
            let mut count = 0;
            if !self.input.take(")") {
                loop {
                    if self.input.ahead_is(1, ":") {
                        let parameter = self.input.identifier()?;
                        self.input.expect(":")?;
                        if native.arguments.get(count).map(|arg| arg.name) != Some(parameter) {
                            return self
                                .at()
                                .reject(format!("unexpected parameter '{parameter}' in '{name}'"));
                        }
                    }
                    self.argument(native, count)?;
                    self.emit(Encoding::Argument, 0)?;
                    count += 1;
                    if self.input.take(")") {
                        break;
                    }
                    self.input.expect(",")?;
                }
            }
            if count != native.arguments.len() {
                return self.at().reject(format!(
                    "'{name}' expects {} arguments, received {count}",
                    native.arguments.len()
                ));
            }
            if native.returns_value == Some(false) && !(statement && self.input.token().is(";")) {
                return at.reject(format!("native::{name} does not return a value"));
            }
            self.emit(Encoding::Native, native.opcode)?;
            None
        } else if let Kind::Word(name) = &self.input.token().kind
            && let Some(encoding) = explicit_width(name)
        {
            self.input.advance();
            self.input.expect("(")?;
            let n = self.integer()?;
            self.input.expect(")")?;
            self.emit(encoding, n)?;
            i32::try_from(n).ok()
        } else {
            self.push_literal()?
        };
        loop {
            if minimum <= POSTFIX_PRECEDENCE && self.input.take("[") {
                self.expression(0)?;
                self.input.expect("]")?;
                self.emit(Encoding::Calc, 0x0f)?;
                value = None;
                continue;
            }
            if minimum <= POSTFIX_PRECEDENCE
                && let Some(op) = self.input.unary(true)
            {
                self.emit(Encoding::Calc, op.opcode)?;
                value = None;
                continue;
            }
            let Some((right, op)) = self.input.infix(minimum) else {
                break;
            };
            let right = self.expression(right)?;
            self.emit(Encoding::Calc, op.opcode)?;
            value = op.fold(value, right);
        }
        Ok(value)
    }
}
