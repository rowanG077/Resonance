//! Managed storage/type adapters for the existing authored compiler walk.
use super::*;
use symphonia_script::{
    managed::{self, Instruction as M, PathStep, Selector},
    schema::{Field, Graph, Shape, Tag, TypeId, Variant as Case},
    value::Value,
};

pub(super) fn profile(graph: &Graph, root: TypeId, at: &Location) -> Checked<managed::Module> {
    graph.check().map_err(|error| at.error(error))?;
    if !graph.contains(root) {
        return at.reject("unknown asset root type");
    }
    let mut graph = graph.clone();
    macro_rules! primitives {($($name:literal=>$ty:ty),* $(,)?)=>{$(let id=graph.register::<$ty>();graph.alias($name,id).map_err(|error|at.error(error))?;)*};}
    primitives!("i8"=>i8,"i16"=>i16,"i32"=>i32,"i64"=>i64,"u8"=>u8,"u16"=>u16,"u32"=>u32,"u64"=>u64,"f32"=>f32,"f64"=>f64,"bool"=>bool,"string"=>String,"()"=>());
    Ok(managed::Module {
        graph: Arc::new(graph),
        result: root,
        literals: vec![],
        records: vec![],
        paths: vec![],
    })
}
pub(super) fn external(graph: Option<&Graph>, import: &str) -> bool {
    graph.is_some_and(|graph| {
        managed::Builtin::is_import(import)
            || graph
                .exports()
                .keys()
                .any(|name| name == import || name.starts_with(&format!("{import}::")))
    })
}
impl Compiler<'_> {
    pub(super) fn metadata_external(&self, import: &str) -> bool {
        self.output
            .managed
            .as_ref()
            .is_some_and(|m| external(Some(&m.graph), import))
    }
    pub(super) fn named_id(&self, name: &str) -> TypeId {
        self.graph().exports()[name]
    }
    pub(super) fn add_shape(&mut self, name: String, shape: Shape) -> TypeId {
        let module = self.output.managed.as_mut().unwrap();
        let graph = Arc::make_mut(&mut module.graph);
        let id = graph.reserve(name);
        graph.define(id, shape);
        id
    }
    pub(super) fn metadata_list(&mut self, element: TypeId) -> TypeId {
        self.add_shape(
            format!("list:{}", element.0),
            Shape::List { element, len: None },
        )
    }
    pub(super) fn graph(&self) -> &Graph {
        &self.output.managed.as_ref().unwrap().graph
    }

    pub(super) fn metadata_get(&self, id: TypeId) -> Shape {
        self.graph().shape(id).clone()
    }
    pub(super) fn define_record(&mut self, name: String, fields: Vec<(String, Ty)>) {
        let Some(module) = &mut self.output.managed else {
            self.records.insert(name, fields);
            return;
        };
        let graph = Arc::make_mut(&mut module.graph);
        let id = graph.exports()[&name];
        let fields = fields
            .into_iter()
            .map(|(name, ty)| {
                let Ty::Managed(ty) = ty else { unreachable!() };
                Field::required(name, ty)
            })
            .collect();
        graph.define(id, Shape::Record(fields));
    }

    pub(super) fn define_enum(&mut self, qualified: String, variants: Vec<Variant>) {
        let Some(module) = &mut self.output.managed else {
            self.enums.insert(qualified, variants);
            return;
        };
        let graph = Arc::make_mut(&mut module.graph);
        let unit = graph.exports()["()"];
        let id = graph.exports()[&qualified];
        let mut cases = Vec::with_capacity(variants.len());
        for v in variants {
            let path = format!("{qualified}::{}", v.name);
            let fields: Vec<_> = v
                .payload
                .into_iter()
                .map(|ty| match ty {
                    Ty::Managed(id) => id,
                    _ => unreachable!(),
                })
                .collect();
            let ty = match fields.as_slice() {
                [] => unit,
                [ty] => *ty,
                _ => {
                    let ty = graph.reserve(format!("source:{path}::payload"));
                    graph.define(ty, Shape::Tuple(fields));
                    ty
                }
            };
            cases.push(Case::named(&v.name, ty));
        }
        // Keep payloads first so TypeIds are stable for all constructors.
        for (index, v) in cases.iter().enumerate() {
            let name = format!("{qualified}::{}", v.name);
            let case = graph.reserve(format!("source:{name}"));
            graph.define(case, Shape::Variant { owner: id, index });
            graph.set_export(name, case);
        }
        graph.define(
            id,
            Shape::Enum {
                tag: Tag::External,
                variants: cases,
            },
        );
    }
    pub(super) fn metadata_entry(
        &self,
        root: &str,
        signatures: &mut BTreeMap<String, Function<'_>>,
        at: &Location,
    ) -> Checked {
        let Some(module) = &self.output.managed else {
            return Ok(());
        };
        if self.modules[root].kind != ScriptKind::Assets {
            return at.reject("metadata entry requires script assets");
        }
        let name = format!("{root}::patch");
        let function = signatures
            .get(&name)
            .ok_or_else(|| at.error("asset entry must export patch(original:T)->T"))?;
        let expected = Ty::Managed(module.result);
        if !function.ast.public
            || function.parameters != [expected.clone()]
            || function.result != expected
        {
            return at
                .reject("patch must export one parameter and the same registered result type");
        }
        select_entry(signatures, &name);
        module.graph.check().map_err(|error| at.error(error))
    }
    pub(super) fn same(&self, expected: &Ty, actual: &Ty, at: &Location) -> Checked {
        if let (Ty::Managed(a), Ty::Managed(b)) = (expected, actual) {
            fn fits(
                g: &Graph,
                a: TypeId,
                b: TypeId,
                seen: &mut BTreeSet<(TypeId, TypeId)>,
            ) -> bool {
                let a = g.resolve_alias(a);
                let b = g.resolve_alias(b);
                if g.assignable(a, b) || !seen.insert((a, b)) {
                    return true;
                }
                match (&g.get(a).shape, &g.get(b).shape) {
                    (Shape::Integer { .. }, Shape::Integer { .. })
                    | (Shape::Float(_), Shape::Integer { .. } | Shape::Float(_)) => true,
                    (Shape::List { element: a, len: x }, Shape::List { element: b, len: y }) => {
                        (x.is_none() || x == y) && fits(g, *a, *b, seen)
                    }
                    (Shape::Option(a), Shape::Option(b)) => fits(g, *a, *b, seen),
                    (Shape::Option(a), _) => fits(g, *a, b, seen),
                    (
                        Shape::Enum {
                            tag: Tag::Untagged,
                            variants,
                        },
                        _,
                    ) => variants
                        .iter()
                        .any(|variant| fits(g, variant.ty, b, &mut seen.clone())),
                    (Shape::Map { key: a, value: x }, Shape::Map { key: b, value: y }) => {
                        a == b && fits(g, *x, *y, seen)
                    }
                    _ => false,
                }
            }
            if fits(self.graph(), *a, *b, &mut BTreeSet::new()) {
                return Ok(());
            }
        }
        same(expected, actual, at)
    }
    pub(super) fn boolean(&self) -> Ty {
        if self.output.managed.is_some() {
            Ty::Managed(self.named_id("bool"))
        } else {
            BOOL
        }
    }
    pub(super) fn integer(&self) -> Ty {
        if self.output.managed.is_some() {
            Ty::Managed(self.named_id("i64"))
        } else {
            INT
        }
    }
}
impl Body<'_, '_> {
    fn managed(&mut self) -> &mut managed::Module {
        self.compiler.output.managed.as_mut().unwrap()
    }
    pub(super) fn graph(&self) -> &Graph {
        self.compiler.graph()
    }

