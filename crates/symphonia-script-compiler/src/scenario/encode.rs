use super::{
    Definitions, POSTFIX_PRECEDENCE, PREFIX_PRECEDENCE, Source, catalog::number, literal_width,
};
use crate::{
    Diagnostic, Location,
    syntax::{Cursor, Kind, Token},
};
use std::collections::{BTreeMap, BTreeSet};
use symphonia_script::{
    Program,
    authored::AssetDeclaration,
    message::TextEncoding,
    scenario,
    semantics::{self, NativeProcedure},
};

/// Compile readable original-VM source into a self-contained scenario resource.
/// Labels relocate branches, event PCs and auxiliary offsets after source edits.
pub fn compile(file: &str, source: &str, definitions: &Definitions) -> Result<Vec<u8>, Diagnostic> {
    Source::single(file, source)?.compile(definitions)
}

impl Source {
    /// Assemble an original scenario binary, including all referenced parts.
    pub fn compile(&self, definitions: &Definitions) -> Result<Vec<u8>, Diagnostic> {
        self.compile_with_encoding(definitions)
            .map(|(bytes, _)| bytes)
    }

    /// Retain the message literal encoding for tools that read the binary back.
    /// The original scenario header has no field for this information.
    pub fn compile_with_encoding(
        &self,
        definitions: &Definitions,
    ) -> Result<(Vec<u8>, TextEncoding), Diagnostic> {
        let (bytes, at, encoding) = self.assemble(definitions)?;
        scenario::Analysis::decode(&bytes).map_err(|e| at.error(e.to_string()))?;
        Ok((bytes, encoding))
    }

    pub(super) fn assemble(
        &self,
        definitions: &Definitions,
    ) -> Result<(Vec<u8>, Location, TextEncoding), Diagnostic> {
        let output = Parser::new(scenario_body(&self.0)?, definitions, false).module()?;
        if !output.assets.is_empty() {
            return Err(output
                .at
                .error("original scenario binaries cannot encode named assets"));
        }
        Ok((output.bytes, output.at, output.encoding))
    }

    /// Link the executable and discover dependencies from the same graph.
    pub fn compile_program(
        &self,
        definitions: &Definitions,
    ) -> Result<(Program, scenario::Analysis), Diagnostic> {
        let output = Parser::new(scenario_body(&self.0)?, definitions, false).module()?;
        Program::link_scenario_with_encoding(
            &output.bytes,
            output.assets,
            &output.offsets,
            output.encoding,
        )
        .map_err(|e| output.at.error(e.to_string()))
    }

    pub(crate) fn validate_syntax(&self) -> Result<(), Diagnostic> {
        Parser::new(scenario_body(&self.0)?, &Definitions::default(), true)
            .module()
            .map(|_| ())
    }
}

pub(super) fn scenario_body(tokens: &[Token]) -> Result<Cursor<'_>, Diagnostic> {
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
) -> Result<(Program, scenario::Analysis), Diagnostic> {
    Source::single(file, source)?.compile_program(definitions)
}

struct Assembly {
    encoding: TextEncoding,
    bytes: Vec<u8>,
    at: Location,
    assets: Vec<AssetDeclaration>,
    offsets: Vec<usize>,
}

struct Parser<'a> {
    assets: Vec<AssetDeclaration>,
    named: BTreeMap<String, u32>,
    message_indices: BTreeMap<String, u16>,
    message_offset: Option<usize>,
    message_encoding: Option<TextEncoding>,
    offsets: Vec<usize>,
    input: Cursor<'a>,
    definitions: &'a Definitions,
    bytes: Vec<u8>,
    code_base: Option<u16>,
    labels: BTreeMap<String, usize>,
    fixups: Vec<(usize, String, Fixup, &'a Location)>,
    // A standalone translation inherits its imports from the owning scenario.
    imports: Option<BTreeSet<String>>,
    exits: Vec<String>,
    temporary: u32,
    syntax_only: bool,
    message_expressions: Vec<(usize, usize)>,
}
#[derive(Clone)]
enum Fixup {
    Pc16,
    Pc32,
    Offset,
    Relative16(String),
    Relative32(String),
}

fn is_message_table(input: &Cursor<'_>) -> bool {
    (input.token().is("messages16") || input.token().is("messages32")) && input.ahead_is(1, "{")
}

/// A translation supplies one table and optional alignment. The complete
/// scenario resolves its constants against the shared imports during linking.
pub(crate) fn validate_messages(input: Cursor<'_>) -> Result<(), Diagnostic> {
    assemble_messages(input, &Definitions::default(), None).map(drop)
}

