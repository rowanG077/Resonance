use super::provenance::Origin;
use super::{
    Context, Definitions, Labels, POSTFIX_PRECEDENCE, PREFIX_PRECEDENCE, domains, error,
    literal_encoding,
};
use super::{catalog::Spelling, operand_profiles::OperandProfiles};
use crate::compiler::Checked;
use crate::message::TextEncoding;
use crate::{
    NativeCall, Op, Width,
    scenario::{self, Encoding, Instruction},
    semantics::{self, CalculatorSpec, NativeProcedure, OperatorForm},
};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};
use symphonia_constants::*;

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
    /// The PC is relative to this control's expression.
    pub identity: IdentityUse,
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

type Annotation<'a> = (&'a str, i32, Spelling);

fn identity(
    pc: u32,
    native: &str,
    parameter: &str,
    (domain, value, spelling): Annotation,
) -> IdentityUse {
    IdentityUse {
        pc,
        native: if spelling == Spelling::IndexedBase {
            format!("indexed::{native}")
        } else {
            native.into()
        },
        parameter: parameter.into(),
        domain: domain.into(),
        value,
        symbolic: spelling != Spelling::Numeric,
        partial_mask: spelling == Spelling::PartialMask,
    }
}
fn known(domain: &str, value: i32, named: bool) -> Annotation<'_> {
    (
        domain,
        value,
        if named {
            Spelling::Symbolic
        } else {
            Spelling::Numeric
        },
    )
}

struct Rendering<'a> {
    analysis: &'a scenario::Analysis,
    labels: &'a Labels,
    definitions: &'a Definitions,
    imports: BTreeSet<String>,
    identities: Vec<IdentityUse>,
    constant_domains: BTreeMap<u32, (&'a str, bool)>,
    roles: BTreeMap<u32, &'static str>,
    snapshots: BTreeMap<u32, Origin>,
    reset_slots: BTreeMap<u32, super::bank_reset::Slot>,
    message_count: usize,
    intrinsic: usize,
    operand_profiles: OperandProfiles,
    context: Context,
}

impl<'a> Rendering<'a> {
    fn analyze(
        analysis: &'a scenario::Analysis,
        labels: &'a Labels,
        definitions: &'a Definitions,
        context: Context,
        operand_profiles: OperandProfiles,
    ) -> Self {
        let roles = operand_profiles
            .pcs()
            .filter_map(|pc| analysis.instruction(*pc))
            .filter_map(|i| operand_profiles.global_role(i).map(|domain| (i.pc, domain)))
            .collect();
        let (snapshots, copies) =
            super::provenance::analyze(analysis, &definitions.global_domains, &roles);
        let mut rendering = Self {
            analysis,
            labels,
            definitions,
            context,
            roles,
            snapshots,
            operand_profiles,
            imports: BTreeSet::new(),
            identities: Vec::new(),
            constant_domains: BTreeMap::new(),
            reset_slots: super::bank_reset::analyze(analysis, labels, definitions),
            message_count: 0,
            intrinsic: 0,
        };
        // Keep audit order stable: comparison proofs, profile-specific roles, then copies.
        for load in analysis.instructions() {
            if let Some(usage) = rendering.global_constant(load) {
                rendering.identities.push(usage);
            }
        }
        let profiles = &rendering.operand_profiles;
        for i in profiles.pcs().filter_map(|pc| analysis.instruction(*pc)) {
            if let Some((literal, calculate)) = rendering.following_pair(i)
                && let Some(domain) =
                    profiles.flag_constant_domain(i, literal, calculate, definitions)
            {
                rendering
                    .constant_domains
                    .insert(literal.pc, (domain, false));
                let parameter = format!("{:#x}/0x10", i.operand);
                let proof = known(domain, literal.operand, true);
                let native = "memory::flag_constant32";
                rendering
                    .identities
                    .push(identity(i.pc, native, &parameter, proof));
            }
            if let Some(&domain) = rendering.roles.get(&i.pc) {
                let value = scenario::global_index(i.operand).expect("profiled global address");
                if definitions.name(domain, value).is_some() {
                    let parameter = format!("{:#x}", i.operand);
                    let proof = known(domain, value, true);
                    let native = "memory::global_alias";
                    rendering
                        .identities
                        .push(identity(i.pc, native, &parameter, proof));
                }
            }
        }
        for usage in copies {
            let value = usage.value;
            let domain = definitions
                .scoped(usage.domain, context, value)
                .unwrap_or(usage.domain);
            let proof = known(domain, value, definitions.name(domain, value).is_some());
            let pc = usage.constant_pc;
            rendering.constant_domains.insert(pc, (domain, false));
            let parameter = format!(
                "{}.{} via {:#X} at {:#X}",
                usage.native, usage.parameter, usage.address, usage.use_pc
            );
            rendering
                .identities
                .push(identity(pc, "memory::copy", &parameter, proof));
        }
        rendering
    }