    fn typed(&mut self, value: &Expr, id: TypeId) -> Checked<Ty> {
        self.expr(value, Some(&Ty::Managed(id)))
    }
    pub(super) fn metadata_literal(
        &mut self,
        value: serde_json::Value,
        ty: TypeId,
        at: &Location,
    ) -> Checked<Ty> {
        let module = self.managed();
        let value = module
            .graph
            .normalize(ty, value)
            .map_err(|error| at.error(error))?;
        let index = module.literals.len();
        module.literals.push(Value::from(value));
        self.emit(M::Literal(index as u32), at);
        Ok(Ty::Managed(ty))
    }
    pub(super) fn integer_literal(&mut self, value: i32, at: &Location) -> Checked {
        if self.compiler.output.managed.is_some() {
            self.metadata_literal(value.into(), self.compiler.named_id("i64"), at)?;
        } else {
            self.emit(Op::Push(value), at);
        }
        Ok(())
    }
    pub(super) fn metadata_number(
        &mut self,
        text: &str,
        expected: Option<&Ty>,
        at: &Location,
    ) -> Checked<Ty> {
        let text = text.replace('_', "");
        let value = if text.contains('.') {
            serde_json::Value::from(
                text.parse::<f64>()
                    .map_err(|_| at.error("invalid float literal"))?,
            )
        } else {
            let integer =
                parse_integer(&text).ok_or_else(|| at.error("invalid integer literal"))?;
            Value::from_integer(integer)
                .map_err(|error| at.error(error))?
                .into()
        };
        let ty = match expected {
            Some(Ty::Managed(ty)) => *ty,
            _ => self.compiler.named_id(if text.contains('.') {
                "f64"
            } else if value.as_i64().is_none() && value.as_u64().is_some() {
                "u64"
            } else {
                "i64"
            }),
        };
        self.metadata_literal(value, ty, at)
    }
    pub(super) fn metadata_constant(
        &mut self,
        name: &str,
        expected: Option<&Ty>,
        at: &Location,
    ) -> Checked<Ty> {
        for candidate in self.compiler.candidates(self.source_module, name) {
            if let Some(Ty::Managed(id)) =
                self.compiler
                    .qualified_type(self.source_module, &candidate, at)?
                && let Some(payload) = self.graph().payload(id)
                && matches!(self.graph().shape(payload), Shape::Unit)
            {
                return self.unit_variant(id, payload, at);
            }
            if let Some((owner, binding)) = self.compiler.binding(&candidate) {
                self.compiler
                    .visible(self.source_module, &candidate, binding.public, at)?;
                if !self.compiler.resolving_constants.insert(candidate.clone()) {
                    return at.reject("constant cycle");
                }
                let hint = binding
                    .ty
                    .as_ref()
                    .map(|ty| self.compiler.ty(owner, ty, at))
                    .transpose()?;
                let scopes = std::mem::replace(&mut self.scopes, vec![Scope::default()]);
                let module = std::mem::replace(&mut self.source_module, owner);
                let result = self.expr(&binding.value, hint.as_ref().or(expected));
                self.source_module = module;
                self.scopes = scopes;
                self.compiler.resolving_constants.remove(&candidate);
                return result;
            }
        }
        at.reject(format!("unknown value {name:?}"))
    }
}

