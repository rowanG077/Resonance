use super::catalog::Spelling;
use super::provenance::Origin;
use super::{
    Context, Definitions, POSTFIX_PRECEDENCE, PREFIX_PRECEDENCE, domains, error, literal_width,
};
use crate::Diagnostic;
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};
use symphonia_script::{
    Op, Width,
    scenario::{self, Instruction},
    semantics::{self, CalculatorSpec, NativeProcedure, OperatorForm},
};

pub struct Decompilation {
    pub source: String,
    pub instructions: usize,
    /// Instructions recovered into expressions, calls and ordinary control flow.
    pub lifted_instructions: usize,
    /// Explicit VM intrinsics used for stack values crossing control-flow edges.
    pub intrinsic_instructions: usize,
    /// Auditable identity operands, excluding scalar coordinates/counts.
    pub identities: Vec<IdentityUse>,
    /// Identities in headerless message expressions use absolute byte locations.
    pub message_identities: Vec<MessageIdentityUse>,
    pub message_controls: usize,
    pub promoted_message_controls: usize,
}

#[derive(Debug, Clone)]
pub struct MessageIdentityUse {
    pub byte_offset: usize,
    pub control: u8,
    pub native: String,
    pub parameter: String,
    pub domain: String,
    pub value: i32,
    pub symbolic: bool,
    pub partial_mask: bool,
}

#[derive(Debug, Clone)]
pub struct IdentityUse {
    pub pc: u32,
    pub native: String,
    pub parameter: String,
    pub domain: String,
    /// The actual operand value, including when represented by a bound formula.
    pub value: i32,
    /// A name or checked bound formula exists; this need not be an enum variant.
    pub symbolic: bool,
    pub partial_mask: bool,
}

struct Rendering {
    imports: BTreeSet<String>,
    identities: Vec<IdentityUse>,
    constant_domains: BTreeMap<u32, ConstantDomain>,
    snapshot_origins: BTreeMap<u32, Origin>,
    global_roles: BTreeMap<u32, &'static str>,
    reset_slots: BTreeMap<u32, super::bank_reset::Slot>,
    message_count: usize,
    operand_profiles: super::operand_profiles::OperandProfiles,
    context: Context,
}

impl Rendering {
    fn analyze(
        analysis: &scenario::Analysis,
        labels: &BTreeMap<usize, String>,
        tasks: &BTreeSet<usize>,
        definitions: &Definitions,
        context: Context,
        operand_profiles: super::operand_profiles::OperandProfiles,
    ) -> Result<Self, Diagnostic> {
        let globals = analysis
            .instructions
            .values()
            .filter(|i| i.encoding.mnemonic == "load.s32")
            .map(|i| i.operand)
            .filter(|&address| {
                global_value_domain(address).is_some()
                    && scenario::global_index(address)
                        .is_some_and(|index| definitions.name("story::GlobalId", index).is_some())
            })
            .collect();
        let profiled = || {
            operand_profiles
                .pcs()
                .filter_map(|pc| analysis.instructions.get(pc))
        };
        let global_roles = profiled()
            .filter_map(|i| operand_profiles.global_role(i).map(|domain| (i.pc, domain)))
            .collect();
        let (snapshot_origins, copies) =
            super::provenance::analyze(analysis, labels, tasks, &globals, &global_roles);
        let mut constant_domains = BTreeMap::new();
        let mut identities = global_constants(
            analysis,
            labels,
            &snapshot_origins,
            definitions,
            context,
            &global_roles,
            &mut constant_domains,
        );
        for i in profiled() {
            if let Some(literal) = analysis.instructions.get(&i.end_pc())
                && let Some(calculate) = analysis.instructions.get(&literal.end_pc())
                && !labels.contains_key(&literal.offset)
                && !labels.contains_key(&calculate.offset)
                && let Some(domain) =
                    operand_profiles.flag_constant_domain(i, literal, calculate, definitions)
            {
                constant_domains.insert(
                    literal.pc,
                    ConstantDomain {
                        name: domain.into(),
                        bound_before: false,
                    },
                );
                identities.push(IdentityUse {
                    pc: i.pc,
                    native: "memory::flag_constant32".into(),
                    parameter: format!("{:#x}/0x10", i.operand),
                    domain: domain.into(),
                    value: literal.operand,
                    symbolic: true,
                    partial_mask: false,
                });
            }
            if let Some(&domain) = global_roles.get(&i.pc) {
                let value = (i.operand - 0x40) / 4;
                if definitions.name(domain, value).is_some() {
                    identities.push(IdentityUse {
                        pc: i.pc,
                        native: "memory::global_alias".into(),
                        parameter: format!("{:#x}", i.operand),
                        domain: domain.into(),
                        value,
                        symbolic: true,
                        partial_mask: false,
                    });
                }
            }
        }
        for mut usage in copies {
            if usage.domain == "story::StoryFlag"
                && let Some(domain) = definitions.scoped_flag_domain(context, usage.value)
            {
                usage.domain = domain.into();
            }
            definitions.require(&usage.domain)?;
            let value = usage.value;
            let symbolic = definitions.name(&usage.domain, value).is_some();
            constant_domains.insert(
                usage.constant_pc,
                ConstantDomain {
                    name: usage.domain.clone(),
                    bound_before: false,
                },
            );
            identities.push(IdentityUse {
                pc: usage.constant_pc,
                native: "memory::copy".into(),
                parameter: format!(
                    "{}.{} via {:#X} at {:#X}",
                    usage.native, usage.parameter, usage.address, usage.use_pc
                ),
                domain: usage.domain,
                value,
                symbolic,
                partial_mask: false,
            });
        }
        Ok(Rendering {
            imports: BTreeSet::new(),
            identities,
            constant_domains,
            snapshot_origins,
            global_roles,
            reset_slots: super::bank_reset::analyze(analysis, labels, definitions),
            message_count: 0,
            operand_profiles,
            context,
        })
    }

    /// Push and load must use the same identity annotations in expressions and
    /// in explicit VM instructions at control-flow boundaries.
    fn operand(&mut self, i: &Instruction, definitions: &Definitions) -> Option<Expression> {
        Some(match i.operation().ok()? {
            Op::Push(_) => literal(
                i,
                self.constant_domains.get(&i.pc),
                definitions,
                &mut self.imports,
            ),
            Op::Load(_, width) => memory(
                i,
                width,
                definitions,
                &self.snapshot_origins,
                &self.global_roles,
                &mut self.imports,
            ),
            _ => return None,
        })
    }

