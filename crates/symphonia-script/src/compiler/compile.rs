mod declarations;
mod expressions;
mod metadata;
mod pattern;
use crate::compiler::{
    Checked, Compilation, Location, ScriptKind, SourceResolver, scenario,
    syntax::{
        self, BindingKind, Expr, Expression as E, Pattern, Statement, StatementKind as S, TypeRef,
        parse_integer,
    },
};
use crate::{
    Op, Place, Program,
    authored::{
        self, BinaryOp as B, Conversion, MAX_MESSAGE_ARGUMENTS, MessageParameter, MessagePart,
        MessageTemplate, NativeDeclaration, StateScope, Type as Scalar, UnaryOp as U, ValueLayout,
    },
    managed::Instruction as ManagedOp,
    schema::{Graph, Shape, TypeId},
    stdlib,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Ty {
    Unit,
    Managed(TypeId),
    Scalar(Scalar),
    Array(Box<Ty>, u16),
    Record(String),
    Enum(String),
    Option(Box<Ty>),
    Task(Box<Ty>),
    Screen(Box<Ty>, Box<Ty>),
}
impl Ty {
    fn managed(&self, at: &Location) -> Checked<TypeId> {
        match self {
            Self::Managed(id) => Ok(*id),
            _ => at.reject("expected metadata value"),
        }
    }
    fn scalar(&self) -> Option<Scalar> {
        match self {
            Self::Scalar(ty) => Some(*ty),
            _ => None,
        }
    }
    fn id(self) -> TypeId {
        let Self::Managed(id) = self else {
            unreachable!("source type in metadata profile")
        };
        id
    }
}
const SCREEN_ASSET: Scalar = Scalar::Asset(authored::SCREEN_KIND);
const INT: Ty = Ty::Scalar(Scalar::I32);
const BOOL: Ty = Ty::Scalar(Scalar::Bool);
const FLOAT: Ty = Ty::Scalar(Scalar::F32);

fn native_ty(ty: Scalar) -> Ty {
    match ty {
        Scalar::Record { name, .. } => Ty::Record(name.into()),
        Scalar::Enum { name, .. } => Ty::Enum(name.into()),
        Scalar::Array { element, len } => Ty::Array(Box::new(native_ty(*element)), len),
        _ => Ty::Scalar(ty),
    }
}

#[derive(Clone)]
struct Variant {
    name: String,
    tag: i32,
    payload: Vec<Ty>,
}
struct Function<'source> {
    module: &'source str,
    ast: &'source syntax::Function,
    parameters: Vec<Ty>,
    result: Ty,
    index: u16,
}
#[derive(Clone)]
struct Constant {
    ty: Ty,
    /// Constant initializers are already executable pushes, including
    /// asset references inside aggregate literals.
    words: Vec<Op>,
}
struct Compiler<'source> {
    /// Permissions belong to the entry host, including in imported libraries.
    kind: ScriptKind,
    painter: bool,
    modules: &'source BTreeMap<String, Arc<syntax::Module>>,
    natives: super::native::NativeCatalog<'source>,
    aliases: BTreeMap<(&'source str, &'source str), &'source str>,
    source_types: BTreeMap<String, (Ty, bool)>,
    records: BTreeMap<String, Vec<(String, Ty)>>,
    layouts: std::cell::RefCell<BTreeMap<String, Option<ValueLayout>>>,
    enums: BTreeMap<String, Vec<Variant>>,
    constants: BTreeMap<String, Constant>,
    states: BTreeMap<String, Local>,
    menu_state_slots: usize,
    resolving_constants: BTreeSet<String>,
    messages: BTreeMap<String, (u32, bool)>,
    /// Emit directly into the VM module. Names and visibility are compiler-only.
    output: authored::Module,
    calls: Vec<Vec<u16>>,
}

