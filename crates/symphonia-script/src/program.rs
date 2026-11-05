use crate::{
    authored::{self, NativeCatalog, Type, ValueLayout},
    message::TextEncoding,
    scenario,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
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
    AuthoredNative(u16),
    CallScreen { opcode: u16, interface: u16 },
    End,
    LoadState(u16),
    StoreState(u16),
    LoadStateIndexed { base: u16, len: u16 },
    StoreStateIndexed { base: u16, len: u16 },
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
    Unary(authored::UnaryOp),
    Binary(authored::BinaryOp),
    Convert(authored::Conversion),
}

/// Immutable, validated code shared by all instances of an event resource.
#[derive(Debug, Clone)]
pub struct Program {
    entry: u32,
    events: BTreeMap<(u32, u32), u32>,
    code: Arc<BTreeMap<u32, scenario::Instruction>>,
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

impl scenario::Analysis {
    /// Admit the same executable instructions as the VM without materializing a Program.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProgramError> {
        // Header/code PCs are 16-bit word offsets; bound analysis allocations.
        if bytes.len() > scenario::BINARY_LIMIT {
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

    /// Decode an imported scenario whose auxiliary text has already been normalized.
    pub fn decode_utf8(bytes: &[u8]) -> Result<Self, ProgramError> {
        Self::decode_with_analysis_utf8(bytes).map(|(program, _)| program)
    }

    pub fn decode_with_analysis_utf8(
        bytes: &[u8],
    ) -> Result<(Self, scenario::Analysis), ProgramError> {
        Self::link_scenario_with_encoding(bytes, Vec::new(), &[], TextEncoding::Utf8)
    }

    /// Decode a runtime program and retain the same instruction analysis for source tools.
    pub fn decode_with_analysis(bytes: &[u8]) -> Result<(Self, scenario::Analysis), ProgramError> {
        Self::link_scenario(bytes, Vec::new(), &[])
    }

    /// Relocate asset operands before sharing the instruction graph with the VM
    /// and dependency analysis. An index is local to this program, never a selector.
    pub fn link_scenario(
        bytes: &[u8],
        assets: Vec<authored::AssetDeclaration>,
        offsets: &[usize],
    ) -> Result<(Self, scenario::Analysis), ProgramError> {
        Self::link_scenario_with_encoding(bytes, assets, offsets, TextEncoding::ShiftJis)
    }

    /// Resolve a source table's encoding once, while linking its dialogue and assets.
    pub fn link_scenario_with_encoding(
        bytes: &[u8],
        assets: Vec<authored::AssetDeclaration>,
        offsets: &[usize],
        encoding: TextEncoding,
    ) -> Result<(Self, scenario::Analysis), ProgramError> {
        let mut analysis = scenario::Analysis::decode(bytes)?;
        analysis.text_encoding = encoding;
        for &offset in offsets {
            let instruction = analysis.at_offset(offset).copied().ok_or_else(|| {
                ProgramError::Invalid(format!("asset outside executable code at {offset:#x}"))
            })?;
            if instruction.encoding.mnemonic != "push.u16"
                || !assets
                    .get(instruction.operand as usize)
                    .is_some_and(|a| a.index == instruction.operand as u32)
            {
                return Err(ProgramError::Invalid(format!(
                    "invalid asset operand at {offset:#x}"
                )));
            }
            Arc::make_mut(&mut analysis.instructions)
                .get_mut(&instruction.pc)
                .unwrap()
                .encoding = &scenario::ASSET;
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
            code: Arc::clone(&analysis.instructions),
            authored: None,
            scenario_assets: assets,
            messages: match analysis.messages() {
                Ok(messages) => messages.into(),
                // A raw auxiliary section may hold data other than a string table.
                Err(crate::message::MessageError::Table) => Arc::default(),
                Err(error) => return Err(ProgramError::Invalid(format!("message table: {error}"))),
            },
        };
        Ok((program, analysis))
    }

    /// PCs in authored modules are instruction indices, independent of scenario byte offsets.
    pub fn from_authored(module: authored::Module) -> Result<Self, ProgramError> {
        Self::link_module(module, None)
    }

    /// The compiler supplies a checked host ABI. Register just the referenced
    /// calls while checking the instruction stream. A raw module must instead
    /// provide and validate its own declarations.
    pub fn link_authored(
        module: authored::Module,
        host: &NativeCatalog<'_>,
    ) -> Result<Self, ProgramError> {
        Self::link_module(module, Some(host))
    }

    fn link_module(
        mut module: authored::Module,
        host: Option<&NativeCatalog<'_>>,
    ) -> Result<Self, ProgramError> {
        module.check_declarations()?;
        let declared;
        let catalog = match host {
            Some(host) => host,
            None => {
                declared = NativeCatalog::new(&module.natives).map_err(ProgramError::Invalid)?;
                &declared
            }
        };
        let mut required = module.check_code(catalog)?;
        if let Some(host) = host {
            for ty in host.types().values() {
                if let Type::Collection { count, get, .. } = ty {
                    required.extend([
                        host.get(count).unwrap().opcode,
                        host.get(get).unwrap().opcode,
                    ]);
                }
            }
            module.natives = host
                .declarations
                .iter()
                .copied()
                .filter(|native| required.contains(&native.opcode))
                .collect();
        }
        let entry = module.functions.first().map_or(0, |first| first.entry);
        Ok(Self {
            entry,
            events: BTreeMap::new(),
            code: Arc::default(),
            authored: Some(Arc::new(module)),
            scenario_assets: Vec::new(),
            messages: Arc::default(),
        })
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
            return module.code.get(pc as usize).copied().map(|op| (op, pc + 1));
        }
        let i = self.code.get(&pc)?;
        Some((i.executable(), i.end_pc()))
    }
    /// Specialize a native call with a known result consumer, preserving all PCs.
    pub fn specialize_native(&mut self, from: u8, to: u8, suffix: &[Op]) {
        self.specialize_native_in(from, to, &[], suffix);
    }

