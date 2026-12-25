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
    /// Optional content can retain malformed JSON until the consumer decides
    /// how to recover. When known, keep its intended type for authoring tools.
    Json(Option<TypeId>),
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
        family: &'static str,
    },
    /// A named link keeps its underlying string or typed resource key in
    /// patches. Final admission can require a narrower resource role.
    StringReference {
        string: TypeId,
        family: &'static str,
    },
}

impl Shape {
    fn children(&self) -> Vec<TypeId> {
        match self {
            Shape::Json(Some(id))
            | Shape::Option(id)
            | Shape::Alias(id)
            | Shape::StringReference { string: id, .. } => {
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

impl Field {
    fn needs_value(&self) -> bool {
        !self.optional && !self.flatten && self.default.is_none()
    }

    pub fn required(name: String, ty: TypeId) -> Self {
        Self {
            name,
            ty,
            optional: false,
            flatten: false,
            default: None,
        }
    }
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
pub type ResourceReference = (&'static str, String, String);

/// Keep the path on the call stack; only a discovered resource key needs a formatted string.
struct Traversal<'a, const COLLECT: bool, const COMPACT: bool = false> {
    graph: &'a Graph,
    path: &'a dyn std::fmt::Display,
    found: &'a mut Vec<ResourceReference>,
}

impl<'a, const COLLECT: bool, const COMPACT: bool> Traversal<'a, COLLECT, COMPACT> {
    fn root(graph: &'a Graph, found: &'a mut Vec<ResourceReference>) -> Self {
        Self {
            graph,
            path: &"$",
            found,
        }
    }

    fn member<R>(
        &mut self,
        suffix: std::fmt::Arguments<'_>,
        f: impl FnOnce(&mut Traversal<'_, COLLECT, COMPACT>) -> R,
    ) -> R {
        if COLLECT {
            f(&mut Traversal {
                graph: self.graph,
                path: &format_args!("{}{suffix}", self.path),
                found: self.found,
            })
        } else {
            f(self)
        }
    }

    fn child(
        &mut self,
        suffix: std::fmt::Arguments<'_>,
        ty: TypeId,
        value: Value,
        depth: usize,
    ) -> Result<Value, String> {
        self.member(suffix, |child| child.normalize(ty, value, depth + 1, None))
            .map_err(|error| format!("{suffix}: {error}"))
    }

    fn reference(&mut self, family: &'static str, key: &str) {
        if COLLECT {
            self.found.push((family, key.into(), self.path.to_string()));
        }
    }
    fn normalize(
        &mut self,
        id: TypeId,
        value: Value,
        depth: usize,
        unused: Option<&mut Map<String, Value>>,
    ) -> Result<Value, String> {
        let graph = self.graph;
        if depth > 128 {
            return Err("asset nesting exceeds 128 levels".into());
        }
        let id = graph.resolve_type::<COLLECT>(id);
        let fail = || format!("expected {}", graph.get(id).name);
        Ok(match &graph.get(id).shape {
            Shape::Json(_) => value,
            Shape::Unit if value.is_null() => value,
            Shape::Bool if value.is_boolean() => value,
            Shape::String if value.is_string() => value,
            Shape::Reference { family } | Shape::StringReference { family, .. } => {
                self.reference(family, value.as_str().ok_or_else(fail)?);
                value
            }
            Shape::Integer {
                signed,
                bits,
                nonzero,
            } => {
                let number = if *signed {
                    value.as_i64().map(i128::from)
                } else {
                    value.as_u64().map(i128::from)
                }
                .ok_or_else(fail)?;
                let limit = 1_i128 << (bits - u8::from(*signed));
                if !(-limit..limit).contains(&number) || (*nonzero && number == 0) {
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
                    self.normalize(*inner, value, depth + 1, unused)?
                }
            }
            array @ (Shape::List { .. } | Shape::Tuple(_)) => {
                let Value::Array(mut values) = value else {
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
                let pairs = values.iter_mut().zip(types.iter().cycle());
                for (i, (slot, &ty)) in pairs.enumerate() {
                    *slot = self.child(format_args!("[{i}]"), ty, slot.take(), depth)?;
                }
                Value::Array(values)
            }
            Shape::Map { key, value: ty } => {
                let Value::Object(mut values) = value else {
                    return Err(fail());
                };
                let key_shape = COLLECT.then(|| &graph.get(graph.resolve_type::<true>(*key)).shape);
                for (wire, value) in &mut values {
                    // Decoding rejects noncanonical keys, so a valid key never needs replacing.
                    if !matches!(graph.shape(*key), Shape::String | Shape::Reference { .. }) {
                        graph.decode_key(*key, wire)?;
                    }
                    *value = self
                        .member(format_args!("[{wire:?}]"), |child| {
                            if let Some(
                                Shape::Reference { family } | Shape::StringReference { family, .. },
                            ) = key_shape
                            {
                                child.reference(family, wire);
                            }
                            child.normalize(*ty, value.take(), depth + 1, None)
                        })
                        .map_err(|e| format!("[{wire:?}]: {e}"))?;
                }
                Value::Object(values)
            }
            Shape::Record(fields) => {
                let Value::Object(mut result) = value else {
                    return Err(fail());
                };
                for field in fields.iter().filter(|f| !f.flatten) {
                    let path = &field.name;
                    let slot = if let Some(value) = result.get_mut(path) {
                        value
                    } else if let Some(default) = &field.default {
                        result.entry(path).or_insert_with(|| default.clone())
                    } else if field.needs_value() {
                        return Err(format!("missing field {path:?}"));
                    } else {
                        continue;
                    };
                    *slot = self.child(format_args!("[{path:?}]"), field.ty, slot.take(), depth)?;
                    if COMPACT && field.default.as_ref() == Some(slot) {
                        result.remove(path);
                    }
                }
                // A flattened field can consume the remaining keys but must
                // never see the enclosing record's ordinary fields.
                let mut rest = Map::new();
                result.retain(|key, value| {
                    let keep = fields.iter().any(|f| !f.flatten && f.name == *key);
                    if !keep {
                        rest.insert(key.clone(), value.take());
                    }
                    keep
                });
                for field in fields.iter().filter(|f| f.flatten) {
                    let input = Value::Object(std::mem::take(&mut rest));
                    let Value::Object(flattened) =
                        self.normalize(field.ty, input, depth + 1, Some(&mut rest))?
                    else {
                        return Err("flatten requires a record or map".into());
                    };
                    for (key, value) in flattened {
                        if result.insert(key.clone(), value).is_some() {
                            return Err(format!("duplicate flattened field {key:?}"));
                        }
                    }
                }
                Self::leftovers(rest, unused, |key| format!("unknown field {key:?}"))?;
                Value::Object(result)
            }
            Shape::Enum { .. } => {
                let (index, payload) = self.decode_enum(id, value, depth, unused)?;
                graph.wrap(id, index, payload)?
            }
            Shape::Variant { owner, .. } => {
                graph.project(id, &value)?;
                self.normalize(*owner, value, depth + 1, unused)?
            }
            _ => return Err(fail()),
        })
    }
    fn leftovers(
        fields: Map<String, Value>,
        unused: Option<&mut Map<String, Value>>,
        error: impl FnOnce(&str) -> String,
    ) -> Result<(), String> {
        if let Some(rest) = unused {
            *rest = fields;
        } else if let Some(key) = fields.keys().next() {
            return Err(error(key));
        }
        Ok(())
    }
    fn decode_enum(
        &mut self,
        owner: TypeId,
        value: Value,
        depth: usize,
        unused: Option<&mut Map<String, Value>>,
    ) -> Result<(usize, Value), String> {
        let graph = self.graph;
        let Shape::Enum { tag, variants } = &graph.get(owner).shape else {
            return Err("expected enum".into());
        };
        let tagged = |value: Value,
                      mut unused: Option<&mut Map<String, Value>>,
                      refs: &mut Self| {
            let find = |label: &str| {
                variants
                    .iter()
                    .position(|variant| !variant.untagged && variant.wire == label)
            };
            let selected =
                |label: &str| find(label).ok_or_else(|| format!("unknown variant {label:?}"));
            let unit = |index: usize| matches!(*graph.shape(variants[index].ty), Shape::Unit);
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
                    let payload = match tag {
                        Tag::Adjacent(_, content) => {
                            let payload = fields.remove(content).unwrap_or(Value::Null);
                            Self::leftovers(fields, unused.as_deref_mut(), |_| {
                                "unknown adjacent enum field".into()
                            })?;
                            payload
                        }
                        _ if unit(index) => {
                            Self::leftovers(fields, unused.as_deref_mut(), |_| {
                                "unit variant has a payload".into()
                            })?;
                            Value::Null
                        }
                        _ => Value::Object(fields),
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
                child.normalize(variant.ty, payload, depth + 1, sibling_fields)
            };
            let payload = match tag {
                Tag::External => refs.member(format_args!("[{:?}]", variant.wire), normalize),
                Tag::Adjacent(_, content) => refs.member(format_args!("[{content:?}]"), normalize),
                _ => normalize(refs),
            }?;
            Ok((index, payload))
        };
        if !matches!(tag, Tag::Untagged) && !variants.iter().any(|v| v.untagged) {
            return tagged(value, unused, self);
        }
        // A named fallback contributes its own diagnostic even if a field is
        // missing. For an untagged record only the first matching case matters.
        let untagged = matches!(tag, Tag::Untagged);
        let candidate = |variant: &Variant, value: &Value| {
            variant.untagged
                || untagged
                    && match graph.shape(variant.ty) {
                        Shape::Record(fields) => fields
                            .iter()
                            .all(|f| !f.needs_value() || value.get(&f.name).is_some()),
                        _ => true,
                    }
        };
        let start = self.found.len();
        let select =
            |value: &mut Value, mut unused: Option<&mut Map<String, Value>>, refs: &mut Self| {
                let mismatch = || format!("no matching variant of {}", graph.get(owner).name);
                let mut error = if untagged {
                    None
                } else {
                    match tagged(value.clone(), unused.as_deref_mut(), refs) {
                        Ok(decoded) => return Ok(decoded),
                        Err(error) => Some(error),
                    }
                };
                let last = variants.iter().rposition(|v| candidate(v, value));
                let mut tried = !untagged;
                for (index, variant) in variants.iter().enumerate() {
                    if !candidate(variant, value) {
                        continue;
                    }
                    refs.found.truncate(start);
                    if let Some(rest) = unused.as_deref_mut() {
                        rest.clear();
                    }
                    // Only an ambiguous choice needs a backup of the input.
                    let input = if !tried && Some(index) == last {
                        value.take()
                    } else {
                        value.clone()
                    };
                    tried = true;
                    match refs.normalize(variant.ty, input, depth + 1, unused.as_deref_mut()) {
                        Ok(payload) => return Ok((index, payload)),
                        Err(reason) if variant.untagged => error
                            .get_or_insert_with(mismatch)
                            .push_str(&format!(" ({}: {reason})", variant.name)),
                        Err(_) => {}
                    }
                }
                Err(error.unwrap_or_else(mismatch))
            };
        let mut original = value;
        let (index, payload) = select(&mut original, unused, self)?;
        // Defaults may enable an earlier variant on the canonical wire.
        if COLLECT
            && payload != original
            && (variants[index].untagged
                || untagged && variants[..index].iter().any(|v| candidate(v, &payload)))
        {
            self.found.truncate(start);
            select(&mut payload.clone(), None, self)?;
        }
        Ok((index, payload))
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
        let wire = Traversal::<true>::root(self, &mut found).normalize(
            root,
            value,
            enclosing_depth,
            None,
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
                && !matches!(
                    self.get(string).shape,
                    Shape::String | Shape::Reference { .. }
                )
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
                let plain = node.name.split('<').next().unwrap();
                let declaration = plain.rsplit("::").next().unwrap();
                short
                    .entry(declaration.into())
                    .and_modify(|previous| *previous = None)
                    .or_insert(Some(id));
                let canonical = plain.split_once("::").map_or(plain, |(_, name)| name);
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
        match self.shape(id) {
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
                    if matches!(*self.shape(variant.ty), Shape::Record(_)) {
                        fields.extend(self.fields(variant.ty));
                    } else if !matches!(*self.shape(variant.ty), Shape::Unit)
                        && self.resolve_alias(*owner) != self.enum_owner(*owner).unwrap()
                    {
                        let name = self.payload_key(*owner, *index).into();
                        fields.push(Field::required(name, variant.ty));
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
    /// The script-visible representation, including string-valued references.
    pub fn shape(&self, id: TypeId) -> &Shape {
        &self.get(self.resolve_alias(id)).shape
    }
    pub fn payload(&self, id: TypeId) -> Option<TypeId> {
        let Shape::Variant { owner, index } = *self.shape(id) else {
            return None;
        };
        Some(self.variant(owner, index)?.ty)
    }
    pub fn element(&self, id: TypeId) -> Option<TypeId> {
        match *self.shape(id) {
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
        match self.shape(id) {
            Shape::Map { key, value } => Some((*key, *value)),
            Shape::Record(fields) => fields
                .iter()
                .filter(|field| field.flatten)
                .find_map(|field| self.map_type(field.ty)),
            _ => None,
        }
    }
    /// Assignment in asset scripts follows the same aliases, untagged alternatives
    /// and element types as wire normalization. Numeric bounds are checked on write.
    pub fn assignable(&self, target: TypeId, source: TypeId) -> bool {
        fn fits(g: &Graph, a: TypeId, b: TypeId, seen: &mut BTreeSet<(TypeId, TypeId)>) -> bool {
            let a = g.resolve_alias(a);
            let b = g.resolve_alias(b);
            if g.nominal(a, b) || !seen.insert((a, b)) {
                return true;
            }
            let accepted = match (&g.get(a).shape, &g.get(b).shape) {
                (Shape::Integer { .. }, Shape::Integer { .. })
                | (Shape::Float(_), Shape::Integer { .. } | Shape::Float(_)) => true,
                (Shape::List { element: a, len: x }, Shape::List { element: b, len: y }) => {
                    (x.is_none() || x == y) && fits(g, *a, *b, seen)
                }
                (Shape::Option(a), Shape::Option(b)) => fits(g, *a, *b, seen),
                (Shape::Option(a), _) => fits(g, *a, b, seen),
                (Shape::Enum { tag, variants }, _) => variants.iter().any(|variant| {
                    (matches!(tag, Tag::Untagged) || variant.untagged)
                        && fits(g, variant.ty, b, seen)
                }),
                (Shape::Map { key: a, value: x }, Shape::Map { key: b, value: y }) => {
                    g.resolve_alias(*a) == g.resolve_alias(*b) && fits(g, *x, *y, seen)
                }
                _ => false,
            };
            seen.remove(&(a, b));
            accepted
        }
        fits(self, target, source, &mut BTreeSet::new())
    }

    fn nominal(&self, target: TypeId, mut source: TypeId) -> bool {
        let target = self.resolve_alias(target);
        if matches!(self.get(target).shape, Shape::Json(_)) {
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
        let value = match *self.shape(ty) {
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
                variant.wire == text && matches!(*self.shape(variant.ty), Shape::Unit)
            }) =>
            {
                Some(Value::String(text.into()))
            }
            _ => None,
        }
        .ok_or_else(|| format!("invalid map key {text:?}"))?;
        self.normal(ty, value, 0)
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
        Traversal::<false, true>::root(self, &mut Vec::new()).normalize(root, value, 0, None)
    }
    fn normal(&self, id: TypeId, value: Value, depth: usize) -> Result<Value, String> {
        Traversal::<false>::root(self, &mut Vec::new()).normalize(id, value, depth, None)
    }
    pub fn construct(&self, id: TypeId, payload: Value) -> Result<Value, String> {
        match *self.shape(id) {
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
            let value = if matches!(*self.shape(variant.ty), Shape::Record(_)) {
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
        let value = if matches!(*self.shape(variant.ty), Shape::Unit)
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
        if let Shape::Variant { owner, index } = *self.shape(ty) {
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
        let mut refs = Traversal::<false>::root(self, &mut found);
        if owner == enum_id {
            return refs.decode_enum(enum_id, source, 0, None);
        }
        let common = self.take_record_fields(
            owner,
            source.as_object_mut().ok_or("expected flattened record")?,
        );
        let (index, payload) = refs.decode_enum(enum_id, source, 0, Some(&mut Map::new()))?;
        let variant = self.variant(owner, index).unwrap();
        let mut values = if matches!(*self.shape(variant.ty), Shape::Record(_)) {
            payload.as_object().cloned().unwrap_or_default()
        } else if matches!(*self.shape(variant.ty), Shape::Unit) {
            Map::new()
        } else {
            [(self.payload_key(owner, index).into(), payload)]
                .into_iter()
                .collect()
        };
        values.extend(common);
        Ok((index, Value::Object(values)))
    }
    fn wrap(&self, owner: TypeId, index: usize, payload: Value) -> Result<Value, String> {
        let Shape::Enum { tag, variants } = &self.get(owner).shape else {
            return Err("not an enum".into());
        };
        let variant = &variants[index];
        if variant.untagged || matches!(tag, Tag::Untagged) {
            return Ok(payload);
        }
        let unit = matches!(self.shape(variant.ty), Shape::Unit);
        let label = || Value::String(variant.wire.clone());
        let mut fields = Map::new();
        match tag {
            Tag::Untagged => unreachable!(),
            Tag::External if unit => return Ok(label()),
            Tag::External => {
                fields.insert(variant.wire.clone(), payload);
            }
            Tag::Internal(key) => {
                fields = match payload {
                    Value::Null => Map::new(),
                    Value::Object(fields) => fields,
                    _ => return Err("internally tagged payload must be a record".into()),
                };
                fields.insert(key.clone(), label());
            }
            Tag::Adjacent(key, content) => {
                fields.insert(key.clone(), label());
                if !unit {
                    fields.insert(content.clone(), payload);
                }
            }
        }
        Ok(Value::Object(fields))
    }
}

// A distinct Rust type always keeps its own graph identity, even when
// several Rust types share the same wire shape.
macro_rules! schema {
    ($ty:ty, $build:expr $(, $parameter:ident)*) => {
        impl<$($parameter: AssetSchema),*> AssetSchema for $ty {
            fn register(g: &mut Graph) -> TypeId { g.declare::<Self>($build) }
        }
    };
}

schema!((), |_| Shape::Unit);
schema!(bool, |_| Shape::Bool);
schema!(String, |_| Shape::String);
schema!(str, |_| Shape::String);
schema!(Value, |_| Shape::Json(None));
schema!(f32, |_| Shape::Float(32));
schema!(f64, |_| Shape::Float(64));

macro_rules! integers {
    ($($ty:ty),*) => {$(
        schema!($ty, |_| Shape::Integer {
            signed: <$ty>::MIN != 0, bits: <$ty>::BITS as u8, nonzero: false
        });
        schema!(std::num::NonZero<$ty>, |_| Shape::Integer {
            signed: <$ty>::MIN != 0, bits: <$ty>::BITS as u8, nonzero: true
        });
    )*};
}
integers!(i8, i16, i32, i64, isize, u8, u16, u32, u64, usize);

fn range<T: AssetSchema>(g: &mut Graph) -> Shape {
    let ty = T::register(g);
    Shape::Record(
        ["start", "end"]
            .map(|name| Field::required(name.into(), ty))
            .into(),
    )
}
fn list<T: AssetSchema>(g: &mut Graph) -> Shape {
    Shape::List {
        element: T::register(g),
        len: None,
    }
}
fn map<K: AssetSchema, V: AssetSchema>(g: &mut Graph) -> Shape {
    Shape::Map {
        key: K::register(g),
        value: V::register(g),
    }
}
schema!(Option<T>, |g| Shape::Option(T::register(g)), T);
schema!(std::ops::Range<T>, range::<T>, T);
schema!(std::ops::RangeInclusive<T>, range::<T>, T);
schema!(Vec<T>, list::<T>, T);
schema!(BTreeSet<T>, list::<T>, T);
schema!(Map<String, Value>, map::<String,Value>);
schema!(BTreeMap<K, V>, map::<K,V>, K, V);
impl<T: AssetSchema, const N: usize> AssetSchema for [T; N] {
    fn register(g: &mut Graph) -> TypeId {
        g.declare::<Self>(|g| Shape::List {
            element: T::register(g),
            len: Some(N),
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
macro_rules! tuples {
    ($(($($t:ident),+)),*) => {$(
        schema!(($($t,)+), |g| Shape::Tuple(vec![$($t::register(g)),+]), $($t),+);
    )*};
}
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
schema!(symphonia_constants::WorldId, known_enum::<Self>);
schema!(symphonia_constants::MountId, known_enum::<Self>);
schema!(symphonia_constants::PartyCharacterId, known_enum::<Self>);
schema!(symphonia_constants::WorldInteraction, known_enum::<Self>);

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

/// Serialization predicate used by sparse asset declarations.
#[doc(hidden)]
pub fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    value == &T::default()
}

/// Canonical decimal resource IDs, including maps nested in tagged enums.
/// Reading the text before inserting preserves duplicate-key diagnostics
/// and rejects aliases such as "01" and "+1".
pub fn id_table<'de, D, K, V>(input: D) -> Result<BTreeMap<K, V>, D::Error>
where
    D: serde::Deserializer<'de>,
    K: Ord + std::str::FromStr + std::fmt::Display,
    K::Err: std::fmt::Display,
    V: serde::Deserialize<'de>,
{
    use serde::de::{Error, MapAccess, Visitor};
    use std::{fmt, marker::PhantomData, str::FromStr};
    struct Table<K, V>(PhantomData<(K, V)>);
    impl<'de, K, V> Visitor<'de> for Table<K, V>
    where
        K: Ord + FromStr + fmt::Display,
        K::Err: fmt::Display,
        V: serde::Deserialize<'de>,
    {
        type Value = BTreeMap<K, V>;
        fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
            out.write_str("an object mapping decimal IDs to resources")
        }
        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            let mut rows = BTreeMap::new();
            while let Some((key, target)) = map.next_entry::<String, V>()? {
                let id = K::from_str(&key).map_err(M::Error::custom)?;
                if id.to_string() != key {
                    return Err(M::Error::custom(format!("noncanonical mapping ID {key:?}")));
                }
                if rows.insert(id, target).is_some() {
                    return Err(M::Error::custom(format!("duplicate mapping ID {key}")));
                }
            }
            Ok(rows)
        }
    }
    input.deserialize_map(Table(PhantomData))
}