    fn check_definitions(
        &self,
        analysis: &scenario::Analysis,
        definitions: &Definitions,
    ) -> Result<(), Diagnostic> {
        // An absent definitions file is a configuration error, not evidence that
        // the original identity is unknown. Never silently downgrade it to a number.
        for identity in &self.identities {
            definitions.require(&identity.domain)?;
        }
        for i in analysis.instructions.values() {
            if i.encoding.mnemonic == "load.s32"
                && let Some(index) = scenario::global_index(i.operand)
            {
                definitions.require("story::GlobalId")?;
                if definitions.name("story::GlobalId", index).is_some()
                    && !self.global_roles.contains_key(&i.pc)
                    && let Some(domain) = global_value_domain(i.operand)
                {
                    definitions.require(domain)?;
                }
            }
            if i.encoding.mnemonic == "proc"
                && matches!(i.operand, 0x98 | 0x9b)
                && self.context.is_field()
            {
                definitions.require("resources::FieldAnimationId")?;
                definitions.require("resources::FieldModelId")?;
            }
        }
        Ok(())
    }
}

struct ConstantDomain {
    name: String,
    bound_before: bool,
}

/// Lift every reachable instruction and preserve the resource's remaining data.
/// Every result is compiled and compared to the input before being returned.
pub fn decompile(bytes: &[u8], definitions: &Definitions) -> Result<Decompilation, Diagnostic> {
    decompile_with_context(bytes, definitions, Context::Unspecified)
}

pub fn decompile_with_context(
    bytes: &[u8],
    definitions: &Definitions,
    context: Context,
) -> Result<Decompilation, Diagnostic> {
    decompile_with_profiles(
        bytes,
        definitions,
        context,
        super::operand_profiles::OperandProfiles::for_bytes(bytes, context),
        symphonia_script::message::TextEncoding::ShiftJis,
    )
}

/// Lift normalized UTF-8 scenarios to editable Unicode message literals.
/// The script compiler verifies the same byte-for-byte round trip as for native binaries.
pub fn decompile_utf8_with_context(
    bytes: &[u8],
    definitions: &Definitions,
    context: Context,
) -> Result<Decompilation, Diagnostic> {
    decompile_with_profiles(
        bytes,
        definitions,
        context,
        super::operand_profiles::OperandProfiles::for_bytes(bytes, context),
        symphonia_script::message::TextEncoding::Utf8,
    )
}

