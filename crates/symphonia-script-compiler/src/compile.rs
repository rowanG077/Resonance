mod metadata;
mod pattern;
mod screen;
mod state;
use crate::{
    AssetReference, Compilation, Diagnostic, Location, ScriptKind, SourceResolver,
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
    fn scalar(&self) -> Option<Scalar> {
        if let Self::Scalar(ty) = self {
            Some(*ty)
        } else {
            None
        }
    }
}
const INT: Ty = Ty::Scalar(Scalar::I32);
const BOOL: Ty = Ty::Scalar(Scalar::Bool);
const FLOAT: Ty = Ty::Scalar(Scalar::F32);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operand {
    Integer,
    Float,
    Bool,
    String,
    Ticks,
    Other,
}

impl Operand {
    fn binary(self, operator: &str) -> Option<B> {
        Some(match (self, operator) {
            (Self::Float, "+") => B::AddF32,
            (Self::Float, "-") => B::SubF32,
            (Self::Float, "*") => B::MulF32,
            (Self::Float, "/") => B::DivF32,
            (Self::Float, "%") => B::RemF32,
            (Self::Float, "==") => B::EqF32,
            (Self::Float, "!=") => B::NeF32,
            (Self::Float, "<") => B::LtF32,
            (Self::Float, "<=") => B::LeF32,
            (Self::Float, ">") => B::GtF32,
            (Self::Float, ">=") => B::GeF32,
            (Self::Integer, "&") => B::BitAnd,
            (Self::Integer, "|") => B::BitOr,
            (Self::Integer, "^") => B::BitXor,
            (Self::Integer, "<<") => B::Shl,
            (Self::Integer, ">>") => B::Shr,
            (_, "+") => B::AddI32,
            (_, "-") => B::SubI32,
            (_, "*") => B::MulI32,
            (_, "/") => B::DivI32,
            (_, "%") => B::RemI32,
            (_, "==") => B::Eq,
            (_, "!=") => B::Ne,
            (_, "<") => B::LtI32,
            (_, "<=") => B::LeI32,
            (_, ">") => B::GtI32,
            (_, ">=") => B::GeI32,
            _ => return None,
        })
    }
}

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
    words: Vec<ConstantWord>,
}

/// Asset indices must reach the VM as resource references, including inside arrays.
#[derive(Clone, Copy)]
enum ConstantWord {
    Bits(i32),
    Asset(u32),
}
#[derive(Clone)]
struct Message {
    index: u32,
    parameters: Vec<Ty>,
    public: bool,
}

struct Compiler<'source> {
    /// Permissions belong to the entry host, including in imported libraries.
    kind: ScriptKind,
    painter: bool,
    managed: Option<std::cell::RefCell<symphonia_script::managed::Module>>,
    modules: &'source BTreeMap<String, syntax::Module>,
    natives: BTreeMap<&'static str, &'source NativeDeclaration>,
    native_types: BTreeMap<&'static str, Scalar>,
    source_types: BTreeMap<String, (Ty, bool)>,
    records: BTreeMap<String, Vec<(String, Ty)>>,
    enums: BTreeMap<String, Vec<Variant>>,
    constants: BTreeMap<String, Constant>,
    states: BTreeMap<String, Local>,
    state_declarations: Vec<authored::State>,
    menu_state_slots: usize,
    resolving_constants: BTreeSet<String>,
    code: Vec<Op>,
    texts: Vec<String>,
    strings: Vec<String>,
    templates: BTreeMap<u32, MessageTemplate>,
    messages: BTreeMap<String, Message>,
    assets: Vec<AssetReference>,
    screen_assets: BTreeMap<u32, Arc<authored::ScreenInterface>>,
    screen_calls: Vec<Arc<authored::ScreenInterface>>,
    locations: BTreeMap<u32, authored::SourceLocation>,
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
) -> Result<Compilation, Diagnostic> {
    compile_profile(root, sources, natives, entry, Profile::Program)
}

/// Compile a menu against a read-only menu snapshot without persistent state access.
pub fn compile_menu_painter(
    root: &str,
    sources: &impl SourceResolver,
    natives: &[NativeDeclaration],
) -> Result<Compilation, Diagnostic> {
    compile_profile(root, sources, natives, None, Profile::Painter)
}

/// Apply the importing host's permissions without requiring an entry task.
pub fn check_library(
    root: &str,
    sources: &impl SourceResolver,
    natives: &[NativeDeclaration],
    host: ScriptKind,
    painter: bool,
) -> Result<(), Diagnostic> {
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
) -> Result<Compilation, Diagnostic> {
    compile_profile(root, sources, &[], None, Profile::Assets(graph, ty))
}
fn compile_profile(
    root: &str,
    sources: &impl SourceResolver,
    natives: &[NativeDeclaration],
    entry: Option<syntax::Module>,
    profile: Profile<'_>,
) -> Result<Compilation, Diagnostic> {
    let at = Location {
        file: root.into(),
        line: 1,
        column: 1,
    };
    let managed = match profile {
        Profile::Assets(graph, ty) => Some((graph, ty)),
        _ => None,
    };
    let mut natives = natives.to_vec();
    if managed.is_none() {
        natives.extend(stdlib::FUNCTIONS.iter().map(|f| f.declaration));
    }
    let native_types = authored::validate_natives(&natives).map_err(|message| at.error(message))?;
    let natives_by_name = natives.iter().map(|native| (native.name, native)).collect();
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
        metadata::external(managed.map(|(graph, _)| graph), import)
            || native_import(&natives_by_name, &native_types, import)
    })?;
    let modules = graph.modules;
    let kind = modules[root].kind;
    let (host, painter) = match profile {
        Profile::Library { host, painter } if kind == ScriptKind::Library => (host, painter),
        Profile::Library { .. } => return Err(at.error("expected `script library;`")),
        Profile::Painter => (kind, true),
        _ => (kind, false),
    };
    if painter && host != ScriptKind::Menu {
        return Err(at.error("expected `script menu;` for a painter"));
    }
    if !matches!(kind, ScriptKind::Library | ScriptKind::Menu) && modules[root].functions.is_empty()
    {
        return Err(at.error(format!(
            "{kind} scripts must declare an entry function or task"
        )));
    }
    let managed = managed
        .map(|(graph, ty)| metadata::profile(graph, ty, &at))
        .transpose()?;
    let mut compiler = Compiler {
        kind: host,
        painter,
        managed,
        modules: &modules,
        natives: natives_by_name,
        native_types,
        source_types: BTreeMap::new(),
        records: BTreeMap::new(),
        enums: BTreeMap::new(),
        constants: BTreeMap::new(),
        states: BTreeMap::new(),
        state_declarations: Vec::new(),
        menu_state_slots: 0,
        resolving_constants: BTreeSet::new(),
        code: Vec::new(),
        texts: Vec::new(),
        strings: Vec::new(),
        templates: BTreeMap::new(),
        messages: BTreeMap::new(),
        assets: Vec::new(),
        screen_assets: BTreeMap::new(),
        screen_calls: Vec::new(),
        locations: BTreeMap::new(),
        calls: BTreeMap::new(),
    };
    compiler.register_native_aggregates();
    compiler.declare_source_types()?;
    let mut signatures = compiler.declarations(root)?;
    compiler.metadata_entry(root, &mut signatures, &at)?;
    let mut screen = None;
    if kind == ScriptKind::Menu {
        let name = format!("{root}::run");
        let expected = if painter {
            "painter must export 'pub task run()' without arguments or a result"
        } else {
            "menu entry must export 'pub task run()' or 'pub task run(request: Request) -> Reply'"
        };
        let run = signatures.get(&name).ok_or_else(|| at.error(expected))?;
        if !run.ast.public || !run.ast.task {
            return Err(run.ast.at.error(expected));
        }
        match (run.parameters.as_slice(), &run.result) {
            ([], Ty::Unit) => {}
            ([_], Ty::Unit) => return Err(run.ast.at.error(expected)),
            ([request], reply) if !painter => {
                screen = Some(compiler.screen_interface(request, reply, &run.ast.at)?);
            }
            _ => return Err(run.ast.at.error(expected)),
        }
        select_entry(&mut signatures, &name);
    }
    let mut ordered: Vec<_> = signatures.values().collect();
    ordered.sort_by_key(|f| f.index);
    let mut functions = Vec::new();
    for function in ordered {
        let entry = compiler.code.len() as u32;
        let parameters = function.parameters.iter().try_fold(0u16, |total, ty| {
            total
                .checked_add(compiler.width(ty, &function.ast.at)?)
                .ok_or_else(|| function.ast.at.error("too many parameter slots"))
        })?;
        let results = compiler.width(&function.result, &function.ast.at)?;
        let parameter_layout = ValueLayout::Sequence(
            function
                .parameters
                .iter()
                .map(|ty| compiler.layout(ty))
                .collect(),
        );
        let mut body = Body {
            compiler: &mut compiler,
            function,
            signatures: &signatures,
            scopes: vec![Scope::default()],
            next_local: 0,
            loops: Vec::new(),
            in_cleanup: false,
            source_module: function.module,
        };
        for ((name, _), ty) in function.ast.parameters.iter().zip(&function.parameters) {
            body.local(name, ty.clone(), false, &function.ast.at)?;
        }
        body.block(&function.ast.body)?;
        if function.result != Ty::Unit && !returns(&function.ast.body) {
            return Err(function
                .ast
                .at
                .error("function must return a value on every path"));
        }
        body.emit(Op::ReturnValues(0), &function.ast.at);
        let locals = body.next_local;
        functions.push(authored::Function {
            name: format!("{}::{}", function.module, function.ast.name),
            entry,
            parameters,
            parameter_layout,
            locals,
            results,
            is_task: function.ast.task,
            public: function.ast.public,
        });
    }
    for function in &functions {
        let index = signatures[&function.name].index;
        if reaches(index, index, &compiler.calls, &mut BTreeSet::new()) {
            return Err(at.error(format!(
                "recursive function cycle contains '{}'",
                function.name
            )));
        }
    }
    // The VM checks these declarations on each resume. Keep only the calls
    // emitted here and the accessors needed to validate collection layouts.
    let mut required = BTreeSet::new();
    for op in &compiler.code {
        if let Op::AuthoredNative(opcode) | Op::CallScreen { opcode, .. } = op {
            required.insert(*opcode);
        }
    }
    for ty in compiler.native_types.values() {
        if let Scalar::Collection { count, get, .. } = ty {
            required.extend([compiler.natives[count].opcode, compiler.natives[get].opcode]);
        }
    }
    let program = Program::from_authored(authored::Module {
        managed: compiler.managed.map(std::cell::RefCell::into_inner),
        assets: compiler.assets.clone(),
        screen,
        screen_assets: compiler.screen_assets,
        screen_calls: compiler.screen_calls,
        code: compiler.code,
        functions,
        natives: natives
            .iter()
            .filter(|native| required.contains(&native.opcode))
            .copied()
            .collect(),
        states: compiler.state_declarations,
        texts: compiler.texts,
        strings: compiler.strings,
        templates: compiler.templates,
        locations: compiler.locations,
    })
    .map_err(|error| at.error(error.to_string()))?;
    Ok(Compilation {
        kind,
        program,
        assets: compiler.assets,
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
) -> Result<BTreeSet<String>, Diagnostic> {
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
    ) -> Result<(), Diagnostic> {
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
                    return Err(at.error(format!("import cycle through '{imported}'")));
                }
                if !self.modules.contains_key(imported) {
                    self.load(imported, syntax::parse(imported, text)?, sources, external)?;
                }
                check_import(module.kind, self.modules[imported].kind, imported, at)?;
            } else if !external(import) {
                return Err(at.error(format!("import '{import}' was not found")));
            }
        }
        self.visiting.remove(name);
        self.modules.insert(name.into(), module);
        Ok(())
    }
}

