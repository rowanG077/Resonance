//! The structural types of Rust asset documents and managed script values.
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TypeId(pub usize);

#[derive(Clone, Debug)]
pub struct Node {
    pub name: String,
    pub shape: Shape,
}

#[derive(Clone, Debug)]
pub enum Shape {
    Pending,
    Unit,
    Bool,
    Integer {
        signed: bool,
        bits: u8,
        nonzero: bool,
    },
    Float(u8),
    String,
    /// Deliberately dynamic Serde JSON values; typed documents never use this implicitly.
    Json,
    Option(TypeId),
    List {
        element: TypeId,
        len: Option<usize>,
    },
    Tuple(Vec<TypeId>),
    Map {
        key: TypeId,
        value: TypeId,
    },
    Record(Vec<Field>),
    Enum {
        tag: Tag,
        variants: Vec<Variant>,
    },
    Variant {
        owner: TypeId,
        index: usize,
    },
    Alias(TypeId),
    Reference {
        family: String,
    },
    /// String-valued fields can point to named assets while retaining ordinary
    /// string operations and assignments in patches.
    StringReference {
        string: TypeId,
        family: String,
    },
}

impl Shape {
    fn children(&self) -> Vec<TypeId> {
        match self {
            Shape::Option(id) | Shape::Alias(id) | Shape::StringReference { string: id, .. } => {
                vec![*id]
            }
            Shape::List { element, .. } => vec![*element],
            Shape::Tuple(items) => items.clone(),
            Shape::Map { key, value } => vec![*key, *value],
            Shape::Record(fields) => fields.iter().map(|field| field.ty).collect(),
            Shape::Enum { variants, .. } => variants.iter().map(|variant| variant.ty).collect(),
            Shape::Variant { owner, .. } => vec![*owner],
            _ => vec![],
        }
    }
}

#[derive(Clone, Debug)]
pub struct Field {
    pub name: String,
    pub ty: TypeId,
    pub optional: bool,
    pub flatten: bool,
    pub default: Option<Value>,
}

#[derive(Clone, Debug)]
pub struct Variant {
    pub name: String,
    pub wire: String,
    pub untagged: bool,
    pub ty: TypeId,
}