pub(super) fn decompile_with_profiles(
    bytes: &[u8],
    definitions: &Definitions,
    context: Context,
    operand_profiles: super::operand_profiles::OperandProfiles,
    encoding: symphonia_script::message::TextEncoding,
) -> Result<Decompilation, Diagnostic> {
    let mut analysis = scenario::Analysis::decode(bytes).map_err(|e| error(e.to_string()))?;
    analysis.text_encoding = encoding;
    let base = analysis.header.code_base();
    let retained = analysis.recover_retained();
    let mut labels = BTreeMap::new();
    let mut tasks = BTreeSet::new();
    let mut event_keys = BTreeSet::new();
    for record in analysis.records.iter().filter(|r| r.active()) {
        let kind = match record.kind {
            0 => "actor",
            1 => "region",
            _ => "spawned",
        };
        let name = if event_keys.insert((record.kind, record.key)) {
            format!("{kind}_{}", record.key)
        } else {
            format!("{kind}_{}_r{}", record.key, record.index)
        };
        labels.entry(base + record.pc as usize * 2).or_insert(name);
        tasks.insert(base + record.pc as usize * 2);
    }
    let entry = base + usize::from(analysis.header.default_pc) * 2;
    labels.insert(entry, "entry".into());
    tasks.insert(entry);
    for &pc in &retained {
        let i = &analysis.instructions[&pc];
        // An unreachable jump after an early return often closes the true
        // arm of an if/else. Splitting it into a task hides the enclosing branch.
        if i.encoding.mnemonic == "jump" {
            continue;
        }
        if analysis
            .instructions
            .range(..pc)
            .next_back()
            .is_some_and(|(&previous, before)| {
                !retained.contains(&previous)
                    && before.end_pc() == pc
                    && matches!(before.encoding.mnemonic, "ret" | "end")
            })
        {
            labels
                .entry(i.offset)
                .or_insert_with(|| format!("unused_{pc:04X}"));
            tasks.insert(i.offset);
        }
    }
    for i in analysis.instructions.values() {
        if let Some(target) = i.target() {
            let offset = base + target as usize * 2;
            labels.entry(offset).or_insert_with(|| {
                if i.encoding.mnemonic == "call" {
                    format!("sub_{:04X}", i.operand)
                } else {
                    format!("L_{:04X}", i.operand)
                }
            });
            if i.encoding.mnemonic == "call" {
                tasks.insert(offset);
            }
        }
    }
    let auxiliary = analysis.header.auxiliary_offset();
    if analysis.header.auxiliary_words != 0 && auxiliary <= bytes.len() {
        labels
            .entry(auxiliary)
            .or_insert_with(|| "auxiliary".into());
    }
    // Normal resources have a header followed by ordered event records, then
    // code. Overlapping headers and unknown inactive PCs retain explicit data.
    let structured_events = base == 8 + analysis.records.len() * 12
        && labels.range(..base).next().is_none()
        && analysis
            .records
            .iter()
            .all(|record| labels.contains_key(&(base + record.pc as usize * 2)));
    let mut data = super::auxiliary::Data::new();
    let mut reference = |offset: usize, size: usize, kind: &str, target: usize| {
        if !analysis.overlaps_code(offset..offset + size)
            && let Some(label) = labels.get(&target)
        {
            data.insert(offset, (size, format!("{kind}({label});")));
        }
    };
    reference(2, 2, "pc", entry);
    if analysis.header.auxiliary_words != 0 {
        reference(4, 2, "offset", auxiliary);
    }
    for record in &analysis.records {
        reference(record.offset + 8, 4, "pc32", base + record.pc as usize * 2);
    }
    let mut scalar = |at, size, text| {
        if !analysis.overlaps_code(at..at + size) {
            data.insert(at, (size, text));
        }
    };
    scalar(
        0,
        2,
        format!("word({}); // code base", analysis.header.code_base_words),
    );
    scalar(
        6,
        2,
        format!(
            "word({}); // event registry count",
            analysis.header.registry_count
        ),
    );
    let mut imports = BTreeSet::new();
    let mut events = String::new();
    if structured_events {
        writeln!(events, "events {{\n    entry {};", labels[&entry]).unwrap();
        if analysis.header.auxiliary_words != 0 {
            writeln!(events, "    auxiliary {};", labels[&auxiliary]).unwrap();
        }
    }
    for record in &analysis.records {
        let mut symbol = |domain: &str, value: u32| -> Result<String, Diagnostic> {
            definitions.require(domain)?;
            Ok(definitions.name(domain, value as i32).map_or_else(
                || value.to_string(),
                |name| {
                    imports.insert(domain.split("::").next().unwrap().to_owned());
                    name.to_owned()
                },
            ))
        };
        let kind = symbol("scenario::EventKind", record.kind)?;
        let key = if context.is_field() && record.kind == 0 && (1..=10).contains(&record.key) {
            symbol("characters::CharacterId", record.key)?
        } else {
            record.key.to_string()
        };
        if structured_events {
            writeln!(
                events,
                "    on {kind}({key}) => {};",
                labels[&(base + record.pc as usize * 2)]
            )
            .unwrap();
        } else {
            scalar(record.offset, 4, format!("dword({kind}); // event kind"));
            scalar(record.offset + 4, 4, format!("dword({key}); // event key"));
        }
    }
    if structured_events {
        events.push_str("}\n\n");
    }
    let auxiliary_text = if analysis.header.auxiliary_words != 0 {
        super::auxiliary::prepare(
            bytes,
            auxiliary,
            &analysis,
            &labels,
            &data,
            (definitions, context),
        )?
    } else {
        super::auxiliary::Plan::default()
    };
    imports.extend(auxiliary_text.imports);
    let mut body = events;
    let (mut offset, mut in_task, mut in_data, mut intrinsic) =
        (if structured_events { base } else { 0 }, false, false, 0);
    let mut rendering = Rendering::analyze(
        &analysis,
        &labels,
        &tasks,
        definitions,
        context,
        operand_profiles,
    )?;
    rendering.imports.extend(imports);
    rendering.message_count = auxiliary_text.count;
    let mut regions = regions::Regions::new(&analysis, &tasks);
    while offset < bytes.len() {
        regions.close(&mut body, offset, false);
        if let Some(first) = regions.open_case(&mut body, offset)
            && first != offset
        {
            offset = first;
            continue;
        }
        if let Some(label) = labels.get(&offset) {
            if in_data {
                body.push_str("}\n\n");
                in_data = false;
            }
            if tasks.contains(&offset) || analysis.at_offset(offset).is_none() {
                if in_task {
                    body.push_str("}\n\n");
                    in_task = false;
                }
                if analysis.at_offset(offset).is_some() {
                    writeln!(body, "pub task {label}() {{").unwrap();
                    in_task = true;
                } else {
                    writeln!(body, "{label}:").unwrap();
                }
            } else {
                regions.label(&mut body, offset, label);
            }
        }
        if offset == auxiliary && !auxiliary_text.table.is_empty() {
            body.push_str(&auxiliary_text.table);
            offset = auxiliary_text.end;
            continue;
        }
        if let Some(i) = analysis.at_offset(offset) {
            if in_data {
                body.push_str("}\n\n");
                in_data = false;
            }
            if !in_task {
                writeln!(body, "task code_{:04X}() {{", i.pc).unwrap();
                in_task = true;
            }
            if regions.close(&mut body, offset, true) {
                // The loop or else clause already emits this jump.
                offset += i.encoding.size();
                continue;
            }
            if i.encoding.mnemonic == "jump"
                && let Some(first) = regions.shared_exit(offset, offset, false)
            {
                let before = rendering.identities.len();
                let switch = regions.switch(first, |at, guard| {
                    let pc = analysis.at_offset(at)?.pc;
                    let saved = rendering.identities.len();
                    if let Some((after, Lifted::Branch(test, target))) =
                        lift(pc, &analysis, &labels, definitions, &mut rendering)
                        && guard.is_none_or(|next| target == next && after <= next)
                    {
                        Some((after, test, target))
                    } else {
                        rendering.identities.truncate(saved);
                        None
                    }
                });
                let keyword = if switch.is_some() {
                    "switch"
                } else {
                    rendering.identities.truncate(before);
                    "block"
                };
                writeln!(body, "{}{keyword} {{", regions.parent_indent()).unwrap();
                offset = first;
                continue;
            }
            let start = offset;
            let identity_count = rendering.identities.len();
            let statement = if let Some((end, statement)) =
                lift(i.pc, &analysis, &labels, definitions, &mut rendering)
            {
                offset = end;
                statement
            } else {
                rendering.identities.truncate(identity_count);
                offset += i.encoding.size();
                let target = || base + i.operand as usize * 2;
                if i.encoding.mnemonic == "branch_false" {
                    Lifted::Branch("result".into(), target())
                } else {
                    let text = match i.encoding.mnemonic {
                        "jump" => regions.jump_text(target(), &labels[&target()]),
                        "call" => format!("call {};", labels[&target()]),
                        "ret" => "return;".into(),
                        "end" => "end;".into(),
                        "calc" => {
                            intrinsic += 1;
                            format!(
                                "vm::calculate({});",
                                semantics::calculator_name(i.operand as u8).unwrap()
                            )
                        }
                        "arg" => "argument result;".into(),
                        "proc" => {
                            intrinsic += 1;
                            let name = NativeProcedure::get(i.operand as u8)
                                .map(|n| n.name.to_owned())
                                .unwrap_or_else(|| format!("0x{:02X}", i.operand));
                            format!("vm::native({name});")
                        }
                        _ => {
                            let operand = rendering.operand(i, definitions).ok_or_else(|| {
                                error(format!("unsupported instruction {}", i.encoding.mnemonic))
                            })?;
                            intrinsic += 1;
                            format!("push {};", operand.text)
                        }
                    };
                    Lifted::Statement(text)
                }
            };
            let indent = regions.indent();
            if let Lifted::Eval(expression) = &statement
                && let Some(first) = regions.shared_exit(start, offset, true)
            {
                if expression.text == "1" {
                    writeln!(body, "{indent}loop {{").unwrap();
                } else {
                    writeln!(body, "{indent}loop while ({}) {{", expression.text).unwrap();
                }
                offset = first;
                continue;
            }
            match statement {
                Lifted::Eval(expression) => {
                    if expression.operator.is_some_and(|op| op.writes_reference) {
                        let before = rendering.identities.len();
                        if let Some((first, test, update)) =
                            regions.counted_loop(start, offset, |pc| {
                                lift(pc, &analysis, &labels, definitions, &mut rendering)
                            })
                        {
                            writeln!(
                                body,
                                "{indent}for ({}; {test}; {update}) {{",
                                expression.text
                            )
                            .unwrap();
                            offset = first;
                            continue;
                        }
                        rendering.identities.truncate(before);
                    }
                    // Assignments and increments already finish a calculation.
                    // Bare native calls leave the return value on the stack.
                    let prefix = if expression.operator.is_some_and(|op| op.writes_reference)
                        && !expression.text.starts_with("native::")
                    {
                        ""
                    } else {
                        "result = "
                    };
                    writeln!(body, "{indent}{prefix}{};", expression.text)
                }
                Lifted::Statement(text) => writeln!(body, "{indent}{text}"),
                Lifted::Branch(condition, target) => {
                    if let Some(keyword) = regions.branch(start, target) {
                        writeln!(body, "{indent}{keyword} ({condition}) {{")
                    } else {
                        regions.target(target);
                        writeln!(
                            body,
                            "{indent}if_false ({condition}) goto {};",
                            labels[&target]
                        )
                    }
                }
            }
            .unwrap();
        } else {
            if in_task {
                body.push_str("}\n\n");
                in_task = false;
            }
            if !in_data {
                body.push_str("data {\n");
                in_data = true;
            }
            if let Some((size, text)) = data.get(&offset) {
                writeln!(body, "    {text}").unwrap();
                offset += size;
            } else {
                let start = offset;
                let padding = bytes[offset..].starts_with(&[0; 4]);
                offset += 1;
                while offset < bytes.len()
                    && analysis.at_offset(offset).is_none()
                    && !data.contains_key(&offset)
                    && !labels.contains_key(&offset)
                {
                    if padding {
                        if bytes[offset] != 0 {
                            break;
                        }
                    } else if offset - start >= 32 || bytes[offset..].starts_with(&[0; 4]) {
                        break;
                    }
                    offset += 1;
                }
                if bytes[start..offset].iter().all(|&b| b == 0) {
                    writeln!(body, "    zeros({});", offset - start).unwrap();
                    continue;
                }
                let mut hex = String::new();
                for b in &bytes[start..offset] {
                    write!(hex, "{b:02X}").unwrap();
                }
                writeln!(body, "    hex(\"{hex}\");").unwrap();
            }
        }
    }
    regions.close(&mut body, offset, false);
    if in_task || in_data {
        body.push_str("}\n");
    }
    if let Some(label) = labels.get(&bytes.len()) {
        writeln!(body, "{label}:").unwrap();
    }
    rendering.check_definitions(&analysis, definitions)?;
    let mut source = String::from("script scenario;\n");
    for import in rendering.imports {
        writeln!(source, "use std::{import};").unwrap();
    }
    source
        .push_str("\n// Original VM: eager expressions, shared memory, native event scheduling.\n");
    if !structured_events {
        writeln!(source, "code_base = {};\n", analysis.header.code_base_words).unwrap();
    }
    source.push_str(&wrap_calls(&regions.finish(&body)));
    // The input already passed VM admission. Exact byte equality below proves
    // the assembled source has the same program, including all event roots.
    let (restored, _, _) = super::Source::single("scenario", &source)?.assemble(definitions)?;
    if restored != bytes {
        let at = restored
            .iter()
            .zip(bytes)
            .position(|(a, b)| a != b)
            .unwrap_or(restored.len().min(bytes.len()));
        return Err(error(format!(
            "decompiled source differs at byte {at:#X} ({} vs {} bytes)",
            restored.len(),
            bytes.len()
        )));
    }
    Ok(Decompilation {
        source,
        instructions: analysis.instructions.len(),
        lifted_instructions: analysis.instructions.len() - intrinsic,
        intrinsic_instructions: intrinsic,
        identities: rendering.identities,
        message_identities: auxiliary_text.identities,
        message_controls: auxiliary_text.controls,
        promoted_message_controls: auxiliary_text.promoted_controls,
    })
}