pub(super) fn assemble_messages(
    input: Cursor<'_>,
    definitions: &Definitions,
    imports: Option<&BTreeSet<String>>,
) -> Result<Vec<u8>, Diagnostic> {
    let mut parser = Parser::new(input.clone(), definitions, imports.is_none());
    parser.imports = imports.cloned();
    parser.message_indices = message_indices(input)?;
    parser.message_table()?;
    if parser.input.take("data") {
        parser.data(true)?;
    }
    if !matches!(parser.input.token().kind, Kind::End) {
        return Err(parser
            .input
            .at()
            .error("unexpected data after message table"));
    }
    Ok(parser.bytes)
}

/// Calls usually precede the auxiliary section. Resolve the names first so
/// even an implicit-width push can be emitted in a single assembly pass.
fn message_indices(mut input: Cursor<'_>) -> Result<BTreeMap<String, u16>, Diagnostic> {
    let mut indices = BTreeMap::new();
    while !matches!(input.token().kind, Kind::End) {
        if !is_message_table(&input) {
            input.advance();
            continue;
        }
        if !indices.is_empty() {
            return Err(input.at().error("duplicate message table"));
        }
        input.advance();
        input.expect("{")?;
        while !input.take("}") {
            loop {
                let at = input.at().clone();
                let name = input.name()?;
                input.expect("=")?;
                if matches!(
                    name.as_str(),
                    "true"
                        | "false"
                        | "result"
                        | "stack_depth"
                        | "encoded"
                        | "globals"
                        | "memory"
                        | "native"
                        | "s8"
                        | "s16"
                        | "s32"
                        | "u16"
                        | "flags"
                        | "bound_before"
                        | "voice_archive"
                        | "flag_slot"
                ) {
                    return Err(at.error(format!("reserved message name '{name}'")));
                }
                let index =
                    u16::try_from(indices.len()).map_err(|_| at.error("too many messages"))?;
                if indices.insert(name.clone(), index).is_some() {
                    return Err(at.error(format!("duplicate message '{name}'")));
                }
                if !input.ahead_is(1, "=") {
                    break;
                }
            }
            while !input.take(";") {
                if matches!(input.token().kind, Kind::End) || input.token().is("}") {
                    return Err(input.at().error("expected ';' after message"));
                }
                input.advance();
            }
        }
        if indices.is_empty() {
            return Err(input.at().error("expected at least one message"));
        }
    }
    Ok(indices)
}