impl Variant {
    /// A case whose script name and serialized name are identical.
    pub fn named(name: &str, ty: TypeId) -> Self {
        Self {
            name: name.into(),
            wire: name.into(),
            untagged: false,
            ty,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Tag {
    External,
    Internal(String),
    Adjacent(String, String),
    Untagged,
}

pub trait AssetSchema {
    fn register(graph: &mut Graph) -> TypeId;
}

/// A custom Serde `with` module supplies the descriptor of its actual wire type.
pub trait Wire<T: ?Sized> {
    fn register(graph: &mut Graph) -> TypeId;
}

/// A Serde module with a fixed representation can name its actual Rust wire type.
impl<T: ?Sized, W: AssetSchema> Wire<T> for W {
    fn register(graph: &mut Graph) -> TypeId {
        W::register(graph)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Graph {
    nodes: Vec<Node>,
    names: BTreeMap<String, TypeId>,
    exports: BTreeMap<String, TypeId>,
    // A graph revision is immutable throughout a compile or VM operation.
    admission: std::sync::OnceLock<Result<(), String>>,
    errors: Vec<String>,
}

/// The resource family, resource key and serialized property path of a reference.
pub type ResourceReference = (String, String, String);

/// Keep the path on the call stack; only a discovered resource key needs a formatted string.
struct Traversal<'a, const COLLECT: bool, const COMPACT: bool = false> {
    path: &'a dyn std::fmt::Display,
    found: &'a mut Vec<ResourceReference>,
}

impl<'a, const COLLECT: bool, const COMPACT: bool> Traversal<'a, COLLECT, COMPACT> {
    fn root(found: &'a mut Vec<ResourceReference>) -> Self {
        Self { path: &"$", found }
    }

    fn member<R>(
        &mut self,
        suffix: std::fmt::Arguments<'_>,
        f: impl FnOnce(&mut Traversal<'_, COLLECT, COMPACT>) -> R,
    ) -> R {
        if COLLECT {
            f(&mut Traversal {
                path: &format_args!("{}{suffix}", self.path),
                found: self.found,
            })
        } else {
            f(self)
        }
    }

    fn reference(&mut self, family: &str, key: &str) {
        if COLLECT {
            self.found
                .push((family.into(), key.into(), self.path.to_string()));
        }
    }
}

impl Graph {
    /// Normalize an embedded document and collect references in canonical wire order.
    pub fn normalize_with_references(
        &self,
        root: TypeId,
        value: Value,
        enclosing_depth: usize,
    ) -> Result<(Value, Vec<ResourceReference>), String> {
        self.check()?;
        let mut found = Vec::new();
        let wire = self.normal_at(
            root,
            value,
            enclosing_depth,
            None,
            &mut Traversal::<true>::root(&mut found),
        )?;
        Ok((wire, found))
    }

    pub fn exports(&self) -> &BTreeMap<String, TypeId> {
        &self.exports
    }
    pub fn set_export(&mut self, name: String, id: TypeId) {
        self.admission.take();
        self.exports.insert(name, id);
    }
    pub fn register<T: AssetSchema + ?Sized>(&mut self) -> TypeId {
        T::register(self)
    }
    pub fn reserve(&mut self, name: impl Into<String>) -> TypeId {
        let name = name.into();
        if let Some(id) = self.names.get(&name) {
            return *id;
        }
        self.admission.take();
        let id = TypeId(self.nodes.len());
        self.nodes.push(Node {
            name: name.clone(),
            shape: Shape::Pending,
        });
        self.names.insert(name, id);
        id
    }
    pub fn define(&mut self, id: TypeId, shape: Shape) {
        self.admission.take();
        self.nodes[id.0].shape = shape;
    }
    pub fn declare<T: ?Sized>(&mut self, build: impl FnOnce(&mut Self) -> Shape) -> TypeId {
        let name = std::any::type_name::<T>();
        if let Some(id) = self.names.get(name) {
            return *id;
        }
        let id = self.reserve(name);
        let shape = build(self);
        self.define(id, shape);
        id
    }
    /// A closed set of Serde string labels used as script enum constructors.
    pub fn unit_enum<'a, T>(&mut self, names: impl IntoIterator<Item = &'a str>) -> TypeId {
        self.declare::<T>(|graph| {
            let unit = graph.register::<()>();
            Shape::Enum {
                tag: Tag::External,
                variants: names
                    .into_iter()
                    .map(|name| Variant::named(name, unit))
                    .collect(),
            }
        })
    }
    pub fn get(&self, id: TypeId) -> &Node {
        &self.nodes[id.0]
    }
    pub fn contains(&self, id: TypeId) -> bool {
        id.0 < self.nodes.len()
    }
    pub fn resolve_alias(&self, id: TypeId) -> TypeId {
        self.resolve_type::<false>(id)
    }
    fn resolve_type<const COLLECT: bool>(&self, mut id: TypeId) -> TypeId {
        for _ in 0..self.nodes.len() {
            match self.get(id).shape {
                Shape::Alias(next) => id = next,
                Shape::StringReference { string, .. } if !COLLECT => id = string,
                _ => return id,
            }
        }
        id
    }
    pub fn encode_default<T: Serialize>(&mut self, value: T) -> Value {
        self.serialized_default(serde_json::to_value(value))
    }
    pub fn serialized_default<E: std::fmt::Display>(&mut self, value: Result<Value, E>) -> Value {
        value.unwrap_or_else(|error| {
            self.admission.take();
            self.errors
                .push(format!("Rust default cannot be serialized: {error}"));
            Value::Null
        })
    }
    pub fn check(&self) -> Result<(), String> {
        self.admission
            .get_or_init(|| self.check_structure())
            .clone()
    }
    fn check_structure(&self) -> Result<(), String> {
        if let Some(error) = self.errors.first() {
            return Err(error.clone());
        }
        if let Some(node) = self
            .nodes
            .iter()
            .find(|node| matches!(node.shape, Shape::Pending))
        {
            return Err(format!("incomplete type {}", node.name));
        }
        if self.exports.values().any(|id| !self.contains(*id)) {
            return Err("invalid exported type".into());
        }
        for node in &self.nodes {
            match node.shape {
                Shape::Integer { bits, .. } if !(1..=64).contains(&bits) => {
                    return Err("invalid integer width".into());
                }
                Shape::Float(bits) if ![32, 64].contains(&bits) => {
                    return Err("invalid float width".into());
                }
                _ => {}
            }
            if node.shape.children().iter().any(|id| !self.contains(*id)) {
                return Err(format!("invalid child type in {}", node.name));
            }
            if let Shape::StringReference { string, .. } = node.shape
                && !matches!(self.get(string).shape, Shape::String)
            {
                return Err(format!("invalid string reference in {}", node.name));
            }
        }
        for index in 0..self.nodes.len() {
            let mut id = TypeId(index);
            let mut seen = BTreeSet::new();
            loop {
                if !seen.insert(id) {
                    return Err(format!("cyclic alias or constructor {}", self.get(id).name));
                }
                match self.get(id).shape {
                    Shape::Alias(next) | Shape::Variant { owner: next, .. } => id = next,
                    _ => break,
                }
            }
        }
        for node in &self.nodes {
            if let Shape::Variant { owner, index } = node.shape
                && self.variant(owner, index).is_none()
            {
                return Err(format!("invalid constructor {}", node.name));
            }
        }
        Ok(())
    }
    pub fn alias(&mut self, name: impl Into<String>, id: TypeId) -> Result<(), String> {
        let name = name.into();
        if self.exports.get(&name).is_some_and(|old| *old != id) {
            return Err(format!("ambiguous type {name}"));
        }
        self.set_export(name, id);
        Ok(())
    }
    /// Supporting declarations and enum constructors come from this same graph.
    pub fn export(&mut self, name: &str, root: TypeId) -> Result<(), String> {
        self.alias(name, root)?;
        let mut seen = BTreeSet::new();
        let mut pending = vec![root];
        let mut short = BTreeMap::<String, Option<TypeId>>::new();
        while let Some(id) = pending.pop() {
            if !seen.insert(id) {
                continue;
            }
            let node = self.get(id);
            pending.extend(self.children(id));
            if node.name.ends_with("::payload") {
                continue;
            }
            if matches!(
                node.shape,
                Shape::Record(_) | Shape::Enum { .. } | Shape::Alias(_)
            ) {
                let declaration = node
                    .name
                    .split('<')
                    .next()
                    .unwrap()
                    .rsplit("::")
                    .next()
                    .unwrap();
                short
                    .entry(declaration.into())
                    .and_modify(|old| {
                        if *old != Some(id) {
                            *old = None;
                        }
                    })
                    .or_insert(Some(id));
                let canonical = node
                    .name
                    .split('<')
                    .next()
                    .unwrap()
                    .split_once("::")
                    .map_or(node.name.as_str(), |(_, name)| name);
                if !node.name.contains('<') {
                    self.alias(format!("assets::{canonical}"), id)?;
                }
            }
            if id == root {
                self.export_constructors(name, id, &mut BTreeSet::new())?;
            }
        }
        for (declaration, id) in short {
            if let Some(id) = id {
                let prefix = format!("{name}::{declaration}");
                // Enum constructors own their namespace. A same-named payload
                // type remains available through its qualified Rust type path.
                if self.exports.get(&prefix).is_some_and(|existing| {
                    matches!(self.get(*existing).shape, Shape::Variant { .. })
                }) {
                    continue;
                }
                self.alias(&prefix, id)?;
                self.export_constructors(&prefix, id, &mut BTreeSet::new())?;
            }
        }
        Ok(())
    }
    fn export_constructors(
        &mut self,
        prefix: &str,
        owner: TypeId,
        seen: &mut BTreeSet<TypeId>,
    ) -> Result<(), String> {
        let Some(enum_id) = self.enum_owner(owner) else {
            return Ok(());
        };
        if !seen.insert(enum_id) {
            return Ok(());
        }
        let Shape::Enum { variants, .. } = self.get(enum_id).shape.clone() else {
            unreachable!()
        };
        for (index, variant) in variants.iter().enumerate() {
            let constructor = self.reserve(format!(
                "{}::{}::constructor",
                self.get(owner).name,
                variant.name
            ));
            self.define(constructor, Shape::Variant { owner, index });
            let name = format!("{prefix}::{}", variant.name);
            self.alias(&name, constructor)?;
            self.export_constructors(&name, constructor, seen)?;
        }
        seen.remove(&enum_id);
        Ok(())
    }
    pub fn children(&self, id: TypeId) -> Vec<TypeId> {
        match &self.get(id).shape {
            Shape::Variant { owner, index } => vec![self.variant(*owner, *index).unwrap().ty],
            shape => shape.children(),
        }
    }
    pub fn field(&self, id: TypeId, name: &str) -> Option<Field> {
        self.fields(id).into_iter().find(|field| field.name == name)
    }
    pub fn fields(&self, id: TypeId) -> Vec<Field> {
        match &self.get(self.resolve_alias(id)).shape {
            Shape::Record(fields) => fields
                .iter()
                .flat_map(|field| {
                    if field.flatten {
                        self.fields(field.ty)
                    } else {
                        vec![field.clone()]
                    }
                })
                .collect(),
            Shape::Variant { owner, index } => {
                let mut fields = self.fields(*owner);
                if let Some(variant) = self.variant(*owner, *index) {
                    if matches!(
                        self.get(self.resolve_alias(variant.ty)).shape,
                        Shape::Record(_)
                    ) {
                        fields.extend(self.fields(variant.ty));
                    } else if !matches!(self.get(self.resolve_alias(variant.ty)).shape, Shape::Unit)
                        && self.resolve_alias(*owner) != self.enum_owner(*owner).unwrap()
                    {
                        fields.push(Field {
                            name: self.payload_key(*owner, *index).to_owned(),
                            ty: variant.ty,
                            optional: false,
                            flatten: false,
                            default: None,
                        });
                    }
                }
                fields
            }
            _ => vec![],
        }
    }
    fn payload_key(&self, owner: TypeId, index: usize) -> &str {
        let enum_id = self.enum_owner(owner).unwrap();
        let variant = self.variant(owner, index).unwrap();
        match &self.get(enum_id).shape {
            Shape::Enum {
                tag: Tag::Adjacent(_, content),
                ..
            } if !variant.untagged => content,
            _ => &variant.wire,
        }
    }
    fn enum_owner(&self, id: TypeId) -> Option<TypeId> {
        let id = self.resolve_alias(id);
        match &self.get(id).shape {
            Shape::Enum { .. } => Some(id),
            Shape::Record(fields) => {
                let mut enums = fields
                    .iter()
                    .filter(|field| field.flatten)
                    .filter_map(|field| {
                        let ty = self.resolve_alias(field.ty);
                        matches!(self.get(ty).shape, Shape::Enum { .. }).then_some(ty)
                    });
                let first = enums.next()?;
                enums.next().is_none().then_some(first)
            }
            Shape::Variant { owner, index } => {
                let payload = self.resolve_alias(self.variant(*owner, *index)?.ty);
                matches!(self.get(payload).shape, Shape::Record(_))
                    .then(|| self.enum_owner(payload))
                    .flatten()
            }
            _ => None,
        }
    }
    pub fn variants(&self, id: TypeId) -> Option<&[Variant]> {
        let Shape::Enum { variants, .. } = &self.get(self.enum_owner(id)?).shape else {
            return None;
        };
        Some(variants)
    }
    pub fn variant(&self, id: TypeId, index: usize) -> Option<&Variant> {
        self.variants(id)?.get(index)
    }
    pub fn element(&self, id: TypeId) -> Option<TypeId> {
        match self.get(self.resolve_alias(id)).shape {
            Shape::List { element, .. } => Some(element),
            _ => None,
        }
    }
    /// Infer array element context only when the declared wire has one matching array shape.
    pub fn array_hint(&self, id: TypeId, len: usize) -> Option<TypeId> {
        fn collect(
            g: &Graph,
            id: TypeId,
            len: usize,
            seen: &mut BTreeSet<TypeId>,
            found: &mut BTreeSet<TypeId>,
        ) {
            let id = g.resolve_alias(id);
            if !seen.insert(id) {
                return;
            }
            match &g.get(id).shape {
                Shape::List { len: size, .. } if size.is_none_or(|size| size == len) => {
                    found.insert(id);
                }
                Shape::Tuple(items) if items.len() == len => {
                    found.insert(id);
                }
                Shape::Option(inner) => collect(g, *inner, len, seen, found),
                Shape::Enum { tag, variants } => {
                    for variant in variants
                        .iter()
                        .filter(|variant| matches!(tag, Tag::Untagged) || variant.untagged)
                    {
                        collect(g, variant.ty, len, seen, found);
                    }
                }
                _ => {}
            }
        }
        let mut found = BTreeSet::new();
        collect(self, id, len, &mut BTreeSet::new(), &mut found);
        (found.len() == 1).then(|| *found.first().unwrap())
    }
    pub fn map_key(&self, id: TypeId) -> Option<TypeId> {
        self.map_type(id).map(|(key, _)| key)
    }
    pub fn map_type(&self, id: TypeId) -> Option<(TypeId, TypeId)> {
        match &self.get(self.resolve_alias(id)).shape {
            Shape::Map { key, value } => Some((*key, *value)),
            Shape::Record(fields) => fields
                .iter()
                .filter(|field| field.flatten)
                .find_map(|field| self.map_type(field.ty)),
            _ => None,
        }
    }
    pub fn assignable(&self, target: TypeId, mut source: TypeId) -> bool {
        let target = self.resolve_alias(target);
        if matches!(self.get(target).shape, Shape::Json) {
            return true;
        }
        for _ in 0..self.nodes.len() {
            source = self.resolve_alias(source);
            if target == source {
                return true;
            }
            match self.get(source).shape {
                Shape::Variant { owner, .. } => source = owner,
                _ => return false,
            }
        }
        false
    }
    pub fn decode_key(&self, ty: TypeId, text: &str) -> Result<Value, String> {
        let value = match self.get(self.resolve_alias(ty)).shape {
            Shape::Integer { signed: true, .. } => text
                .parse::<i64>()
                .ok()
                .filter(|n| n.to_string() == text)
                .map(Value::from),
            Shape::Integer { signed: false, .. } => text
                .parse::<u64>()
                .ok()
                .filter(|n| n.to_string() == text)
                .map(Value::from),
            Shape::Bool => match text {
                "true" => Some(Value::Bool(true)),
                "false" => Some(Value::Bool(false)),
                _ => None,
            },
            Shape::String | Shape::Reference { .. } => Some(Value::String(text.into())),
            Shape::Enum {
                tag: Tag::External,
                ref variants,
            } if variants.iter().any(|variant| {
                variant.wire == text
                    && matches!(self.get(self.resolve_alias(variant.ty)).shape, Shape::Unit)
            }) =>
            {
                Some(Value::String(text.into()))
            }
            _ => None,
        }
        .ok_or_else(|| format!("invalid map key {text:?}"))?;
        self.normal(ty, value, 0)
    }
    pub fn encode_key(&self, ty: TypeId, value: &Value) -> Result<String, String> {
        Self::key_text(self.normal(ty, value.clone(), 0)?)
    }
    fn key_text(value: Value) -> Result<String, String> {
        match value {
            Value::String(value) => Ok(value),
            Value::Bool(value) => Ok(value.to_string()),
            Value::Number(value) => Ok(value.to_string()),
            _ => Err("map keys must be strings, integers or booleans".into()),
        }
    }
    pub fn validate(&self, root: TypeId, value: &Value) -> Result<(), String> {
        self.normalize(root, value.clone()).map(|_| ())
    }
    pub fn checked(&self) -> Result<&Self, String> {
        self.check()?;
        Ok(self)
    }
    pub fn normalize(&self, root: TypeId, value: Value) -> Result<Value, String> {
        self.check()?;
        self.normal(root, value, 0)
            .map_err(|error| format!("{}: {error}", self.get(root).name))
    }
    /// Omit record fields matching their serialized Rust defaults. Callers must
    /// check the result against the original when untagged cases can overlap.
    pub fn omit_defaults(&self, root: TypeId, value: Value) -> Result<Value, String> {
        self.check()?;
        self.normal_at(
            root,
            value,
            0,
            None,
            &mut Traversal::<false, true>::root(&mut Vec::new()),
        )
    }
    fn normal(&self, id: TypeId, value: Value, depth: usize) -> Result<Value, String> {
        self.normal_at(
            id,
            value,
            depth,
            None,
            &mut Traversal::<false>::root(&mut Vec::new()),
        )
    }
    fn normal_at<const COLLECT: bool, const COMPACT: bool>(
        &self,
        id: TypeId,
        value: Value,
        depth: usize,
        unused: Option<&mut Map<String, Value>>,
        refs: &mut Traversal<'_, COLLECT, COMPACT>,
    ) -> Result<Value, String> {
        if depth > 128 {
            return Err("asset nesting exceeds 128 levels".into());
        }
        let id = self.resolve_type::<COLLECT>(id);
        let fail = || format!("expected {}", self.get(id).name);
        Ok(match &self.get(id).shape {
            Shape::Json => value,
            Shape::Unit if value.is_null() => value,
            Shape::Bool if value.is_boolean() => value,
            Shape::String if value.is_string() => value,
            Shape::Reference { family } | Shape::StringReference { family, .. } => {
                refs.reference(family, value.as_str().ok_or_else(fail)?);
                value
            }
            Shape::Integer {
                signed,
                bits,
                nonzero,
            } => {
                let valid = if *signed {
                    value.as_i64().is_some_and(|n| {
                        *bits == 64
                            || (-(1_i64 << (*bits - 1))..(1_i64 << (*bits - 1))).contains(&n)
                    })
                } else {
                    value
                        .as_u64()
                        .is_some_and(|n| *bits == 64 || n < (1_u64 << bits))
                };
                if !valid || (*nonzero && (value.as_u64() == Some(0) || value.as_i64() == Some(0)))
                {
                    return Err(fail());
                }
                value
            }
            Shape::Float(bits) => {
                let number = value.as_f64().ok_or_else(fail)?;
                let number = if *bits == 32 {
                    f64::from(number as f32)
                } else {
                    number
                };
                Value::Number(serde_json::Number::from_f64(number).ok_or_else(fail)?)
            }
            Shape::Option(inner) => {
                if value.is_null() {
                    value
                } else {
                    self.normal_at(*inner, value, depth + 1, unused, refs)?
                }
            }
            array @ (Shape::List { .. } | Shape::Tuple(_)) => {
                let Value::Array(values) = value else {
                    return Err(fail());
                };
                // A list repeats its element type; a tuple supplies one type per slot.
                let types = match array {
                    Shape::List { element, len } if len.is_none_or(|n| n == values.len()) => {
                        std::slice::from_ref(element)
                    }
                    Shape::Tuple(types) if types.len() == values.len() => types.as_slice(),
                    _ => return Err(fail()),
                };
                Value::Array(
                    values
                        .into_iter()
                        .zip(types.iter().cycle())
                        .enumerate()
                        .map(|(i, (value, ty))| {
                            refs.member(format_args!("[{i}]"), |child| {
                                self.normal_at(*ty, value, depth + 1, None, child)
                            })
                            .map_err(|e| format!("[{i}]: {e}"))
                        })
                        .collect::<Result<_, _>>()?,
                )
            }
            Shape::Map { key, value: ty } => {
                let Value::Object(values) = value else {
                    return Err(fail());
                };
                let mut result = Map::new();
                let key_shape = COLLECT.then(|| &self.get(self.resolve_type::<true>(*key)).shape);
                for (wire, value) in values {
                    let name = Self::key_text(self.decode_key(*key, &wire)?)?;
                    let value = refs
                        .member(format_args!("[{name:?}]"), |child| {
                            if let Some(
                                Shape::Reference { family } | Shape::StringReference { family, .. },
                            ) = key_shape
                            {
                                child.reference(family, &name);
                            }
                            self.normal_at(*ty, value, depth + 1, None, child)
                        })
                        .map_err(|e| format!("[{wire:?}]: {e}"))?;
                    if result.insert(name.clone(), value).is_some() {
                        return Err(format!("duplicate map key {name:?}"));
                    }
                }
                Value::Object(result)
            }
            Shape::Record(fields) => {
                let Value::Object(mut rest) = value else {
                    return Err(fail());
                };
                let mut result = Map::new();
                for field in fields.iter().filter(|f| !f.flatten) {
                    let value = rest.remove(&field.name).or_else(|| field.default.clone());
                    if let Some(value) = value {
                        let value = refs
                            .member(format_args!("[{:?}]", field.name), |child| {
                                self.normal_at(field.ty, value, depth + 1, None, child)
                            })
                            .map_err(|e| format!("[{:?}]: {e}", field.name))?;
                        if !COMPACT || field.default.as_ref() != Some(&value) {
                            result.insert(field.name.clone(), value);
                        }
                    } else if !field.optional {
                        return Err(format!("missing field {:?}", field.name));
                    }
                }
                for field in fields.iter().filter(|f| f.flatten) {
                    let input = Value::Object(std::mem::take(&mut rest));
                    let Value::Object(flattened) =
                        self.normal_at(field.ty, input, depth + 1, Some(&mut rest), refs)?
                    else {
                        return Err("flatten requires a record or map".into());
                    };
                    for (key, value) in flattened {
                        if result.insert(key.clone(), value).is_some() {
                            return Err(format!("duplicate flattened field {key:?}"));
                        }
                    }
                }
                if let Some(unused) = unused {
                    *unused = rest;
                } else if let Some(key) = rest.keys().next() {
                    return Err(format!("unknown field {key:?}"));
                }
                Value::Object(result)
            }
            Shape::Enum { .. } => {
                let (index, payload) = self.decode_enum(id, value, depth, unused, refs)?;
                self.wrap(id, index, payload)?
            }
            Shape::Variant { owner, index } => {
                let (selected, _) = self.deconstruct(*owner, &value)?;
                if selected != *index {
                    return Err("value has a different enum variant".into());
                }
                self.normal_at(*owner, value, depth + 1, unused, refs)?
            }
            _ => return Err(fail()),
        })
    }
    pub fn construct(&self, id: TypeId, payload: Value) -> Result<Value, String> {
        match self.get(self.resolve_alias(id)).shape {
            Shape::Variant { owner, index } => self.construct_variant(owner, index, payload, 0),
            _ => self.normalize(id, payload),
        }
    }
    fn take_record_fields(
        &self,
        owner: TypeId,
        fields: &mut Map<String, Value>,
    ) -> Map<String, Value> {
        self.fields(owner)
            .into_iter()
            .filter_map(|field| fields.remove(&field.name).map(|value| (field.name, value)))
            .collect()
    }
    fn construct_variant(
        &self,
        owner: TypeId,
        index: usize,
        value: Value,
        depth: usize,
    ) -> Result<Value, String> {
        let owner = self.resolve_alias(owner);
        let enum_id = self.enum_owner(owner).ok_or("not an enum constructor")?;
        if enum_id != owner {
            let Value::Object(mut payload) = value else {
                return Err("record constructor requires fields".into());
            };
            let ordinary = self.take_record_fields(owner, &mut payload);
            let variant = self.variant(owner, index).ok_or("unknown variant")?;
            let value = if matches!(
                self.get(self.resolve_alias(variant.ty)).shape,
                Shape::Record(_)
            ) {
                Value::Object(payload)
            } else {
                let value = payload
                    .remove(self.payload_key(owner, index))
                    .unwrap_or(Value::Null);
                if !payload.is_empty() {
                    return Err("unknown variant constructor field".into());
                }
                value
            };
            let Value::Object(mut wire) =
                self.construct_variant(enum_id, index, value, depth + 1)?
            else {
                return Err("flattened enum must serialize as a record".into());
            };
            wire.extend(ordinary);
            return if matches!(self.get(owner).shape, Shape::Variant { .. }) {
                self.construct(owner, Value::Object(wire))
            } else {
                self.normal(owner, Value::Object(wire), depth + 1)
            };
        }
        let variant = self.variant(owner, index).ok_or("unknown variant")?;
        let value = if matches!(self.get(self.resolve_alias(variant.ty)).shape, Shape::Unit)
            && value.as_object().is_some_and(Map::is_empty)
        {
            Value::Null
        } else {
            value
        };
        let payload = self.normal(variant.ty, value, depth + 1)?;
        self.wrap(owner, index, payload)
    }
    /// Project a constructor view without discarding its actual Serde owner value.
    pub fn project(&self, ty: TypeId, wire: &Value) -> Result<Value, String> {
        if let Shape::Variant { owner, index } = self.get(self.resolve_alias(ty)).shape {
            let (selected, payload) = self.deconstruct(owner, wire)?;
            if selected != index {
                return Err("value has a different enum variant".into());
            }
            Ok(payload)
        } else {
            Ok(wire.clone())
        }
    }
    pub fn deconstruct(&self, owner: TypeId, wire: &Value) -> Result<(usize, Value), String> {
        let owner = self.resolve_alias(owner);
        let enum_id = self.enum_owner(owner).ok_or("expected enum value")?;
        let mut source = self.project(owner, wire)?;
        let mut found = Vec::new();
        let mut refs = Traversal::<false>::root(&mut found);
        if owner == enum_id {
            return self.decode_enum(enum_id, source, 0, None, &mut refs);
        }
        let common = self.take_record_fields(
            owner,
            source.as_object_mut().ok_or("expected flattened record")?,
        );
        let (index, payload) =
            self.decode_enum(enum_id, source, 0, Some(&mut Map::new()), &mut refs)?;
        let variant = self.variant(owner, index).unwrap();
        let mut values = if matches!(
            self.get(self.resolve_alias(variant.ty)).shape,
            Shape::Record(_)
        ) {
            payload.as_object().cloned().unwrap_or_default()
        } else if matches!(self.get(self.resolve_alias(variant.ty)).shape, Shape::Unit) {
            Map::new()
        } else {
            [(self.payload_key(owner, index).into(), payload)]
                .into_iter()
                .collect()
        };
        values.extend(common);
        Ok((index, Value::Object(values)))
    }
    fn decode_enum<const COLLECT: bool, const COMPACT: bool>(
        &self,
        owner: TypeId,
        value: Value,
        depth: usize,
        unused: Option<&mut Map<String, Value>>,
        refs: &mut Traversal<'_, COLLECT, COMPACT>,
    ) -> Result<(usize, Value), String> {
        let Shape::Enum { tag, variants } = &self.get(owner).shape else {
            return Err("expected enum".into());
        };
        let tagged = |value: Value,
                      mut unused: Option<&mut Map<String, Value>>,
                      refs: &mut Traversal<'_, COLLECT, COMPACT>| {
            let find = |label: &str| {
                variants
                    .iter()
                    .position(|variant| !variant.untagged && variant.wire == label)
            };
            let selected =
                |label: &str| find(label).ok_or_else(|| format!("unknown variant {label:?}"));
            let unit = |index: usize| {
                matches!(
                    self.get(self.resolve_alias(variants[index].ty)).shape,
                    Shape::Unit
                )
            };
            let (index, payload) = match tag {
                Tag::External => match value {
                    Value::String(label) => (selected(&label)?, Value::Null),
                    Value::Object(mut fields) if fields.len() == 1 || unused.is_some() => {
                        let (index, label) = fields
                            .keys()
                            .find_map(|label| Some((find(label)?, label.clone())))
                            .ok_or("missing enum variant")?;
                        let payload = fields.remove(&label).unwrap();
                        if let Some(rest) = unused.as_deref_mut() {
                            *rest = fields;
                        }
                        (index, payload)
                    }
                    _ => return Err("expected enum label or one variant field".into()),
                },
                Tag::Internal(key) | Tag::Adjacent(key, _) => {
                    let Value::Object(mut fields) = value else {
                        return Err("expected tagged enum record".into());
                    };
                    let label = fields.remove(key).ok_or("missing enum tag")?;
                    let index = selected(label.as_str().ok_or("missing enum tag")?)?;
                    let payload = if let Tag::Adjacent(_, content) = tag {
                        let payload = fields.remove(content).unwrap_or(Value::Null);
                        if let Some(rest) = unused.as_deref_mut() {
                            *rest = fields;
                        } else if !fields.is_empty() {
                            return Err("unknown adjacent enum field".into());
                        }
                        payload
                    } else if unit(index) {
                        if let Some(rest) = unused.as_deref_mut() {
                            *rest = fields;
                        } else if !fields.is_empty() {
                            return Err("unit variant has a payload".into());
                        }
                        Value::Null
                    } else {
                        Value::Object(fields)
                    };
                    (index, payload)
                }
                Tag::Untagged => unreachable!(),
            };
            // Only internally tagged payloads share their object with sibling fields.
            let sibling_fields = unused.filter(|_| matches!(tag, Tag::Internal(_)));
            if unit(index) && !payload.is_null() {
                return Err("unit variant has a payload".into());
            }
            let variant = &variants[index];
            let normalize = |child: &mut Traversal<'_, COLLECT, COMPACT>| {
                self.normal_at(variant.ty, payload, depth + 1, sibling_fields, child)
            };
            let payload = match tag {
                Tag::External => refs.member(format_args!("[{:?}]", variant.wire), normalize),
                Tag::Adjacent(_, content) => refs.member(format_args!("[{content:?}]"), normalize),
                _ => normalize(refs),
            }?;
            Ok((index, payload))
        };
        if !matches!(tag, Tag::Untagged) && !variants.iter().any(|v| v.untagged) {
            return tagged(value, unused, refs);
        }
        let select = |value: &Value,
                      mut unused: Option<&mut Map<String, Value>>,
                      refs: &mut Traversal<'_, COLLECT, COMPACT>| {
            let start = refs.found.len();
            let error = if matches!(tag, Tag::Untagged) {
                format!("no matching variant of {}", self.get(owner).name)
            } else {
                match tagged(value.clone(), unused.as_deref_mut(), refs) {
                    Ok(decoded) => return Ok(decoded),
                    Err(error) => error,
                }
            };
            for (index, variant) in variants.iter().enumerate() {
                if matches!(tag, Tag::Untagged) || variant.untagged {
                    if COLLECT {
                        refs.found.truncate(start);
                    }
                    if let Some(rest) = unused.as_deref_mut() {
                        rest.clear();
                    }
                    if let Ok(payload) = self.normal_at(
                        variant.ty,
                        value.clone(),
                        depth + 1,
                        unused.as_deref_mut(),
                        refs,
                    ) {
                        return Ok((index, payload));
                    }
                }
            }
            Err(error)
        };
        let start = refs.found.len();
        let (index, payload) = select(&value, unused, refs)?;
        // A default can make an earlier case match the canonical wire.
        // Only this changed, ambiguous payload needs its reference ownership resolved again.
        if COLLECT
            && (variants[index].untagged || (matches!(tag, Tag::Untagged) && index > 0))
            && payload != value
        {
            refs.found.truncate(start);
            select(&payload, None, refs)?;
        }
        Ok((index, payload))
    }
    fn wrap(&self, owner: TypeId, index: usize, payload: Value) -> Result<Value, String> {
        let Shape::Enum { tag, variants } = &self.get(owner).shape else {
            return Err("not an enum".into());
        };
        let variant = &variants[index];
        if variant.untagged {
            return Ok(payload);
        }
        Ok(match tag {
            Tag::Untagged => payload,
            Tag::External
                if matches!(self.get(self.resolve_alias(variant.ty)).shape, Shape::Unit) =>
            {
                Value::String(variant.wire.clone())
            }
            Tag::External => Value::Object([(variant.wire.clone(), payload)].into_iter().collect()),
            Tag::Internal(tag) => {
                let mut fields = match payload {
                    Value::Null => Map::new(),
                    Value::Object(fields) => fields,
                    _ => return Err("internally tagged payload must be a record".into()),
                };
                fields.insert(tag.clone(), Value::String(variant.wire.clone()));
                Value::Object(fields)
            }
            Tag::Adjacent(tag, _)
                if matches!(self.get(self.resolve_alias(variant.ty)).shape, Shape::Unit) =>
            {
                Value::Object(
                    [(tag.clone(), Value::String(variant.wire.clone()))]
                        .into_iter()
                        .collect(),
                )
            }
            Tag::Adjacent(tag, content) => Value::Object(
                [
                    (tag.clone(), Value::String(variant.wire.clone())),
                    (content.clone(), payload),
                ]
                .into_iter()
                .collect(),
            ),
        })
    }
}

macro_rules! scalar {
    ($($ty:ty => $shape:expr),* $(,)?) => {$(impl AssetSchema for $ty { fn register(g:&mut Graph)->TypeId { g.declare::<Self>(|_|$shape) } })*};
}
scalar! {()=>Shape::Unit,bool=>Shape::Bool,String=>Shape::String,str=>Shape::String,Value=>Shape::Json,f32=>Shape::Float(32),f64=>Shape::Float(64)}
impl AssetSchema for Map<String, Value> {
    fn register(g: &mut Graph) -> TypeId {
        g.declare::<Self>(|g| Shape::Map {
            key: g.register::<String>(),
            value: g.register::<Value>(),
        })
    }
}
macro_rules! integers {
    ($signed:expr;$($ty:ty),*) => {$(impl AssetSchema for $ty {fn register(g:&mut Graph)->TypeId{g.declare::<Self>(|_|Shape::Integer{signed:$signed,bits:<$ty>::BITS as u8,nonzero:false})}})*};
}
integers!(true;i8,i16,i32,i64,isize);
integers!(false;u8,u16,u32,u64,usize);
macro_rules! nonzero_integers {
    ($signed:expr; $($ty:ty => $bits:expr),* $(,)?) => {$(impl AssetSchema for $ty {
        fn register(g: &mut Graph) -> TypeId { g.declare::<Self>(|_| Shape::Integer { signed: $signed, bits: $bits, nonzero: true }) }
    })*};
}
nonzero_integers!(false; std::num::NonZeroU8=>8, std::num::NonZeroU16=>16, std::num::NonZeroU32=>32, std::num::NonZeroU64=>64, std::num::NonZeroUsize=>usize::BITS as u8);
nonzero_integers!(true; std::num::NonZeroI8=>8, std::num::NonZeroI16=>16, std::num::NonZeroI32=>32, std::num::NonZeroI64=>64, std::num::NonZeroIsize=>isize::BITS as u8);
impl<T: AssetSchema> AssetSchema for Option<T> {
    fn register(g: &mut Graph) -> TypeId {
        g.declare::<Self>(|g| Shape::Option(T::register(g)))
    }
}
macro_rules! ranges {
    ($($range:ident),*) => {$(impl<T: AssetSchema> AssetSchema for std::ops::$range<T> {
        fn register(g: &mut Graph) -> TypeId {
            g.declare::<Self>(|g| {
                let ty = g.register::<T>();
                Shape::Record(["start", "end"].into_iter().map(|name| Field {
                    name: name.into(), ty, optional: false, flatten: false, default: None
                }).collect())
            })
        }
    })*};
}
ranges!(Range, RangeInclusive);
impl<T: AssetSchema> AssetSchema for Vec<T> {
    fn register(g: &mut Graph) -> TypeId {
        g.declare::<Self>(|g| Shape::List {
            element: T::register(g),
            len: None,
        })
    }
}
impl<T: AssetSchema> AssetSchema for BTreeSet<T> {
    fn register(g: &mut Graph) -> TypeId {
        g.declare::<Self>(|g| Shape::List {
            element: T::register(g),
            len: None,
        })
    }
}
impl<T: AssetSchema, const N: usize> AssetSchema for [T; N] {
    fn register(g: &mut Graph) -> TypeId {
        g.declare::<Self>(|g| Shape::List {
            element: T::register(g),
            len: Some(N),
        })
    }
}
impl<K: AssetSchema, V: AssetSchema> AssetSchema for BTreeMap<K, V> {
    fn register(g: &mut Graph) -> TypeId {
        g.declare::<Self>(|g| Shape::Map {
            key: K::register(g),
            value: V::register(g),
        })
    }
}
impl<T: AssetSchema + ?Sized> AssetSchema for Box<T> {
    fn register(g: &mut Graph) -> TypeId {
        T::register(g)
    }
}
impl<T: AssetSchema + ?Sized> AssetSchema for std::sync::Arc<T> {
    fn register(g: &mut Graph) -> TypeId {
        T::register(g)
    }
}
macro_rules! tuples {($(($($t:ident),+)),*)=>{$(impl<$($t:AssetSchema),+>AssetSchema for($($t,)+){fn register(g:&mut Graph)->TypeId{g.declare::<Self>(|g|Shape::Tuple(vec![$($t::register(g)),+]))}})*};}
tuples!((A), (A, B), (A, B, C), (A, B, C, D));

fn known_enum<T: symphonia_constants::KnownId + Serialize>(graph: &mut Graph) -> Shape {
    let unit = graph.register::<()>();
    let variants = T::ALL
        .iter()
        .map(|value| {
            let wire = graph.encode_default(value);
            let wire = wire.as_str().map(str::to_owned).unwrap_or_else(|| {
                graph
                    .errors
                    .push(format!("{} is not a string Serde enum", T::TYPE_NAME));
                String::new()
            });
            Variant {
                name: value.name().into(),
                wire,
                untagged: false,
                ty: unit,
            }
        })
        .collect();
    Shape::Enum {
        tag: Tag::External,
        variants,
    }
}
macro_rules! known_enums {
    ($($ty:ty),* $(,)?) => {$(impl AssetSchema for $ty {
        fn register(graph: &mut Graph) -> TypeId {
            graph.declare::<Self>(known_enum::<Self>)
        }
    })*};
}
impl AssetSchema for symphonia_constants::EquipmentClass {
    fn register(graph: &mut Graph) -> TypeId {
        graph.register::<u8>()
    }
}

impl AssetSchema for symphonia_constants::ItemCategory {
    fn register(graph: &mut Graph) -> TypeId {
        graph.unit_enum::<Self>(Self::ALL.map(|category| category.resource_name().unwrap()))
    }
}

known_enums!(
    symphonia_constants::WorldId,
    symphonia_constants::MountId,
    symphonia_constants::PartyCharacterId,
    symphonia_constants::WorldInteraction
);