    /// Match adjacent operations on either side of the call, regardless of literal width.
    pub fn specialize_native_in(&mut self, from: u8, to: u8, prefix: &[Op], suffix: &[Op]) {
        let sites: Vec<_> = self
            .code
            .iter()
            .filter_map(|(&pc, i)| {
                if i.executable() != Op::Native(from) {
                    return None;
                }
                if !prefix.is_empty() {
                    let mut before = self.code.range(..pc).rev();
                    let mut end = pc;
                    for expected in prefix.iter().rev() {
                        let (_, op) = before.next()?;
                        if op.end_pc() != end || op.executable() != *expected {
                            return None;
                        }
                        end = op.pc;
                    }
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

fn invalid(message: &str) -> ProgramError {
    ProgramError::Invalid(message.to_owned())
}

impl authored::Module {
    fn check_declarations(&self) -> Result<(), ProgramError> {
        if self.functions.is_empty() && !self.code.is_empty() {
            return Err(invalid(
                "authored module has instructions without functions",
            ));
        }
        if let Some(managed) = &self.managed {
            managed.graph.check().map_err(ProgramError::Invalid)?;
            if !managed.graph.contains(managed.result) {
                return Err(invalid("managed result references a missing type"));
            }
        }
        if self.assets.iter().enumerate().any(|(index, asset)| {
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
        if self.strings.len() > i32::MAX as usize
            || self.strings.iter().collect::<BTreeSet<_>>().len() != self.strings.len()
        {
            return Err(invalid(
                "authored strings must have unique, representable indices",
            ));
        }
        let mut state_names = BTreeSet::new();
        let mut menu_slots = 0;
        for state in &self.states {
            if state.scope != authored::StateScope::Persistent {
                menu_slots += 1;
                if menu_slots > authored::VALUE_SLOT_LIMIT {
                    return Err(invalid("too many menu state slots"));
                }
            }
            if state.name.is_empty()
                || !state_names.insert(&state.name)
                || !state.accepts(state.initial)
            {
                return Err(invalid("invalid or duplicate state declaration"));
            }
            if let ValueLayout::Scalar(Type::Asset(kind)) = state.layout
                && !self
                    .assets
                    .get(state.initial as usize)
                    .is_some_and(|asset| asset.kind == kind)
            {
                return Err(invalid(
                    "persistent asset default is absent from the program bank",
                ));
            }
        }
        if let Some(screen) = &self.screen {
            screen.validate().map_err(ProgramError::Invalid)?;
            if !self.functions.first().is_some_and(|entry| {
                entry.is_task
                    && matches!(&entry.parameter_layout,
                    ValueLayout::Sequence(args)
                        if args.as_slice() == std::slice::from_ref(&screen.request.layout))
                    && screen.result.layout.slots() == Some(usize::from(entry.results))
            }) {
                return Err(invalid("screen contract does not match the entry task"));
            }
        }
        for (&index, interface) in &self.screen_assets {
            if !self
                .assets
                .get(index as usize)
                .is_some_and(|asset| asset.kind == authored::SCREEN_KIND)
            {
                return Err(invalid("screen contract requires a screen asset"));
            }
            interface.validate().map_err(ProgramError::Invalid)?;
        }
        for interface in &self.screen_calls {
            interface.validate().map_err(ProgramError::Invalid)?;
        }
        self.check_functions()
    }

    fn check_functions(&self) -> Result<(), ProgramError> {
        let valid_pc = |pc: u32| (pc as usize) < self.code.len();
        let graph = self.managed.as_ref().map(|m| m.graph.as_ref());
        let mut entries = BTreeSet::new();
        let mut names = BTreeSet::new();
        for function in &self.functions {
            let slots = function
                .parameter_layout
                .validated_slots(graph)
                .map_err(ProgramError::Invalid)?;
            if !valid_pc(function.entry)
                || function.parameters > function.locals
                || slots != Some(usize::from(function.parameters))
                || usize::from(function.locals) > authored::LOCAL_SLOT_LIMIT
                || usize::from(function.results) > authored::VALUE_SLOT_LIMIT
                || function.parameters > 64
                || !entries.insert(function.entry)
                || !names.insert(&function.name)
            {
                return Err(invalid(
                    "invalid, duplicate, or oversized authored function",
                ));
            }
        }
        Ok(())
    }

    fn check_code(&self, catalog: &NativeCatalog<'_>) -> Result<BTreeSet<u16>, ProgramError> {
        use Op::*;
        let valid_pc = |pc: u32| (pc as usize) < self.code.len();
        let mut required = BTreeSet::new();
        for (&index, template) in &self.templates {
            use authored::{MAX_MESSAGE_ARGUMENTS, MessagePart};
            let mut parameters = BTreeSet::new();
            if index as usize >= self.texts.len()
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
        for &op in &self.code {
            match op {
                Asset(index) if (index as usize) >= self.assets.len() => {
                    return Err(invalid("authored asset references a missing declaration"));
                }
                Managed(op) => {
                    let managed = self
                        .managed
                        .as_ref()
                        .ok_or_else(|| invalid("managed instruction lacks its type graph"))?;
                    if !managed.accepts(op) {
                        return Err(invalid("managed instruction references missing metadata"));
                    }
                }
                Jump(target) | BranchFalseStack(target) if !valid_pc(target) => {
                    return Err(invalid("authored jump targets missing instruction"));
                }
                CallFunction(index) | SpawnFunction(index)
                    if usize::from(index) >= self.functions.len() =>
                {
                    return Err(invalid("authored call targets missing function"));
                }
                SpawnFunction(index) if !self.functions[usize::from(index)].is_task => {
                    return Err(invalid("spawn targets a synchronous function"));
                }
                LoadState(index) | StoreState(index) if usize::from(index) >= self.states.len() => {
                    return Err(invalid("state instruction targets missing declaration"));
                }
                LoadStateIndexed { base, len } | StoreStateIndexed { base, len }
                    if len == 0 || usize::from(base) + usize::from(len) > self.states.len() =>
                {
                    return Err(invalid("invalid indexed state range"));
                }
                End if self.screen.is_some() => {
                    return Err(invalid("typed screens must return a reply"));
                }
                CallScreen { opcode, interface } => {
                    if usize::from(interface) >= self.screen_calls.len()
                        || !catalog
                            .by_opcode
                            .get(&opcode)
                            .is_some_and(|d| d.is_screen_call())
                    {
                        return Err(invalid(
                            "screen call requires a valid interface and suspending screen native",
                        ));
                    }
                    required.insert(opcode);
                }
                AuthoredNative(opcode) => {
                    if !catalog.by_opcode.contains_key(&opcode) {
                        return Err(invalid("authored native lacks declaration"));
                    }
                    required.insert(opcode);
                }
                Native(_) | Load(..) | Argument | Calculate(_) | Call(_) | Return
                | BranchFalse(_) => {
                    return Err(invalid("scenario instruction in authored module"));
                }
                _ => {}
            }
        }
        if self
            .code
            .last()
            .is_some_and(|op| !matches!(op, End | ReturnValues(_) | Jump(_)))
        {
            return Err(invalid("authored code falls past module end"));
        }
        if self.locations.keys().any(|pc| !valid_pc(*pc)) {
            return Err(invalid("source location targets missing instruction"));
        }
        Ok(required)
    }
}