fn check_import(
    kind: ScriptKind,
    imported: ScriptKind,
    name: &str,
    at: &Location,
) -> Result<(), Diagnostic> {
    if kind == imported || imported == ScriptKind::Library {
        Ok(())
    } else {
        Err(at.error(format!(
            "{kind} script cannot use {imported} module '{name}'"
        )))
    }
}

fn native_import(
    natives: &BTreeMap<&str, &NativeDeclaration>,
    types: &BTreeMap<&str, Scalar>,
    import: &str,
) -> bool {
    let prefix = format!("{import}::");
    natives
        .keys()
        .chain(types.keys())
        .copied()
        .any(|name| name == import || name.starts_with(&prefix))
}

impl<'source> Compiler<'source> {
    fn register_native_aggregates(&mut self) {
        for &ty in self.native_types.values() {
            match ty {
                Scalar::Enum { name, variants } => {
                    self.enums.insert(
                        name.into(),
                        variants
                            .iter()
                            .map(|v| Variant {
                                name: v.name.into(),
                                tag: v.tag,
                                payload: v.payload.iter().copied().map(native_ty).collect(),
                            })
                            .collect(),
                    );
                }
                Scalar::Record { name, fields } => {
                    self.records.insert(
                        name.into(),
                        fields
                            .iter()
                            .map(|field| (field.name.into(), native_ty(field.ty)))
                            .collect(),
                    );
                }
                _ => {}
            }
        }
    }
    fn candidates(&self, module: &str, name: &str) -> Vec<String> {
        let mut candidates = vec![format!("{module}::{name}")];
        for (import, _) in &self.modules[module].imports {
            let short = import.rsplit("::").next().unwrap();
            if name == short {
                candidates.push(import.clone());
            }
            if let Some(rest) = name.strip_prefix(&format!("{short}::")) {
                candidates.push(format!("{import}::{rest}"));
            }
        }
        candidates.push(name.into());
        candidates
    }
    fn visible(
        &self,
        module: &str,
        qualified: &str,
        public: bool,
        at: &Location,
    ) -> Result<(), Diagnostic> {
        if let Some((owner, _)) = qualified.rsplit_once("::")
            && let Some(imported) = self.modules.get(owner)
        {
            check_import(self.modules[module].kind, imported.kind, owner, at)?;
        }
        if qualified
            .rsplit_once("::")
            .is_some_and(|(parent, _)| parent == module)
            || public
        {
            Ok(())
        } else {
            Err(at.error(format!("'{qualified}' is private")))
        }
    }
    fn declare_source_types(&mut self) -> Result<(), Diagnostic> {
        let mut graph = self
            .managed
            .as_mut()
            .map(|m| std::sync::Arc::make_mut(&mut m.get_mut().graph));
        for (module, source) in self.modules {
            let records = source.records.iter().map(|r| (&r.name, r.public, true));
            let enums = source.enums.iter().map(|e| (&e.name, e.public, false));
            for (short, public, record) in records.chain(enums) {
                let name = format!("{module}::{short}");
                let ty = if let Some(graph) = &mut graph {
                    let id = graph.reserve(format!("source:{name}"));
                    graph.alias(name.clone(), id).map_err(|error| {
                        Location {
                            file: module.clone(),
                            line: 1,
                            column: 1,
                        }
                        .error(error)
                    })?;
                    Ty::Managed(id)
                } else if record {
                    Ty::Record(name.clone())
                } else {
                    Ty::Enum(name.clone())
                };
                self.source_types.insert(name, (ty, public));
            }
        }
        Ok(())
    }

    fn qualified_type(
        &self,
        module: &str,
        name: &str,
        at: &Location,
    ) -> Result<Option<Ty>, Diagnostic> {
        if let Some((ty, public)) = self.source_types.get(name) {
            self.visible(module, name, *public, at)?;
            return Ok(Some(ty.clone()));
        }
        if self.managed.is_some() {
            let graph = self.metadata_graph();
            let Some(&id) = graph.exports().get(name) else {
                return Ok(None);
            };
            if matches!(
                graph.get(id).shape,
                symphonia_script::schema::Shape::Variant { .. }
            ) && let Some((owner, _)) = name.rsplit_once("::")
                && let Some((_, public)) = self.source_types.get(owner)
            {
                self.visible(module, owner, *public, at)?;
            }
            Ok(Some(Ty::Managed(id)))
        } else {
            Ok(self.native_types.get(name).copied().map(native_ty))
        }
    }

    fn named_type(
        &self,
        module: &str,
        name: &str,
        at: &Location,
    ) -> Result<Option<Ty>, Diagnostic> {
        for qualified in self.candidates(module, name) {
            if let Some(ty) = self.qualified_type(module, &qualified, at)? {
                return Ok(Some(ty));
            }
        }
        Ok(None)
    }

    fn value_ty(&self, module: &str, source: &TypeRef, at: &Location) -> Result<Ty, Diagnostic> {
        let ty = self.ty(module, source, at)?;
        value_type(&ty, at)?;
        Ok(ty)
    }

    fn ty(&self, module: &str, source: &TypeRef, at: &Location) -> Result<Ty, Diagnostic> {
        use symphonia_script::schema::Shape;
        let metadata =
            |shape| Ty::Managed(self.metadata_shape(format!("source:{module}::{source:?}"), shape));
        Ok(match source {
            TypeRef::Named(name) => {
                if self.managed.is_none() {
                    match name.as_str() {
                        "i32" => return Ok(INT),
                        "f32" => return Ok(FLOAT),
                        "bool" => return Ok(BOOL),
                        "Ticks" | "ticks" => return Ok(Ty::Scalar(Scalar::Ticks)),
                        "Message" => return Ok(Ty::Scalar(Scalar::Message)),
                        "string" => return Ok(Ty::Scalar(Scalar::String)),
                        _ => (),
                    }
                }
                self.named_type(module, name, at)?.ok_or_else(|| {
                    if self.managed.is_some() {
                        at.error(format!("unknown asset type {name:?}"))
                    } else {
                        at.error(format!("unknown type '{name}'"))
                    }
                })?
            }
            TypeRef::List(_) | TypeRef::Map(_) if self.managed.is_none() => {
                return Err(at.error("variable collections require script assets"));
            }
            TypeRef::Array(inner, _)
            | TypeRef::Optional(inner)
            | TypeRef::List(inner)
            | TypeRef::Map(inner) => {
                let inner = self.value_ty(module, inner, at)?;
                match (source, inner) {
                    (TypeRef::Optional(_), Ty::Managed(id)) => metadata(Shape::Option(id)),
                    (TypeRef::Array(_, len), Ty::Managed(element)) => metadata(Shape::List {
                        element,
                        len: Some(usize::from(*len)),
                    }),
                    (TypeRef::List(_), Ty::Managed(element)) => {
                        metadata(Shape::List { element, len: None })
                    }
                    (TypeRef::Map(_), Ty::Managed(value)) => metadata(Shape::Map {
                        key: self.metadata_named("string"),
                        value,
                    }),
                    (TypeRef::Array(_, len), inner) => Ty::Array(Box::new(inner), *len),
                    (TypeRef::Optional(_), inner) => Ty::Option(Box::new(inner)),
                    _ => unreachable!(),
                }
            }
            TypeRef::Screen(name, request, reply) => {
                if self.named_type(module, name, at)? != Some(Ty::Scalar(screen::ASSET)) {
                    return Err(at.error("expected game::ui::Screen<Request, Reply>"));
                }
                Ty::Screen(
                    Box::new(self.value_ty(module, request, at)?),
                    Box::new(self.value_ty(module, reply, at)?),
                )
            }
            TypeRef::Task(result) => {
                if self.managed.is_some() {
                    return Err(at.error("asset transformations cannot schedule tasks"));
                }
                let result = result
                    .as_ref()
                    .map(|result| self.value_ty(module, result, at))
                    .transpose()?
                    .unwrap_or(Ty::Unit);
                Ty::Task(Box::new(result))
            }
        })
    }
    fn operand(&self, ty: &Ty) -> Operand {
        use symphonia_script::schema::Shape;
        match ty {
            Ty::Managed(id) => {
                let graph = self.metadata_graph();
                match graph.get(graph.resolve_alias(*id)).shape {
                    Shape::Integer { .. } => Operand::Integer,
                    Shape::Float(_) => Operand::Float,
                    Shape::Bool => Operand::Bool,
                    Shape::String => Operand::String,
                    _ => Operand::Other,
                }
            }
            &INT => Operand::Integer,
            &FLOAT => Operand::Float,
            &BOOL => Operand::Bool,
            Ty::Scalar(Scalar::String) => Operand::String,
            Ty::Scalar(Scalar::Ticks) => Operand::Ticks,
            _ => Operand::Other,
        }
    }