    fn following_pair(&self, i: &Instruction) -> Option<(&'a Instruction, &'a Instruction)> {
        let literal = self.analysis.instruction(i.end_pc())?;
        let calc = self.analysis.instruction(literal.end_pc())?;
        (!self.labels.contains_key(&literal.offset) && !self.labels.contains_key(&calc.offset))
            .then_some((literal, calc))
    }

    /// Push and load must use the same identity annotations in expressions and
    /// in explicit VM instructions at control-flow boundaries.
    fn operand(&mut self, i: &Instruction, op: &Op) -> Option<Expression> {
        match *op {
            Op::Push(n) => {
                let width = i.encoding;
                let mut expr = Expression {
                    text: spell_literal(width, n, n.to_string()),
                    literal_width: Some(width),
                    constant: Some(n),
                    ..Expression::default()
                };
                self.name_constant(i.pc, &mut expr);
                Some(expr)
            }
            Op::Load(_, width) => Some(self.memory(i, width)),
            _ => None,
        }
    }

    fn name_constant(&mut self, pc: u32, expr: &mut Expression) {
        if let Some(&(domain, bound)) = self.constant_domains.get(&pc) {
            self.annotate(expr, domain, bound);
        }
    }

    fn check_definitions(&self) -> Checked {
        let definitions = self.definitions;
        // An absent definitions file is a configuration error, not evidence that
        // the original identity is unknown. Never silently downgrade it to a number.
        for identity in &self.identities {
            definitions.require(&identity.domain)?;
        }
        for i in self.analysis.instructions() {
            if i.encoding == Encoding::Load32 && scenario::global_index(i.operand).is_some() {
                definitions.require(GlobalId::SCRIPT_DOMAIN)?;
                if !self.roles.contains_key(&i.pc)
                    && let Some(domain) = definitions.global_domains.get(&i.operand)
                {
                    definitions.require(domain)?;
                }
            }
            if i.encoding == Encoding::Native
                && matches!(
                    u8::try_from(i.operand)
                        .ok()
                        .and_then(NativeCall::from_opcode),
                    Some(NativeCall::ResolveScriptResource | NativeCall::ConfigureActorAnimation)
                )
                && self.context.is_field()
            {
                definitions.require(FieldAnimationId::SCRIPT_DOMAIN)?;
                definitions.require(FieldModelId::SCRIPT_DOMAIN)?;
            }
        }
        Ok(())
    }
}

/// A validated, unchanged scenario and its runtime view. Lifting works on a
/// private copy so recovered instructions cannot become executable roots.
pub struct Binary {
    analysis: scenario::Analysis,
    program: crate::Program,
}

impl Binary {
    pub fn decode_utf8(bytes: &[u8]) -> Result<Self, crate::ProgramError> {
        let (program, analysis) = crate::Program::decode_with_analysis_utf8(bytes)?;
        Ok(Self { analysis, program })
    }

    pub fn analysis(&self) -> &scenario::Analysis {
        &self.analysis
    }
    pub fn program(&self) -> &crate::Program {
        &self.program
    }
    pub fn into_analysis(self) -> scenario::Analysis {
        self.analysis
    }

    pub fn decompile(&self, definitions: &Definitions, context: Context) -> Checked<Decompilation> {
        let profiles = OperandProfiles::for_bytes(&self.analysis.data, context);
        decompile_with_profiles(self.analysis.clone(), definitions, context, profiles)
    }
}

