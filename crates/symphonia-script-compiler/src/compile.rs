mod declarations;
mod expressions;
mod metadata;
mod pattern;
use crate::{
    AssetReference, Checked, Compilation, Location, ScriptKind, SourceResolver,
    syntax::{
        self, BindingKind, Expr, Expression as E, Pattern, Statement, StatementKind as S, TypeRef,
    },
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use symphonia_script::{
    Op, Program,
    authored::{
        self, BinaryOp as B, Conversion, MAX_MESSAGE_ARGUMENTS, MessageParameter, MessagePart,
        MessageTemplate, NativeDeclaration, StateScope, Type as Scalar, UnaryOp as U, ValueLayout,
    },
    managed::Instruction as ManagedOp,
    stdlib,
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Ty {
    Unit,
    Managed(symphonia_script::schema::TypeId),
    Scalar(Scalar),
    Array(Box<Ty>, u16),
    Record(String),
    Enum(String),
    Option(Box<Ty>),
    Task(Box<Ty>),
    Screen(Box<Ty>, Box<Ty>),
}
impl Ty {
    fn managed(&self, at: &Location) -> Checked<symphonia_script::schema::TypeId> {
        match self {
            Self::Managed(id) => Ok(*id),
            _ => at.reject("expected metadata value"),
        }
    }
    fn scalar(&self) -> Option<Scalar> {
        if let Self::Scalar(ty) = self {
            Some(*ty)
        } else {
            None
        }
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
    modules: &'source BTreeMap<String, syntax::Module>,
    natives: authored::NativeCatalog<'source>,
    source_types: BTreeMap<String, (Ty, bool)>,
    records: BTreeMap<String, Vec<(String, Ty)>>,
    layouts: BTreeMap<String, ValueLayout>,
    enums: BTreeMap<String, Vec<Variant>>,
    constants: BTreeMap<String, Constant>,
    states: BTreeMap<String, Local>,
    menu_state_slots: usize,
    resolving_constants: BTreeSet<String>,
    messages: BTreeMap<String, (u32, bool)>,
    /// Emit directly into the VM module. Names and visibility are compiler-only.
    output: authored::Module,
    calls: BTreeMap<u16, BTreeSet<u16>>,
}

enum Profile<'a> {
    Program,
    Painter,
    Library {
        host: ScriptKind,
        painter: bool,
    },
    Assets(
        &'a symphonia_script::schema::Graph,
        symphonia_script::schema::TypeId,
    ),
}

pub(super) fn compile(
    root: &str,
    sources: &impl SourceResolver,
    natives: &[NativeDeclaration],
    entry: Option<syntax::Module>,
) -> Checked<Compilation> {
    compile_profile(root, sources, natives, entry, Profile::Program)
}

/// Compile a menu against a read-only menu snapshot without persistent state access.
pub fn compile_menu_painter(
    root: &str,
    sources: &impl SourceResolver,
    natives: &[NativeDeclaration],
) -> Checked<Compilation> {
    compile_profile(root, sources, natives, None, Profile::Painter)
}

/// Apply the importing host's permissions without requiring an entry task.
pub fn check_library(
    root: &str,
    sources: &impl SourceResolver,
    natives: &[NativeDeclaration],
    host: ScriptKind,
    painter: bool,
) -> Checked {
    compile_profile(
        root,
        sources,
        natives,
        None,
        Profile::Library { host, painter },
    )
    .map(drop)
}

pub(super) fn compile_assets(
    root: &str,
    sources: &impl SourceResolver,
    graph: &symphonia_script::schema::Graph,
    ty: symphonia_script::schema::TypeId,
) -> Checked<Compilation> {
    compile_profile(root, sources, &[], None, Profile::Assets(graph, ty))
}
fn compile_profile(
    root: &str,
    sources: &impl SourceResolver,
    natives: &[NativeDeclaration],
    entry: Option<syntax::Module>,
    profile: Profile<'_>,
) -> Checked<Compilation> {
    let at = Location::start(root);
    let managed = match profile {
        Profile::Assets(graph, ty) => Some((graph, ty)),
        _ => None,
    };
    let mut natives = natives.to_vec();
    if managed.is_none() {
        natives.extend(stdlib::FUNCTIONS.iter().map(|f| f.declaration));
    }
    let natives = authored::NativeCatalog::new(&natives).map_err(|message| at.error(message))?;
    let module = match entry {
        Some(entry) => entry,
        None => {
            let source = sources
                .source(root)
                .ok_or_else(|| at.error(format!("module '{root}' was not found")))?;
            syntax::parse(root, source)?
        }
    };
    let mut graph = ModuleGraph::default();
    graph.load(root, module, sources, &|import| {
        metadata::external(managed.map(|(graph, _)| graph), import) || natives.imports(import)
    })?;
    let modules = graph.modules;
    let kind = modules[root].kind;
    let (host, painter) = match profile {
        Profile::Library { host, painter } if kind == ScriptKind::Library => (host, painter),
        Profile::Library { .. } => return at.reject("expected `script library;`"),
        Profile::Painter => (kind, true),
        _ => (kind, false),
    };
    if painter && host != ScriptKind::Menu {
        return at.reject("expected `script menu;` for a painter");
    }
    if !matches!(kind, ScriptKind::Library | ScriptKind::Menu) && modules[root].functions.is_empty()
    {
        return at.reject(format!(
            "{kind} scripts must declare an entry function or task"
        ));
    }
    let managed = managed
        .map(|(graph, ty)| metadata::profile(graph, ty, &at))
        .transpose()?;
    let mut compiler = Compiler {
        kind: host,
        painter,
        modules: &modules,
        natives,
        source_types: BTreeMap::new(),
        records: BTreeMap::new(),
        layouts: BTreeMap::new(),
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
        calls: BTreeMap::new(),
    };
    compiler.register_native_aggregates();
    compiler.declare_source_types()?;
    let mut signatures = compiler.declarations(root)?;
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
    for function in ordered {
        compiler.function(function, &signatures)?;
    }
    for function in &compiler.output.functions {
        let index = signatures[&function.name].index;
        if reaches(index, index, &compiler.calls, &mut BTreeSet::new()) {
            return at.reject(format!(
                "recursive function cycle contains '{}'",
                function.name
            ));
        }
    }
    let program = Program::link_authored(compiler.output, &compiler.natives)
        .map_err(|error| at.error(error.to_string()))?;
    Ok(Compilation {
        kind,
        assets: program.assets().to_vec(),
        program,
        scenario_bytes: None,
    })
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
    modules: BTreeMap<String, syntax::Module>,
    visiting: BTreeSet<String>,
}

/// Message declarations cannot introduce imports or includes. Discover the
/// project files needing translations from the shared sources alone. Native
/// and standard imports outside this tree are resolved by the eventual host.
pub fn selected_sources(
    roots: &[String],
    sources: &impl SourceResolver,
) -> Checked<BTreeSet<String>> {
    let mut graph = ModuleGraph::default();
    let mut selected = BTreeSet::new();
    for root in roots {
        if graph.modules.contains_key(root) || selected.contains(root) {
            continue;
        }
        let Some(source) = sources.source(root) else {
            continue;
        };
        let tokens = syntax::lex(root, source)?;
        let mut input = syntax::Cursor::new(&tokens);
        // Formatting a directory may encounter a scenario part before its entry.
        if !input.token().is("script") {
            continue;
        }
        if let Some(module) = input.authored_entry()? {
            graph.load(root, module, sources, &|_| true)?;
        } else {
            selected.insert(root.clone());
            crate::scenario::Source::from_modules(root, tokens, sources, |part| {
                selected.insert(part);
            })?;
        }
    }
    selected.extend(graph.modules.into_keys());
    Ok(selected)
}

impl ModuleGraph {
    fn load(
        &mut self,
        name: &str,
        module: syntax::Module,
        sources: &impl SourceResolver,
        external: &impl Fn(&str) -> bool,
    ) -> Checked {
        self.visiting.insert(name.into());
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
                    self.load(imported, syntax::parse(imported, text)?, sources, external)?;
                }
                check_import(module.kind, self.modules[imported].kind, imported, at)?;
            } else if !external(import) {
                return at.reject(format!("import '{import}' was not found"));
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
        let parameter_layout = ValueLayout::Sequence(
            function
                .parameters
                .iter()
                .map(|ty| self.layout(ty, at))
                .collect::<Result<_, _>>()?,
        );
        let parameters = parameter_layout
            .slots()
            .and_then(|n| u16::try_from(n).ok())
            .ok_or_else(|| at.error("too many parameter slots"))?;
        let results = self.width(&function.result, at)?;
        let mut body = Body::new(self, function.module, Some(function), signatures);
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
            parameters,
            parameter_layout,
            locals,
            results,
            is_task: function.ast.task,
            public: function.ast.public,
        });
        Ok(())
    }
}