/// Select the services and capabilities available to the whole module graph.
/// Pure patches get their schema in place of a host native table.
pub enum Target<'a> {
    Program(&'a [NativeDeclaration]),
    Painter(&'a [NativeDeclaration]),
    Library {
        natives: &'a [NativeDeclaration],
        host: ScriptKind,
        painter: bool,
    },
    Assets(&'a Graph, TypeId),
}

pub fn compile(
    root: &str,
    sources: &impl SourceResolver,
    natives: &[NativeDeclaration],
) -> Checked<Compilation> {
    Target::Program(natives).compile(root, sources)
}

/// Bind public functions against their resolved source types. Only the host's
/// bindings and the executable program survive compilation.
pub fn compile_functions<B>(
    root: &str,
    sources: &impl SourceResolver,
    natives: &[NativeDeclaration],
    kind: ScriptKind,
    bind: impl FnOnce(&Exports<'_>) -> Checked<B>,
) -> Checked<(Program, B)> {
    let at = Location::start(root);
    let source = sources
        .source(root)
        .ok_or_else(|| at.error(format!("module '{root}' was not found")))?;
    let module = syntax::parse(root, source)?;
    if module.kind != kind {
        return at.reject(format!("expected `script {kind};`"));
    }
    let (compiled, bindings) =
        Target::Program(natives).compile_authored(root, sources, module, bind)?;
    Ok((compiled.program, bindings))
}

/// A host may accept a raw value or a particular fieldless standard enum.
#[derive(Clone, Copy)]
pub enum SlotType {
    Scalar(Scalar),
    StandardEnum(&'static str),
}

/// The arity used for validation also constrains each host invocation.
#[derive(Clone, Copy, Debug)]
pub struct Hook<const INPUTS: usize, const OUTPUTS: usize> {
    pub name: &'static str,
    pub entry: u32,
}

pub struct Exports<'a> {
    root: &'a str,
    signatures: &'a BTreeMap<String, Function<'a>>,
    enums: &'a BTreeMap<String, Vec<Variant>>,
    code: &'a [authored::Function],
}

impl Exports<'_> {
    /// Each parameter lists its accepted one-slot types. The result is either
    /// absent or a single slot with its own accepted types.
    pub fn function<const I: usize, const O: usize>(
        &self,
        name: &'static str,
        parameters: [&[SlotType]; I],
        result: [&[SlotType]; O],
    ) -> Checked<Hook<I, O>> {
        let entry = self.entry(name, parameters, result)?;
        Ok(Hook { name, entry })
    }

    /// Resolve the unqualified name selected by a content document in this root.
    pub fn entry<const I: usize, const O: usize>(
        &self,
        name: &str,
        parameters: [&[SlotType]; I],
        result: [&[SlotType]; O],
    ) -> Checked<u32> {
        let key = format!("{}::{name}", self.root);
        let function = self
            .signatures
            .get(&key)
            .filter(|f| f.module == self.root)
            .ok_or_else(|| Location::start(self.root).error(format!("missing {key}")))?;
        let code = &self.code[usize::from(function.index)];
        let accepts = |ty: &Ty, types: &[SlotType]| {
            types.iter().any(|allowed| match (allowed, ty) {
                (SlotType::Scalar(expected), Ty::Scalar(actual)) => expected == actual,
                (SlotType::StandardEnum(domain), Ty::Enum(name)) => {
                    name.strip_prefix("std::") == Some(*domain)
                        && self.enums[name]
                            .iter()
                            .all(|variant| variant.payload.is_empty())
                }
                _ => false,
            })
        };
        let result_matches = match result.as_slice() {
            [] => function.result == Ty::Unit,
            [types] => accepts(&function.result, types),
            _ => false,
        };
        if function.ast.public
            && !function.ast.task
            && result_matches
            && function.parameters.len() == I
            && usize::from(code.parameters) == I
            && usize::from(code.results) == O
            && function
                .parameters
                .iter()
                .zip(parameters)
                .all(|(ty, allowed)| accepts(ty, allowed))
        {
            return Ok(code.entry);
        }
        let names = |types: &[SlotType]| {
            types
                .iter()
                .map(|ty| match ty {
                    SlotType::Scalar(ty) => ty.to_string(),
                    SlotType::StandardEnum(domain) => format!("std::{domain}"),
                })
                .collect::<Vec<_>>()
                .join(" or ")
        };
        let params = parameters.map(names).join(", ");
        let suffix = if result.is_empty() {
            String::new()
        } else {
            format!(" -> {}", result.map(names).join(", "))
        };
        function.ast.at.reject(format!(
            "invalid signature for {key}, expected pub fn {name}({params}){suffix}"
        ))
    }
}

impl Target<'_> {
    pub fn compile(self, root: &str, sources: &impl SourceResolver) -> Checked<Compilation> {
        let at = Location::start(root);
        let source = sources
            .source(root)
            .ok_or_else(|| at.error(format!("module '{root}' was not found")))?;
        let module = if matches!(self, Self::Program(_)) {
            let tokens = syntax::lex(root, source)?;
            let Some(module) = syntax::Cursor::new(&tokens).authored_entry()? else {
                let definitions = scenario::Definitions::from_sources(sources)?;
                let scenario = scenario::Source::from_modules(root, tokens, sources, |_| {})?;
                let (program, analysis) = scenario.compile_program(&definitions)?;
                return Ok(Compilation {
                    kind: ScriptKind::Scenario,
                    scenario_bytes: program.assets().is_empty().then_some(analysis.data),
                    program,
                });
            };
            module
        } else {
            syntax::parse(root, source)?
        };
        let (compiled, ()) = self.compile_authored(root, sources, module, |_| Ok(()))?;
        Ok(compiled)
    }

    fn compile_authored<B>(
        self,
        root: &str,
        sources: &impl SourceResolver,
        module: syntax::Module,
        bind: impl FnOnce(&Exports<'_>) -> Checked<B>,
    ) -> Checked<(Compilation, B)> {
        let at = Location::start(root);
        let (managed, declarations) = match self {
            Self::Assets(graph, ty) => (Some((graph, ty)), Vec::new()),
            Self::Program(host) | Self::Painter(host) | Self::Library { natives: host, .. } => {
                let mut natives = host.to_vec();
                natives.extend(stdlib::FUNCTIONS.iter().map(|f| f.declaration));
                (None, natives)
            }
        };
        let natives = super::native::NativeCatalog::new(&declarations)
            .map_err(|message| at.error(message))?;
        let mut graph = ModuleGraph::default();
        graph.load(root, Arc::new(module), sources)?;
        let modules = graph.modules;
        let kind = modules[root].kind;
        let (host, painter) = match self {
            Self::Library { host, painter, .. } if kind == ScriptKind::Library => (host, painter),
            Self::Library { .. } => return at.reject("expected `script library;`"),
            Self::Painter(_) => (kind, true),
            _ => (kind, false),
        };
        if painter && host != ScriptKind::Menu {
            return at.reject("expected `script menu;` for a painter");
        }
        if !matches!(kind, ScriptKind::Library | ScriptKind::Menu)
            && modules[root].functions.is_empty()
        {
            return at.reject(format!(
                "{kind} scripts must declare an entry function or task"
            ));
        }
        let schema = managed.map(|(graph, _)| graph);
        let managed = managed
            .map(|(graph, ty)| metadata::profile(graph, ty, &at))
            .transpose()?;
        let mut compiler = Compiler {
            kind: host,
            painter,
            modules: &modules,
            natives,
            aliases: BTreeMap::new(),
            source_types: BTreeMap::new(),
            records: BTreeMap::new(),
            layouts: Default::default(),
            enums: BTreeMap::new(),
            constants: BTreeMap::new(),
            states: BTreeMap::new(),
            menu_state_slots: 0,
            resolving_constants: BTreeSet::new(),
            messages: BTreeMap::new(),
            output: authored::Module {
                managed,
                ..Default::default()
            },
            calls: Vec::new(),
        };
        compiler.register_native_aggregates();
        compiler.declare_source_types()?;
        let mut signatures = compiler.declarations(root, schema)?;
        compiler.metadata_entry(root, &mut signatures, &at)?;
        if kind == ScriptKind::Menu {
            let name = format!("{root}::run");
            let expected = if painter {
                "painter must export 'pub task run()' without arguments or a result"
            } else {
                "menu entry must export 'pub task run()' or 'pub task run(request: Request) -> Reply'"
            };
            let run = signatures.get(&name).ok_or_else(|| at.error(expected))?;
            if !run.ast.public || !run.ast.task {
                return run.ast.at.reject(expected);
            }
            match (run.parameters.as_slice(), &run.result) {
                ([], Ty::Unit) => {}
                ([_], Ty::Unit) => return run.ast.at.reject(expected),
                ([request], reply) if !painter => {
                    compiler.output.screen =
                        Some(compiler.screen_interface(request, reply, &run.ast.at)?);
                }
                _ => return run.ast.at.reject(expected),
            }
            select_entry(&mut signatures, &name);
        }
        let mut ordered: Vec<_> = signatures.values().collect();
        ordered.sort_by_key(|f| f.index);
        compiler.calls.resize_with(ordered.len(), Vec::new);
        for function in ordered {
            compiler.function(function, &signatures)?;
        }
        check_cycles(&compiler.output.functions, &compiler.calls, &at)?;
        let bindings = bind(&Exports {
            root,
            signatures: &signatures,
            enums: &compiler.enums,
            code: &compiler.output.functions,
        })?;
        // Preserve host order for diagnostics. Collection accessors are
        // part of the ABI even if a script never iterates the collection.
        compiler.output.natives = declarations
            .iter()
            .copied()
            .filter(|n| compiler.natives.required.contains(&n.opcode))
            .collect();
        let program = Program::compiled(compiler.output);
        Ok((
            Compilation {
                kind,
                program,
                scenario_bytes: None,
            },
            bindings,
        ))
    }
}

/// Place the host's checked entry at instruction zero regardless of source order.
fn select_entry(signatures: &mut BTreeMap<String, Function<'_>>, name: &str) {
    signatures.get_mut(name).unwrap().index = 0;
    for (index, (_, function)) in signatures
        .iter_mut()
        .filter(|(key, _)| key.as_str() != name)
        .enumerate()
    {
        function.index = (index + 1) as u16;
    }
}

#[derive(Default)]
struct ModuleGraph {
    modules: BTreeMap<String, Arc<syntax::Module>>,
    visiting: BTreeSet<String>,
}

/// Message declarations cannot introduce imports or includes. Discover the
/// project files needing translations from the shared sources alone. Native
/// and standard imports outside this tree are resolved by the eventual host.
pub fn selected_sources(
    roots: &[String],
    sources: &impl SourceResolver,
) -> Checked<BTreeSet<String>> {
    prepare_sources(roots, sources, None)
}

/// Both passes must discover the same scenario entries and included parts.
/// Localization follows authored imports too. Formatting only writes requested
/// authored modules, retaining the original untranslated text.
pub(crate) fn prepare_sources(
    roots: &[String],
    sources: &impl SourceResolver,
    mut formatting: Option<&mut BTreeMap<String, String>>,
) -> Checked<BTreeSet<String>> {
    use crate::compiler::format::render;
    let mut graph = ModuleGraph::default();
    let mut selected = BTreeSet::new();
    let mut fragments = Vec::new();
    for root in roots {
        if graph.modules.contains_key(root) || selected.contains(root) {
            continue;
        }
        let source = if formatting.is_some() {
            sources
                .original_source(root)
                .ok_or_else(|| Location::start(root).error("module not found"))?
        } else if let Some(text) = sources.source(root) {
            text
        } else {
            continue;
        };
        let tokens = syntax::lex(root, source)?;
        let mut input = syntax::Cursor::new(&tokens);
        // Directory-wide formatting can encounter a part before its entry.
        if !input.token().is("script") {
            fragments.push(input.at().clone());
        } else if let Some(module) = input.authored_entry()? {
            if let Some(formatted) = &mut formatting {
                formatted.insert(root.clone(), render(&tokens, false));
            } else {
                graph.load(root, Arc::new(module), sources)?;
            }
        } else {
            selected.insert(root.clone());
            let localized = formatting.is_some()
                && crate::compiler::message_separator(source.as_bytes()).is_some();
            let tokens = if localized {
                syntax::lex(root, sources.source(root).unwrap_or(source))?
            } else {
                tokens
            };
            let standalone =
                formatting.is_some() && !localized && !tokens.iter().any(|t| t.is("include"));
            let scenario = scenario::Source::from_modules(root, tokens, sources, |id| {
                selected.insert(id);
            })?;
            if let Some(formatted) = &mut formatting {
                scenario.validate_syntax()?;
                if standalone {
                    formatted.insert(root.clone(), render(&scenario.0, true));
                }
            }
        }
    }
    if let Some(formatted) = formatting {
        for at in fragments {
            if !selected.contains(at.file.as_ref()) {
                return at
                    .reject("expected a script header or a part included by a selected scenario");
            }
        }
        // Re-read only files transformed by translation or include expansion.
        for id in &selected {
            if !formatted.contains_key(id) {
                let source = sources
                    .original_source(id)
                    .expect("resolved scenario source");
                formatted.insert(id.clone(), render(&syntax::lex(id, source)?, true));
            }
        }
    }
    selected.extend(graph.modules.into_keys());
    Ok(selected)
}

impl ModuleGraph {
    fn load(
        &mut self,
        name: &str,
        module: Arc<syntax::Module>,
        sources: &impl SourceResolver,
    ) -> Checked {
        self.visiting.insert(name.into());
        // Selection needs only project files. Resolve host and schema names
        // once, when declarations are checked against the selected graph.
        for (import, at) in &module.imports {
            let selected = sources
                .source(import)
                .map(|text| (import.as_str(), text))
                .or_else(|| {
                    let (parent, _) = import.rsplit_once("::")?;
                    sources.source(parent).map(|text| (parent, text))
                });
            if let Some((imported, text)) = selected {
                if self.visiting.contains(imported) {
                    return at.reject(format!("import cycle through '{imported}'"));
                }
                if !self.modules.contains_key(imported) {
                    let parse = || syntax::parse(imported, text).map(Arc::new);
                    let module = match sources.import(imported) {
                        Some(slot) => slot.0.get_or_init(parse).clone()?,
                        None => parse()?,
                    };
                    self.load(imported, module, sources)?;
                }
                check_import(module.kind, self.modules[imported].kind, imported, at)?;
            }
        }
        self.visiting.remove(name);
        self.modules.insert(name.into(), module);
        Ok(())
    }
}

fn check_import(kind: ScriptKind, imported: ScriptKind, name: &str, at: &Location) -> Checked {
    if kind == imported || imported == ScriptKind::Library {
        Ok(())
    } else {
        at.reject(format!(
            "{kind} script cannot use {imported} module '{name}'"
        ))
    }
}

impl<'source> Compiler<'source> {
    fn function(
        &mut self,
        function: &Function<'source>,
        signatures: &BTreeMap<String, Function<'source>>,
    ) -> Checked {
        let entry = self.output.code.len() as u32;
        let at = &function.ast.at;
        let parameter_layout = ValueLayout::sequence(
            function
                .parameters
                .iter()
                .map(|ty| self.layout(ty, at))
                .collect::<Result<_, _>>()?,
        );
        let parameters = parameter_layout
            .parameter_slots()
            .map_err(|why| at.error(why))?;
        at.require(
            parameters <= crate::vm::ARGUMENT_STACK_LIMIT,
            "too many parameter slots",
        )?;
        let results = self.width(&function.result, at)?;
        at.require(
            usize::from(results) <= authored::VALUE_SLOT_LIMIT,
            "too many result slots",
        )?;
        let mut body = Body::new(self, function.module, Some(function), signatures);
        body.enter();
        for ((name, _), ty) in function.ast.parameters.iter().zip(&function.parameters) {
            body.local(name, ty.clone(), false, &function.ast.at)?;
        }
        let returns = body.block(&function.ast.body)?;
        if function.result != Ty::Unit && !returns {
            return at.reject("function must return a value on every path");
        }
        body.emit(Op::ReturnValues(0), at);
        let locals = body.next_local;
        self.output.functions.push(authored::Function {
            name: format!("{}::{}", function.module, function.ast.name),
            entry,
            parameters: parameters as u16,
            parameter_layout,
            locals,
            results,
            is_task: function.ast.task,
            public: function.ast.public,
        });
        Ok(())
    }
}

/// A place is resolved once per access. A computed index or metadata path
/// survives the right hand side of a compound assignment, including suspension.
#[derive(Clone)]
struct Local {
    base: u16,
    ty: Ty,
    mutable: bool,
    scope: Option<StateScope>,
    place: Place,
}

impl Local {
    fn new(base: u16, ty: Ty, mutable: bool) -> Self {
        Self {
            base,
            ty,
            mutable,
            scope: None,
            place: Place::Local,
        }
    }
}

struct Loop {
    continues: Vec<usize>,
    breaks: Vec<usize>,
    first_scope: usize,
}

/// A defer closes the current name table. The next table starts at
/// the same lexical depth so duplicate checks still cover the whole block.
/// Unwinding visits this stack backwards, exposing only earlier names.
#[derive(Default)]
struct Scope<'source> {
    first: usize,
    names: BTreeMap<&'source str, Local>,
    cleanup: Option<&'source [Statement]>,
}

struct Body<'a, 'source> {
    compiler: &'a mut Compiler<'source>,
    // A constant initializer shares expression lowering but can emit only literal
    // pushes. It has no function, source map or runtime control flow.
    function: Option<&'a Function<'source>>,
    signatures: &'a BTreeMap<String, Function<'source>>,
    scopes: Vec<Scope<'source>>,
    next_local: u16,
    loops: Vec<Loop>,
    in_cleanup: bool,
    source_module: &'source str,
}
impl<'a, 'source> Body<'a, 'source> {
    fn new(
        compiler: &'a mut Compiler<'source>,
        source_module: &'source str,
        function: Option<&'a Function<'source>>,
        signatures: &'a BTreeMap<String, Function<'source>>,
    ) -> Self {
        Self {
            compiler,
            function,
            signatures,
            scopes: Vec::new(),
            next_local: 0,
            loops: Vec::new(),
            in_cleanup: false,
            source_module,
        }
    }
    fn emit(&mut self, op: impl Into<Op>, at: &Location) -> usize {
        let op = op.into();
        let output = &mut self.compiler.output;
        let index = output.code.len();
        if let Some(function) = self.function {
            output.locations.push(at.clone());
            match op {
                Op::CallFunction(target) | Op::SpawnFunction(target) => {
                    self.compiler.calls[function.index as usize].push(target);
                }
                Op::AuthoredNative(opcode) | Op::CallScreen { opcode, .. } => {
                    self.compiler.natives.required.insert(opcode);
                }
                _ => {}
            }
        } else {
            debug_assert!(matches!(op, Op::Asset(_) | Op::Push(_)));
        }
        output.code.push(op);
        index
    }
    fn emit_all(&mut self, ops: impl IntoIterator<Item = Op>, at: &Location) {
        for op in ops {
            self.emit(op, at);
        }
    }
    fn patch(&mut self, instruction: usize, target: u32) {
        match &mut self.compiler.output.code[instruction] {
            Op::Jump(pc) | Op::BranchFalseStack(pc) => *pc = target,
            _ => unreachable!(),
        }
    }
    fn pc(&self) -> u32 {
        self.compiler.output.code.len() as u32
    }
    fn reserve(&mut self, ty: &Ty, at: &Location) -> Checked<u16> {
        let base = self.next_local;
        self.next_local = base
            .checked_add(self.compiler.width(ty, at)?)
            .filter(|&end| usize::from(end) <= authored::LOCAL_SLOT_LIMIT)
            .ok_or_else(|| at.error("too many local slots"))?;
        Ok(base)
    }
    fn enter(&mut self) -> usize {
        let first = self.scopes.len();
        self.scopes.push(Scope {
            first,
            ..Scope::default()
        });
        first
    }
    fn leave(&mut self) {
        self.scopes.truncate(self.scopes.last().unwrap().first);
    }
    fn local(
        &mut self,
        name: &'source str,
        ty: Ty,
        mutable: bool,
        at: &Location,
    ) -> Checked<Local> {
        let first = self.scopes.last().unwrap().first;
        if self.scopes[first..]
            .iter()
            .any(|scope| scope.names.contains_key(name))
        {
            return at.reject(format!("duplicate local '{name}'"));
        }
        let local = Local::new(self.reserve(&ty, at)?, ty, mutable);
        self.scopes
            .last_mut()
            .unwrap()
            .names
            .insert(name, local.clone());
        Ok(local)
    }
    fn find_local(&self, name: &str) -> Option<Local> {
        self.scopes
            .iter()
            .rev()
            .find_map(|scope| scope.names.get(name))
            .cloned()
    }
    fn store(&mut self, base: u16, ty: &Ty, at: &Location) -> Checked {
        let width = self.compiler.width(ty, at)?;
        self.emit(Op::Write(Place::Local, base, width), at);
        Ok(())
    }
    fn load(&mut self, base: u16, ty: &Ty, at: &Location) -> Checked {
        let width = self.compiler.width(ty, at)?;
        self.emit(Op::Read(Place::Local, base, width), at);
        Ok(())
    }
    /// Type-check every statement, including unreachable code. The result
    /// says whether all paths return or remain inside an unconditional loop.
    fn block(&mut self, statements: &'source [Statement]) -> Checked<bool> {
        let before = self.enter();
        let mut returns = false;
        for statement in statements {
            returns |= self.statement(statement)?;
        }
        self.unwind(before)?;
        self.leave();
        Ok(returns)
    }
    fn unwind(&mut self, first: usize) -> Checked {
        let mut hidden = Vec::new();
        for index in (first..self.scopes.len()).rev() {
            let Some(body) = self.scopes[index].cleanup else {
                continue;
            };
            hidden.extend(self.scopes.drain(index + 1..).rev());
            let loops = std::mem::take(&mut self.loops);
            let cleanup = std::mem::replace(&mut self.in_cleanup, true);
            self.block(body)?;
            self.in_cleanup = cleanup;
            self.loops = loops;
        }
        self.scopes.extend(hidden.into_iter().rev());
        Ok(())
    }
    fn statement(&mut self, statement: &'source Statement) -> Checked<bool> {
        let at = &statement.at;
        match &statement.kind {
            S::Block(body) => return self.block(body),
            S::Defer(body) => {
                let current = self.scopes.last_mut().unwrap();
                current.cleanup = Some(body);
                let first = current.first;
                self.scopes.push(Scope {
                    first,
                    ..Scope::default()
                });
            }
            S::Let(name, mutable, ty, value) => {
                let hint = ty
                    .as_ref()
                    .map(|ty| self.compiler.ty(self.source_module, ty, at))
                    .transpose()?;
                let ty = self.expr(value, hint.as_ref())?;
                at.require(ty != Ty::Unit, "cannot bind a function with no result")?;
                let local = self.local(name, ty, *mutable, at)?;
                self.store(local.base, &local.ty, at)?;
            }
            S::Assign(target, op, value) => self.assign(target, op, value, at)?,
            S::Expression(expr) => {
                let ty = self.expr(expr, None)?;
                for _ in 0..self.compiler.width(&ty, at)? {
                    self.emit(Op::Pop, at);
                }
            }
            S::Return(value) => {
                at.require(
                    !self.in_cleanup,
                    "cleanup cannot return from its enclosing function",
                )?;
                let expected = self.function.unwrap().result.clone();
                let ty = if let Some(value) = value {
                    self.expr(value, Some(&expected))?
                } else {
                    Ty::Unit
                };
                self.compiler.same(&expected, &ty, at)?;
                self.unwind(0)?;
                self.emit(Op::ReturnValues(self.compiler.width(&ty, at)?), at);
                return Ok(true);
            }
            S::If(test, yes, no) => {
                self.expr(test, Some(&self.compiler.boolean()))?;
                let branch = self.emit(Op::BranchFalseStack(0), at);
                let then_returns = self.block(yes)?;
                let jump = self.emit(Op::Jump(0), at);
                self.patch(branch, self.pc());
                let else_returns = self.block(no)?;
                self.patch(jump, self.pc());
                return Ok(then_returns && else_returns);
            }
            S::While(test, body) => {
                let start = self.pc();
                self.expr(test, Some(&self.compiler.boolean()))?;
                self.start_loop(at);
                self.block(body)?;
                self.emit(Op::Jump(start), at);
                let no_break = self.finish_loop(start);
                return Ok(no_break && matches!(test.kind, E::Bool(true)));
            }
            S::For(name, start, end, body) => self.for_loop(name, start, end.as_ref(), body, at)?,
            S::Match(value, arms) => return self.match_value(value, arms, at),
            S::Break | S::Continue => {
                if self.loops.is_empty() {
                    return at.reject(if self.in_cleanup {
                        "cleanup cannot exit an outer loop"
                    } else {
                        "loop control used outside a loop"
                    });
                }
                self.unwind(self.loops.last().unwrap().first_scope)?;
                let jump = self.emit(Op::Jump(0), at);
                let cycle = self.loops.last_mut().unwrap();
                if matches!(statement.kind, S::Break) {
                    cycle.breaks.push(jump);
                } else {
                    cycle.continues.push(jump);
                }
            }
        }
        Ok(false)
    }

    fn start_loop(&mut self, at: &Location) {
        let exit = self.emit(Op::BranchFalseStack(0), at);
        self.loops.push(Loop {
            continues: Vec::new(),
            breaks: vec![exit],
            first_scope: self.scopes.len(),
        });
    }

    /// The condition is always the first exit. Additional exits belong to
    /// this loop, never to a nested one.
    fn finish_loop(&mut self, continue_pc: u32) -> bool {
        let cycle = self.loops.pop().unwrap();
        let no_break = cycle.breaks.len() == 1;
        for jump in cycle.continues {
            self.patch(jump, continue_pc);
        }
        for jump in cycle.breaks {
            self.patch(jump, self.pc());
        }
        no_break
    }
    fn for_loop(
        &mut self,
        name: &'source str,
        start: &Expr,
        end: Option<&Expr>,
        body: &'source [Statement],
        at: &Location,
    ) -> Checked {
        use crate::{Op::*, Place::Local, managed::Builtin, schema::Shape};
        self.enter();
        let integer = self.compiler.integer();
        let index = self.reserve(&integer, at)?;
        // Each iterator leaves its bound on the stack, then uses the shared
        // loop guard before fetching the element for the current index.
        let guard = |this: &mut Self, ty| -> Checked<_> {
            let limit = this.reserve(&integer, at)?;
            this.emit(Write(Local, limit, 1), at);
            let item = this.local(name, ty, false, at)?;
            let begin = this.pc();
            this.emit_all([Read(Local, index, 1), Read(Local, limit, 1)], at);
            this.binary("<", &integer, at)?;
            this.start_loop(at);
            Ok((begin, item))
        };
        let mut step = 1;
        let (begin, item) =
            if let Some(end) = end {
                self.expr(start, Some(&integer))?;
                self.emit(Write(Local, index, 1), at);
                self.expr(end, Some(&integer))?;
                let position = guard(self, integer.clone())?;
                self.emit(Read(Local, index, 1), at);
                position
            } else {
                // Collections are captured exactly once, including a host view.
                let ty = self.expr(start, None)?;
                let base = self.reserve(&ty, at)?;
                self.store(base, &ty, at)?;
                self.integer_literal(0, at)?;
                self.emit(Write(Local, index, 1), at);
                match ty {
                    Ty::Managed(id) => {
                        let element = match self.graph().shape(id).clone() {
                            Shape::List { element, .. } => element,
                            Shape::Map { value, .. } => {
                                self.emit(Read(Local, base, 1), at);
                                self.emit(ManagedOp::Builtin(Builtin::Values), at);
                                self.emit(Write(Local, base, 1), at);
                                value
                            }
                            _ => return at.reject("for requires a list, map or integer range"),
                        };
                        self.emit(Read(Local, base, 1), at);
                        self.emit(ManagedOp::Builtin(Builtin::Len), at);
                        let position = guard(self, Ty::Managed(element))?;
                        self.emit_all([Read(Local, base, 1), Read(Local, index, 1)], at);
                        self.emit(ManagedOp::Index, at);
                        position
                    }
                    Ty::Array(item, length) => {
                        let stride = self.compiler.width(&item, at)?;
                        // Iterate in slots. Even a zero-width item runs the body once.
                        step = stride.max(1);
                        let bound = length * step;
                        self.emit(Push(i32::from(bound)), at);
                        let position = guard(self, *item)?;
                        let place = Place::Indexed {
                            offset: index,
                            bound,
                            state: false,
                        };
                        self.emit(Read(place, base, stride), at);
                        position
                    }
                    Ty::Scalar(Scalar::Collection {
                        element,
                        count,
                        get,
                        ..
                    }) => {
                        let count = self.compiler.natives.get(count).unwrap().opcode;
                        let get = self.compiler.natives.get(get).unwrap().opcode;
                        let view = || [Read(Local, base, 1), ArgumentValues(1)];
                        self.emit_all(view(), at);
                        self.emit(AuthoredNative(count), at);
                        let position = guard(self, Ty::Scalar(*element))?;
                        self.emit_all(view(), at);
                        self.emit_all(
                            [
                                Read(Local, index, 1),
                                ArgumentValues(1),
                                AuthoredNative(get),
                            ],
                            at,
                        );
                        position
                    }
                    _ => return at.reject(
                        "for expects an integer range, fixed array or read-only host collection",
                    ),
                }
            };
        self.store(item.base, &item.ty, at)?;
        self.block(body)?;
        let advance = self.pc();
        self.emit(Read(Local, index, 1), at);
        self.integer_literal(i32::from(step), at)?;
        self.binary("+", &integer, at)?;
        self.emit_all([Write(Local, index, 1), Jump(begin)], at);
        self.finish_loop(advance);
        self.leave();
        Ok(())
    }
}

fn value_type(ty: &Ty, at: &Location) -> Checked {
    if matches!(ty, Ty::Task(_)) {
        at.reject("task handles must remain in task-local variables")
    } else {
        Ok(())
    }
}

fn same(expected: &Ty, actual: &Ty, at: &Location) -> Checked {
    if expected == actual {
        Ok(())
    } else {
        at.reject(format!("expected {expected:?}, found {actual:?}"))
    }
}
fn array_length(length: usize, at: &Location) -> Checked<u16> {
    u16::try_from(length).map_err(|_| at.error("array length exceeds u16"))
}
fn number_value(source: &str, at: &Location) -> Checked<(Ty, i32)> {
    let text = source.replace('_', "");
    if let Some(ticks) = text.strip_suffix("ticks") {
        let value = ticks
            .parse::<i32>()
            .map_err(|_| at.error("tick literal is outside i32"))?;
        at.require(value >= 0, "tick duration cannot be negative")?;
        return Ok((Ty::Scalar(Scalar::Ticks), value));
    }
    if text.contains('.') {
        let value = text
            .parse::<f32>()
            .map_err(|_| at.error("invalid f32 literal"))?;
        at.require(value.is_finite(), "f32 literal must be finite")?;
        return Ok((FLOAT, value.to_bits() as i32));
    }
    let value = parse_integer(&text)
        .and_then(|value| i32::try_from(value).ok())
        .ok_or_else(|| at.error("integer literal is outside i32"))?;
    Ok((INT, value))
}
/// Keep the first cyclic function in declaration order. Visit iteratively so
/// a long call chain cannot exhaust the compiler's stack.
fn check_cycles(functions: &[authored::Function], calls: &[Vec<u16>], at: &Location) -> Checked {
    let mut seen = vec![usize::MAX; functions.len()];
    let mut work = Vec::new();
    for (root, function) in functions.iter().enumerate() {
        work.extend_from_slice(&calls[root]);
        while let Some(index) = work.pop().map(usize::from) {
            if index == root {
                return at.reject(format!(
                    "recursive function cycle contains '{}'",
                    function.name
                ));
            }
            if seen[index] != root {
                seen[index] = root;
                work.extend_from_slice(&calls[index]);
            }
        }
    }
    Ok(())
}