impl<'a> Parser<'a> {
    fn new(input: Cursor<'a>, definitions: &'a Definitions, syntax_only: bool) -> Self {
        Self {
            input,
            definitions,
            syntax_only,
            bytes: Vec::new(),
            named: BTreeMap::new(),
            message_indices: BTreeMap::new(),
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
        }
    }
    fn integer(&mut self) -> Result<i64, Diagnostic> {
        let negative = self.input.take("-");
        let at = self.input.at().clone();
        let value = if self.input.take("flags") {
            self.input.expect("(")?;
            let mut value = self.integer()?;
            while self.input.take(",") {
                value |= self.integer()?;
            }
            self.input.expect(")")?;
            value
        } else if self.input.take("bound_before") {
            self.input.expect("(")?;
            let anchor = i32::try_from(self.integer()?)
                .map_err(|_| at.error("bound_before anchor exceeds i32"))?;
            self.input.expect(")")?;
            i64::from(
                anchor
                    .checked_sub(1)
                    .ok_or_else(|| at.error("bound_before result is below i32::MIN"))?,
            )
        } else if self.input.take("voice_archive") {
            self.input.expect("(")?;
            let base = self.integer()?;
            self.input.expect(",")?;
            let member = self.integer()?;
            self.input.expect(")")?;
            if !(0..=i64::from(u32::MAX)).contains(&base) || base & 0xffff != 0 {
                return Err(at.error("voice_archive requires an aligned u32 archive base"));
            }
            if !(0..=65535).contains(&member) {
                return Err(at.error("voice_archive member must fit u16"));
            }
            i64::from((base as u32 | member as u32) as i32)
        } else if self.input.take("flag_slot") {
            self.input.expect("(")?;
            let base = self.integer()?;
            self.input.expect(",")?;
            let slot = self.integer()?;
            self.input.expect(")")?;
            let value = base
                .checked_add(slot)
                .ok_or_else(|| at.error("flag_slot result exceeds i32"))?;
            if base < 0 || slot < 0 || value > i64::from(i32::MAX) {
                return Err(at.error("flag_slot requires nonnegative constants whose sum fits i32"));
            }
            value
        } else if let Kind::Number(n) = self.input.token().kind.clone() {
            self.input.advance();
            number(&n).ok_or_else(|| at.error("expected integer"))?
        } else if let Kind::Word(name) = &self.input.token().kind
            && let Some(&index) = self.message_indices.get(name)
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
                return Err(at.error(format!("constant '{path}' requires 'use std::{domain};'")));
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
    fn emit(&mut self, mnemonic: &str, operand: impl Into<i64>) -> Result<(), Diagnostic> {
        let encoding = scenario::Encoding::named(mnemonic).expect("canonical emitted instruction");
        encoding
            .write(
                operand.into(),
                self.input.at().line as usize,
                &mut self.bytes,
            )
            .map_err(|error| {
                self.input.at().error(match error {
                    scenario::Error::Source { message, .. } => message,
                    other => other.to_string(),
                })
            })
    }
    fn label(&mut self, name: String) -> Result<(), Diagnostic> {
        if self.labels.insert(name.clone(), self.bytes.len()).is_some() {
            return Err(self.input.at().error(format!("duplicate label '{name}'")));
        }
        Ok(())
    }
    fn reference(&mut self, label: String, kind: Fixup, at: &'a Location) {
        let wide = matches!(kind, Fixup::Pc32 | Fixup::Relative32(_));
        self.fixups.push((self.bytes.len(), label, kind, at));
        self.bytes
            .resize(self.bytes.len() + if wide { 4 } else { 2 }, 0);
    }
    fn branch(&mut self, mnemonic: &str, label: String) -> Result<(), Diagnostic> {
        self.emit(mnemonic, 0)?;
        self.fixups
            .push((self.bytes.len() - 2, label, Fixup::Pc16, self.input.at()));
        Ok(())
    }
    fn temporary(&mut self) -> String {
        self.temporary += 1;
        format!("$flow{}", self.temporary)
    }
    fn dword(&mut self, value: u32) {
        self.bytes.extend(value.to_be_bytes());
    }
    fn events(&mut self) -> Result<(), Diagnostic> {
        let at = self.input.at().clone();
        if !self.bytes.is_empty() || self.code_base.is_some() || !self.labels.is_empty() {
            return Err(at.error("events must precede resource data and replace code_base"));
        }
        self.input.expect("{")?;
        let mut entry = None;
        let mut auxiliary = None;
        let mut records = Vec::new();
        while !self.input.take("}") {
            if self.input.take("entry") {
                if entry
                    .replace((self.input.at(), self.input.name()?))
                    .is_some()
                {
                    return Err(at.error("duplicate event entry"));
                }
            } else if self.input.take("auxiliary") {
                if auxiliary
                    .replace((self.input.at(), self.input.name()?))
                    .is_some()
                {
                    return Err(at.error("duplicate auxiliary table"));
                }
            } else {
                self.input.expect("on")?;
                let kind = u32::try_from(self.integer()?)
                    .map_err(|_| self.input.at().error("event kind must fit u32"))?;
                self.input.expect("(")?;
                let key = u32::try_from(self.integer()?)
                    .map_err(|_| self.input.at().error("event key must fit u32"))?;
                self.input.expect(")")?;
                self.input.expect("=>")?;
                records.push((kind, key, self.input.at(), self.input.name()?));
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
    fn asset(&mut self, kind: String) -> Result<u32, Diagnostic> {
        let Kind::Text(path) = self.input.token().kind.clone() else {
            return Err(self.input.at().error("expected resource path"));
        };
        if path.contains(['\\', ':']) || path.split('/').any(|p| matches!(p, "" | "." | "..")) {
            return Err(self
                .input
                .at()
                .error(format!("invalid resource path '{path}'")));
        }
        let index = u16::try_from(self.assets.len())
            .map_err(|_| self.input.at().error("too many assets"))?;
        self.assets.push(AssetDeclaration {
            index: index.into(),
            kind,
            path,
        });
        self.input.advance();
        Ok(index.into())
    }

    fn emit_asset(&mut self, index: u32) -> Result<(), Diagnostic> {
        self.offsets.push(self.bytes.len());
        self.emit("push.u16", index)
    }

    fn argument(
        &mut self,
        native: &semantics::NativeProcedure,
        i: usize,
    ) -> Result<(), Diagnostic> {
        let kinds = native.asset_families.get(i).copied().unwrap_or_default();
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
                        self.input.at().error(format!(
                            "{} argument {} requires a scalar",
                            native.name,
                            i + 1
                        ))
                    })?;
                self.asset((*kind).to_owned())?
            }
            Kind::Word(name) if self.named.contains_key(name) => {
                let index = self.named[name];
                let kind = &self.assets[index as usize].kind;
                if !kinds.contains(&kind.as_str()) {
                    return Err(self.input.at().error(format!(
                        "{} argument {} does not accept {kind}",
                        native.name,
                        i + 1
                    )));
                }
                self.input.advance();
                index
            }
            _ => return self.evaluate(),
        };
        self.emit_asset(index)?;
        self.emit("calc", 0)
    }