/// Lift every reachable instruction and preserve the resource's remaining data.
/// Every result is compiled and compared to the input before being returned.
/// The original header does not record whether the text has been normalized.
pub fn decompile(
    bytes: &[u8],
    definitions: &Definitions,
    context: Context,
    encoding: TextEncoding,
) -> Checked<Decompilation> {
    let mut analysis = scenario::Analysis::decode(bytes).map_err(|e| error(e.to_string()))?;
    analysis.text_encoding = encoding;
    let profiles = OperandProfiles::for_bytes(bytes, context);
    decompile_with_profiles(analysis, definitions, context, profiles)
}

pub(super) fn decompile_with_profiles(
    mut analysis: scenario::Analysis,
    definitions: &Definitions,
    context: Context,
    operand_profiles: OperandProfiles,
) -> Checked<Decompilation> {
    let labels = registry::targets(&mut analysis);
    let bytes = analysis.data.as_ref();
    let mut rendering =
        Rendering::analyze(&analysis, &labels, definitions, context, operand_profiles);
    let mut body = String::new();
    let data = rendering.registry(&mut body)?;
    let auxiliary_text =
        super::auxiliary::prepare(&analysis, &labels, &data, (definitions, context))?;
    let auxiliary = analysis.header.auxiliary_offset();
    let structured_events = !body.is_empty();
    let mut offset = if structured_events {
        analysis.header.code_base()
    } else {
        0
    };
    #[derive(PartialEq)]
    enum Section {
        Task,
        Data,
    }
    let mut section = None;
    rendering.imports.extend(auxiliary_text.imports);
    rendering.message_count = auxiliary_text.count;
    let mut regions = regions::Regions::new(&analysis, &labels);
    while offset < bytes.len() {
        regions.close(&mut body, offset, false);
        if let Some(first) = regions.open_case(&mut body, offset)
            && first != offset
        {
            offset = first;
            continue;
        }
        let instruction = analysis.at_offset(offset);
        let label = labels.get(&offset);
        let task = label.is_some_and(|l| l.task);
        let close = match section {
            Some(Section::Task) => task || instruction.is_none(),
            Some(Section::Data) => label.is_some() || instruction.is_some(),
            None => false,
        };
        if close {
            body.push_str("}\n\n");
            section = None;
        }
        if let Some(label) = label.map(|l| &l.name) {
            if instruction.is_none() {
                writeln!(body, "{label}:").unwrap();
            } else if task {
                writeln!(body, "pub task {label}() {{").unwrap();
                section = Some(Section::Task);
            } else {
                regions.label(&mut body, offset, label);
            }
        }
        if offset == auxiliary && !auxiliary_text.table.is_empty() {
            body.push_str(&auxiliary_text.table);
            offset = auxiliary_text.end;
            continue;
        }
        if let Some(i) = instruction {
            if section.is_none() {
                writeln!(body, "task code_{:04X}() {{", i.pc).unwrap();
                section = Some(Section::Task);
            }
            offset = rendering.statement(i, &mut regions, &mut body)?;
        } else {
            if section.is_none() {
                body.push_str("data {\n");
                section = Some(Section::Data);
            }
            if let Some((size, text)) = data.get(&offset) {
                writeln!(body, "    {text}").unwrap();
                offset += size;
            } else {
                offset = rendering.raw(&data, offset, &mut body);
            }
        }
    }
    regions.close(&mut body, offset, false);
    if section.is_some() {
        body.push_str("}\n");
    }
    if let Some(label) = labels.get(&bytes.len()).map(|l| &l.name) {
        writeln!(body, "{label}:").unwrap();
    }
    rendering.check_definitions()?;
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
    let intrinsic = rendering.intrinsic;
    let instructions = analysis.instructions().count();
    Ok(Decompilation {
        source,
        instructions,
        lifted_instructions: instructions - intrinsic,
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
    literal_width: Option<Encoding>,
    value_domain: Option<&'static str>,
    /// A temporary snapshot has a comparison domain, not a permanent slot type.
    snapshot_domain: Option<&'static str>,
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
    fn binary(spec: CalculatorSpec, left: Self, right: Self) -> Self {
        let symbol = spec.symbol;
        Self {
            text: Self::infix(symbol, &left, &right),
            constant: spec.fold(left.constant, right.constant),
            binary: matches!(spec.opcode, 0x31 | 0x37)
                .then(|| (symbol, Box::new(left), Box::new(right))),
            ..Self::default()
        }
    }
    fn prefix(spec: CalculatorSpec, value: Self) -> Self {
        let symbol = spec.spelling();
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
            constant: spec.fold(value.constant, None),
            ..Self::default()
        }
    }
}

impl<'a> Rendering<'a> {
    /// Name the outermost declared base in an addition chain with one constant
    /// operand at each step. The other operand still computes the original index.
    fn indexed_base(&mut self, expr: &mut Expression) -> Option<Annotation<'a>> {
        let ("+", left, right) = expr.binary.as_mut()? else {
            return None;
        };
        let (base, constant, offset) = match (left.constant, right.constant) {
            (Some(base), None) => (base, &mut **left, &mut **right),
            (None, Some(base)) => (base, &mut **right, &mut **left),
            _ => return None,
        };
        let domain = self
            .definitions
            .scoped(StoryFlagBase::SCRIPT_DOMAIN, self.context, base)
            .unwrap_or(StoryFlagBase::SCRIPT_DOMAIN);
        let proof = if self.definitions.name(domain, base).is_some() {
            self.annotate(constant, domain, false);
            (domain, base, Spelling::IndexedBase)
        } else {
            self.indexed_base(offset)?
        };
        expr.text = Expression::infix("+", left, right);
        Some(proof)
    }

    fn use_domain(&mut self, domain: &str) {
        self.imports
            .insert(domain.split("::").next().unwrap().into());
    }

    fn annotate(
        &mut self,
        expr: &mut Expression,
        domain: &'a str,
        bound: bool,
    ) -> Option<Annotation<'a>> {
        let value = expr.constant?;
        let Some((name, spelling)) = self.definitions.spelling(domain, value, bound) else {
            return Some((domain, value, Spelling::Numeric));
        };
        self.use_domain(domain);
        if let Some(width) = expr.literal_width {
            expr.text = spell_literal(width, value, name);
        } else if matches!(
            domain,
            DialogueFlag::SCRIPT_DOMAIN | AnimationFlag::SCRIPT_DOMAIN
        ) && let Some(("|", left, right)) = &mut expr.binary
        {
            self.annotate(left, domain, false);
            self.annotate(right, domain, false);
            expr.text = Expression::infix("|", left, right);
        } else {
            // Replacing a constant calculator tree with a push would change
            // matching bytecode. The symbol is checked against the retained
            // encoding, without emitting an extra literal or operation.
            expr.text = format!("encoded({name}, {})", expr.text);
            expr.operator = None;
        }
        Some((domain, value, spelling))
    }
}
/// A name or number can omit its width only when the compiler would emit the same push.
fn spell_literal(width: Encoding, value: i32, text: String) -> String {
    if literal_encoding(value) == width {
        text
    } else {
        let name = width
            .mnemonic()
            .strip_prefix("push.")
            .expect("literal encoding");
        format!("{name}({text})")
    }
}