#[derive(Default)]
struct Expression {
    text: String,
    operator: Option<CalculatorSpec>,
    constant: Option<i32>,
    literal_width: Option<&'static str>,
    value_domain: Option<String>,
    /// A temporary snapshot has a comparison domain, not a permanent slot type.
    snapshot_domain: Option<String>,
    // Only additions and bitwise ORs need their operands for subsequent naming.
    binary: Option<(&'static str, Box<Expression>, Box<Expression>)>,
}
impl Expression {
    fn text(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }
    fn operand(&self, minimum: u8) -> Cow<'_, str> {
        let precedence = match self.operator {
            None => u8::MAX,
            Some(op) => match op.form {
                OperatorForm::Prefix | OperatorForm::Noop => PREFIX_PRECEDENCE,
                OperatorForm::Postfix | OperatorForm::Index => POSTFIX_PRECEDENCE,
                _ => semantics::calculator_infix(op.symbol).unwrap().0,
            },
        };
        if precedence < minimum {
            Cow::Owned(format!("({})", self.text))
        } else {
            Cow::Borrowed(&self.text)
        }
    }
    fn infix(symbol: &str, left: &Self, right: &Self) -> String {
        let (precedence, _) = semantics::calculator_infix(symbol).unwrap();
        // Only assignments associate to the right. Even associative arithmetic
        // must preserve the instruction order of the original expression tree.
        let left = left.operand(precedence + u8::from(precedence == 1));
        let right = right.operand(precedence + u8::from(precedence != 1));
        format!("{left} {symbol} {right}")
    }
    fn binary(opcode: u8, symbol: &'static str, left: Self, right: Self) -> Self {
        Self {
            text: Self::infix(symbol, &left, &right),
            constant: left
                .constant
                .zip(right.constant)
                .and_then(|(a, b)| super::constant::binary(opcode, a, b)),
            binary: matches!(opcode, 0x31 | 0x37)
                .then(|| (symbol, Box::new(left), Box::new(right))),
            ..Self::default()
        }
    }
    fn prefix(opcode: u8, symbol: &str, value: Self) -> Self {
        // A leading minus followed by a number is a single signed push.
        // Adjacent signs can also lex as increment or decrement.
        let grouped = (symbol == "-" && value.text.starts_with(|c: char| c.is_ascii_digit()))
            || (symbol.ends_with(['+', '-']) && value.text.starts_with(['+', '-']));
        Self {
            text: if grouped {
                format!("{symbol}({})", value.text)
            } else {
                format!("{symbol}{}", value.operand(PREFIX_PRECEDENCE))
            },
            constant: value
                .constant
                .and_then(|n| super::constant::unary(opcode, n)),
            ..Self::default()
        }
    }
    /// Name the outermost declared base in an addition chain with one constant
    /// operand at each step. The other operand still computes the original index.
    fn name_indexed_base<'a>(
        &mut self,
        definitions: &'a Definitions,
        imports: &mut BTreeSet<String>,
        context: Context,
    ) -> Option<(&'a str, i32)> {
        let ("+", left, right) = self.binary.as_mut()? else {
            return None;
        };
        let (base, constant, offset) = match (left.constant, right.constant) {
            (Some(base), None) => (base, &mut **left, &mut **right),
            (None, Some(base)) => (base, &mut **right, &mut **left),
            _ => return None,
        };
        let domain = definitions
            .scoped_flag_base_domain(context, base)
            .unwrap_or("story::StoryFlagBase");
        let found = if definitions.name(domain, base).is_some() {
            constant.domain(Some(domain), definitions, imports);
            (domain, base)
        } else {
            offset.name_indexed_base(definitions, imports, context)?
        };
        self.text = Self::infix("+", left, right);
        Some(found)
    }
    fn treasure_reward(
        &mut self,
        definitions: &Definitions,
        imports: &mut BTreeSet<String>,
    ) -> bool {
        if let Some(("+", left, right)) = &mut self.binary
            && left.literal_width.is_some()
            && left.constant == Some(1024)
        {
            left.domain(
                Some("treasure::TreasureRewardEncoding"),
                definitions,
                imports,
            );
            self.text = Self::infix("+", left, right);
            true
        } else {
            false
        }
    }
    fn domain(
        &mut self,
        domain: Option<&str>,
        definitions: &Definitions,
        imports: &mut BTreeSet<String>,
    ) {
        self.domain_or_bound(domain, false, definitions, imports);
    }
    fn domain_or_bound(
        &mut self,
        domain: Option<&str>,
        allow_bound_before: bool,
        definitions: &Definitions,
        imports: &mut BTreeSet<String>,
    ) {
        self.annotate(
            domain,
            allow_bound_before,
            definitions,
            imports,
            Context::Unspecified,
        );
    }
    fn annotate<'a>(
        &mut self,
        domain: Option<&'a str>,
        allow_bound_before: bool,
        definitions: &'a Definitions,
        imports: &mut BTreeSet<String>,
        context: Context,
    ) -> Option<(&'a str, i32, Spelling)> {
        let domain = domain?;
        if let Some(value) = self.constant {
            let Some((name, spelling)) = definitions.spelling(domain, value, allow_bound_before)
            else {
                return Some((domain, value, Spelling::Numeric));
            };
            imports.insert(domain.split("::").next().unwrap().into());
            if let Some(width) = self.literal_width {
                self.text = if width == literal_width(value) {
                    name
                } else {
                    format!("{width}({name})")
                };
            } else if matches!(domain, "scenario::DialogueFlag" | "scenario::AnimationFlag")
                && let Some(("|", left, right)) = &mut self.binary
            {
                left.domain(Some(domain), definitions, imports);
                right.domain(Some(domain), definitions, imports);
                self.text = Self::infix("|", left, right);
            } else {
                // Replacing a constant calculator tree with a push would change
                // matching bytecode. The symbol is checked against the retained
                // encoding, without emitting an extra literal or operation.
                self.text = format!("encoded({name}, {})", self.text);
                self.operator = None;
            }
            Some((domain, value, spelling))
        } else if domain == "story::StoryFlag" {
            let (base, value) = self.name_indexed_base(definitions, imports, context)?;
            Some((base, value, Spelling::IndexedBase))
        } else {
            None
        }
    }
}
fn literal(
    i: &Instruction,
    domain: Option<&ConstantDomain>,
    definitions: &Definitions,
    imports: &mut BTreeSet<String>,
) -> Expression {
    let n = i.operand;
    let width = i.encoding.mnemonic.strip_prefix("push.").unwrap();
    let mut expression = Expression {
        text: if literal_width(n) == width {
            n.to_string()
        } else {
            format!("{width}({n})")
        },
        literal_width: Some(width),
        constant: Some(n),
        ..Expression::default()
    };
    expression.domain_or_bound(
        domain.map(|d| d.name.as_str()),
        domain.is_some_and(|d| d.bound_before),
        definitions,
        imports,
    );
    expression
}
fn global_value_domain(address: i32) -> Option<&'static str> {
    match address {
        0x40 => Some("story::StoryStage"),
        0x4c => Some("story::ColetteAngelStage"),
        0x50 => Some("world::MusicBankId"),
        0x124 => Some("characters::CharacterId"),
        0x128 => Some("story::KateRescueStage"),
        0x12c => Some("story::ManaLeafHerbStage"),
        0x13c => Some("story::SideEventState"),
        0xb8 => Some("story::PalmacostaRanchAssaultStage"),
        0xbc => Some("story::PalmacostaRanchDorrStage"),
        0xc0 => Some("story::FireSealStage"),
        0xc4 => Some("story::WaterSealStage"),
        0xc8 => Some("story::WindSealStage"),
        0xcc => Some("story::LightSealStage"),
        0xd0 => Some("story::BoltzmanTowerKeyStage"),
        0xd4 => Some("story::PietroInfiltrationStage"),
        0xd8 => Some("story::AsgardRanchEarlyRouteStage"),
        0xdc => Some("story::AsgardRanchLaterRouteStage"),
        0xe0 => Some("story::AsgardRanchStage"),
        0xe4 => Some("story::BookOfRegenerationStage"),
        0xe8 => Some("story::CelsiusPactStage"),
        0xec => Some("story::GnomePactStage"),
        0xf0 => Some("story::ShadowPactStage"),
        0xf8 => Some("story::LuinRebuildingStage"),
        0x130 => Some("story::LinkiteTreeStage"),
        // Counters and newly recovered words are not generic milestones.
        _ => None,
    }
}