impl Body<'_, '_> {
    fn unit_variant(&mut self, id: TypeId, payload: TypeId, at: &Location) -> Checked<Ty> {
        self.metadata_literal(serde_json::Value::Null, payload, at)?;
        self.emit(M::Construct(id), at);
        Ok(Ty::Managed(id))
    }
    fn member(&self, id: TypeId, name: &str, at: &Location) -> Checked<TypeId> {
        let graph = self.graph();
        if let Some(field) = graph.field(id, name) {
            return Ok(field.ty);
        }
        if let Some((key, value)) = graph.map_type(id)
            && graph.normalize(key, name.into()).is_ok()
        {
            return Ok(value);
        }
        if matches!(graph.shape(id), Shape::Json) {
            return Ok(id);
        }
        at.reject(format!("unknown field {name:?}"))
    }

    fn index(&self, id: TypeId, index: &Expr, at: &Location) -> Checked<(TypeId, TypeId)> {
        let graph = self.graph();
        let string = graph.exports()["string"];
        let integer = graph.exports()["i64"];
        if let E::Text(name) = &index.kind
            && let Some(field) = graph.field(id, name)
        {
            return Ok((string, field.ty));
        }
        if let Some(map) = graph.map_type(id) {
            return Ok(map);
        }
        let payload = graph.payload(id).unwrap_or(id);
        Ok(match graph.shape(payload) {
            Shape::Json => (id, id),
            Shape::List { element, .. } => (integer, *element),
            Shape::Tuple(elements) => {
                let E::Number(number) = &index.kind else {
                    return at.reject("tuple indexing requires a constant");
                };
                let item = number
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| elements.get(i))
                    .ok_or_else(|| at.error("tuple index out of bounds"))?;
                (integer, *item)
            }
            Shape::Record(_) => {
                let E::Text(name) = &index.kind else {
                    return at.reject("record indexing requires a constant field name");
                };
                (string, self.member(id, name, at)?)
            }
            _ => return at.reject("indexing requires a list, tuple, map or record"),
        })
    }

    /// The same access either reads from the stack right now or captures a path
    /// into a mutable local. A dynamic key always evaluates exactly once.
    fn access(
        &mut self,
        id: TypeId,
        target: &Expr,
        at: &Location,
        mut path: Option<&mut Vec<PathStep<Selector>>>,
    ) -> Checked<TypeId> {
        if self.graph().payload(id).is_some() {
            if let Some(path) = &mut path {
                path.push(PathStep::Project(id));
            } else {
                self.emit(M::Project(id), at);
            }
        }
        let child = match &target.kind {
            E::Field(_, name) => {
                let child = self.member(id, name, at)?;
                if let Some(path) = &mut path {
                    path.push(PathStep::Member(Selector::Field(name.as_str().into())));
                } else {
                    self.metadata_literal(
                        name.as_str().into(),
                        self.graph().exports()["string"],
                        at,
                    )?;
                }
                child
            }
            E::Index(_, index) => {
                let (ty, child) = self.index(id, index, at)?;
                self.typed(index, ty)?;
                if let Some(path) = &mut path {
                    let slot = self.reserve(&Ty::Managed(ty), at)?;
                    self.emit(Op::StoreLocal(slot), at);
                    path.push(PathStep::Member(Selector::Index(slot)));
                }
                child
            }
            _ => unreachable!(),
        };
        if path.is_none() {
            self.emit(M::Index, at);
        }
        Ok(child)
    }
    pub(super) fn metadata_read(&mut self, expr: &Expr, parent: &Expr) -> Checked<Ty> {
        let id = self.expr(parent, None)?.managed(&expr.at)?;
        self.access(id, expr, &expr.at, None).map(Ty::Managed)
    }
    pub(super) fn metadata_assign(
        &mut self,
        mut target: &Expr,
        operator: &str,
        value: &Expr,
        at: &Location,
    ) -> Checked {
        let mut members = Vec::new();
        while let E::Field(parent, _) | E::Index(parent, _) = &target.kind {
            members.push(target);
            target = parent;
        }
        let local = match &target.kind {
            E::Name(name) => self.find_local(name).filter(|l| l.mutable),
            _ => None,
        }
        .ok_or_else(|| at.error("assignment needs a mutable local"))?;
        let mut id = local.ty.managed(at)?;
        let local = local.base;
        let mut selectors = Vec::new();
        for member in members.into_iter().rev() {
            id = self.access(id, member, at, Some(&mut selectors))?;
        }
        let (load, store) = if selectors.is_empty() {
            (Op::LoadLocal(local), Op::StoreLocal(local))
        } else {
            let paths = &mut self.managed().paths;
            let path = paths.len() as u32;
            paths.push(selectors);
            (
                M::ReadPath { local, path }.into(),
                M::WritePath { local, path }.into(),
            )
        };
        self.assign_slot(&Ty::Managed(id), operator, value, load, store, at)
    }
    pub(super) fn metadata_record_literal(
        &mut self,
        name: &str,
        fields: &[(String, Expr)],
        at: &Location,
    ) -> Checked<Ty> {
        let ty = self
            .compiler
            .require_named_type(self.source_module, name, at)?;
        let id = ty.managed(at)?;
        let declared = self.graph().fields(id);
        let mut seen = BTreeSet::new();
        for (name, value) in fields {
            if !seen.insert(name) {
                return at.reject("duplicate record field");
            }
            let field = self.member(id, name, at)?;
            self.typed(value, field)?;
        }
        if let Some(field) = declared.iter().find(|field| {
            !field.flatten
                && !field.optional
                && field.default.is_none()
                && !seen.contains(&field.name)
        }) {
            return at.reject(format!("missing field {:?}", field.name));
        }
        let records = &mut self.managed().records;
        let layout = records.len() as u32;
        records.push(fields.iter().map(|(name, _)| name.clone()).collect());
        self.emit(M::Record(layout), at);
        self.emit(M::Construct(id), at);
        Ok(ty)
    }
    pub(super) fn metadata_call(
        &mut self,
        name: &str,
        args: &[Expr],
        expected: Option<&Ty>,
        at: &Location,
    ) -> Checked<Option<Ty>> {
        if matches!(name, "Some" | "Option::Some") {
            if args.len() != 1 {
                return at.reject("Some requires one argument");
            }
            let hint = match expected {
                Some(Ty::Managed(id)) => match self.compiler.metadata_get(*id) {
                    Shape::Option(inner) => Some(Ty::Managed(inner)),
                    _ => None,
                },
                _ => None,
            };
            let inner = self.expr(&args[0], hint.as_ref())?.managed(at)?;
            let id = self
                .compiler
                .add_shape(format!("option:{}", inner.0), Shape::Option(inner));
            return Ok(Some(Ty::Managed(id)));
        }
        for candidate in self.compiler.candidates(self.source_module, name) {
            if let Some(Ty::Managed(id)) =
                self.compiler
                    .qualified_type(self.source_module, &candidate, at)?
                && let Some(ty) = self.metadata_constructor(id, args, at)?
            {
                return Ok(Some(ty));
            }
            if candidate == "std::map::new" {
                if !args.is_empty() {
                    return at.reject("map::new takes no arguments");
                }
                let Some(Ty::Managed(id)) = expected else {
                    return at.reject("map::new requires a typed context");
                };
                if !matches!(self.compiler.metadata_get(*id), Shape::Map { .. }) {
                    return at.reject("map::new requires a map type");
                }
                self.metadata_literal(serde_json::json!({}), *id, at)?;
                return Ok(Some(Ty::Managed(*id)));
            }
            if let Some(builtin) = managed::Builtin::resolve(&candidate) {
                return self.metadata_builtin(builtin, args, expected, at).map(Some);
            }
        }
        Ok(None)
    }

    fn metadata_constructor(
        &mut self,
        id: TypeId,
        args: &[Expr],
        at: &Location,
    ) -> Checked<Option<Ty>> {
        match self.compiler.metadata_get(id) {
            Shape::Integer { .. }
            | Shape::Float(_)
            | Shape::Bool
            | Shape::String
            | Shape::Reference { .. }
            | Shape::Json => {
                if args.len() != 1 {
                    return at.reject("scalar conversion requires one argument");
                }
                self.expr(&args[0], None)?;
                self.emit(M::Check(id), at);
            }
            Shape::Variant { .. } => {
                let payload = self.graph().payload(id).unwrap();
                match self.graph().shape(payload).clone() {
                    Shape::Unit if args.is_empty() => {
                        return self.unit_variant(id, payload, at).map(Some);
                    }
                    Shape::Tuple(fields) if fields.len() == args.len() => {
                        for (arg, ty) in args.iter().zip(&fields) {
                            self.typed(arg, *ty)?;
                        }
                        self.emit(M::List(array_length(args.len(), at)?), at);
                    }
                    _ if args.len() == 1 => {
                        self.typed(&args[0], payload)?;
                    }
                    _ => return at.reject("constructor argument shape differs"),
                }
                self.emit(M::Construct(id), at);
            }
            _ => return Ok(None),
        }
        Ok(Some(Ty::Managed(id)))
    }

    fn metadata_builtin(
        &mut self,
        builtin: managed::Builtin,
        args: &[Expr],
        expected: Option<&Ty>,
        at: &Location,
    ) -> Checked<Ty> {
        use managed::Builtin::*;
        if args.len() != builtin.arguments() {
            return at.reject("wrong collection argument count");
        }
        let collection_hint = matches!(builtin, Push | Insert | Remove)
            .then_some(expected)
            .flatten();
        let first = self.expr(&args[0], collection_hint)?.managed(at)?;
        let g = self.graph();
        let shape = g.shape(first);
        let string = g.exports()["string"];
        let integer = g.exports()["i64"];
        let map = g.map_type(first);
        let element = g.element(first);
        let named = matches!(shape, Shape::Record(_) | Shape::String);
        let key = map.map_or(if named { string } else { integer }, |(key, _)| key);
        let value = map.map(|(_, v)| v).or(element);
        let result = match builtin {
            Len => {
                if !matches!(
                    shape,
                    Shape::List { .. }
                        | Shape::Tuple(_)
                        | Shape::Map { .. }
                        | Shape::Record(_)
                        | Shape::String
                ) {
                    return at.reject("len requires a collection or string");
                }
                integer
            }
            Keys | Values => {
                let item = if builtin == Keys {
                    key
                } else if let Some(value) = value {
                    value
                } else {
                    let types: BTreeSet<_> =
                        g.fields(first).into_iter().map(|field| field.ty).collect();
                    if types.len() != 1 {
                        return at.reject("record values require one field type");
                    }
                    *types.first().unwrap()
                };
                if map.is_none() && !matches!(shape, Shape::Record(_)) {
                    return at.reject("keys/values require a map or record");
                }
                self.compiler.metadata_list(item)
            }
            Contains => {
                let item = if map.is_some() || named {
                    key
                } else {
                    value.ok_or_else(|| at.error("contains requires a collection or string"))?
                };
                self.typed(&args[1], item)?;
                self.compiler.named_id("bool")
            }
            Push => {
                if !matches!(shape, Shape::List { len: None, .. }) {
                    return at.reject("push requires a variable list");
                }
                self.typed(&args[1], element.unwrap())?;
                first
            }
            Insert | Remove => {
                if matches!(shape, Shape::List { len: Some(_), .. } | Shape::Tuple(_)) {
                    return at.reject("cannot resize fixed arrays or tuples");
                }
                let value =
                    value.ok_or_else(|| at.error("insert/remove requires a map or list"))?;
                self.typed(&args[1], key)?;
                if builtin == Insert {
                    self.typed(&args[2], value)?;
                }
                first
            }
            Lowercase | Uppercase | Replace | Split => {
                self.compiler
                    .same(&Ty::Managed(string), &Ty::Managed(first), at)?;
                for arg in &args[1..] {
                    self.typed(arg, string)?;
                }
                if builtin == Split {
                    self.compiler.add_shape(
                        "list:string".into(),
                        Shape::List {
                            element: string,
                            len: None,
                        },
                    )
                } else {
                    string
                }
            }
            Join => {
                if element != Some(string) {
                    return at.reject("join requires a list of strings");
                }
                self.typed(&args[1], string)?;
                string
            }
            ToString => {
                if !matches!(
                    shape,
                    Shape::String | Shape::Bool | Shape::Integer { .. } | Shape::Float(_)
                ) {
                    return at.reject("to_string requires a scalar");
                }
                string
            }
        };
        let op = if builtin == Keys {
            M::Keys(key)
        } else {
            M::Builtin(builtin)
        };
        self.emit(op, at);
        Ok(Ty::Managed(result))
    }
}