impl Origin {
    fn domain(self, definitions: &Definitions) -> Option<&'static str> {
        match self {
            Self::Global(address) => definitions.global_domains.get(&address).copied(),
            Self::BattleOutcome => Some(BattleOutcome::SCRIPT_DOMAIN),
        }
    }
}

impl Rendering<'_> {
    /// Report direct globals and must-proven snapshots. Snapshot slots have no
    /// permanent type: only comparisons are identities, never overwriting literals.
    fn global_constant(&mut self, load: &Instruction) -> Option<IdentityUse> {
        if load.encoding != Encoding::Load32 || self.roles.contains_key(&load.pc) {
            return None;
        }
        let address = load.operand;
        let origin = self
            .snapshots
            .get(&load.pc)
            .copied()
            .unwrap_or(Origin::Global(address));
        let snapshot = origin != Origin::Global(address);
        let defs = self.definitions;
        let hint = origin.domain(defs)?;
        let (literal, calculate) = self.following_pair(load)?;
        let op = calculate.operand;
        if !matches!(literal.decoded(), Some(crate::Op::Push(_)))
            || calculate.encoding != Encoding::Calc
            || !matches!(op, 0x10 | 0x20..=0x25)
            || (snapshot && op == 0x10)
        {
            return None;
        }
        let value = literal.operand;
        let (domain, bound) = defs.comparison(hint, self.context, value, op == 0x22);
        let named = defs.name(domain, value).is_some();
        if snapshot || bound {
            self.constant_domains.insert(literal.pc, (domain, bound));
        }
        let (native, via) = match origin {
            Origin::BattleOutcome => ("memory::battle_outcome", " from battle".to_owned()),
            Origin::Global(origin) if snapshot => {
                ("memory::snapshot32", format!(" from {origin:#x}"))
            }
            _ => ("memory::constant32", String::new()),
        };
        let parameter = format!("{address:#x}{via}/{op:#x}");
        Some(identity(
            load.pc,
            native,
            &parameter,
            known(domain, value, named || bound),
        ))
    }

    fn memory(&mut self, i: &Instruction, width: Width) -> Expression {
        let definitions = self.definitions;
        let imports = &mut self.imports;
        let address = i.operand;
        let role = self.roles.get(&i.pc).copied();
        if width == Width::S32
            && let Some(index) = scenario::global_index(address)
        {
            let name = role
                .and_then(|domain| definitions.name(domain, index))
                .or_else(|| definitions.name(GlobalId::SCRIPT_DOMAIN, index));
            if let Some(name) = name {
                imports.insert("story".into());
                return Expression {
                    text: format!("globals[{name}]"),
                    value_domain: if role.is_some() {
                        None
                    } else {
                        definitions.global_domains.get(&address).copied()
                    },
                    ..Expression::default()
                };
            }
        }
        // Address aliases are optional and width-specific. They name shared cells,
        // without giving the values in those cells an identity domain.
        let offset_domain = match width {
            Width::S8 => Some(ByteOffset::SCRIPT_DOMAIN),
            Width::S16 => Some(HalfwordOffset::SCRIPT_DOMAIN),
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
        expression.snapshot_domain = self
            .snapshots
            .get(&i.pc)
            .and_then(|&origin| origin.domain(definitions));
        expression
    }
}
enum Lifted {
    Eval(Expression),
    Branch(String, usize),
    Statement(String),
}