/// Report direct globals and must-proven snapshots. Snapshot slots have no
/// permanent type: only comparisons are identities, never overwriting literals.
fn global_constants(
    analysis: &scenario::Analysis,
    labels: &BTreeMap<usize, String>,
    snapshot_origins: &BTreeMap<u32, Origin>,
    definitions: &Definitions,
    context: Context,
    global_roles: &BTreeMap<u32, &'static str>,
    constant_domains: &mut BTreeMap<u32, ConstantDomain>,
) -> Vec<IdentityUse> {
    analysis
        .instructions
        .values()
        .filter_map(|load| {
            if load.encoding.mnemonic != "load.s32" || global_roles.contains_key(&load.pc) {
                return None;
            }
            let address = load.operand;
            let origin = snapshot_origins
                .get(&load.pc)
                .copied()
                .unwrap_or(Origin::Global(address));
            let snapshot = origin != Origin::Global(address);
            let domain = match origin {
                Origin::Global(origin) => {
                    definitions.name("story::GlobalId", scenario::global_index(origin)?)?;
                    global_value_domain(origin)?
                }
                Origin::BattleOutcome => "battle::BattleOutcome",
            };
            let literal = analysis.instructions.get(&load.end_pc())?;
            let calculate = analysis.instructions.get(&literal.end_pc())?;
            if !literal.encoding.mnemonic.starts_with("push.")
                || calculate.encoding.mnemonic != "calc"
                || !matches!(calculate.operand, 0x10 | 0x20..=0x25)
                || (snapshot && calculate.operand == 0x10)
                || labels.contains_key(&literal.offset)
                || labels.contains_key(&calculate.offset)
            {
                return None;
            }
            let value = literal.operand;
            let bound_before = calculate.operand == 0x22;
            let domain = definitions.scoped_comparison_domain(
                Some(domain),
                context,
                Some(value),
                bound_before,
            )?;
            let named = definitions.name(domain, value).is_some();
            let bound_before =
                !named && bound_before && definitions.bound_before(domain, value).is_some();
            if snapshot || bound_before {
                constant_domains.insert(
                    literal.pc,
                    ConstantDomain {
                        name: domain.into(),
                        bound_before,
                    },
                );
            }
            Some(IdentityUse {
                pc: load.pc,
                native: if origin == Origin::BattleOutcome {
                    "memory::battle_outcome"
                } else if snapshot {
                    "memory::snapshot32"
                } else {
                    "memory::constant32"
                }
                .into(),
                parameter: match origin {
                    Origin::BattleOutcome => {
                        format!("{address:#x} from battle/{:#x}", calculate.operand)
                    }
                    Origin::Global(origin) if snapshot => {
                        format!("{address:#x} from {origin:#x}/{:#x}", calculate.operand)
                    }
                    _ => format!("{address:#x}/{:#x}", calculate.operand),
                },
                domain: domain.into(),
                value,
                symbolic: named || bound_before,
                partial_mask: false,
            })
        })
        .collect()
}

