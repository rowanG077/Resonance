//! Managed storage/type adapters for the existing authored compiler walk.
use super::*;
use std::{
    cell::{Ref, RefCell},
    sync::Arc,
};
use symphonia_script::{
    managed::{self, Instruction as M, PathStep, Selector},
    schema::{Field, Graph, Shape, Tag, TypeId, Variant as Case},
    value::Value,
};

pub(super) fn profile(
    graph: &Graph,
    root: TypeId,
    at: &Location,
) -> Result<RefCell<managed::Module>, Diagnostic> {
    graph.check().map_err(|error| at.error(error))?;
    if !graph.contains(root) {
        return Err(at.error("unknown asset root type"));
    }
    let mut graph = graph.clone();
    macro_rules! primitives {($($name:literal=>$ty:ty),* $(,)?)=>{$(let id=graph.register::<$ty>();graph.alias($name,id).map_err(|error|at.error(error))?;)*};}
    primitives!("i8"=>i8,"i16"=>i16,"i32"=>i32,"i64"=>i64,"u8"=>u8,"u16"=>u16,"u32"=>u32,"u64"=>u64,"f32"=>f32,"f64"=>f64,"bool"=>bool,"string"=>String,"()"=>());
    Ok(RefCell::new(managed::Module {
        graph: Arc::new(graph),
        result: root,
        literals: vec![],
        records: vec![],
        paths: vec![],
    }))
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
        self.managed
            .as_ref()
            .is_some_and(|m| external(Some(&m.borrow().graph), import))
    }
    pub(super) fn metadata_named(&self, name: &str) -> TypeId {
        self.metadata_graph().exports()[name]
    }
    pub(super) fn metadata_shape(&self, name: String, shape: Shape) -> TypeId {
        let mut module = self.managed.as_ref().unwrap().borrow_mut();
        let graph = Arc::make_mut(&mut module.graph);
        let id = graph.reserve(name);
        graph.define(id, shape);
        id
    }
    pub(super) fn metadata_list(&self, element: TypeId) -> TypeId {
        self.metadata_shape(
            format!("list:{}", element.0),
            Shape::List { element, len: None },
        )
    }
    pub(super) fn metadata_graph(&self) -> Ref<'_, Graph> {
        Ref::map(self.managed.as_ref().unwrap().borrow(), |module| {
            module.graph.as_ref()
        })
    }

    pub(super) fn metadata_get(&self, id: TypeId) -> Shape {
        let graph = self.metadata_graph();
        graph.get(graph.resolve_alias(id)).shape.clone()
    }
    pub(super) fn define_record(&mut self, name: String, fields: Vec<(String, Ty)>) {
        let Some(module) = &mut self.managed else {
            self.records.insert(name, fields);
            return;
        };
        let graph = Arc::make_mut(&mut module.get_mut().graph);
        let id = graph.exports()[&name];
        graph.define(
            id,
            Shape::Record(
                fields
                    .into_iter()
                    .map(|(name, ty)| {
                        let Ty::Managed(ty) = ty else { unreachable!() };
                        Field {
                            aliases: vec![],
                            name,
                            ty,
                            optional: false,
                            flatten: false,
                            default: None,
                        }
                    })
                    .collect(),
            ),
        );
    }

    pub(super) fn define_enum(&mut self, qualified: String, variants: Vec<Variant>) {
        let Some(module) = &mut self.managed else {
            self.enums.insert(qualified, variants);
            return;
        };
        let graph = Arc::make_mut(&mut module.get_mut().graph);
        let unit = graph.exports()["()"];
        let id = graph.exports()[&qualified];
        let variants = variants
            .iter()
            .map(|v| {
                let fields = v
                    .payload
                    .iter()
                    .map(|ty| {
                        let Ty::Managed(id) = ty else { unreachable!() };
                        *id
                    })
                    .collect::<Vec<_>>();
                let ty = match fields.as_slice() {
                    [] => unit,
                    [one] => *one,
                    _ => {
                        let ty = graph.reserve(format!("source:{qualified}::{}::payload", v.name));
                        graph.define(ty, Shape::Tuple(fields));
                        ty
                    }
                };
                Case::named(&v.name, ty)
            })
            .collect::<Vec<_>>();
        for (index, v) in variants.iter().enumerate() {
            let case = graph.reserve(format!("source:{qualified}::{}", v.name));
            graph.define(case, Shape::Variant { owner: id, index });
            graph.set_export(format!("{qualified}::{}", v.name), case);
        }
        graph.define(
            id,
            Shape::Enum {
                tag: Tag::External,
                variants,
            },
        );
    }
    pub(super) fn metadata_entry(
        &self,
        root: &str,
        signatures: &mut BTreeMap<String, Function<'_>>,
        at: &Location,
    ) -> Result<(), Diagnostic> {
        let Some(module) = &self.managed else {
            return Ok(());
        };
        if self.modules[root].kind != ScriptKind::Assets {
            return Err(at.error("metadata entry requires script assets"));
        }
        let name = format!("{root}::patch");
        let function = signatures
            .get(&name)
            .ok_or_else(|| at.error("asset entry must export patch(original:T)->T"))?;
        let expected = Ty::Managed(module.borrow().result);
        if !function.ast.public
            || function.parameters != [expected.clone()]
            || function.result != expected
        {
            return Err(
                at.error("patch must export one parameter and the same registered result type")
            );
        }
        signatures.get_mut(&name).unwrap().index = 0;
        for (index, (_, function)) in signatures
            .iter_mut()
            .filter(|(key, _)| *key != &name)
            .enumerate()
        {
            function.index = (index + 1) as u16;
        }
        module
            .borrow()
            .graph
            .check()
            .map_err(|error| at.error(error))
    }
    pub(super) fn same(&self, expected: &Ty, actual: &Ty, at: &Location) -> Result<(), Diagnostic> {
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
            if fits(&self.metadata_graph(), *a, *b, &mut BTreeSet::new()) {
                return Ok(());
            }
        }
        same(expected, actual, at)
    }
    pub(super) fn boolean(&self) -> Ty {
        if self.managed.is_some() {
            Ty::Managed(self.metadata_named("bool"))
        } else {
            BOOL
        }
    }
    pub(super) fn integer(&self) -> Ty {
        if self.managed.is_some() {
            Ty::Managed(self.metadata_named("i64"))
        } else {
            INT
        }
    }
}
impl Body<'_, '_> {
    pub(super) fn metadata_emit(&mut self, op: M, at: &Location) -> usize {
        self.emit(Op::Managed(op), at)
    }
    pub(super) fn metadata_literal(
        &mut self,
        value: serde_json::Value,
        ty: TypeId,
        at: &Location,
    ) -> Result<Ty, Diagnostic> {
        let index = {
            let mut module = self.compiler.managed.as_ref().unwrap().borrow_mut();
            let value = module
                .graph
                .normalize(ty, value)
                .map_err(|error| at.error(error))?;
            let index = module.literals.len();
            module.literals.push(Value::from(value));
            index
        };
        self.metadata_emit(M::Literal(index as u32), at);
        Ok(Ty::Managed(ty))
    }
    pub(super) fn integer_literal(&mut self, value: i32, at: &Location) -> Result<(), Diagnostic> {
        if self.compiler.managed.is_some() {
            self.metadata_literal(value.into(), self.compiler.metadata_named("i64"), at)?;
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
    ) -> Result<Ty, Diagnostic> {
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
            _ => self.compiler.metadata_named(if text.contains('.') {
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
    ) -> Result<Ty, Diagnostic> {
        for candidate in self.compiler.candidates(self.source_module, name) {
            if let Some(Ty::Managed(id)) =
                self.compiler
                    .qualified_type(self.source_module, &candidate, at)?
            {
                if let Shape::Variant { owner, index } = self.compiler.metadata_get(id) {
                    let payload = self
                        .compiler
                        .metadata_graph()
                        .variant(owner, index)
                        .unwrap()
                        .ty;
                    if matches!(self.compiler.metadata_get(payload), Shape::Unit) {
                        self.metadata_literal(serde_json::Value::Null, payload, at)?;
                        self.metadata_emit(M::Construct(id), at);
                        return Ok(Ty::Managed(id));
                    }
                }
            }
            if let Some((owner, binding)) = self.compiler.binding(&candidate) {
                self.compiler
                    .visible(self.source_module, &candidate, binding.public, at)?;
                if !self.compiler.resolving_constants.insert(candidate.clone()) {
                    return Err(at.error("constant cycle"));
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
        Err(at.error(format!("unknown value {name:?}")))
    }
}

enum MemberKey<'e> {
    Field(&'e str),
    Index(&'e Expr, TypeId),
}
impl Body<'_, '_> {
    pub(super) fn metadata_id(ty: &Ty, at: &Location) -> Result<TypeId, Diagnostic> {
        if let Ty::Managed(id) = ty {
            Ok(*id)
        } else {
            Err(at.error("expected metadata value"))
        }
    }
    fn metadata_member(&self, id: TypeId, name: &str, at: &Location) -> Result<TypeId, Diagnostic> {
        let graph = self.compiler.metadata_graph();
        graph
            .field(id, name)
            .map(|field| field.ty)
            .or_else(|| {
                graph
                    .map_type(id)
                    .filter(|(key, _)| graph.normalize(*key, name.into()).is_ok())
                    .map(|(_, value)| value)
            })
            .or_else(|| {
                matches!(graph.get(graph.resolve_alias(id)).shape, Shape::Json).then_some(id)
            })
            .ok_or_else(|| at.error(format!("unknown field {name:?}")))
    }
    fn metadata_index(
        &self,
        id: TypeId,
        index: &Expr,
        at: &Location,
    ) -> Result<(TypeId, TypeId), Diagnostic> {
        let graph = self.compiler.metadata_graph();
        if let E::Text(name) = &index.kind {
            if let Some(field) = graph.field(id, name) {
                return Ok((self.compiler.metadata_named("string"), field.ty));
            }
        }
        if let Some((key, value)) = graph.map_type(id) {
            return Ok((key, value));
        }
        let shape = match &graph.get(graph.resolve_alias(id)).shape {
            Shape::Variant { owner, index } => graph
                .get(graph.resolve_alias(graph.variant(*owner, *index).unwrap().ty))
                .shape
                .clone(),
            shape => shape.clone(),
        };
        match shape {
            Shape::Json => Ok((id, id)),
            Shape::List { element, .. } => Ok((self.compiler.metadata_named("i64"), element)),
            Shape::Tuple(elements) => {
                let E::Number(number) = &index.kind else {
                    return Err(at.error("tuple indexing requires a constant"));
                };
                let n = number
                    .parse::<usize>()
                    .ok()
                    .and_then(|n| elements.get(n).copied())
                    .ok_or_else(|| at.error("tuple index out of bounds"))?;
                Ok((self.compiler.metadata_named("i64"), n))
            }
            Shape::Record(_) => {
                let E::Text(name) = &index.kind else {
                    return Err(at.error("record indexing requires a constant field name"));
                };
                Ok((
                    self.compiler.metadata_named("string"),
                    self.metadata_member(id, name, at)?,
                ))
            }
            _ => Err(at.error("indexing requires a list, tuple, map or record")),
        }
    }
    fn metadata_access<'e>(
        &self,
        id: TypeId,
        expr: &'e Expr,
        at: &Location,
    ) -> Result<(Option<TypeId>, MemberKey<'e>, TypeId), Diagnostic> {
        let (key, child) = match &expr.kind {
            E::Field(_, name) => (MemberKey::Field(name), self.metadata_member(id, name, at)?),
            E::Index(_, index) => {
                let (ty, child) = self.metadata_index(id, index, at)?;
                (MemberKey::Index(index, ty), child)
            }
            _ => unreachable!(),
        };
        let graph = self.compiler.metadata_graph();
        let project = matches!(
            graph.get(graph.resolve_alias(id)).shape,
            Shape::Variant { .. }
        )
        .then_some(id);
        Ok((project, key, child))
    }

    pub(super) fn metadata_read(&mut self, expr: &Expr) -> Result<Ty, Diagnostic> {
        let at = &expr.at;
        let (E::Field(parent, _) | E::Index(parent, _)) = &expr.kind else {
            unreachable!()
        };
        let ty = self.expr(parent, None)?;
        let (project, key, child) = self.metadata_access(Self::metadata_id(&ty, at)?, expr, at)?;
        if let Some(ty) = project {
            self.metadata_emit(M::Project(ty), at);
        }
        match key {
            MemberKey::Field(name) => {
                self.metadata_literal(name.into(), self.compiler.metadata_named("string"), at)?;
            }
            MemberKey::Index(index, ty) => {
                self.expr(index, Some(&Ty::Managed(ty)))?;
            }
        }
        self.metadata_emit(M::Index, at);
        Ok(Ty::Managed(child))
    }
    fn metadata_place(
        &mut self,
        target: &Expr,
        at: &Location,
        selectors: &mut Vec<PathStep<Selector>>,
    ) -> Result<(u16, TypeId), Diagnostic> {
        let parent = match &target.kind {
            E::Field(parent, _) | E::Index(parent, _) => parent,
            E::Name(name) if let Some(local) = self.find_local(name).filter(|l| l.mutable) => {
                return Ok((local.base, Self::metadata_id(&local.ty, at)?));
            }
            _ => return Err(at.error("assignment needs a mutable local")),
        };
        let (local, id) = self.metadata_place(parent, at, selectors)?;
        let (project, key, child) = self.metadata_access(id, target, at)?;
        if let Some(ty) = project {
            selectors.push(PathStep::Project(ty));
        }
        let key = match key {
            MemberKey::Field(name) => Selector::Field(name.into()),
            MemberKey::Index(index, ty) => {
                let ty = Ty::Managed(ty);
                self.expr(index, Some(&ty))?;
                let slot = self.reserve(&ty, at)?;
                self.emit(Op::StoreLocal(slot), at);
                Selector::Index(slot)
            }
        };
        selectors.push(PathStep::Member(key));
        Ok((local, child))
    }
    pub(super) fn metadata_assign(
        &mut self,
        target: &Expr,
        operator: &str,
        value: &Expr,
        at: &Location,
    ) -> Result<(), Diagnostic> {
        let mut selectors = Vec::new();
        let (local, id) = self.metadata_place(target, at, &mut selectors)?;
        let (load, store) = if selectors.is_empty() {
            (Op::LoadLocal(local), Op::StoreLocal(local))
        } else {
            let mut module = self.compiler.managed.as_ref().unwrap().borrow_mut();
            let path = module.paths.len() as u32;
            module.paths.push(selectors);
            (
                Op::Managed(M::ReadPath { local, path }),
                Op::Managed(M::WritePath { local, path }),
            )
        };
        self.assign_slot(&Ty::Managed(id), operator, value, load, store, at)
    }
    pub(super) fn metadata_record_literal(
        &mut self,
        name: &str,
        fields: &[(String, Expr)],
        at: &Location,
    ) -> Result<Ty, Diagnostic> {
        let ty = self
            .compiler
            .ty(self.source_module, &TypeRef::Named(name.into()), at)?;
        let id = Self::metadata_id(&ty, at)?;
        let declared = self.compiler.metadata_graph().fields(id);
        let mut seen = BTreeSet::new();
        for (name, value) in fields {
            if !seen.insert(name) {
                return Err(at.error("duplicate record field"));
            }
            let field = self.metadata_member(id, name, at)?;
            self.expr(value, Some(&Ty::Managed(field)))?;
        }
        if let Some(field) = declared.iter().find(|field| {
            !field.flatten
                && !field.optional
                && field.default.is_none()
                && !seen.contains(&field.name)
        }) {
            return Err(at.error(format!("missing field {:?}", field.name)));
        }
        let layout = {
            let mut m = self.compiler.managed.as_ref().unwrap().borrow_mut();
            let n = m.records.len();
            m.records
                .push(fields.iter().map(|(name, _)| name.clone()).collect());
            n as u32
        };
        self.metadata_emit(M::Record(layout), at);
        self.metadata_emit(M::Construct(id), at);
        Ok(ty)
    }
    pub(super) fn metadata_call(
        &mut self,
        name: &str,
        args: &[Expr],
        expected: Option<&Ty>,
        at: &Location,
    ) -> Result<Option<Ty>, Diagnostic> {
        if matches!(name, "Some" | "Option::Some") {
            if args.len() != 1 {
                return Err(at.error("Some requires one argument"));
            }
            let hint = match expected {
                Some(Ty::Managed(id)) => match self.compiler.metadata_get(*id) {
                    Shape::Option(inner) => Some(Ty::Managed(inner)),
                    _ => None,
                },
                _ => None,
            };
            let inner = self.expr(&args[0], hint.as_ref())?;
            let inner = Self::metadata_id(&inner, at)?;
            let id = self
                .compiler
                .metadata_shape(format!("option:{}", inner.0), Shape::Option(inner));
            return Ok(Some(Ty::Managed(id)));
        }
        for candidate in self.compiler.candidates(self.source_module, name) {
            if let Some(Ty::Managed(id)) =
                self.compiler
                    .qualified_type(self.source_module, &candidate, at)?
            {
                match self.compiler.metadata_get(id) {
                    Shape::Integer { .. }
                    | Shape::Float(_)
                    | Shape::Bool
                    | Shape::String
                    | Shape::Reference { .. }
                    | Shape::Json => {
                        if args.len() != 1 {
                            return Err(at.error("scalar conversion requires one argument"));
                        }
                        self.expr(&args[0], None)?;
                        self.metadata_emit(M::Check(id), at);
                        return Ok(Some(Ty::Managed(id)));
                    }
                    Shape::Variant { owner, index } => {
                        let payload = self
                            .compiler
                            .metadata_graph()
                            .variant(owner, index)
                            .unwrap()
                            .ty;
                        match self.compiler.metadata_get(payload) {
                            Shape::Unit if args.is_empty() => {
                                self.metadata_literal(serde_json::Value::Null, payload, at)?;
                            }
                            Shape::Tuple(fields) if fields.len() == args.len() => {
                                for (arg, ty) in args.iter().zip(&fields) {
                                    self.expr(arg, Some(&Ty::Managed(*ty)))?;
                                }
                                self.metadata_emit(M::List(array_length(args.len(), at)?), at);
                            }
                            _ if args.len() == 1 => {
                                self.expr(&args[0], Some(&Ty::Managed(payload)))?;
                            }
                            _ => return Err(at.error("constructor argument shape differs")),
                        }
                        self.metadata_emit(M::Construct(id), at);
                        return Ok(Some(Ty::Managed(id)));
                    }
                    _ => (),
                }
            }
            if candidate == "std::map::new" {
                if !args.is_empty() {
                    return Err(at.error("map::new takes no arguments"));
                }
                let Some(Ty::Managed(id)) = expected else {
                    return Err(at.error("map::new requires a typed context"));
                };
                if !matches!(self.compiler.metadata_get(*id), Shape::Map { .. }) {
                    return Err(at.error("map::new requires a map type"));
                }
                self.metadata_literal(serde_json::json!({}), *id, at)?;
                return Ok(Some(Ty::Managed(*id)));
            }
            use managed::Builtin::*;
            let Some(builtin) = managed::Builtin::resolve(&candidate) else {
                continue;
            };
            if args.len() != builtin.arguments() {
                return Err(at.error("wrong collection argument count"));
            }
            let collection_hint = matches!(builtin, Push | Insert | Remove)
                .then_some(expected)
                .flatten();
            let first = self.expr(&args[0], collection_hint)?;
            let first = Self::metadata_id(&first, at)?;
            let shape = self.compiler.metadata_get(first);
            let string = self.compiler.metadata_named("string");
            let integer = self.compiler.metadata_named("i64");
            let map = self.compiler.metadata_graph().map_type(first);
            let element = match &shape {
                Shape::List { element, .. } => Some(*element),
                _ => None,
            };
            let key = map.map(|(key, _)| key).unwrap_or(
                if matches!(shape, Shape::Record(_) | Shape::String) {
                    string
                } else {
                    integer
                },
            );
            let value = map.map(|(_, value)| value).or(element);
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
                        return Err(at.error("len requires a collection or string"));
                    }
                    integer
                }
                Keys | Values => {
                    let item = if builtin == Keys {
                        key
                    } else if let Some(value) = value {
                        value
                    } else {
                        let mut fields = self
                            .compiler
                            .metadata_graph()
                            .fields(first)
                            .into_iter()
                            .map(|field| field.ty);
                        let Some(first) = fields
                            .next()
                            .filter(|first| fields.all(|field| field == *first))
                        else {
                            return Err(at.error("record values require one field type"));
                        };
                        first
                    };
                    if map.is_none() && !matches!(shape, Shape::Record(_)) {
                        return Err(at.error("keys/values require a map or record"));
                    }
                    self.compiler.metadata_list(item)
                }
                Contains => {
                    let item = if map.is_some() || matches!(shape, Shape::Record(_) | Shape::String)
                    {
                        key
                    } else {
                        value.ok_or_else(|| at.error("contains requires a collection or string"))?
                    };
                    self.expr(&args[1], Some(&Ty::Managed(item)))?;
                    self.compiler.metadata_named("bool")
                }
                Push => {
                    if !matches!(shape, Shape::List { len: None, .. }) {
                        return Err(at.error("push requires a variable list"));
                    }
                    self.expr(&args[1], Some(&Ty::Managed(element.unwrap())))?;
                    first
                }
                Insert | Remove => {
                    if matches!(shape, Shape::List { len: Some(_), .. } | Shape::Tuple(_)) {
                        return Err(at.error("cannot resize fixed arrays or tuples"));
                    }
                    let value =
                        value.ok_or_else(|| at.error("insert/remove requires a map or list"))?;
                    self.expr(&args[1], Some(&Ty::Managed(key)))?;
                    if builtin == Insert {
                        self.expr(&args[2], Some(&Ty::Managed(value)))?;
                    }
                    first
                }
                Lowercase | Uppercase => {
                    self.compiler
                        .same(&Ty::Managed(string), &Ty::Managed(first), at)?;
                    string
                }
                Replace => {
                    self.compiler
                        .same(&Ty::Managed(string), &Ty::Managed(first), at)?;
                    for arg in &args[1..] {
                        self.expr(arg, Some(&Ty::Managed(string)))?;
                    }
                    string
                }
                Split => {
                    self.compiler
                        .same(&Ty::Managed(string), &Ty::Managed(first), at)?;
                    self.expr(&args[1], Some(&Ty::Managed(string)))?;
                    self.compiler.metadata_shape(
                        "list:string".into(),
                        Shape::List {
                            element: string,
                            len: None,
                        },
                    )
                }
                Join => {
                    if element != Some(string) {
                        return Err(at.error("join requires a list of strings"));
                    }
                    self.expr(&args[1], Some(&Ty::Managed(string)))?;
                    string
                }
                ToString => {
                    if !matches!(
                        shape,
                        Shape::String | Shape::Bool | Shape::Integer { .. } | Shape::Float(_)
                    ) {
                        return Err(at.error("to_string requires a scalar"));
                    }
                    string
                }
            };
            if builtin == Keys {
                self.metadata_emit(M::Keys(key), at);
            } else {
                self.metadata_emit(M::Builtin(builtin), at);
            }
            return Ok(Some(Ty::Managed(result)));
        }
        Ok(None)
    }
}