    fn field_slot(
        &self,
        record: &str,
        field: &str,
        at: &Location,
    ) -> Result<(u16, Ty), Diagnostic> {
        let mut offset = 0;
        for (name, ty) in &self.records[record] {
            if name == field {
                return Ok((offset, ty.clone()));
            }
            offset += self.width(ty, at)?;
        }
        Err(at.error(format!("unknown field '{field}'")))
    }
    fn width(&self, ty: &Ty, at: &Location) -> Result<u16, Diagnostic> {
        fn width(compiler: &Compiler, ty: &Ty, visiting: &mut BTreeSet<String>) -> Option<u16> {
            match ty {
                Ty::Unit => Some(0),
                Ty::Managed(_) => Some(1),
                Ty::Scalar(ty) => Some(ty.slots() as u16),
                Ty::Task(_) | Ty::Screen(..) => Some(1),
                Ty::Array(item, length) => width(compiler, item, visiting)?.checked_mul(*length),
                Ty::Option(item) => width(compiler, item, visiting)?.checked_add(1),
                Ty::Record(name) => {
                    if !visiting.insert(name.clone()) {
                        return None;
                    }
                    let result = compiler
                        .records
                        .get(name)?
                        .iter()
                        .try_fold(0u16, |sum, (_, ty)| {
                            sum.checked_add(width(compiler, ty, visiting)?)
                        });
                    visiting.remove(name);
                    result
                }
                Ty::Enum(name) => {
                    if !visiting.insert(name.clone()) {
                        return None;
                    }
                    let mut largest = 0;
                    for variant in compiler.enums.get(name)? {
                        let size = variant.payload.iter().try_fold(0u16, |sum, ty| {
                            sum.checked_add(width(compiler, ty, visiting)?)
                        })?;
                        largest = largest.max(size);
                    }
                    visiting.remove(name);
                    largest.checked_add(1)
                }
            }
        }
        width(self, ty, &mut BTreeSet::new())
            .ok_or_else(|| at.error("recursive or oversized value layout"))
    }
    fn layout(&self, ty: &Ty) -> ValueLayout {
        match ty {
            Ty::Unit => ValueLayout::Sequence(Vec::new()),
            Ty::Managed(id) => ValueLayout::Managed(*id),
            Ty::Scalar(ty) => ValueLayout::Scalar(*ty),
            Ty::Array(element, len) => ValueLayout::Array {
                element: Box::new(self.layout(element)),
                len: *len,
            },
            Ty::Record(name) => ValueLayout::Sequence(
                self.records[name]
                    .iter()
                    .map(|(_, ty)| self.layout(ty))
                    .collect(),
            ),
            Ty::Enum(name) => ValueLayout::Variants(
                self.enums[name]
                    .iter()
                    .map(|variant| {
                        (
                            variant.tag,
                            ValueLayout::Sequence(
                                variant.payload.iter().map(|ty| self.layout(ty)).collect(),
                            ),
                        )
                    })
                    .collect(),
            ),
            Ty::Option(element) => ValueLayout::Variants(BTreeMap::from([
                (0, ValueLayout::Sequence(Vec::new())),
                (1, self.layout(element)),
            ])),
            Ty::Screen(..) => ValueLayout::Scalar(screen::ASSET),
            Ty::Task(_) => unreachable!("task handles cannot cross function parameters"),
        }
    }
    fn contains_text(&self, ty: &Ty) -> bool {
        match ty {
            Ty::Scalar(stdlib::TEXT) => true,
            Ty::Record(name) => self.records[name]
                .iter()
                .any(|(_, ty)| self.contains_text(ty)),
            Ty::Enum(name) => self.enums[name]
                .iter()
                .any(|variant| variant.payload.iter().any(|ty| self.contains_text(ty))),
            Ty::Array(_, 0) => false,
            Ty::Array(ty, _) | Ty::Option(ty) => self.contains_text(ty),
            _ => false,
        }
    }
    fn declarations(
        &mut self,
        root: &str,
    ) -> Result<BTreeMap<String, Function<'source>>, Diagnostic> {
        let mut signatures = BTreeMap::new();
        let modules = self.modules;
        for (module, ast) in modules {
            let mut names = BTreeSet::new();
            for (name, _, at) in ast.declarations() {
                if !names.insert(name)
                    || self
                        .native_types
                        .contains_key(format!("{module}::{name}").as_str())
                {
                    return Err(at.error(format!("duplicate declaration '{name}'")));
                }
            }
            let mut aliases = BTreeSet::new();
            for (import, at) in &ast.imports {
                let alias = import.rsplit("::").next().unwrap();
                if names.contains(alias) || !aliases.insert(alias) {
                    return Err(at.error(format!("duplicate imported name '{alias}'")));
                }
                if modules.contains_key(import) {
                    continue;
                }
                let public = import.rsplit_once("::").and_then(|(parent, name)| {
                    modules
                        .get(parent)?
                        .declarations()
                        .find_map(|(candidate, public, _)| (candidate == name).then_some(public))
                });
                match public {
                    Some(false) => return Err(at.error(format!("import '{import}' is private"))),
                    Some(true) => (),
                    None if self.metadata_external(import)
                        || native_import(&self.natives, &self.native_types, import) =>
                    {
                        if self.managed.is_some() {
                            self.qualified_type(module, import, at)?;
                        }
                    }
                    None => return Err(at.error(format!("import '{import}' was not found"))),
                }
            }
            for record in &ast.records {
                let mut fields = Vec::new();
                for (name, ty) in &record.fields {
                    if fields.iter().any(|(field, _)| field == name) {
                        return Err(record.at.error(format!("duplicate field '{name}'")));
                    }
                    fields.push((name.clone(), self.value_ty(module, ty, &record.at)?));
                }
                self.define_record(format!("{module}::{}", record.name), fields);
            }
            for enumeration in &ast.enums {
                let variants: BTreeSet<_> = enumeration
                    .variants
                    .iter()
                    .map(|(name, _, _)| name)
                    .collect();
                if variants.len() != enumeration.variants.len() || variants.is_empty() {
                    return Err(enumeration
                        .at
                        .error("enum variants must be unique and nonempty"));
                }
                let mut variants = Vec::new();
                let mut tags = BTreeSet::new();
                let mut next = Some(0i32);
                for (name, parameters, explicit) in &enumeration.variants {
                    let tag = if let Some(literal) = explicit {
                        let (ty, value) = number_value(literal, &enumeration.at)?;
                        self.same(&INT, &ty, &enumeration.at)?;
                        value
                    } else {
                        next.ok_or_else(|| enumeration.at.error("enum discriminant overflows i32"))?
                    };
                    if !tags.insert(tag) {
                        return Err(enumeration.at.error("duplicate enum discriminant"));
                    }
                    next = tag.checked_add(1);
                    let payload = parameters
                        .iter()
                        .map(|ty| self.value_ty(module, ty, &enumeration.at))
                        .collect::<Result<_, Diagnostic>>()?;
                    variants.push(Variant {
                        name: name.clone(),
                        tag,
                        payload,
                    });
                }
                self.define_enum(format!("{module}::{}", enumeration.name), variants);
            }
        }
        for (module, ast) in modules {
            for message in &ast.messages {
                if message.parameters.len() > MAX_MESSAGE_ARGUMENTS {
                    return Err(message.at.error(format!(
                        "message accepts at most {MAX_MESSAGE_ARGUMENTS} arguments"
                    )));
                }
                let mut names = BTreeSet::new();
                let mut parameters = Vec::new();
                let mut types = Vec::new();
                for (name, reference) in &message.parameters {
                    if !names.insert(name) {
                        return Err(message
                            .at
                            .error(format!("duplicate message parameter '{name}'")));
                    }
                    let ty = self.ty(module, reference, &message.at)?;
                    let Ty::Scalar(scalar @ (Scalar::I32 | Scalar::TextReference { .. })) = ty
                    else {
                        return Err(message
                            .at
                            .error("message substitutions require i32 or a typed text reference"));
                    };
                    parameters.push(MessageParameter {
                        name: name.clone(),
                        ty: scalar,
                    });
                    types.push(Ty::Scalar(scalar));
                }
                let parts = message_parts(&message.text, &parameters, &message.at)?;
                let index = self.texts.len() as u32;
                self.texts.push(message.text.clone());
                self.templates
                    .insert(index, MessageTemplate { parameters, parts });
                self.messages.insert(
                    format!("{module}::{}", message.name),
                    Message {
                        index,
                        parameters: types,
                        public: message.public,
                    },
                );
            }
            let records = ast.records.iter().map(|r| (&r.name, &r.at, r.fields.len()));
            let enums = ast.enums.iter().map(|e| {
                let payload = e
                    .variants
                    .iter()
                    .map(|(_, fields, _)| fields.len())
                    .max()
                    .unwrap_or(0);
                (&e.name, &e.at, 1 + payload)
            });
            for (name, at, slots) in records.chain(enums) {
                let (ty, _) = &self.source_types[&format!("{module}::{name}")];
                if matches!(ty, Ty::Managed(_)) {
                    u16::try_from(slots)
                        .map_err(|_| at.error("recursive or oversized value layout"))?;
                } else {
                    self.width(ty, at)?;
                }
            }
        }
        let mut order: Vec<_> = modules.iter().collect();
        order.sort_by_key(|(name, _)| (*name != root, *name));
        for (module, ast) in order {
            for function in &ast.functions {
                if self.managed.is_some() && function.task {
                    return Err(function.at.error("asset transformations are synchronous"));
                }
                let index = u16::try_from(signatures.len())
                    .map_err(|_| function.at.error("too many functions"))?;
                let parameters = function
                    .parameters
                    .iter()
                    .map(|(_, ty)| self.value_ty(module, ty, &function.at))
                    .collect::<Result<_, Diagnostic>>()?;
                let result = function
                    .result
                    .as_ref()
                    .map(|ty| self.value_ty(module, ty, &function.at))
                    .transpose()?
                    .unwrap_or(Ty::Unit);
                signatures.insert(
                    format!("{module}::{}", function.name),
                    Function {
                        module,
                        ast: function,
                        parameters,
                        result,
                        index,
                    },
                );
            }
        }
        for (module, ast) in modules {
            for binding in &ast.bindings {
                if self.managed.is_some() {
                    if binding.kind != BindingKind::Constant {
                        return Err(binding
                            .value
                            .at
                            .error("asset transformations admit pure constants only"));
                    }
                    continue;
                }
                if let BindingKind::State(scope) = binding.kind {
                    self.declare_state(module, binding, scope)?;
                } else {
                    self.constant(&format!("{module}::{}", binding.name), &binding.value.at)?;
                }
            }
        }
        Ok(signatures)
    }
    fn text(&mut self, value: &str) -> i32 {
        if let Some(index) = self.texts.iter().enumerate().position(|(index, text)| {
            text == value && !self.templates.contains_key(&(index as u32))
        }) {
            return index as i32;
        }
        let index = self.texts.len();
        self.texts.push(value.into());
        index as i32
    }
    fn string(&mut self, value: &str) -> i32 {
        if let Some(index) = self.strings.iter().position(|text| text == value) {
            index as i32
        } else {
            let index = self.strings.len();
            self.strings.push(value.into());
            index as i32
        }
    }
    fn binding(&self, qualified: &str) -> Option<(&'source str, &'source syntax::Binding)> {
        let (owner, short) = qualified.rsplit_once("::")?;
        let (module, ast) = self.modules.get_key_value(owner)?;
        let binding = ast.bindings.iter().find(|binding| binding.name == short)?;
        Some((module, binding))
    }
    fn constant(&mut self, name: &str, at: &Location) -> Result<Constant, Diagnostic> {
        if let Some(value) = self.constants.get(name) {
            return Ok(value.clone());
        }
        if !self.resolving_constants.insert(name.into()) {
            return Err(at.error(format!("constant cycle through '{name}'")));
        }
        let (module, binding) = self.binding(name).unwrap();
        let declared = binding
            .ty
            .as_ref()
            .map(|ty| self.ty(module, ty, at))
            .transpose()?;
        let value = if binding.kind == BindingKind::Asset {
            let (kind, interface) = match &declared {
                Some(Ty::Scalar(Scalar::Asset(kind))) => (*kind, None),
                Some(Ty::Screen(request, reply)) => (
                    screen::KIND,
                    Some(self.screen_interface(request, reply, at)?),
                ),
                _ => return Err(at.error("asset declaration needs a native asset type")),
            };
            let E::Text(path) = &binding.value.kind else {
                return Err(at.error("asset declaration needs a literal logical resource path"));
            };
            if path.is_empty()
                || path.starts_with('/')
                || path.split('/').any(|part| part == ".." || part.is_empty())
            {
                return Err(at.error("asset path must be a nonempty logical resource path"));
            }
            let index = if let Some(asset) = self
                .assets
                .iter()
                .find(|asset| asset.kind == kind && asset.path == *path)
            {
                if self.screen_assets.get(&asset.index) != interface.as_ref() {
                    return Err(at.error(format!("conflicting screen interfaces for '{path}'")));
                }
                asset.index
            } else {
                let index = self.assets.len() as u32;
                self.assets.push(AssetReference {
                    index,
                    kind: kind.into(),
                    path: path.clone(),
                });
                if let Some(interface) = interface {
                    self.screen_assets.insert(index, interface);
                }
                index
            };
            Constant {
                ty: declared.unwrap(),
                words: vec![ConstantWord::Asset(index)],
            }
        } else {
            self.constant_expr(module, &binding.value, declared.as_ref())?
        };
        self.resolving_constants.remove(name);
        self.constants.insert(name.into(), value.clone());
        Ok(value)
    }
    fn constant_expr(
        &mut self,
        module: &str,
        expr: &Expr,
        expected: Option<&Ty>,
    ) -> Result<Constant, Diagnostic> {
        let (ty, words) = match &expr.kind {
            E::Number(number) => {
                let (ty, value) = number_value(number, &expr.at)?;
                (ty, vec![ConstantWord::Bits(value)])
            }
            E::Bool(value) => (BOOL, vec![ConstantWord::Bits(i32::from(*value))]),
            E::Text(value) if expected == Some(&Ty::Scalar(Scalar::Message)) => {
                let mut words = vec![ConstantWord::Bits(0); Scalar::Message.slots()];
                words[0] = ConstantWord::Bits(self.text(value));
                (Ty::Scalar(Scalar::Message), words)
            }
            E::Text(value) => (
                Ty::Scalar(Scalar::String),
                vec![ConstantWord::Bits(self.string(value))],
            ),
            E::Name(name) => {
                let value = self.named_constant(module, name, None, &expr.at)?;
                (value.ty, value.words)
            }
            E::Call(name, args) => {
                let value = self.named_constant(module, name, Some(args), &expr.at)?;
                (value.ty, value.words)
            }
            E::Record(name, fields) => {
                let ty = self.ty(module, &TypeRef::Named(name.clone()), &expr.at)?;
                let Ty::Record(record) = &ty else {
                    return Err(expr.at.error("record literal requires a record type"));
                };
                let declared = self.records[record].clone();
                if fields.len() != declared.len() {
                    return Err(expr
                        .at
                        .error("record literal must provide every field exactly once"));
                }
                let mut words = Vec::new();
                for (field, ty) in declared {
                    let (_, value) = fields
                        .iter()
                        .find(|(name, _)| *name == field)
                        .ok_or_else(|| expr.at.error(format!("missing field '{field}'")))?;
                    words.extend(self.constant_expr(module, value, Some(&ty))?.words);
                }
                (ty, words)
            }
            E::Unary(op, value) if op == "-" => {
                if let E::Number(number) = &value.kind {
                    let (ty, value) = number_value(&format!("-{number}"), &expr.at)?;
                    (ty, vec![ConstantWord::Bits(value)])
                } else {
                    return Err(expr
                        .at
                        .error("constant negation requires a numeric literal"));
                }
            }
            E::Array(items) => {
                let hint = match expected {
                    Some(Ty::Array(item, _)) => Some(item.as_ref()),
                    _ => None,
                };
                let mut ty = hint.cloned();
                let mut words = Vec::new();
                for item in items {
                    let value = self.constant_expr(module, item, ty.as_ref())?;
                    ty.get_or_insert(value.ty);
                    words.extend(value.words);
                }
                (
                    Ty::Array(
                        Box::new(ty.ok_or_else(|| {
                            expr.at.error("empty array requires an explicit type")
                        })?),
                        array_length(items.len(), &expr.at)?,
                    ),
                    words,
                )
            }
            _ => {
                return Err(expr.at.error(
                    "constant requires a literal, record, enum variant, array or another constant",
                ));
            }
        };
        if let Some(expected) = expected {
            self.same(expected, &ty, &expr.at)?;
        }
        Ok(Constant { ty, words })
    }
    fn state(&self, module: &str, name: &str, at: &Location) -> Result<Option<Local>, Diagnostic> {
        for qualified in self.candidates(module, name) {
            if let Some(state) = self.states.get(&qualified) {
                let (_, binding) = self.binding(&qualified).unwrap();
                self.visible(module, &qualified, binding.public, at)?;
                if self.painter && state.scope == Some(StateScope::Persistent) {
                    return Err(at.error("painters cannot read persistent script state"));
                }
                return Ok(Some(state.clone()));
            }
        }
        Ok(None)
    }
    fn named_constant(
        &mut self,
        module: &str,
        name: &str,
        args: Option<&[Expr]>,
        at: &Location,
    ) -> Result<Constant, Diagnostic> {
        for qualified in self.candidates(module, name) {
            if let Some((owner, short)) = qualified.rsplit_once("::") {
                if args.is_none()
                    && let Some((_, binding)) = self.binding(&qualified)
                {
                    self.visible(module, &qualified, binding.public, at)?;
                    if matches!(binding.kind, BindingKind::State(_)) {
                        return Err(at.error("state is not a compile-time constant"));
                    }
                    return self.constant(&qualified, at);
                }
                if let Some(variants) = self.enums.get(owner)
                    && let Some(variant) = variants.iter().find(|variant| variant.name == short)
                {
                    let args = args.unwrap_or_default();
                    if args.len() != variant.payload.len() {
                        return Err(at.error("enum variant has the wrong number of arguments"));
                    }
                    let ty = self.ty(module, &TypeRef::Named(owner.into()), at)?;
                    let mut words = vec![ConstantWord::Bits(variant.tag)];
                    for (arg, param) in args.iter().zip(variant.payload.clone()) {
                        words.extend(self.constant_expr(module, arg, Some(&param))?.words);
                    }
                    words.resize(self.width(&ty, at)? as usize, ConstantWord::Bits(0));
                    return Ok(Constant { ty, words });
                }
            }
        }
        if args.is_some() {
            return Err(at.error("only enum constructors may be called in constants"));
        }
        Err(at.error(format!("unknown value '{name}'")))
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
    Managed {
        base: u16,
        item: symphonia_script::schema::TypeId,
    },
    Range,
    Array {
        base: u16,
        length: u16,
        item: Ty,
    },
    Host {
        handle: u16,
        item: Scalar,
        get: u16,
    },
}
struct Body<'a, 'source> {
    compiler: &'a mut Compiler<'source>,
    function: &'a Function<'source>,
    signatures: &'a BTreeMap<String, Function<'source>>,
    scopes: Vec<Scope<'source>>,
    next_local: u16,
    loops: Vec<Loop>,
    in_cleanup: bool,
    source_module: &'source str,
}
impl<'source> Body<'_, 'source> {
    fn emit(&mut self, op: Op, at: &Location) -> usize {
        let index = self.compiler.code.len();
        self.compiler.code.push(op);
        self.compiler.locations.insert(
            index as u32,
            authored::SourceLocation {
                file: at.file.clone(),
                line: at.line,
                column: at.column,
            },
        );
        index
    }
    fn patch(&mut self, instruction: usize, target: u32) {
        self.compiler.code[instruction] = match self.compiler.code[instruction] {
            Op::Jump(_) => Op::Jump(target),
            Op::BranchFalseStack(_) => Op::BranchFalseStack(target),
            _ => unreachable!(),
        };
    }
    fn pc(&self) -> u32 {
        self.compiler.code.len() as u32
    }
    fn reserve(&mut self, ty: &Ty, at: &Location) -> Result<u16, Diagnostic> {
        let base = self.next_local;
        self.next_local = base
            .checked_add(self.compiler.width(ty, at)?)
            .ok_or_else(|| at.error("too many local slots"))?;
        Ok(base)
    }
    fn local(
        &mut self,
        name: &str,
        ty: Ty,
        mutable: bool,
        at: &Location,
    ) -> Result<Local, Diagnostic> {
        if self.scopes.last().unwrap().locals.contains_key(name) {
            return Err(at.error(format!("duplicate local '{name}'")));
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
    fn store(&mut self, base: u16, ty: &Ty, at: &Location) -> Result<(), Diagnostic> {
        for offset in (0..self.compiler.width(ty, at)?).rev() {
            self.emit(Op::StoreLocal(base + offset), at);
        }
        Ok(())
    }
    fn load(&mut self, base: u16, ty: &Ty, at: &Location) -> Result<(), Diagnostic> {
        for offset in 0..self.compiler.width(ty, at)? {
            self.emit(Op::LoadLocal(base + offset), at);
        }
        Ok(())
    }
    fn block(&mut self, statements: &'source [Statement]) -> Result<(), Diagnostic> {
        self.scopes.push(Scope::default());
        for statement in statements {
            self.statement(statement)?;
        }
        self.unwind(self.scopes.len() - 1)?;
        self.scopes.pop();
        Ok(())
    }
    fn unwind(&mut self, first: usize) -> Result<(), Diagnostic> {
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
    fn assign_slot(
        &mut self,
        ty: &Ty,
        operator: &str,
        value: &Expr,
        load: Op,
        store: Op,
        at: &Location,
    ) -> Result<(), Diagnostic> {
        if operator != "=" {
            self.emit(load, at);
        }
        self.assignment_value(ty, operator, value, at)?;
        self.emit(store, at);
        Ok(())
    }

    fn assignment_value(
        &mut self,
        ty: &Ty,
        operator: &str,
        value: &Expr,
        at: &Location,
    ) -> Result<(), Diagnostic> {
        self.expr(value, Some(ty))?;
        if operator != "=" {
            self.binary(operator.strip_suffix('=').unwrap(), ty, at)?;
        }
        Ok(())
    }
    fn statement(&mut self, statement: &'source Statement) -> Result<(), Diagnostic> {
        let at = &statement.at;
        match &statement.kind {
            S::Block(body) => self.block(body)?,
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
                    return Err(at.error("cannot bind a function with no result"));
                }
                let local = self.local(name, ty, *mutable, at)?;
                self.store(local.base, &local.ty, at)?;
            }
            S::Assign(target, op, value) => {
                if self.compiler.managed.is_some() {
                    return self.metadata_assign(target, op, value, at);
                }
                let local = self.place(target)?;
                match local.scope {
                    None if !local.mutable => {
                        return Err(at.error("assignment requires a mutable local"));
                    }
                    Some(StateScope::Persistent) if self.compiler.kind == ScriptKind::Menu => {
                        return Err(at.error("menus can only read persistent state"));
                    }
                    Some(_) if self.compiler.painter => {
                        return Err(at.error("menu state is read-only in a painter"));
                    }
                    _ => {}
                }
                if op != "=" {
                    if self.compiler.width(&local.ty, at)? != 1 {
                        return Err(at.error("compound assignment requires a scalar"));
                    }
                    self.read_place(&local, at)?;
                }
                let ty = local.ty;
                self.assignment_value(&ty, op, value, at)?;
                if let Some((index_slot, len)) = local.index {
                    let temp = self.reserve(&ty, at)?;
                    self.store(temp, &ty, at)?;
                    for offset in 0..self.compiler.width(&ty, at)? {
                        self.emit(Op::LoadLocal(index_slot), at);
                        self.emit(Op::LoadLocal(temp + offset), at);
                        let base = local.base + offset;
                        let op = if local.scope.is_some() {
                            Op::StoreStateIndexed { base, len }
                        } else {
                            Op::StoreLocalIndexed { base, len }
                        };
                        self.emit(op, at);
                    }
                } else if local.scope.is_some() {
                    for offset in (0..self.compiler.width(&ty, at)?).rev() {
                        self.emit(Op::StoreState(local.base + offset), at);
                    }
                } else {
                    self.store(local.base, &ty, at)?;
                }
            }
            S::Expression(expr) => {
                let ty = self.expr(expr, None)?;
                for _ in 0..self.compiler.width(&ty, at)? {
                    self.emit(Op::Pop, at);
                }
            }
            S::Return(value) => {
                if self.in_cleanup {
                    return Err(at.error("cleanup cannot return from its enclosing function"));
                }
                let expected = self.function.result.clone();
                let ty = if let Some(value) = value {
                    self.expr(value, Some(&expected))?
                } else {
                    Ty::Unit
                };
                self.compiler.same(&expected, &ty, at)?;
                self.unwind(0)?;
                self.emit(Op::ReturnValues(self.compiler.width(&ty, at)?), at);
            }
            S::If(test, yes, no) => {
                self.expr(test, Some(&self.compiler.boolean()))?;
                let branch = self.emit(Op::BranchFalseStack(0), at);
                self.block(yes)?;
                let jump = self.emit(Op::Jump(0), at);
                self.patch(branch, self.pc());
                self.block(no)?;
                self.patch(jump, self.pc());
            }
            S::While(test, body) => {
                let start = self.pc();
                self.expr(test, Some(&self.compiler.boolean()))?;
                let exit = self.emit(Op::BranchFalseStack(0), at);
                self.loops.push(Loop {
                    continues: Vec::new(),
                    breaks: vec![exit],
                    scope_depth: self.scopes.len(),
                });
                self.block(body)?;
                self.emit(Op::Jump(start), at);
                self.finish_loop(start);
            }
            S::For {
                name,
                start,
                end,
                body,
            } => self.for_loop(name, start, end.as_ref(), body, at)?,
            S::Match(value, arms) => self.match_value(value, arms, at)?,
            S::Break | S::Continue => {
                if self.loops.is_empty() {
                    return Err(at.error(if self.in_cleanup {
                        "cleanup cannot exit an outer loop"
                    } else {
                        "loop control used outside a loop"
                    }));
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
        Ok(())
    }
    fn finish_loop(&mut self, continue_pc: u32) {
        let cycle = self.loops.pop().unwrap();
        for jump in cycle.continues {
            self.patch(jump, continue_pc);
        }
        for jump in cycle.breaks {
            self.patch(jump, self.pc());
        }
    }
    fn for_loop(
        &mut self,
        name: &str,
        start: &Expr,
        end: Option<&Expr>,
        body: &'source [Statement],
        at: &Location,
    ) -> Result<(), Diagnostic> {
        self.scopes.push(Scope::default());
        let integer = self.compiler.integer();
        let index = self.reserve(&integer, at)?;
        let iteration =
            if let Some(end) = end {
                self.expr(start, Some(&integer))?;
                self.emit(Op::StoreLocal(index), at);
                self.expr(end, Some(&integer))?;
                Iteration::Range
            } else {
                let ty = self.expr(start, None)?;
                let base = self.reserve(&ty, at)?;
                self.store(base, &ty, at)?;
                self.integer_literal(0, at)?;
                self.emit(Op::StoreLocal(index), at);
                match ty {
                    Ty::Managed(id) => {
                        let element = match self.compiler.metadata_get(id) {
                            symphonia_script::schema::Shape::List { element, .. } => element,
                            symphonia_script::schema::Shape::Map { value, .. } => {
                                self.emit(Op::LoadLocal(base), at);
                                self.metadata_emit(
                                    symphonia_script::managed::Instruction::Builtin(
                                        symphonia_script::managed::Builtin::Values,
                                    ),
                                    at,
                                );
                                self.emit(Op::StoreLocal(base), at);
                                value
                            }
                            _ => return Err(at.error("for requires a list, map or integer range")),
                        };
                        self.emit(Op::LoadLocal(base), at);
                        self.metadata_emit(
                            symphonia_script::managed::Instruction::Builtin(
                                symphonia_script::managed::Builtin::Len,
                            ),
                            at,
                        );
                        Iteration::Managed {
                            base,
                            item: element,
                        }
                    }
                    Ty::Array(item, length) => {
                        self.emit(Op::Push(i32::from(length)), at);
                        Iteration::Array {
                            base,
                            length,
                            item: *item,
                        }
                    }
                    Ty::Scalar(Scalar::Collection {
                        element,
                        count,
                        get,
                        ..
                    }) => {
                        self.emit(Op::LoadLocal(base), at);
                        self.emit(Op::ArgumentValues(1), at);
                        self.emit(Op::AuthoredNative(self.compiler.natives[count].opcode), at);
                        Iteration::Host {
                            handle: base,
                            item: *element,
                            get: self.compiler.natives[get].opcode,
                        }
                    }
                    _ => return Err(at.error(
                        "for expects an integer range, fixed array or read-only host collection",
                    )),
                }
            };
        let limit = self.reserve(&integer, at)?;
        self.emit(Op::StoreLocal(limit), at);
        let item_ty = match &iteration {
            Iteration::Range => integer.clone(),
            Iteration::Managed { item, .. } => Ty::Managed(*item),
            Iteration::Array { item, .. } => item.clone(),
            Iteration::Host { item, .. } => Ty::Scalar(*item),
        };
        let item = self.local(name, item_ty, false, at)?;
        let begin = self.pc();
        self.emit(Op::LoadLocal(index), at);
        self.emit(Op::LoadLocal(limit), at);
        self.binary("<", &integer, at)?;
        let exit = self.emit(Op::BranchFalseStack(0), at);
        match iteration {
            Iteration::Managed { base, .. } => {
                self.emit(Op::LoadLocal(base), at);
                self.emit(Op::LoadLocal(index), at);
                self.metadata_emit(symphonia_script::managed::Instruction::Index, at);
            }
            Iteration::Array { base, length, item } => {
                let stride = self.compiler.width(&item, at)?;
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
            Iteration::Host { handle, get, .. } => {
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
        self.loops.push(Loop {
            continues: Vec::new(),
            breaks: vec![exit],
            scope_depth: self.scopes.len(),
        });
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
    /// Keep a dynamic index in one local so compound assignments evaluate it once.
    fn place(&mut self, expr: &Expr) -> Result<Local, Diagnostic> {
        match &expr.kind {
            E::Name(name) if let Some(local) = self.find_local(name) => Ok(local),
            E::Name(name)
                if let Some(state) = self.compiler.state(self.source_module, name, &expr.at)? =>
            {
                Ok(state)
            }
            E::Field(value, field) => {
                let mut local = self.place(value)?;
                let Ty::Record(name) = &local.ty else {
                    return Err(expr.at.error("field access requires a record"));
                };
                let (offset, ty) = self.compiler.field_slot(name, field, &expr.at)?;
                local.base += offset;
                local.ty = ty;
                Ok(local)
            }
            E::Index(value, index) => {
                let mut local = self.place(value)?;
                if local.index.is_some() {
                    return Err(expr
                        .at
                        .error("nested dynamic indexing requires an intermediate local"));
                }
                let Ty::Array(item, length) = &local.ty else {
                    return Err(expr.at.error("indexing requires a fixed array"));
                };
                let item = item.as_ref().clone();
                let length = *length;
                self.expr(index, Some(&INT))?;
                let stride = self.compiler.width(&item, &expr.at)?;
                self.emit(Op::Push(i32::from(stride)), &expr.at);
                self.emit(Op::Binary(B::MulI32), &expr.at);
                let slot = self.reserve(&INT, &expr.at)?;
                self.emit(Op::StoreLocal(slot), &expr.at);
                local.ty = item;
                // The base already includes the field's offset within its element.
                let len = if stride == 0 || length == 0 {
                    0
                } else {
                    (length - 1) * stride + 1
                };
                local.index = Some((slot, len));
                Ok(local)
            }
            _ => {
                let ty = self.expr(expr, None)?;
                let base = self.reserve(&ty, &expr.at)?;
                self.store(base, &ty, &expr.at)?;
                Ok(Local {
                    base,
                    ty,
                    mutable: false,
                    scope: None,
                    index: None,
                })
            }
        }
    }
    fn read_place(&mut self, local: &Local, at: &Location) -> Result<(), Diagnostic> {
        for offset in 0..self.compiler.width(&local.ty, at)? {
            let base = local.base + offset;
            if let Some((slot, _)) = local.index {
                self.emit(Op::LoadLocal(slot), at);
            }
            let op = match (local.scope, local.index) {
                (Some(_), Some((_, len))) => Op::LoadStateIndexed { base, len },
                (None, Some((_, len))) => Op::LoadLocalIndexed { base, len },
                (Some(_), None) => Op::LoadState(base),
                (None, None) => Op::LoadLocal(base),
            };
            self.emit(op, at);
        }
        Ok(())
    }
    fn expr(&mut self, expr: &Expr, expected: Option<&Ty>) -> Result<Ty, Diagnostic> {
        let at = &expr.at;
        let ty = match &expr.kind {
            E::Number(number) => self.number_literal(number, expected, at)?,
            E::Bool(value) => self.boolean_literal(*value, at)?,
            E::Text(value) if self.compiler.managed.is_some() => {
                let ty = match expected {
                    Some(Ty::Managed(id)) => *id,
                    _ => self.compiler.metadata_named("string"),
                };
                self.metadata_literal(value.clone().into(), ty, at)?
            }
            E::Name(name)
                if self.compiler.managed.is_some()
                    && (name == "None" || name == "Option::None") =>
            {
                let Some(Ty::Managed(ty)) = expected else {
                    return Err(at.error("None requires an Option context"));
                };
                self.metadata_literal(serde_json::Value::Null, *ty, at)?
            }
            E::Field(_, _) | E::Index(_, _) if self.compiler.managed.is_some() => {
                self.metadata_read(expr)?
            }
            E::Record(name, fields) if self.compiler.managed.is_some() => {
                self.metadata_record_literal(name, fields, at)?
            }
            E::Text(value) if expected == Some(&Ty::Scalar(Scalar::Message)) => {
                let index = self.compiler.text(value);
                self.emit(Op::Push(index), at);
                for _ in 0..MAX_MESSAGE_ARGUMENTS {
                    self.emit(Op::Push(0), at);
                }
                Ty::Scalar(Scalar::Message)
            }
            E::Text(value) => {
                let index = self.compiler.string(value);
                self.emit(Op::Push(index), at);
                Ty::Scalar(Scalar::String)
            }
            E::Name(name) if name == "None" => {
                let Some(Ty::Option(inner)) = expected else {
                    return Err(at.error("None requires an Option type"));
                };
                for _ in 0..=self.compiler.width(inner, at)? {
                    self.emit(Op::Push(0), at);
                }
                expected.unwrap().clone()
            }
            E::Name(name) => {
                if let Some(local) = self.find_local(name) {
                    self.load(local.base, &local.ty, at)?;
                    local.ty
                } else if self.compiler.managed.is_some() {
                    self.metadata_constant(name, expected, at)?
                } else if let Some(state) = self.compiler.state(self.source_module, name, at)? {
                    self.read_place(&state, at)?;
                    state.ty
                } else {
                    let value = self
                        .compiler
                        .named_constant(self.source_module, name, None, at)?;
                    for word in value.words {
                        let op = match word {
                            ConstantWord::Bits(word) => Op::Push(word),
                            ConstantWord::Asset(index) => Op::Asset(index),
                        };
                        self.emit(op, at);
                    }
                    value.ty
                }
            }
            E::Field(_, _) | E::Index(_, _) => {
                let local = self.place(expr)?;
                self.read_place(&local, at)?;
                local.ty
            }
            E::Unary(op, value)
                if op == "-"
                    && let E::Number(number) = &value.kind =>
            {
                self.number_literal(&format!("-{number}"), expected, at)?
            }
            E::Unary(op, value) => {
                let ty = self.expr(value, None)?;
                self.unary(op, &ty, at)?;
                ty
            }
            E::Binary(op, left, right) if op == "&&" || op == "||" => {
                let boolean = self.compiler.boolean();
                self.expr(left, Some(&boolean))?;
                if op == "||" {
                    self.unary("!", &boolean, at)?;
                }
                let branch = self.emit(Op::BranchFalseStack(0), at);
                self.expr(right, Some(&boolean))?;
                let done = self.emit(Op::Jump(0), at);
                self.patch(branch, self.pc());
                self.boolean_literal(op == "||", at)?;
                self.patch(done, self.pc());
                boolean
            }
            E::Binary(op, left, right) => {
                let ty = self.expr(left, None)?;
                // A dynamic link identifies the same asset as a typed screen.
                // Comparing keys never grants the link a call signature.
                if (op == "==" || op == "!=")
                    && matches!(ty, Ty::Screen(..) | Ty::Scalar(screen::ASSET))
                {
                    match (&ty, self.expr(right, None)?) {
                        (Ty::Screen(..), Ty::Scalar(screen::ASSET))
                        | (Ty::Scalar(screen::ASSET), Ty::Screen(..)) => {}
                        (_, other) => same(&ty, &other, at)?,
                    }
                } else {
                    self.expr(right, Some(&ty))?;
                }
                self.binary(op, &ty, at)?
            }
            E::Call(name, arguments) => self.call(name, arguments, false, expected, at)?,
            E::Await(value) => {
                if let E::Call(name, arguments) = &value.kind {
                    self.call(name, arguments, true, expected, at)?
                } else {
                    self.check_await(true, true, at)?;
                    let Ty::Task(result) = self.expr(value, None)? else {
                        return Err(at.error("await expects a task handle or suspendable call"));
                    };
                    self.emit(
                        Op::JoinTask {
                            results: self.compiler.width(&result, at)?,
                        },
                        at,
                    );
                    *result
                }
            }
            E::Spawn(name, arguments) => self.spawn(name, arguments, at)?,
            E::Array(items) => self.array_literal(items, expected, at)?,
            E::Record(name, fields) => {
                let ty = self
                    .compiler
                    .ty(self.source_module, &TypeRef::Named(name.clone()), at)?;
                let Ty::Record(record_name) = &ty else {
                    return Err(at.error("record literal requires a record type"));
                };
                if fields.len() != self.compiler.records[record_name].len() {
                    return Err(at.error("record literal must provide every field exactly once"));
                }
                let mut seen = BTreeSet::new();
                let temporary = self.reserve(&ty, at)?;
                // Preserve authored evaluation order while laying out declaration order.
                for (name, value) in fields {
                    if !seen.insert(name) {
                        return Err(at.error(format!("duplicate field '{name}'")));
                    }
                    let (offset, field_ty) = self.compiler.field_slot(record_name, name, at)?;
                    self.expr(value, Some(&field_ty))?;
                    self.store(temporary + offset, &field_ty, at)?;
                }
                self.load(temporary, &ty, at)?;
                ty
            }
        };
        if let Some(expected) = expected {
            self.compiler.same(expected, &ty, at)?;
            if let (Ty::Managed(target), Ty::Managed(source)) = (expected, &ty)
                && target != source
            {
                self.metadata_emit(ManagedOp::Check(*target), at);
                return Ok(expected.clone());
            }
        }
        Ok(ty)
    }

    fn array_literal(
        &mut self,
        values: &[Expr],
        expected: Option<&Ty>,
        at: &Location,
    ) -> Result<Ty, Diagnostic> {
        use symphonia_script::schema::Shape;
        let managed = self.compiler.managed.is_some();
        let hint = match expected {
            Some(ty) if managed => self
                .compiler
                .metadata_graph()
                .array_hint(Self::metadata_id(ty, at)?, values.len()),
            _ => None,
        };
        let shape = hint.map(|id| self.compiler.metadata_get(id));
        let mut element = match (expected, &shape) {
            (Some(Ty::Array(item, _)), _) => Some((**item).clone()),
            (_, Some(Shape::List { element, .. })) => Some(Ty::Managed(*element)),
            _ => None,
        };
        for (index, value) in values.iter().enumerate() {
            let tuple_item = match &shape {
                Some(Shape::Tuple(types)) => Some(Ty::Managed(types[index])),
                _ => None,
            };
            let ty = self.expr(value, tuple_item.as_ref().or(element.as_ref()))?;
            if !managed {
                if ty == Ty::Unit {
                    return Err(value.at.error("array element cannot be unit"));
                }
                value_type(&ty, &value.at)?;
            }
            element.get_or_insert(ty);
        }
        if !managed {
            let element = element.ok_or_else(|| at.error("empty array needs an explicit type"))?;
            return Ok(Ty::Array(
                Box::new(element),
                array_length(values.len(), at)?,
            ));
        }
        let id = match hint {
            Some(id) => id,
            None => {
                let element =
                    element.ok_or_else(|| at.error("empty list requires a type context"))?;
                self.compiler
                    .metadata_list(Self::metadata_id(&element, at)?)
            }
        };
        self.metadata_emit(ManagedOp::List(array_length(values.len(), at)?), at);
        Ok(Ty::Managed(id))
    }

    fn number_literal(
        &mut self,
        text: &str,
        expected: Option<&Ty>,
        at: &Location,
    ) -> Result<Ty, Diagnostic> {
        if self.compiler.managed.is_some() {
            return self.metadata_number(text, expected, at);
        }
        let (ty, word) = number_value(text, at)?;
        self.emit(Op::Push(word), at);
        Ok(ty)
    }

    fn boolean_literal(&mut self, value: bool, at: &Location) -> Result<Ty, Diagnostic> {
        let ty = self.compiler.boolean();
        match ty {
            Ty::Managed(id) => self.metadata_literal(value.into(), id, at),
            _ => {
                self.emit(Op::Push(i32::from(value)), at);
                Ok(ty)
            }
        }
    }

    fn unary(&mut self, operator: &str, ty: &Ty, at: &Location) -> Result<(), Diagnostic> {
        let op = match (operator, self.compiler.operand(ty)) {
            ("-", Operand::Float) => U::NegF32,
            ("-", Operand::Integer) => U::NegI32,
            ("!", Operand::Bool) => U::Not,
            ("!" | "~", Operand::Integer) => U::BitNot,
            _ if matches!(ty, Ty::Managed(_)) => return Err(at.error("invalid unary operand")),
            _ => return Err(at.error("invalid unary operation for this type")),
        };
        self.emit(
            match ty {
                Ty::Managed(id) => Op::Managed(ManagedOp::NumericUnary { op, ty: *id }),
                _ => Op::Unary(op),
            },
            at,
        );
        Ok(())
    }

    fn binary(&mut self, operator: &str, ty: &Ty, at: &Location) -> Result<Ty, Diagnostic> {
        let operand = self.compiler.operand(ty);
        let equality = matches!(operator, "==" | "!=");
        let comparison = equality || matches!(operator, "<" | "<=" | ">" | ">=");
        let operation = operand.binary(operator);
        let instruction = match ty {
            Ty::Managed(id) => {
                if operand == Operand::Other && !equality {
                    return Err(at.error("operator requires scalar operands"));
                }
                let op = operation.ok_or_else(|| at.error("unknown operator"))?;
                Op::Managed(ManagedOp::NumericBinary { op, ty: *id })
            }
            _ => {
                let numeric = matches!(operand, Operand::Integer | Operand::Float | Operand::Ticks);
                if (!numeric && !equality) || self.compiler.width(ty, at)? != 1 {
                    return Err(at.error("operator is not defined for this type"));
                }
                // A single-slot wrapper can also hold a VM-local text handle.
                Op::Binary(if equality && self.compiler.contains_text(ty) {
                    if operator == "==" {
                        B::EqText
                    } else {
                        B::NeText
                    }
                } else {
                    operation.ok_or_else(|| at.error("invalid operation for this type"))?
                })
            }
        };
        self.emit(instruction, at);
        if !comparison && operand == Operand::Ticks {
            self.emit(Op::Convert(Conversion::I32ToTicks), at);
        }
        Ok(if comparison {
            self.compiler.boolean()
        } else {
            ty.clone()
        })
    }
    fn call(
        &mut self,
        name: &str,
        arguments: &[Expr],
        awaited: bool,
        expected: Option<&Ty>,
        at: &Location,
    ) -> Result<Ty, Diagnostic> {
        if self.compiler.managed.is_some() {
            if awaited {
                return Err(at.error("asset transformations cannot suspend"));
            }
            if let Some(ty) = self.metadata_call(name, arguments, expected, at)? {
                return Ok(ty);
            }
        }
        if name == "Some" {
            if awaited || arguments.len() != 1 {
                return Err(at.error("Some expects one synchronous value"));
            }
            self.emit(Op::Push(1), at);
            let hint = if let Some(Ty::Option(inner)) = expected {
                Some(inner.as_ref())
            } else {
                None
            };
            let inner = self.expr(&arguments[0], hint)?;
            value_type(&inner, at)?;
            return Ok(Ty::Option(Box::new(inner)));
        }
        if matches!(name, "i32" | "f32" | "ticks") {
            if awaited || arguments.len() != 1 {
                return Err(at.error("conversion expects one synchronous argument"));
            }
            let from = self.expr(&arguments[0], None)?;
            let to = match name {
                "i32" => INT,
                "f32" => FLOAT,
                _ => Ty::Scalar(Scalar::Ticks),
            };
            if let Ty::Enum(name) = &from
                && to == INT
                && self.compiler.enums[name]
                    .iter()
                    .all(|v| v.payload.is_empty())
            {
                return Ok(INT);
            }
            match (from.scalar(), to.scalar()) {
                (Some(Scalar::I32), Some(Scalar::F32)) => {
                    self.emit(Op::Convert(Conversion::I32ToF32), at);
                }
                (Some(Scalar::F32), Some(Scalar::I32)) => {
                    self.emit(Op::Convert(Conversion::F32ToI32), at);
                }
                (Some(Scalar::I32), Some(Scalar::Ticks)) => {
                    self.emit(Op::Convert(Conversion::I32ToTicks), at);
                }
                (Some(Scalar::Ticks), Some(Scalar::I32)) => {}
                _ if from == to => {}
                _ => return Err(at.error("unsupported explicit conversion")),
            }
            return Ok(to);
        }
        for qualified in self.compiler.candidates(self.source_module, name) {
            if let Some(message) = self.compiler.messages.get(&qualified).cloned() {
                self.compiler
                    .visible(self.source_module, &qualified, message.public, at)?;
                if awaited {
                    return Err(at.error("message construction cannot be awaited"));
                }
                if arguments.len() != message.parameters.len() {
                    return Err(at.error(format!(
                        "message '{name}' expects {} arguments",
                        message.parameters.len()
                    )));
                }
                self.emit(Op::Push(message.index as i32), at);
                for (argument, ty) in arguments.iter().zip(&message.parameters) {
                    self.expr(argument, Some(ty))?;
                }
                for _ in arguments.len()..MAX_MESSAGE_ARGUMENTS {
                    self.emit(Op::Push(0), at);
                }
                return Ok(Ty::Scalar(Scalar::Message));
            }
            if let Some((enum_name, variant)) = qualified.rsplit_once("::")
                && let Some(variants) = self.compiler.enums.get(enum_name)
                && let Some(variant) = variants.iter().find(|v| v.name == variant)
            {
                if awaited {
                    return Err(at.error("enum construction cannot be awaited"));
                }
                let tag = variant.tag;
                let parameters = variant.payload.clone();
                if parameters.len() != arguments.len() {
                    return Err(at.error("enum variant has the wrong number of arguments"));
                }
                let ty =
                    self.compiler
                        .ty(self.source_module, &TypeRef::Named(enum_name.into()), at)?;
                self.emit(Op::Push(tag), at);
                let mut used = 1;
                for (value, parameter) in arguments.iter().zip(&parameters) {
                    self.expr(value, Some(parameter))?;
                    used += self.compiler.width(parameter, at)?;
                }
                for _ in used..self.compiler.width(&ty, at)? {
                    self.emit(Op::Push(0), at);
                }
                return Ok(ty);
            }
            if let Some(&&native) = self.compiler.natives.get(qualified.as_str()) {
                self.check_await(awaited, native.suspends, at)?;
                if native.is_screen_call() {
                    return self.screen_call(native, arguments, at);
                }
                if self.compiler.modules[self.source_module].kind == ScriptKind::Menu
                    && self.function.index == 0
                    && self.function.result != Ty::Unit
                    && matches!(native.name, "game::ui::set_result" | "game::page::leave")
                {
                    return Err(at.error("return a typed reply from this screen instead"));
                }
                if arguments.len() != native.parameters.len() {
                    return Err(at.error(format!(
                        "'{name}' expects {} arguments",
                        native.parameters.len()
                    )));
                }
                for (argument, parameter) in arguments.iter().zip(native.parameters) {
                    self.argument(argument, &native_ty(*parameter))?;
                }
                self.emit(Op::AuthoredNative(native.opcode), at);
                return Ok(native.result.map(native_ty).unwrap_or(Ty::Unit));
            }
            if let Some(function) = self.signatures.get(&qualified) {
                self.compiler
                    .visible(self.source_module, &qualified, function.ast.public, at)?;
                self.check_await(awaited, function.ast.task, at)?;
                self.arguments(function, arguments, at)?;
                self.emit(Op::CallFunction(function.index), at);
                return Ok(function.result.clone());
            }
        }
        Err(at.error(format!("unknown function '{name}'")))
    }
    fn arguments(
        &mut self,
        function: &Function,
        arguments: &[Expr],
        at: &Location,
    ) -> Result<(), Diagnostic> {
        if arguments.len() != function.parameters.len() {
            return Err(at.error(format!(
                "'{}' expects {} arguments",
                function.ast.name,
                function.parameters.len()
            )));
        }
        for (argument, parameter) in arguments.iter().zip(&function.parameters) {
            self.argument(argument, parameter)?;
        }
        self.compiler
            .calls
            .entry(self.function.index)
            .or_default()
            .insert(function.index);
        Ok(())
    }
    fn argument(&mut self, argument: &Expr, parameter: &Ty) -> Result<(), Diagnostic> {
        self.expr(argument, Some(parameter))?;
        let width = self.compiler.width(parameter, &argument.at)?;
        if width != 0 {
            self.emit(Op::ArgumentValues(width), &argument.at);
        }
        Ok(())
    }
    fn spawn(&mut self, name: &str, arguments: &[Expr], at: &Location) -> Result<Ty, Diagnostic> {
        if self.compiler.kind == ScriptKind::Menu {
            return Err(at.error("menus cannot spawn tasks"));
        }
        if self.in_cleanup {
            return Err(at.error("cleanup cannot spawn tasks"));
        }
        if !self.function.ast.task {
            return Err(at.error("spawn is only valid inside a task"));
        }
        for qualified in self.compiler.candidates(self.source_module, name) {
            if let Some(function) = self.signatures.get(&qualified) {
                self.compiler
                    .visible(self.source_module, &qualified, function.ast.public, at)?;
                if !function.ast.task {
                    return Err(at.error("spawn requires a task, not a synchronous function"));
                }
                if function
                    .parameters
                    .iter()
                    .chain([&function.result])
                    .any(|ty| self.compiler.contains_text(ty))
                {
                    return Err(at.error("std::text::Text cannot cross a spawned task boundary"));
                }
                self.arguments(function, arguments, at)?;
                self.emit(Op::SpawnFunction(function.index), at);
                return Ok(Ty::Task(Box::new(function.result.clone())));
            }
        }
        Err(at.error(format!("unknown authored task '{name}'")))
    }
    fn check_await(&self, awaited: bool, suspends: bool, at: &Location) -> Result<(), Diagnostic> {
        if awaited && self.in_cleanup {
            return Err(at.error("cleanup cannot suspend"));
        }
        if awaited && !self.function.ast.task {
            return Err(at.error("await is only valid inside a task"));
        }
        if awaited != suspends {
            return Err(at.error(if suspends {
                "suspendable operation requires await"
            } else {
                "synchronous operation cannot be awaited"
            }));
        }
        Ok(())
    }
}

fn value_type(ty: &Ty, at: &Location) -> Result<(), Diagnostic> {
    if matches!(ty, Ty::Task(_)) {
        Err(at.error("task handles must remain in task-local variables"))
    } else {
        Ok(())
    }
}

fn message_parts(
    text: &str,
    parameters: &[MessageParameter],
    at: &Location,
) -> Result<Vec<MessagePart>, Diagnostic> {
    let mut parts = Vec::new();
    let mut literal = String::new();
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '{' if characters.peek() == Some(&'{') => {
                characters.next();
                literal.push('{');
            }
            '}' if characters.peek() == Some(&'}') => {
                characters.next();
                literal.push('}');
            }
            '{' => {
                if !literal.is_empty() {
                    parts.push(MessagePart::Text(std::mem::take(&mut literal)));
                }
                let mut name = String::new();
                loop {
                    match characters.next() {
                        Some('}') => break,
                        Some('{') | None => {
                            return Err(at.error(
                                "unclosed message placeholder; use '{{' for a literal brace",
                            ));
                        }
                        Some(character) => name.push(character),
                    }
                }
                let index = parameters
                    .iter()
                    .position(|parameter| parameter.name == name)
                    .ok_or_else(|| at.error(format!("unknown message placeholder '{{{name}}}'")))?;
                parts.push(MessagePart::Argument(index as u8));
            }
            '}' => return Err(at.error("unmatched message brace; use '}}' for a literal brace")),
            character => literal.push(character),
        }
    }
    if !literal.is_empty() {
        parts.push(MessagePart::Text(literal));
    }
    Ok(parts)
}

fn same(expected: &Ty, actual: &Ty, at: &Location) -> Result<(), Diagnostic> {
    if expected == actual {
        Ok(())
    } else {
        Err(at.error(format!("expected {expected:?}, found {actual:?}")))
    }
}
fn array_length(length: usize, at: &Location) -> Result<u16, Diagnostic> {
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

fn number_value(source: &str, at: &Location) -> Result<(Ty, i32), Diagnostic> {
    let text = source.replace('_', "");
    if let Some(ticks) = text.strip_suffix("ticks") {
        let value = ticks
            .parse::<i32>()
            .map_err(|_| at.error("tick literal is outside i32"))?;
        if value < 0 {
            return Err(at.error("tick duration cannot be negative"));
        }
        return Ok((Ty::Scalar(Scalar::Ticks), value));
    }
    if text.contains('.') {
        let value = text
            .parse::<f32>()
            .map_err(|_| at.error("invalid f32 literal"))?;
        if !value.is_finite() {
            return Err(at.error("f32 literal must be finite"));
        }
        return Ok((FLOAT, value.to_bits() as i32));
    }
    let value = parse_integer(&text)
        .and_then(|value| i32::try_from(value).ok())
        .ok_or_else(|| at.error("integer literal is outside i32"))?;
    Ok((INT, value))
}
// A menu often stays in a tick loop until one of several inputs returns a
// reply. Only breaks belonging to this loop can reach the following code.
fn breaks_loop(statements: &[Statement]) -> bool {
    statements.iter().any(|statement| match &statement.kind {
        S::Break => true,
        S::If(_, yes, no) => breaks_loop(yes) || breaks_loop(no),
        S::Match(_, arms) => arms.iter().any(|(_, body)| breaks_loop(body)),
        S::Block(body) => breaks_loop(body),
        _ => false,
    })
}

fn returns(statements: &[Statement]) -> bool {
    statements.iter().any(|statement| match &statement.kind {
        S::Return(_) => true,
        S::While(test, body) if matches!(test.kind, E::Bool(true)) => !breaks_loop(body),
        S::If(_, yes, no) => returns(yes) && returns(no),
        S::Match(_, arms) => !arms.is_empty() && arms.iter().all(|(_, body)| returns(body)),
        S::Block(body) => returns(body),
        _ => false,
    })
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