#[derive(Clone)]
struct Local {
    base: u16,
    ty: Ty,
    mutable: bool,
    scope: Option<StateScope>,
    index: Option<(u16, u16)>,
}
struct Loop {
    continues: Vec<usize>,
    breaks: Vec<usize>,
    scope_depth: usize,
}
#[derive(Clone)]
struct Deferred<'source> {
    body: &'source [Statement],
    bindings: Vec<BTreeMap<String, Local>>,
}
#[derive(Default)]
struct Scope<'source> {
    locals: BTreeMap<String, Local>,
    defers: Vec<Deferred<'source>>,
}
enum Iteration {
    Range,
    Managed(u16),
    Array { base: u16, length: u16 },
    Host { handle: u16, get: u16 },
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
            scopes: vec![Scope::default()],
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
        output.code.push(op);
        if let Some(function) = self.function {
            output.locations.insert(index as u32, at.clone());
            if let Op::CallFunction(target) | Op::SpawnFunction(target) = op {
                self.compiler
                    .calls
                    .entry(function.index)
                    .or_default()
                    .insert(target);
            }
        } else {
            debug_assert!(matches!(op, Op::Asset(_) | Op::Push(_)));
        }
        index
    }
    fn patch(&mut self, instruction: usize, target: u32) {
        self.compiler.output.code[instruction] = match self.compiler.output.code[instruction] {
            Op::Jump(_) => Op::Jump(target),
            Op::BranchFalseStack(_) => Op::BranchFalseStack(target),
            _ => unreachable!(),
        };
    }
    fn pc(&self) -> u32 {
        self.compiler.output.code.len() as u32
    }
    fn reserve(&mut self, ty: &Ty, at: &Location) -> Checked<u16> {
        let base = self.next_local;
        self.next_local = base
            .checked_add(self.compiler.width(ty, at)?)
            .ok_or_else(|| at.error("too many local slots"))?;
        Ok(base)
    }
    fn local(&mut self, name: &str, ty: Ty, mutable: bool, at: &Location) -> Checked<Local> {
        if self.scopes.last().unwrap().locals.contains_key(name) {
            return at.reject(format!("duplicate local '{name}'"));
        }
        let local = Local {
            base: self.reserve(&ty, at)?,
            ty,
            mutable,
            scope: None,
            index: None,
        };
        self.scopes
            .last_mut()
            .unwrap()
            .locals
            .insert(name.into(), local.clone());
        Ok(local)
    }
    fn find_local(&self, name: &str) -> Option<Local> {
        self.scopes
            .iter()
            .rev()
            .find_map(|scope| scope.locals.get(name).cloned())
    }
    fn store(&mut self, base: u16, ty: &Ty, at: &Location) -> Checked {
        for offset in (0..self.compiler.width(ty, at)?).rev() {
            self.emit(Op::StoreLocal(base + offset), at);
        }
        Ok(())
    }
    fn load(&mut self, base: u16, ty: &Ty, at: &Location) -> Checked {
        for offset in 0..self.compiler.width(ty, at)? {
            self.emit(Op::LoadLocal(base + offset), at);
        }
        Ok(())
    }
    /// Type-check every statement, including unreachable code. The result
    /// says whether all paths return or remain inside an unconditional loop.
    fn block(&mut self, statements: &'source [Statement]) -> Checked<bool> {
        self.scopes.push(Scope::default());
        let mut returns = false;
        for statement in statements {
            returns |= self.statement(statement)?;
        }
        self.unwind(self.scopes.len() - 1)?;
        self.scopes.pop();
        Ok(returns)
    }
    fn unwind(&mut self, first: usize) -> Checked {
        let defers: Vec<_> = self.scopes[first..]
            .iter()
            .rev()
            .flat_map(|scope| scope.defers.iter().rev().cloned())
            .collect();
        for deferred in defers {
            let bindings = deferred
                .bindings
                .into_iter()
                .map(|locals| Scope {
                    locals,
                    defers: Vec::new(),
                })
                .collect();
            let scopes = std::mem::replace(&mut self.scopes, bindings);
            let loops = std::mem::take(&mut self.loops);
            let in_cleanup = std::mem::replace(&mut self.in_cleanup, true);
            let result = self.block(deferred.body);
            self.scopes = scopes;
            self.loops = loops;
            self.in_cleanup = in_cleanup;
            result?;
        }
        Ok(())
    }
    fn statement(&mut self, statement: &'source Statement) -> Checked<bool> {
        let at = &statement.at;
        match &statement.kind {
            S::Block(body) => return self.block(body),
            S::Defer(body) => {
                let bindings = self
                    .scopes
                    .iter()
                    .map(|scope| scope.locals.clone())
                    .collect();
                self.scopes
                    .last_mut()
                    .unwrap()
                    .defers
                    .push(Deferred { body, bindings });
            }
            S::Let {
                name,
                mutable,
                ty,
                value,
            } => {
                let hint = ty
                    .as_ref()
                    .map(|ty| self.compiler.ty(self.source_module, ty, at))
                    .transpose()?;
                let ty = self.expr(value, hint.as_ref())?;
                if ty == Ty::Unit {
                    return at.reject("cannot bind a function with no result");
                }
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
                if self.in_cleanup {
                    return at.reject("cleanup cannot return from its enclosing function");
                }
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
            S::For {
                name,
                start,
                end,
                body,
            } => self.for_loop(name, start, end.as_ref(), body, at)?,
            S::Match(value, arms) => return self.match_value(value, arms, at),
            S::Break | S::Continue => {
                if self.loops.is_empty() {
                    return at.reject(if self.in_cleanup {
                        "cleanup cannot exit an outer loop"
                    } else {
                        "loop control used outside a loop"
                    });
                }
                self.unwind(self.loops.last().unwrap().scope_depth)?;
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
            scope_depth: self.scopes.len(),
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
        name: &str,
        start: &Expr,
        end: Option<&Expr>,
        body: &'source [Statement],
        at: &Location,
    ) -> Checked {
        self.scopes.push(Scope::default());
        let integer = self.compiler.integer();
        let index = self.reserve(&integer, at)?;
        let (iteration, item_ty) = if let Some(end) = end {
            self.expr(start, Some(&integer))?;
            self.emit(Op::StoreLocal(index), at);
            self.expr(end, Some(&integer))?;
            (Iteration::Range, integer.clone())
        } else {
            let ty = self.expr(start, None)?;
            let base = self.reserve(&ty, at)?;
            self.store(base, &ty, at)?;
            self.integer_literal(0, at)?;
            self.emit(Op::StoreLocal(index), at);
            self.iteration(ty, base, at)?
        };
        let limit = self.reserve(&integer, at)?;
        self.emit(Op::StoreLocal(limit), at);
        let item = self.local(name, item_ty, false, at)?;
        let begin = self.pc();
        self.emit(Op::LoadLocal(index), at);
        self.emit(Op::LoadLocal(limit), at);
        self.binary("<", &integer, at)?;
        self.start_loop(at);
        match iteration {
            Iteration::Managed(base) => {
                self.emit(Op::LoadLocal(base), at);
                self.emit(Op::LoadLocal(index), at);
                self.emit(ManagedOp::Index, at);
            }
            Iteration::Array { base, length } => {
                let stride = self.compiler.width(&item.ty, at)?;
                for offset in 0..stride {
                    self.emit(Op::LoadLocal(index), at);
                    self.emit(Op::Push(i32::from(stride)), at);
                    self.emit(Op::Binary(B::MulI32), at);
                    self.emit(
                        Op::LoadLocalIndexed {
                            base: base + offset,
                            len: length * stride,
                        },
                        at,
                    );
                }
            }
            Iteration::Host { handle, get } => {
                self.emit(Op::LoadLocal(handle), at);
                self.emit(Op::ArgumentValues(1), at);
                self.emit(Op::LoadLocal(index), at);
                self.emit(Op::ArgumentValues(1), at);
                self.emit(Op::AuthoredNative(get), at);
            }
            Iteration::Range => {
                self.emit(Op::LoadLocal(index), at);
            }
        }
        self.store(item.base, &item.ty, at)?;
        self.block(body)?;
        let advance = self.pc();
        self.emit(Op::LoadLocal(index), at);
        self.integer_literal(1, at)?;
        self.binary("+", &integer, at)?;
        self.emit(Op::StoreLocal(index), at);
        self.emit(Op::Jump(begin), at);
        self.finish_loop(advance);
        self.scopes.pop();
        Ok(())
    }

    /// Capture the collection once and leave the upper bound on the stack,
    /// exactly like an explicit range.
    fn iteration(&mut self, ty: Ty, base: u16, at: &Location) -> Checked<(Iteration, Ty)> {
        use symphonia_script::{managed::Builtin, schema::Shape};
        Ok(match ty {
            Ty::Managed(id) => {
                let item = match self.compiler.metadata_get(id) {
                    Shape::List { element, .. } => element,
                    Shape::Map { value, .. } => {
                        self.emit(Op::LoadLocal(base), at);
                        self.emit(ManagedOp::Builtin(Builtin::Values), at);
                        self.emit(Op::StoreLocal(base), at);
                        value
                    }
                    _ => return at.reject("for requires a list, map or integer range"),
                };
                self.emit(Op::LoadLocal(base), at);
                self.emit(ManagedOp::Builtin(Builtin::Len), at);
                (Iteration::Managed(base), Ty::Managed(item))
            }
            Ty::Array(item, length) => {
                self.emit(Op::Push(i32::from(length)), at);
                (Iteration::Array { base, length }, *item)
            }
            Ty::Scalar(Scalar::Collection {
                element,
                count,
                get,
                ..
            }) => {
                let count = self.compiler.natives.get(count).unwrap().opcode;
                let get = self.compiler.natives.get(get).unwrap().opcode;
                self.emit(Op::LoadLocal(base), at);
                self.emit(Op::ArgumentValues(1), at);
                self.emit(Op::AuthoredNative(count), at);
                (Iteration::Host { handle: base, get }, Ty::Scalar(*element))
            }
            _ => {
                return at.reject(
                    "for expects an integer range, fixed array or read-only host collection",
                );
            }
        })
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
fn parse_integer(text: &str) -> Option<i128> {
    let (negative, digits) = text
        .strip_prefix('-')
        .map_or((false, text), |digits| (true, digits));
    let magnitude = if let Some(hex) = digits.strip_prefix("0x") {
        i128::from_str_radix(hex, 16).ok()?
    } else {
        digits.parse::<i128>().ok()?
    };
    Some(if negative { -magnitude } else { magnitude })
}

fn number_value(source: &str, at: &Location) -> Checked<(Ty, i32)> {
    let text = source.replace('_', "");
    if let Some(ticks) = text.strip_suffix("ticks") {
        let value = ticks
            .parse::<i32>()
            .map_err(|_| at.error("tick literal is outside i32"))?;
        if value < 0 {
            return at.reject("tick duration cannot be negative");
        }
        return Ok((Ty::Scalar(Scalar::Ticks), value));
    }
    if text.contains('.') {
        let value = text
            .parse::<f32>()
            .map_err(|_| at.error("invalid f32 literal"))?;
        if !value.is_finite() {
            return at.reject("f32 literal must be finite");
        }
        return Ok((FLOAT, value.to_bits() as i32));
    }
    let value = parse_integer(&text)
        .and_then(|value| i32::try_from(value).ok())
        .ok_or_else(|| at.error("integer literal is outside i32"))?;
    Ok((INT, value))
}
fn reaches(
    start: u16,
    at: u16,
    edges: &BTreeMap<u16, BTreeSet<u16>>,
    visited: &mut BTreeSet<u16>,
) -> bool {
    if !visited.insert(at) {
        return false;
    }
    edges.get(&at).is_some_and(|next| {
        next.iter()
            .any(|next| *next == start || reaches(start, *next, edges, visited))
    })
}