    fn module(mut self) -> Result<Assembly, Diagnostic> {
        self.message_indices = message_indices(self.input.clone())?;
        while !matches!(self.input.token().kind, Kind::End) {
            if self.input.take("use") {
                let path = self.input.path()?;
                let Some(module) = path.strip_prefix("std::").filter(|m| !m.contains("::")) else {
                    return Err(self
                        .input
                        .at()
                        .error("scenario imports must name a generated std module"));
                };
                self.imports.get_or_insert_default().insert(module.into());
                self.input.expect(";")?;
            } else if self.input.take("asset") {
                let name = self.input.name()?;
                if self.message_indices.contains_key(&name) {
                    return Err(self
                        .input
                        .at()
                        .error(format!("'{name}' is already a message")));
                }
                self.input.expect(":")?;
                let ty = self.input.name()?;
                let kind = NativeProcedure::iter()
                    .flat_map(|proc| proc.asset_families.iter().copied().flatten())
                    .find(|kind| {
                        **kind == ty || kind.replace(['_', '-'], "").eq_ignore_ascii_case(&ty)
                    })
                    .ok_or_else(|| {
                        self.input
                            .at()
                            .error(format!("unknown scenario resource type '{ty}'"))
                    })?;
                self.input.expect("=")?;
                let index = self.asset((*kind).to_owned())?;
                if self.named.insert(name, index).is_some() {
                    return Err(self.input.at().error("duplicate asset declaration"));
                }
                self.input.expect(";")?;
            } else if self.input.take("events") {
                self.events()?;
            } else if self.input.take("code_base") {
                self.input.expect("=")?;
                let n = self.integer()?;
                let base = u16::try_from(n)
                    .map_err(|_| self.input.at().error("code_base must fit u16"))?;
                if self.code_base.replace(base).is_some() {
                    return Err(self.input.at().error("duplicate code_base"));
                }
                self.input.expect(";")?;
            } else if self.input.take("data") {
                self.data(false)?;
            } else if is_message_table(&self.input) {
                self.message_table()?;
            } else {
                let public = self.input.take("pub");
                if self.input.take("task") {
                    let name = self.input.name()?;
                    self.label(name)?;
                    self.input.expect("(")?;
                    self.input.expect(")")?;
                    self.block()?;
                } else if !public {
                    let label = self.input.name()?;
                    self.input.expect(":")?;
                    self.label(label)?;
                } else {
                    return Err(self.input.at().error("expected task"));
                }
            }
        }
        let base = self
            .code_base
            .ok_or_else(|| self.input.at().error("missing code_base"))?;
        scenario::check_code_base(&self.bytes, base)
            .map_err(|e| self.input.at().error(e.to_string()))?;
        let at = self.input.at();
        let label = |name: &str, at: &Location| {
            self.labels
                .get(name)
                .copied()
                .ok_or_else(|| at.error(format!("undefined label '{name}'")))
        };
        for (patch, name, kind, at) in &self.fixups {
            let target = label(name, at)?;
            let (value, subject) = match kind {
                Fixup::Relative16(origin) | Fixup::Relative32(origin) => {
                    let value = target.checked_sub(label(origin, at)?).ok_or_else(|| {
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
                        return Err(at.error(format!("label '{name}' is not word aligned")));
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
            let output = &mut self.bytes[*patch..];
            if matches!(kind, Fixup::Relative32(_) | Fixup::Pc32) {
                let n =
                    u32::try_from(value).map_err(|_| at.error(format!("{subject} exceeds u32")))?;
                output[..4].copy_from_slice(&n.to_be_bytes());
            } else {
                let n =
                    u16::try_from(value).map_err(|_| at.error(format!("{subject} exceeds u16")))?;
                output[..2].copy_from_slice(&n.to_be_bytes());
            }
        }
        if !self.syntax_only {
            if let Some(offset) = self.message_offset {
                let header =
                    scenario::parse_header(&self.bytes).map_err(|e| at.error(e.to_string()))?;
                if offset == 0 || header.auxiliary_offset() != offset {
                    return Err(
                        at.error("message table must start at the scenario auxiliary label")
                    );
                }
            }
            for &(start, end) in &self.message_expressions {
                symphonia_script::message::Expression::from_native(&self.bytes[start..end])
                    .map_err(|e| {
                        self.input
                            .at()
                            .error(format!("invalid message control expression: {e}"))
                    })?;
            }
        }
        Ok(Assembly {
            encoding: self.message_encoding.unwrap_or(TextEncoding::ShiftJis),
            bytes: self.bytes,
            at: at.clone(),
            assets: self.assets,
            offsets: self.offsets,
        })
    }
    fn message_table(&mut self) -> Result<(), Diagnostic> {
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
        while !self.input.take("}") {
            let start = self.bytes.len();
            let offset = start - origin;
            // Chained names share the same body but occupy separate slots.
            loop {
                let name = self.input.name()?;
                self.input.expect("=")?;
                let patch = origin + usize::from(self.message_indices[&name]) * width;
                let target = &mut self.bytes[patch..patch + width];
                if width == 2 {
                    let value = u16::try_from(offset)
                        .map_err(|_| self.input.at().error("relative byte offset exceeds u16"))?;
                    target.copy_from_slice(&value.to_be_bytes());
                } else {
                    let value = u32::try_from(offset)
                        .map_err(|_| self.input.at().error("relative byte offset exceeds u32"))?;
                    target.copy_from_slice(&value.to_be_bytes());
                }
                if !self.input.ahead_is(1, "=") {
                    break;
                }
            }
            self.message_part(true)?;
            while self.input.take("+") {
                self.message_part(true)?;
            }
            if self.bytes.len() == start {
                return Err(self
                    .input
                    .at()
                    .error("empty message body requires a terminator"));
            }
            self.input.expect(";")?;
        }
        Ok(())
    }

    fn message_part(&mut self, in_table: bool) -> Result<(), Diagnostic> {
        if let Kind::Bytes(bytes, encoding) = &self.input.token().kind {
            if in_table && self.message_encoding.get_or_insert(*encoding) != encoding {
                return Err(self
                    .input
                    .at()
                    .error("cannot mix UTF-8 and Shift-JIS literals in a message table"));
            }
            self.bytes.extend_from_slice(bytes);
            self.input.advance();
            return Ok(());
        }
        self.input.expect("message_control")?;
        self.input.expect("(")?;
        let opcode = u8::try_from(self.integer()?)
            .map_err(|_| self.input.at().error("message control must fit u8"))?;
        if !self.syntax_only && symphonia_constants::MessageControl::try_from(opcode).is_err() {
            return Err(self.input.at().error("unrecognized message control"));
        }
        self.input.expect(",")?;
        self.bytes.push(opcode);
        let start = self.bytes.len();
        let assets = self.offsets.len();
        self.expression(0)?;
        if self.offsets.len() != assets {
            return Err(self
                .input
                .at()
                .error("message controls cannot reference named assets"));
        }
        self.emit("calc", 0)?;
        self.emit("end", 0)?;
        self.message_expressions.push((start, self.bytes.len()));
        self.input.expect(")")
    }

    fn data(&mut self, padding_only: bool) -> Result<(), Diagnostic> {
        self.input.expect("{")?;
        while !self.input.take("}") {
            if padding_only && !self.input.token().is("zeros") {
                return Err(self
                    .input
                    .at()
                    .error("only zero padding may follow localized messages"));
            }
            if matches!(self.input.token().kind, Kind::Bytes(..))
                || self.input.token().is("message_control")
            {
                self.message_part(false)?;
                self.input.expect(";")?;
                continue;
            }
            let kind = self.input.name()?;
            self.input.expect("(")?;
            let at = self.input.at();
            match kind.as_str() {
                "pc" | "pc32" | "offset" => {
                    let label = self.input.name()?;
                    self.reference(
                        label,
                        match kind.as_str() {
                            "pc" => Fixup::Pc16,
                            "pc32" => Fixup::Pc32,
                            _ => Fixup::Offset,
                        },
                        at,
                    );
                }
                "relative16" | "relative32" => {
                    let label = self.input.name()?;
                    self.input.expect(",")?;
                    let base = self.input.name()?;
                    self.reference(
                        label,
                        if kind == "relative16" {
                            Fixup::Relative16(base)
                        } else {
                            Fixup::Relative32(base)
                        },
                        at,
                    );
                }
                "word" | "byte" => {
                    let n = self.integer()?;
                    self.emit(if kind == "word" { ".word" } else { ".byte" }, n)?;
                }
                "zeros" => {
                    let size = usize::try_from(self.integer()?)
                        .ok()
                        .and_then(|n| self.bytes.len().checked_add(n))
                        .filter(|&n| n <= scenario::BINARY_LIMIT)
                        .ok_or_else(|| self.input.at().error("invalid zero padding size"))?;
                    self.bytes.resize(size, 0);
                }
                "dword" => {
                    let n = u32::try_from(self.integer()?)
                        .map_err(|_| self.input.at().error("dword must fit u32"))?;
                    self.dword(n);
                }
                "hex" => {
                    let Kind::Text(text) = self.input.token().kind.clone() else {
                        return Err(self.input.at().error("expected hex string"));
                    };
                    self.input.advance();
                    let text: String = text.chars().filter(|c| !c.is_ascii_whitespace()).collect();
                    if !text.len().is_multiple_of(2) || !text.is_ascii() {
                        return Err(self
                            .input
                            .at()
                            .error("hex data requires pairs of ASCII digits"));
                    }
                    for pair in text.as_bytes().chunks(2) {
                        let n = u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16)
                            .map_err(|_| self.input.at().error("invalid hex byte"))?;
                        self.bytes.push(n);
                    }
                }
                _ => {
                    return Err(self.input.at()
                        .error("expected word, dword, byte, pc, pc32, offset, relative16, relative32, Shift-JIS literal, message_control, zeros or hex"));
                }
            }
            self.input.expect(")")?;
            self.input.expect(";")?;
        }
        Ok(())
    }
    fn block(&mut self) -> Result<(), Diagnostic> {
        self.input.expect("{")?;
        while !self.input.take("}") {
            if matches!(self.input.token().kind, Kind::End) {
                return Err(self.input.at().error("unclosed block"));
            }
            self.statement()?;
        }
        Ok(())
    }
    fn evaluate(&mut self) -> Result<(), Diagnostic> {
        // Branches and argument instructions can reuse the previous calculation
        // directly. There is no instruction to push it as part of an expression.
        if !self.input.take("result") {
            self.expression(0)?;
            self.emit("calc", 0)?;
        }
        Ok(())
    }
    fn switch_body(&mut self) -> Result<(), Diagnostic> {
        self.input.expect("{")?;
        let mut fallthrough = None;
        loop {
            self.input.expect("case")?;
            let next = self.temporary();
            loop {
                self.input.expect("(")?;
                self.evaluate()?;
                self.input.expect(")")?;
                self.branch("branch_false", next.clone())?;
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
            let label = self.temporary();
            self.branch("jump", label.clone())?;
            fallthrough = Some(label);
            self.label(next)?;
        }
        if self.input.take("default") {
            self.block()?;
        }
        self.input.expect("}")
    }
    fn statement(&mut self) -> Result<(), Diagnostic> {
        if self.input.ahead_is(1, ":") {
            let name = self.input.name()?;
            self.input.expect(":")?;
            return self.label(name);
        }
        if self.input.take("if_false") {
            self.input.expect("(")?;
            self.evaluate()?;
            self.input.expect(")")?;
            self.input.expect("goto")?;
            let label = self.input.name()?;
            self.branch("branch_false", label)?;
        } else if self.input.take("if") {
            self.input.expect("(")?;
            self.evaluate()?;
            self.input.expect(")")?;
            let otherwise = self.temporary();
            self.branch("branch_false", otherwise.clone())?;
            self.block()?;
            if self.input.take("else") {
                let end = self.temporary();
                self.branch("jump", end.clone())?;
                self.label(otherwise)?;
                self.block()?;
                self.label(end)?;
            } else {
                // A terminating semicolon preserves the original compiler's
                // jump over an empty else arm. Both paths meet at otherwise.
                if self.input.take(";") {
                    self.branch("jump", otherwise.clone())?;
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
                    self.input
                        .at()
                        .error("break must name an enclosing loop or block")
                })?;
            self.branch("jump", exit.clone())?;
        } else if self.input.token().is("block")
            || self.input.token().is("loop")
            || self.input.token().is("switch")
            || self.input.token().is("for")
        {
            let kind = self.input.name()?;
            let start = self.temporary();
            let exit = self.temporary();
            let body = self.temporary();
            let end = self.temporary();
            if kind == "for" {
                self.input.expect("(")?;
                self.evaluate()?;
                self.input.expect(";")?;
                self.label(start.clone())?;
            } else if kind == "loop" {
                self.label(start.clone())?;
                if self.input.take("while") {
                    self.input.expect("(")?;
                    self.evaluate()?;
                    self.input.expect(")")?;
                } else {
                    self.emit("push.s8", 1)?;
                    self.emit("calc", 0)?;
                }
            }
            // Native loops and dispatch blocks jump over their shared exit.
            self.branch("jump", body.clone())?;
            self.label(exit.clone())?;
            self.branch("jump", end.clone())?;
            self.label(body)?;
            let repeat = match kind.as_str() {
                "loop" => {
                    self.branch("branch_false", exit.clone())?;
                    Some(start)
                }
                "for" => {
                    let step = self.temporary();
                    let statements = self.temporary();
                    self.evaluate()?;
                    self.input.expect(";")?;
                    self.branch("branch_false", exit.clone())?;
                    self.branch("jump", statements.clone())?;
                    self.label(step.clone())?;
                    self.evaluate()?;
                    self.input.expect(")")?;
                    self.branch("jump", start)?;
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
                self.branch("jump", repeat)?;
            }
            self.label(end)?;
            return Ok(());
        } else if self.input.take("while") {
            let start = self.temporary();
            let end = self.temporary();
            self.label(start.clone())?;
            self.input.expect("(")?;
            self.evaluate()?;
            self.input.expect(")")?;
            self.branch("branch_false", end.clone())?;
            self.exits.push(end.clone());
            self.block()?;
            self.exits.pop();
            self.branch("jump", start)?;
            self.label(end)?;
            return Ok(());
        } else if self.input.take("goto") {
            let name = self.input.name()?;
            self.branch("jump", name)?;
        } else if self.input.take("call") {
            let name = self.input.name()?;
            self.branch("call", name)?;
        } else if self.input.take("return") {
            self.emit("ret", 0)?;
        } else if self.input.take("end") {
            self.emit("end", 0)?;
        } else if self.input.take("push") {
            self.expression(0)?;
        } else if self.input.take("argument") {
            self.evaluate()?;
            self.emit("arg", 0)?;
        } else if self.input.take("result") {
            self.input.expect("=")?;
            self.evaluate()?;
        } else if self.input.take("vm") {
            self.input.expect("::")?;
            let op = self.input.name()?;
            self.input.expect("(")?;
            match op.as_str() {
                "calculate" => {
                    let n = if matches!(self.input.token().kind, Kind::Word(_)) {
                        let name = self.input.name()?;
                        i64::from(
                            semantics::calculator_by_name(&name)
                                .ok_or_else(|| {
                                    self.input.at().error("unknown calculator operation")
                                })?
                                .opcode,
                        )
                    } else {
                        self.integer()?
                    };
                    self.emit("calc", n)?;
                }
                "argument" => self.emit("arg", 0)?,
                "native" => {
                    let opcode = if matches!(self.input.token().kind, Kind::Number(_)) {
                        self.integer()?
                    } else {
                        let name = self.input.name()?;
                        i64::from(
                            NativeProcedure::get_by_name(&name)
                                .ok_or_else(|| self.input.at().error("unknown native"))?
                                .opcode,
                        )
                    };
                    self.emit("proc", opcode)?;
                }
                _ => return Err(self.input.at().error("unknown VM intrinsic")),
            }
            self.input.expect(")")?;
        } else {
            // A native statement leaves its VM result on the operand stack. An
            // ordinary expression statement ends the calculator expression.
            let native = self.input.token().is("native");
            self.parse_expression(0, true)?;
            if !native {
                self.emit("calc", 0)?;
            }
        }
        self.input.expect(";")
    }
    fn expression(&mut self, minimum: u8) -> Result<Option<i32>, Diagnostic> {
        self.parse_expression(minimum, false)
    }
    fn parse_expression(
        &mut self,
        minimum: u8,
        statement: bool,
    ) -> Result<Option<i32>, Diagnostic> {
        // Track a proven constant alongside the bytes for encoded(name, expression).
        let mut value = if self.input.take("(") {
            let inner = self.expression(0)?;
            self.input.expect(")")?;
            inner
        } else if ["++", "--", "-", "+", "~", "!"]
            .iter()
            .any(|s| self.input.token().is(s))
        {
            let op = self.input.token().kind.clone();
            self.input.advance();
            // Negative literals are single pushes, unlike -(expression).
            if matches!(&op, Kind::Symbol(s) if s == "-")
                && matches!(self.input.token().kind, Kind::Number(_))
            {
                let n = self
                    .integer()?
                    .checked_neg()
                    .and_then(|n| i32::try_from(n).ok())
                    .ok_or_else(|| self.input.at().error("literal exceeds i32"))?;
                self.emit(&format!("push.{}", literal_width(n)), n)?;
                Some(n)
            } else {
                let inner = self.expression(PREFIX_PRECEDENCE)?;
                let Kind::Symbol(op) = op else { unreachable!() };
                let opcode = match op.as_str() {
                    "++" => 3,
                    "--" => 4,
                    "-" => 5,
                    "+" => 6,
                    "~" => 7,
                    _ => 8,
                };
                self.emit("calc", opcode)?;
                inner.and_then(|n| super::constant::unary(opcode, n))
            }
        } else if self.input.take("stack_depth") {
            // No push: the following expression-end/argument/push sequence
            // reads the retail interpreter's aliased stack-depth word.
            self.input.expect("(")?;
            self.input.expect(")")?;
            None
        } else if self.input.take("encoded") {
            let at = self.input.at().clone();
            self.input.expect("(")?;
            let expected = i32::try_from(self.integer()?)
                .map_err(|_| at.error("encoded identity exceeds i32"))?;
            self.input.expect(",")?;
            let actual = self.expression(0)?;
            self.input.expect(")")?;
            let actual = actual
                .ok_or_else(|| at.error("encoded identity requires a constant expression without calls or memory accesses"))?;
            if !self.syntax_only && expected != actual {
                return Err(at.error(format!(
                    "encoded identity is {expected}, but its expression evaluates to {actual}"
                )));
            }
            Some(actual)
        } else if let Kind::Word(name) = &self.input.token().kind
            && let Some(&index) = self.named.get(name)
        {
            self.input.advance();
            self.emit_asset(index)?;
            None
        } else if self.input.take("globals") {
            self.input.expect("[")?;
            let index = self.integer()?;
            self.input.expect("]")?;
            let offset = scenario::global_address(index).ok_or_else(|| {
                self.input.at().error(format!(
                    "global index must be in 0..{}",
                    scenario::STORY_GLOBAL_COUNT
                ))
            })?;
            self.emit("load.s32", offset)?;
            None
        } else if self.input.take("memory") {
            self.input.expect("::")?;
            let width = self.input.name()?;
            if !matches!(width.as_str(), "i8" | "i16" | "i32") {
                return Err(self.input.at().error("memory width must be i8, i16 or i32"));
            }
            self.input.expect("[")?;
            let offset = self.integer()?;
            self.input.expect("]")?;
            self.emit(&format!("load.s{}", &width[1..]), offset)?;
            None
        } else if self.input.take("native") {
            self.input.expect("::")?;
            let at = self.input.at();
            let name = self.input.name()?;
            let native = NativeProcedure::get_by_name(&name)
                .ok_or_else(|| self.input.at().error(format!("unknown native '{name}'")))?;
            if native.control_flow {
                return Err(self
                    .input
                    .at()
                    .error("control-flow opcode is not a native call"));
            }
            self.input.expect("(")?;
            let mut count = 0;
            if !self.input.take(")") {
                loop {
                    if self.input.ahead_is(1, ":") {
                        let parameter = self.input.name()?;
                        self.input.expect(":")?;
                        if !native
                            .arguments
                            .get(count)
                            .is_some_and(|name| name == &parameter)
                        {
                            return Err(self
                                .input
                                .at()
                                .error(format!("unexpected parameter '{parameter}' in '{name}'")));
                        }
                    }
                    self.argument(native, count)?;
                    self.emit("arg", 0)?;
                    count += 1;
                    if self.input.take(")") {
                        break;
                    }
                    self.input.expect(",")?;
                }
            }
            if count != native.arguments.len() {
                return Err(self.input.at().error(format!(
                    "'{name}' expects {} arguments, received {count}",
                    native.arguments.len()
                )));
            }
            if native.returns_value == Some(false) && !(statement && self.input.token().is(";")) {
                return Err(at.error(format!("native::{name} does not return a value")));
            }
            self.emit("proc", native.opcode)?;
            None
        } else if ["s8", "s16", "s32", "u16"]
            .iter()
            .any(|s| self.input.token().is(s))
        {
            let width = self.input.name()?;
            self.input.expect("(")?;
            let n = self.integer()?;
            self.input.expect(")")?;
            self.emit(&format!("push.{width}"), n)?;
            i32::try_from(n).ok()
        } else {
            let n = if self.input.take("true") {
                1
            } else if self.input.take("false") {
                0
            } else {
                i32::try_from(self.integer()?)
                    .map_err(|_| self.input.at().error("literal exceeds i32"))?
            };
            self.emit(&format!("push.{}", literal_width(n)), n)?;
            Some(n)
        };
        loop {
            if minimum <= POSTFIX_PRECEDENCE && self.input.take("[") {
                self.expression(0)?;
                self.input.expect("]")?;
                self.emit("calc", 0x0f)?;
                value = None;
                continue;
            }
            if minimum <= POSTFIX_PRECEDENCE
                && (self.input.token().is("++") || self.input.token().is("--"))
            {
                let increment = self.input.take("++");
                if !increment {
                    self.input.expect("--")?;
                }
                self.emit("calc", if increment { 1 } else { 2 })?;
                value = None;
                continue;
            }
            let Some((precedence, opcode)) = binary(self.input.token()) else {
                break;
            };
            if precedence < minimum {
                break;
            }
            self.input.advance();
            let right = self.expression(if precedence == 1 {
                precedence
            } else {
                precedence + 1
            })?;
            self.emit("calc", opcode)?;
            value = value
                .zip(right)
                .and_then(|(a, b)| super::constant::binary(opcode, a, b));
        }
        Ok(value)
    }
}

fn binary(token: &Token) -> Option<(u8, u8)> {
    let Kind::Symbol(s) = &token.kind else {
        return None;
    };
    semantics::calculator_infix(s)
}