impl Rendering<'_> {
    /// Emit one expression, region opener, or explicit stack instruction.
    /// The caller resumes at the first unconsumed byte.
    fn statement(
        &mut self,
        i: &Instruction,
        regions: &mut regions::Regions<'_>,
        body: &mut String,
    ) -> Checked<usize> {
        let start = i.offset;
        if regions.close(body, start, true) {
            // The loop or else clause already emits this jump.
            return Ok(i.end_offset());
        }
        let indent = regions.indent();
        if i.encoding == Encoding::Jump
            && let Some(first) = regions.shared_exit(start, start, false)
        {
            let switch = self.attempt(|r| {
                regions.switch(first, |at, guard| {
                    let pc = r.analysis.at_offset(at)?.pc;
                    r.attempt(|r| {
                        let (end, Lifted::Branch(test, target)) = r.lift(pc)? else {
                            return None;
                        };
                        guard
                            .is_none_or(|next| target == next && end <= next)
                            .then_some((end, test, target))
                    })
                })
            });
            let keyword = if switch.is_some() { "switch" } else { "block" };
            writeln!(body, "{indent}{keyword} {{").unwrap();
            return Ok(first);
        }
        let (end, line) = if let Some(lifted) = self.attempt(|r| r.lift(i.pc)) {
            lifted
        } else {
            (i.end_offset(), self.single(i, regions)?)
        };
        match line {
            Lifted::Eval(expr) => {
                let text = expr.text;
                let writes = expr.operator.is_some_and(|op| op.writes_reference);
                if let Some(first) = regions.shared_exit(start, end, true) {
                    if text == "1" {
                        writeln!(body, "{indent}loop {{").unwrap();
                    } else {
                        writeln!(body, "{indent}loop while ({text}) {{").unwrap();
                    }
                    return Ok(first);
                }
                if writes
                    && let Some((first, test, update)) =
                        self.attempt(|r| regions.counted_loop(start, end, |pc| r.lift(pc)))
                {
                    writeln!(body, "{indent}for ({text}; {test}; {update}) {{").unwrap();
                    return Ok(first);
                }
                // Bare native calls leave the return value on the stack.
                let prefix = if writes && !text.starts_with("native::") {
                    ""
                } else {
                    "result = "
                };
                writeln!(body, "{indent}{prefix}{text};")
            }
            Lifted::Statement(text) => writeln!(body, "{indent}{text}"),
            Lifted::Branch(condition, target) => {
                if let Some(keyword) = regions.branch(start, target) {
                    writeln!(body, "{indent}{keyword} ({condition}) {{")
                } else {
                    regions.target(target);
                    let label = &self.labels[&target].name;
                    writeln!(body, "{indent}if_false ({condition}) goto {label};")
                }
            }
        }
        .unwrap();
        Ok(end)
    }

    fn single(&mut self, i: &Instruction, regions: &mut regions::Regions<'_>) -> Checked<Lifted> {
        let target = || self.analysis.header.offset(i.operand as u32);
        let op = i
            .operation()
            .map_err(|_| error(format!("unsupported instruction {}", i.encoding.mnemonic())))?;
        let text = match op {
            Op::BranchFalse(_) => return Ok(Lifted::Branch("result".into(), target())),
            Op::Jump(_) => regions.jump_text(target(), &self.labels[&target()].name),
            Op::Call(_) => format!("call {};", self.labels[&target()].name),
            Op::Return => "return;".into(),
            Op::End => "end;".into(),
            Op::Argument => "argument result;".into(),
            _ => {
                self.intrinsic += 1;
                match op {
                    Op::Calculate(op) => format!(
                        "vm::calculate({});",
                        semantics::calculator_name(op).unwrap()
                    ),
                    Op::Native(op) => match NativeProcedure::get(op) {
                        Some(n) => format!("vm::native({});", n.name),
                        None => format!("vm::native(0x{op:02X});"),
                    },
                    _ => {
                        let expr = self.operand(i, &op).ok_or_else(|| {
                            error(format!("unsupported instruction {}", i.encoding.mnemonic()))
                        })?;
                        format!("push {};", expr.text)
                    }
                }
            }
        };
        Ok(Lifted::Statement(text))
    }

    /// Keep long zero runs separate from retained data and never consume
    /// another label, instruction or relocatable word.
    fn raw(&self, data: &super::auxiliary::Data, start: usize, body: &mut String) -> usize {
        let bytes = &self.analysis.data;
        let padding = bytes[start..].starts_with(&[0; 4]);
        let mut end = start + 1;
        while end < bytes.len()
            && self.analysis.at_offset(end).is_none()
            && !data.contains_key(&end)
            && !self.labels.contains_key(&end)
        {
            if padding && bytes[end] != 0
                || !padding && (end - start >= 32 || bytes[end..].starts_with(&[0; 4]))
            {
                break;
            }
            end += 1;
        }
        let raw = &bytes[start..end];
        if raw.iter().all(|&b| b == 0) {
            writeln!(body, "    zeros({});", raw.len()).unwrap();
        } else {
            body.push_str("    hex(\"");
            for b in raw {
                write!(body, "{b:02X}").unwrap();
            }
            body.push_str("\");\n");
        }
        end
    }

    /// Speculation about a structured control-flow region must leave no identity
    /// observations behind if we have to print the underlying VM instructions.
    fn attempt<T>(&mut self, lift: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        let saved = self.identities.len();
        let result = lift(self);
        if result.is_none() {
            self.identities.truncate(saved);
        }
        result
    }

    /// Recognize an exactly contiguous expression/call tree. Labels are barriers:
    /// values crossing an incoming edge must remain explicit VM operations.
    fn lift(&mut self, start: u32) -> Option<(usize, Lifted)> {
        let analysis = self.analysis;
        let mut values: Vec<Expression> = Vec::new();
        // The VM has separate argument and operand stacks. For a source call to
        // preserve evaluation order, its arguments must form a contiguous tree
        // above the same pending operands until the native instruction consumes them.
        let mut arguments: Vec<(Expression, usize)> = Vec::new();
        let mut line = super::straight_line(analysis, self.labels, start).peekable();
        // Limits keep malformed or very large blocks from causing quadratic scans.
        for _ in 0..1024 {
            let i = line.next()?;
            let op = i.operation().ok()?;
            if let Some(operand) = self.operand(i, &op) {
                values.push(operand);
                continue;
            }
            let reserved = arguments.last().map_or(0, |(_, depth)| *depth);
            match op {
                // A standalone argument reuses the register, including across jumps.
                Op::Argument if values.is_empty() => {
                    arguments.push((Expression::text("result".into()), 0))
                }
                Op::Calculate(0) => {
                    if reserved != 0 && values.len() <= reserved {
                        return None;
                    }
                    let argument = line.next_if(|i| i.encoding == Encoding::Argument);
                    let expression = values.pop().or_else(|| {
                        // This sequence passes the empty stack depth (-1) as an
                        // argument, then restores the depth with a push. Keep the
                        // original operations when expressing the value.
                        let push = analysis.at_offset(argument?.end_offset())?;
                        let end = analysis.at_offset(push.end_offset())?;
                        (matches!(push.decoded(), Some(crate::Op::Push(_)))
                            && end.encoding == Encoding::Calc
                            && end.operand == 0
                            && !arguments.is_empty())
                        .then(|| Expression::text("stack_depth()".into()))
                    })?;
                    if argument.is_some() {
                        arguments.push((expression, values.len()));
                    } else if values.is_empty() && arguments.is_empty() {
                        if let Some(branch) = line.next_if(|i| i.encoding == Encoding::Branch) {
                            // PC targets are relative to the same code base as i.
                            let target = analysis.header.offset(branch.operand as u32);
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
                    let mut expression = self.calculate(spec, &mut values)?;
                    expression.operator = Some(spec);
                    self.name_constant(i.pc, &mut expression);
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
                    let args = arguments.drain(at..).map(|(arg, _)| arg).collect();
                    let call = self.call(i.pc, native, args)?;
                    if native.returns_value == Some(true) {
                        values.push(call);
                    } else if values.is_empty() && arguments.is_empty() {
                        return Some((
                            i.end_offset(),
                            Lifted::Statement(format!("{};", call.text)),
                        ));
                    } else {
                        return None;
                    }
                }
                _ => return None,
            }
        }
        None
    }
}

impl Rendering<'_> {
    fn calculate(
        &mut self,
        spec: CalculatorSpec,
        stack: &mut Vec<Expression>,
    ) -> Option<Expression> {
        let mut right = stack.pop()?;
        let op = spec.opcode;
        Some(match spec.form {
            OperatorForm::Prefix | OperatorForm::Noop => Expression::prefix(spec, right),
            OperatorForm::Postfix => Expression::text(format!(
                "{}{}",
                right.operand(POSTFIX_PRECEDENCE),
                spec.spelling()
            )),
            OperatorForm::Index => Expression::text(format!(
                "{}[{}]",
                stack.pop()?.operand(POSTFIX_PRECEDENCE),
                right.text
            )),
            OperatorForm::Binary | OperatorForm::Assignment | OperatorForm::CompoundAssignment => {
                let mut left = stack.pop()?;
                if matches!(op, 0x10 | 0x20..=0x25) {
                    let mut name = |expr: &mut Expression, peer: &Expression, bound| {
                        let hint = if op == 0x10 {
                            peer.value_domain
                        } else {
                            peer.value_domain.or(peer.snapshot_domain)
                        };
                        if let (Some(hint), Some(value)) = (hint, expr.constant) {
                            let (domain, bound) =
                                self.definitions
                                    .comparison(hint, self.context, value, bound);
                            self.annotate(expr, domain, bound);
                        }
                    };
                    name(&mut right, &left, op == 0x22);
                    name(&mut left, &right, op == 0x23);
                }
                Expression::binary(spec, left, right)
            }
            _ => return None,
        })
    }

    fn call(
        &mut self,
        pc: u32,
        native: &NativeProcedure,
        args: Vec<Expression>,
    ) -> Option<Expression> {
        let values: Vec<_> = args.iter().map(|arg| arg.constant).collect();
        let mut text = format!("native::{}(", native.name);
        for (index, (mut arg, operand)) in args.into_iter().zip(native.arguments).enumerate() {
            let parameter = operand.name;
            let defs = self.definitions;
            let name = native.name;
            let proof = if domains::message_slot(native.opcode, index, &values)
                && let (Some(value), Some(width)) = (arg.constant, arg.literal_width)
                && (value as usize) < self.message_count
            {
                let line = super::auxiliary::line_name(value as usize);
                arg.text = spell_literal(width, value, line);
                None
            } else if index == 0
                && let Some(slot) = self.reset_slots.get(&pc)
                && let (Some(value), Some(width)) = (arg.constant, arg.literal_width)
                && value == slot.base + slot.index
            {
                let domain = StoryFlagBase::SCRIPT_DOMAIN;
                let alias = defs.name(domain, slot.base)?;
                let symbol = format!("flag_slot({alias}, {})", slot.index);
                arg.text = spell_literal(width, value, symbol);
                self.imports.insert("story".into());
                let native = format!("bank_reset::{name}");
                let slot_name = format!("{parameter}[{}]", slot.index);
                Some(identity(
                    pc,
                    &native,
                    &slot_name,
                    known(domain, slot.base, true),
                ))
            } else if native.opcode == NativeCall::CreateTreasureChest as u8
                && index == 1
                && let Some(("+", left, right)) = &mut arg.binary
                && left.literal_width.is_some()
                && left.constant == Some(TreasureRewardEncoding::GaldBase.into())
            {
                let domain = TreasureRewardEncoding::SCRIPT_DOMAIN;
                let value = TreasureRewardEncoding::GaldBase.into();
                self.annotate(left, domain, false);
                arg.text = Expression::infix("+", left, right);
                let proof = known(domain, value, defs.name(domain, value).is_some());
                Some(identity(pc, name, "reward_base", proof))
            } else {
                let profiled = self
                    .operand_profiles
                    .domain(pc, native, index, arg.constant, defs);
                let domain = profiled
                    .or_else(|| domains::argument(native, index, &values, self.context, defs));
                domain
                    .and_then(|domain| {
                        if domain == StoryFlag::SCRIPT_DOMAIN && arg.constant.is_none() {
                            self.indexed_base(&mut arg)
                        } else {
                            self.annotate(&mut arg, domain, false)
                        }
                    })
                    .map(|proof| identity(pc, name, parameter, proof))
            };
            self.identities.extend(proof);
            if index > 0 {
                text.push_str(", ");
            }
            if !parameter
                .strip_prefix("arg")
                .is_some_and(|n| n.parse::<u32>().is_ok())
            {
                write!(text, "{parameter}: ").unwrap();
            }
            text.push_str(&arg.text);
        }
        text.push(')');
        let mut expression = Expression::text(text);
        expression.value_domain = domains::result(native, &values);
        Some(expression)
    }
}