fn memory(
    i: &Instruction,
    width: Width,
    definitions: &Definitions,
    snapshot_origins: &BTreeMap<u32, Origin>,
    global_roles: &BTreeMap<u32, &'static str>,
    imports: &mut BTreeSet<String>,
) -> Expression {
    let address = i.operand;
    let role = global_roles.get(&i.pc).copied();
    if width == Width::S32
        && let Some(index) = scenario::global_index(address)
    {
        let name = role
            .and_then(|domain| definitions.name(domain, index))
            .or_else(|| definitions.name("story::GlobalId", index));
        if let Some(name) = name {
            imports.insert("story".into());
            return Expression {
                text: format!("globals[{name}]"),
                value_domain: if role.is_some() {
                    None
                } else {
                    global_value_domain(address).map(str::to_owned)
                },
                ..Expression::default()
            };
        }
    }
    // Address aliases are optional and width-specific. They name shared cells,
    // without giving the values in those cells an identity domain.
    let offset_domain = match width {
        Width::S8 => Some("story::ByteOffset"),
        Width::S16 => Some("story::HalfwordOffset"),
        Width::S32 => None,
    };
    let offset = offset_domain
        .and_then(|domain| definitions.name(domain, address))
        .map_or_else(
            || format!("0x{address:04X}"),
            |name| {
                imports.insert("story".into());
                name.to_owned()
            },
        );
    let mut expression = Expression::text(format!("memory::i{}[{offset}]", width.bytes() * 8));
    expression.snapshot_domain = snapshot_origins
        .get(&i.pc)
        .and_then(|&origin| match origin {
            Origin::Global(origin) => global_value_domain(origin),
            Origin::BattleOutcome => Some("battle::BattleOutcome"),
        })
        .map(str::to_owned);
    expression
}

enum Lifted {
    Eval(Expression),
    Branch(String, usize),
    Statement(String),
}

/// Recognize an exactly contiguous expression/call tree. Labels are barriers:
/// values crossing an incoming edge must remain explicit VM operations.
fn lift(
    start: u32,
    analysis: &scenario::Analysis,
    labels: &BTreeMap<usize, String>,
    definitions: &Definitions,
    rendering: &mut Rendering,
) -> Option<(usize, Lifted)> {
    let mut values: Vec<Expression> = Vec::new();
    // The VM has separate argument and operand stacks. For a source call to
    // preserve evaluation order, its arguments must form a contiguous tree
    // above the same pending operands until the native instruction consumes them.
    let mut arguments: Vec<(Expression, usize)> = Vec::new();
    let mut line = super::straight_line(analysis, labels, start).peekable();
    // Limits keep malformed or very large blocks from causing quadratic scans.
    for _ in 0..1024 {
        let i = line.next()?;
        if let Some(operand) = rendering.operand(i, definitions) {
            values.push(operand);
            continue;
        }
        let reserved = arguments.last().map_or(0, |(_, depth)| *depth);
        match i.operation().ok()? {
            // A standalone argument reuses the register, including across jumps.
            Op::Argument if values.is_empty() => {
                arguments.push((Expression::text("result".into()), 0))
            }
            Op::Calculate(0) => {
                if reserved != 0 && values.len() <= reserved {
                    return None;
                }
                let argument = line.next_if(|i| i.encoding.mnemonic == "arg");
                let expression = values.pop().or_else(|| {
                    // The retail interpreter aliases its depth word immediately
                    // below an empty operand stack. This exact sequence passes
                    // -1 as a native argument, then restores depth with a push.
                    // Keep the original operations while expressing the value.
                    let push = analysis.at_offset(argument?.end_offset())?;
                    let end = analysis.at_offset(push.end_offset())?;
                    (push.encoding.mnemonic.starts_with("push.")
                        && end.encoding.mnemonic == "calc"
                        && end.operand == 0
                        && !arguments.is_empty())
                    .then(|| Expression::text("stack_depth()".into()))
                })?;
                if argument.is_some() {
                    arguments.push((expression, values.len()));
                } else if values.is_empty() && arguments.is_empty() {
                    if let Some(branch) = line.next_if(|i| i.encoding.mnemonic == "branch_false") {
                        // PC targets are relative to the same code base as i.
                        let target = analysis.header.code_base() + branch.operand as usize * 2;
                        return Some((
                            branch.end_offset(),
                            Lifted::Branch(expression.text, target),
                        ));
                    }
                    return Some((i.end_offset(), Lifted::Eval(expression)));
                } else {
                    return None;
                }
            }
            Op::Calculate(opcode) => {
                let spec = semantics::calculator(opcode)?;
                if values.len() < reserved + usize::from(spec.inputs) {
                    return None;
                }
                let mut expression = match spec.form {
                    OperatorForm::Prefix | OperatorForm::Noop => {
                        let value = values.pop()?;
                        let symbol = match spec.opcode {
                            3 => "++",
                            4 => "--",
                            _ => spec.symbol,
                        };
                        Expression::prefix(spec.opcode, symbol, value)
                    }
                    OperatorForm::Postfix => {
                        let value = values.pop()?;
                        Expression::text(format!(
                            "{}{}",
                            value.operand(POSTFIX_PRECEDENCE),
                            if spec.opcode == 1 { "++" } else { "--" }
                        ))
                    }
                    OperatorForm::Index => {
                        let right = values.pop()?;
                        let left = values.pop()?;
                        Expression::text(format!(
                            "{}[{}]",
                            left.operand(POSTFIX_PRECEDENCE),
                            right.text
                        ))
                    }
                    OperatorForm::Binary
                    | OperatorForm::Assignment
                    | OperatorForm::CompoundAssignment => {
                        let mut right = values.pop()?;
                        let mut left = values.pop()?;
                        if matches!(spec.opcode, 0x10 | 0x20..=0x25) {
                            let mut name_operand =
                                |operand: &mut Expression, peer: &Expression, bound| {
                                    let hint = if spec.opcode == 0x10 {
                                        peer.value_domain.as_deref()
                                    } else {
                                        peer.value_domain
                                            .as_deref()
                                            .or(peer.snapshot_domain.as_deref())
                                    };
                                    let domain = definitions.scoped_comparison_domain(
                                        hint,
                                        rendering.context,
                                        operand.constant,
                                        bound,
                                    );
                                    operand.domain_or_bound(
                                        domain,
                                        bound,
                                        definitions,
                                        &mut rendering.imports,
                                    );
                                };
                            name_operand(&mut right, &left, spec.opcode == 0x22);
                            name_operand(&mut left, &right, spec.opcode == 0x23);
                        }
                        Expression::binary(spec.opcode, spec.symbol, left, right)
                    }
                    _ => return None,
                };
                expression.operator = Some(spec);
                let annotation = rendering.constant_domains.get(&i.pc);
                expression.domain_or_bound(
                    annotation.map(|d| d.name.as_str()),
                    annotation.is_some_and(|d| d.bound_before),
                    definitions,
                    &mut rendering.imports,
                );
                values.push(expression);
            }
            Op::Native(opcode) => {
                let native = NativeProcedure::get(opcode)?;
                let at = arguments.len().checked_sub(native.arguments.len())?;
                if arguments
                    .get(at)
                    .is_some_and(|(_, depth)| *depth != values.len())
                {
                    return None;
                }
                let mut args: Vec<_> = arguments.drain(at..).map(|(arg, _)| arg).collect();
                let argument_values: Vec<_> = args.iter().map(|arg| arg.constant).collect();
                for (index, arg) in args.iter_mut().enumerate() {
                    if domains::message_slot(native.opcode, index, &argument_values)
                        && let (Some(value), Some(width)) = (arg.constant, arg.literal_width)
                        && (value as usize) < rendering.message_count
                    {
                        let name = super::auxiliary::line_name(value as usize);
                        arg.text = if width == literal_width(value) {
                            name
                        } else {
                            format!("{width}({name})")
                        };
                        continue;
                    }
                    if index == 0
                        && let Some(slot) = rendering.reset_slots.get(&i.pc)
                        && let (Some(value), Some(width)) = (arg.constant, arg.literal_width)
                        && value == slot.base + slot.index
                    {
                        let domain = "story::StoryFlagBase";
                        let name = definitions.name(domain, slot.base)?;
                        let text = format!("flag_slot({name}, {})", slot.index);
                        arg.text = if width == literal_width(value) {
                            text
                        } else {
                            format!("{width}({text})")
                        };
                        rendering.imports.insert("story".into());
                        rendering.identities.push(IdentityUse {
                            pc: i.pc,
                            native: format!("bank_reset::{}", native.name),
                            parameter: format!("{}[{}]", native.arguments[index], slot.index),
                            domain: domain.into(),
                            value: slot.base,
                            symbolic: true,
                            partial_mask: false,
                        });
                        continue;
                    }
                    if native.opcode == 0x35
                        && index == 1
                        && arg.treasure_reward(definitions, &mut rendering.imports)
                    {
                        rendering.identities.push(IdentityUse {
                            pc: i.pc,
                            native: native.name.to_owned(),
                            parameter: "reward_base".into(),
                            domain: "treasure::TreasureRewardEncoding".into(),
                            value: 1024,
                            symbolic: definitions
                                .name("treasure::TreasureRewardEncoding", 1024)
                                .is_some(),
                            partial_mask: false,
                        });
                        continue;
                    }
                    let domain = rendering
                        .operand_profiles
                        .domain(i.pc, native, index, arg.constant, definitions)
                        .or_else(|| {
                            domains::argument(
                                native,
                                index,
                                &argument_values,
                                rendering.context,
                                definitions,
                            )
                        });
                    if let Some((domain, value, spelling)) = arg.annotate(
                        domain,
                        false,
                        definitions,
                        &mut rendering.imports,
                        rendering.context,
                    ) {
                        rendering.identities.push(IdentityUse {
                            pc: i.pc,
                            native: if spelling == Spelling::IndexedBase {
                                format!("indexed::{}", native.name)
                            } else {
                                native.name.to_owned()
                            },
                            parameter: native.arguments[index].to_owned(),
                            domain: domain.into(),
                            value,
                            symbolic: spelling != Spelling::Numeric,
                            partial_mask: spelling == Spelling::PartialMask,
                        });
                    }
                }
                let text = format!(
                    "native::{}({})",
                    native.name,
                    args.iter()
                        .zip(native.arguments)
                        .map(|(a, name)| {
                            if name.starts_with("arg") && name[3..].parse::<u32>().is_ok() {
                                a.text.clone()
                            } else {
                                format!("{name}: {}", a.text)
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                if native.returns_value == Some(true) {
                    let mut expression = Expression::text(text);
                    expression.value_domain =
                        domains::result(native, &argument_values).map(str::to_owned);
                    values.push(expression);
                } else if values.is_empty() && arguments.is_empty() {
                    return Some((i.end_offset(), Lifted::Statement(format!("{text};"))));
                } else {
                    return None;
                }
            }
            _ => return None,
        }
    }
    None
}

mod regions;

/// Keep the large native configuration calls useful to edit one parameter at a
/// time. Nested calls stay intact; splitting does not change token order.
pub(crate) fn wrap_calls(source: &str) -> String {
    let mut output = String::new();
    for line in source.lines() {
        let text = line.trim_start();
        let indent = &line[..line.len() - text.len()];
        if let Some(text) = text.strip_suffix(';') {
            let (prefix, call) = if text.starts_with("result = ")
                || text.starts_with("memory::")
                || text.starts_with("globals[")
            {
                text.split_at(text.find(" = ").map_or(0, |at| at + 3))
            } else {
                ("", text)
            };
            if let Some(wrapped) = wrap_native_call(call, indent, prefix.len()) {
                writeln!(output, "{indent}{prefix}{wrapped};").unwrap();
                continue;
            }
        }
        writeln!(output, "{line}").unwrap();
    }
    output
}

/// Wrap only outer arguments of a native call, leaving nested expressions intact.
fn wrap_native_call(call: &str, indent: &str, prefix_len: usize) -> Option<String> {
    if indent.len() + prefix_len + call.len() < 120 || !call.starts_with("native::") {
        return None;
    }
    let (name, arguments) = call.strip_suffix(')')?.split_once('(')?;
    let mut depth = 0usize;
    let mut quoted = false;
    let mut escaped = false;
    let mut parts = Vec::new();
    let mut start = 0;
    for (index, character) in arguments.char_indices() {
        match character {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            _ if quoted => {}
            '(' | '[' => depth += 1,
            // An early outer ')' means the call is only part of a larger expression.
            ')' | ']' => depth = depth.checked_sub(1)?,
            ',' if depth == 0 => {
                parts.push(arguments[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    if quoted || depth != 0 || parts.is_empty() {
        return None;
    }
    parts.push(arguments[start..].trim());
    let separator = format!(",\n{indent}    ");
    Some(format!(
        "{name}(\n{indent}    {}\n{indent})",
        parts.join(&separator)
    ))
}

pub(super) struct MessageExpression {
    pub text: String,
    pub imports: BTreeSet<String>,
    pub identities: Vec<IdentityUse>,
}

pub(super) fn message_expression(
    bytes: &[u8],
    control: u8,
    definitions: &Definitions,
    context: Context,
) -> Result<Option<MessageExpression>, Diagnostic> {
    let analysis = scenario::analyze_message(bytes).map_err(error)?;
    let labels = BTreeMap::new();
    let mut rendering = Rendering::analyze(
        &analysis,
        &labels,
        &BTreeSet::from([0]),
        definitions,
        context,
        Default::default(),
    )?;
    let Some((end, Lifted::Eval(mut expression))) =
        lift(0, &analysis, &labels, definitions, &mut rendering)
    else {
        return Ok(None);
    };
    if end + 2 != bytes.len()
        || analysis
            .at_offset(end)
            .is_none_or(|i| i.encoding.mnemonic != "end")
    {
        return Ok(None);
    }
    // The terminating calculator instruction owns the control's result.
    let end_pc = (end / 2 - 1) as u32;
    let domain = match control {
        1 if expression.constant == Some(999999) => Some("scenario::ActorSelector"),
        1 => Some("characters::CharacterId"),
        4 => Some("items::ItemId"),
        9 if matches!(expression.constant, Some(-1 | 0)) => Some("scenario::VoiceControl"),
        // A high-nibble8 reference is the native direct-stream
        // path, not an archive/member reference.
        9 if expression
            .constant
            .is_some_and(|value| value as u32 & 0xf0000000 == 0x80000000) =>
        {
            None
        }
        9 => Some("resources::VoiceArchiveReference"),
        17 => Some("characters::TitleId"),
        18 => Some("techniques::TechniqueId"),
        _ => None,
    };
    if let Some((domain, value, spelling)) = expression.annotate(
        domain,
        false,
        definitions,
        &mut rendering.imports,
        Context::Unspecified,
    ) {
        rendering.identities.push(IdentityUse {
            pc: end_pc,
            native: "message::value".into(),
            parameter: "value".into(),
            domain: domain.into(),
            value,
            symbolic: spelling != Spelling::Numeric,
            partial_mask: false,
        });
    }
    rendering.check_definitions(&analysis, definitions)?;
    Ok(Some(MessageExpression {
        text: wrap_native_call(&expression.text, "    ", "message_control(".len())
            .unwrap_or(expression.text),
        imports: rendering.imports,
        identities: rendering.identities,
    }))
}