mod regions;
mod registry;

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
) -> Checked<Option<MessageExpression>> {
    let analysis = scenario::analyze_message(bytes).map_err(error)?;
    let labels = BTreeMap::new();
    let mut rendering =
        Rendering::analyze(&analysis, &labels, definitions, context, Default::default());
    let Some((end, Lifted::Eval(mut expression))) = rendering.lift(0) else {
        return Ok(None);
    };
    if end + 2 != bytes.len()
        || analysis
            .at_offset(end)
            .is_none_or(|i| i.encoding != Encoding::End)
    {
        return Ok(None);
    }
    // The terminating calculator instruction owns the control's result.
    let end_pc = (end / 2 - 1) as u32;
    let domain = match control {
        1 if expression.constant == Some(ActorSelector::Controlled.raw()) => {
            Some(ActorSelector::SCRIPT_DOMAIN)
        }
        1 => Some(CharacterId::SCRIPT_DOMAIN),
        4 => Some(ItemId::SCRIPT_DOMAIN),
        9 if matches!(expression.constant, Some(-1 | 0)) => Some(VoiceControl::SCRIPT_DOMAIN),
        // A high-nibble8 reference is the native direct-stream
        // path, not an archive/member reference.
        9 if expression
            .constant
            .is_some_and(|value| value as u32 & 0xf0000000 == 0x80000000) =>
        {
            None
        }
        9 => Some(VoiceArchiveReference::SCRIPT_DOMAIN),
        17 => Some(TitleId::SCRIPT_DOMAIN),
        18 => Some(TechniqueId::SCRIPT_DOMAIN),
        _ => None,
    };
    if let Some(domain) = domain
        && let Some(proof) = rendering.annotate(&mut expression, domain, false)
    {
        rendering
            .identities
            .push(identity(end_pc, "message::value", "value", proof));
    }
    rendering.check_definitions()?;
    Ok(Some(MessageExpression {
        text: wrap_native_call(&expression.text, "    ", "message_control(".len())
            .unwrap_or(expression.text),
        imports: rendering.imports,
        identities: rendering.identities,
    }))
}
