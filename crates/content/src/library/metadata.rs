//! Compose real entry documents in layer order using their one Rust descriptor.
use super::*;
use crate::Required;
use crate::action::{Effect, EffectRef};
use crate::media::links::Role;
use crate::resources::{Descriptor, Pattern, property};
use serde_json::Value;
use std::cell::OnceCell;
use symphonia_script::{
    schema::{Graph, ResourceReference, TypeId as Schema},
    value::Value as Managed,
};

type Modules<'a> = BTreeMap<&'a str, OnceCell<std::result::Result<String, String>>>;

/// The compiler borrows module text for the duration of a layer. A later
/// layer can change the text by editing just the message table.
struct Sources<'a> {
    index: &'a Index,
    ordinal: usize,
    tables: MessageTables,
    modules: OnceCell<Modules<'a>>,
}

impl symphonia_script::compiler::SourceResolver for Sources<'_> {
    fn source(&self, module: &str) -> Option<&str> {
        let path = format!("{}.sym", module.replace("::", "/"));
        // Most layers contain no patches. Only index executable names when
        // the compiler actually requests a source, borrowing the active paths.
        self.modules
            .get_or_init(|| {
                self.index
                    .files
                    .keys()
                    .filter(|path| path.ends_with(".sym"))
                    .map(|path| (path.as_ref(), OnceCell::new()))
                    .collect()
            })
            .get(path.as_str())?
            .get_or_init(|| self.read(&path).map_err(|error| format!("{error:#}")))
            .as_deref()
            .ok()
    }
}

impl Sources<'_> {
    fn layer(&self) -> &Layer {
        &self.index.layers[self.ordinal]
    }

    fn read(&self, path: &str) -> Result<String> {
        let (file, _) = self.index.open_selected(&self.tables, path, JSON_LIMIT)?;
        String::from_utf8(file.read(JSON_LIMIT)?.to_vec())
            .with_context(|| format!("script is not UTF-8: {path}"))
    }

    fn error(&self) -> Option<&str> {
        self.modules
            .get()?
            .values()
            .filter_map(|source| source.get()?.as_ref().err())
            .map(String::as_str)
            .next()
    }
}

/// Only collection members are immutable across repeated language checks.
/// Loose files are read again and edits run in the selected namespace.
#[derive(Clone, Default)]
pub(super) struct Documents {
    rows: HashMap<Arc<str>, Arc<Packed>>,
    pub patches: BTreeMap<String, Arc<str>>,
    pub translations: BTreeMap<String, Arc<str>>,
    pub overlay: bool,
}

struct Packed {
    source: Value,
    unedited: OnceLock<Selected>,
}

impl Documents {
    pub fn insert(&mut self, name: Arc<str>, source: Value) {
        self.rows.insert(
            name,
            Arc::new(Packed {
                source,
                unedited: OnceLock::new(),
            }),
        );
    }
}

impl Packed {
    fn source(self: Arc<Self>) -> Value {
        Arc::try_unwrap(self).map_or_else(|packed| packed.source.clone(), |packed| packed.source)
    }
}

/// A fixed row can release its tree on the worker that checked it. An
/// editable row stays in the VM until the last writer has run.
#[derive(Clone)]
enum Normalized {
    Fixed(Arc<[u8]>),
    Editable(Managed),
}

#[derive(Clone)]
struct Selected {
    typed: Erased,
    references: Vec<ResourceReference>,
    value: Normalized,
}

impl Selected {
    fn shared(&self) -> Managed {
        let Normalized::Editable(value) = &self.value else {
            unreachable!("all patch and translation targets are declared before composition")
        };
        value.clone()
    }

    fn new(graph: &Graph, descriptor: &Descriptor, input: Value, editing: bool) -> Result<Self> {
        let (value, references) = graph
            .normalize_with_references(descriptor.schema, input, 2)
            .map_err(anyhow::Error::msg)?;
        Ok(Self {
            typed: (descriptor.admit)(&value)?,
            value: if editing {
                Normalized::Editable(value.into())
            } else {
                Normalized::Fixed(serde_json::to_vec(&value)?.into())
            },
            references,
        })
    }
}

pub(super) type Writers = BTreeMap<String, Arc<Contribution>>;

/// A deletion keeps its authorship for diagnostics and a later replacement.
#[derive(Default)]
struct Row {
    selected: Option<Selected>,
    file: IndexedFile,
    last: Option<usize>,
    writers: Writers,
}

impl Row {
    fn value(&self) -> Option<Managed> {
        self.selected.as_ref().map(Selected::shared)
    }

    fn live(&self) -> Option<Managed> {
        self.value().filter(|v| !matches!(v, Managed::Null))
    }

    fn write(
        &mut self,
        pass: &Sources<'_>,
        path: &str,
        selected: Option<Selected>,
        edit: Option<&Arc<Contribution>>,
    ) {
        if let Some(author) = edit {
            let previous = self.value();
            let current = selected.as_ref().map(Selected::shared);
            changed(
                &mut self.writers,
                previous.as_ref(),
                current.as_ref(),
                "$",
                author,
            );
        } else {
            self.writers.clear();
            self.file.layer = Some(pass.ordinal);
        }
        self.selected = selected;
        if let Some(previous) = self.last.replace(pass.ordinal)
            && previous != pass.ordinal
        {
            self.file
                .record_override(path, &pass.index.layers[previous], pass.layer());
        }
    }

    fn edit(
        &mut self,
        pass: &Sources<'_>,
        owner: &Descriptor,
        path: &str,
        value: Option<Value>,
        source: &Arc<Contribution>,
    ) -> Result<()> {
        let selected = value
            .map(|v| Selected::new(&pass.index.registry.graph, owner, v, true))
            .transpose()?;
        self.write(pass, path, selected, Some(source));
        Ok(())
    }
}

/// Objects merge by key, arrays and scalars replace. Remove a key before
/// admission so the ordinary schema supplies its default or reports it missing.
fn patch_json(inherited: Managed, patch: Value, source: &str) -> Result<Value> {
    type Object = serde_json::Map<String, Value>;
    fn merge(fields: &mut Object, changes: Object) -> Result<()> {
        for (key, change) in changes {
            match change {
                Value::Null => {
                    fields
                        .remove(&key)
                        .with_context(|| format!("cannot remove missing field {key:?}"))?;
                }
                Value::Object(nested) => {
                    let mut children = match fields.remove(&key) {
                        Some(Value::Object(object)) => object,
                        _ => Object::new(),
                    };
                    merge(&mut children, nested).with_context(|| format!("[{key:?}]"))?;
                    fields.insert(key, Value::Object(children));
                }
                value => {
                    fields.insert(key, value);
                }
            }
        }
        Ok(())
    }

    let Value::Object(changes) = patch else {
        anyhow::bail!("expected a JSON object of properties to change")
    };
    let mut value = Value::from(inherited);
    if source.ends_with(".patch.jsonc") {
        let fields = value.as_object_mut().context(
            "only object documents accept .patch.jsonc. Use .jsonc for replacements or translated array entries",
        )?;
        merge(fields, changes)?;
    } else {
        // Localized .jsonc files target exact properties, including array entries.
        // Process a parent pointer before any of its nested overrides.
        for (pointer, replacement) in changes {
            let slot = value
                .pointer_mut(&pointer)
                .with_context(|| format!("unknown property {pointer:?}"))?;
            *slot = replacement;
        }
    }
    Ok(value)
}

/// Keep only the real rows between layers. Materialize a VM collection on
/// demand for whole-library overlays and reuse every unchanged collection.
#[derive(Default)]
struct Column {
    rows: BTreeMap<String, Row>,
    projection: Option<Managed>,
}

impl Column {
    fn row(&mut self, key: &str) -> &mut Row {
        self.projection.take();
        self.rows.entry(key.into()).or_default()
    }

    fn view(&mut self, pattern: &Pattern) -> Managed {
        self.projection
            .get_or_insert_with(|| match pattern {
                Pattern::Single(path) => self
                    .rows
                    .get(path)
                    .and_then(Row::value)
                    .unwrap_or(Managed::Null),
                _ => Managed::Map(Arc::new(
                    self.rows
                        .iter()
                        .filter_map(|(key, row)| Some((key.clone(), row.value()?)))
                        .collect(),
                )),
            })
            .clone()
    }
}

fn edited_members<'a>(
    before: &'a Fields,
    after: &'a Fields,
) -> impl Iterator<Item = (&'a String, Option<&'a Managed>, Option<&'a Managed>)> {
    let edits = after.iter().filter_map(|(key, value)| {
        let previous = before.get(key);
        (!previous.is_some_and(|old| same(old, value))).then_some((key, previous, Some(value)))
    });
    edits.chain(
        before.iter().filter_map(|(key, value)| {
            (!after.contains_key(key)).then_some((key, Some(value), None))
        }),
    )
}

fn changed(
    writers: &mut Writers,
    before: Option<&Managed>,
    after: Option<&Managed>,
    property: &str,
    source: &Arc<Contribution>,
) {
    if before == after {
        return;
    }
    match (before, after) {
        (Some(Managed::Map(before)), Some(Managed::Map(after))) => {
            for (key, old, new) in edited_members(before, after) {
                changed(writers, old, new, &format!("{property}[{key:?}]"), source);
            }
        }
        (Some(Managed::List(before)), Some(Managed::List(after))) => {
            for index in 0..before.len().max(after.len()) {
                changed(
                    writers,
                    before.get(index),
                    after.get(index),
                    &format!("{property}[{index}]"),
                    source,
                );
            }
        }
        _ => {
            writers.retain(|path, _| !path.starts_with(property));
            writers.insert(property.into(), source.clone());
        }
    }
}

// Resource slots belong to the final catalogue of this namespace. A named
// program is also editable media, so it keeps its full selector.
enum Target {
    Resource(&'static str, usize),
    Program(usize, String),
    Media(Role, String),
}

pub(super) struct Document {
    pub bytes: Arc<[u8]>,
    pub(super) typed: Erased,
    links: Vec<(Target, String)>,
}

impl Document {
    pub(super) fn resources(&self, family: &str) -> impl Iterator<Item = (usize, &str)> {
        self.links.iter().filter_map(move |(target, property)| {
            let index = match target {
                Target::Resource(owner, index) if *owner == family => *index,
                Target::Program(index, _) if family == Effect::FAMILY => *index,
                _ => return None,
            };
            Some((index, property.as_str()))
        })
    }

    fn assets(&self) -> impl Iterator<Item = (Role, &str, &str)> {
        self.links.iter().filter_map(|(target, property)| {
            let (role, name) = match target {
                Target::Media(role, name) => (*role, name),
                Target::Program(_, name) => (Role::Program, name),
                _ => return None,
            };
            Some((role, name.as_str(), property.as_str()))
        })
    }
}

impl Index {
    pub(super) fn property_sources(
        &self,
        path: &str,
    ) -> impl Iterator<Item = (&str, &Contribution)> {
        self.writers
            .get(path)
            .into_iter()
            .flatten()
            .map(|(key, writer)| (key.as_str(), writer.as_ref()))
    }

    pub(super) fn catalogue<T: Resource>(&self) -> Result<&Catalogue<T>> {
        self.catalogues
            .get(&TypeId::of::<T>())
            .and_then(|value| value.downcast_ref())
            .with_context(|| format!("unregistered resource family {}", T::FAMILY))
    }

    fn row(&self, owner: &Descriptor, key: &str) -> Result<(usize, &dyn std::any::Any)> {
        let Pattern::Resource { lookup, family, .. } = owner.pattern else {
            anyhow::bail!("{} is not a resource family", owner.field)
        };
        self.catalogues
            .get(&owner.rust_type)
            .and_then(|catalogue| lookup(catalogue, key))
            .with_context(|| format!("missing {family} resource {key}"))
    }

    pub(super) fn provenance(&self, path: &str, property: &str) -> Option<Contribution> {
        if let Some((_, source)) = self
            .property_sources(path)
            .filter(|(prefix, _)| property.starts_with(prefix))
            .max_by_key(|(prefix, _)| prefix.len())
        {
            return Some(source.clone());
        }
        let selected = self.files.get(path)?;
        if let Some(edits) = self.edits.get(path) {
            let (layer, target) = edits.patches.last()?;
            return Some(self.layers[*layer].contribution(&format!("{target}.patch")));
        }
        let layer = &self.layers[selected.layer?];
        (selected.document.is_none() || property.starts_with('$')).then(|| layer.contribution(path))
    }

    fn describe(&self, document: &str, property: &str) -> String {
        self.provenance(document, property).map_or_else(
            || format!("no entry for {document}"),
            |source| source.to_string(),
        )
    }

    pub(super) fn typed(&self, path: &str) -> Option<&Erased> {
        Some(&self.document(path)?.typed)
    }

    fn check_media(&self, kind: &str, name: &str) -> Result<Role> {
        if !name.contains('#') {
            crate::media::validate_reference(name)?;
            return crate::media::links::check(kind, name, None);
        }
        (!kind.starts_with("file:"))
            .require_with(|| format!("expected a direct file path, found media member {name}"))?;
        let (layer, _, entry) = self
            .member(name)
            .with_context(|| format!("missing {kind} media {name}"))?;
        crate::media::links::check(kind, name, Some(entry)).with_context(|| {
            format!(
                "{name} supplied by {}",
                self.layers[layer].contribution(name)
            )
        })
    }
}
impl Library {
    /// Admitted documents in stable path order, after all mods have run.
    pub fn document_paths(&self) -> impl Iterator<Item = &str> {
        self.documents().map(|(path, _)| path)
    }

    fn documents(&self) -> impl Iterator<Item = (&str, &Document)> {
        self.index
            .files
            .iter()
            .filter_map(|(path, file)| Some((path.as_ref(), file.document.as_deref()?)))
    }

    /// Collect roles and referrers together from the final, patched fields.
    #[cfg(any(test, feature = "media-export"))]
    pub(super) fn asset_usage(&self, name: &str) -> (BTreeSet<Role>, Vec<String>) {
        let resource = self
            .index
            .registry
            .owner(name)
            .ok()
            .and_then(|(descriptor, key)| {
                Some((
                    descriptor.pattern.family()?,
                    self.index.row(descriptor, key).ok()?.0,
                ))
            });
        let mut roles = BTreeSet::new();
        let mut consumers = Vec::new();
        for (source, document) in self.documents() {
            let mut used = resource.is_some_and(|(family, key)| {
                document.resources(family).any(|(target, _)| target == key)
            });
            for (role, _, _) in document.assets().filter(|(_, target, _)| *target == name) {
                roles.insert(role);
                used = true;
            }
            if used {
                consumers.push(source.to_owned());
            }
        }
        (roles, consumers)
    }

    #[cfg(feature = "media-export")]
    pub(super) fn document_script_type(&self, path: &str) -> Result<&str> {
        let (descriptor, _) = self.index.registry.owner(path)?;
        Ok(&descriptor.script_type)
    }

    #[cfg(feature = "media-export")]
    pub(crate) fn document_schema(&self, path: &str) -> Result<(&Graph, Schema)> {
        let registry = self.index.registry;
        let (descriptor, _) = registry.owner(path)?;
        Ok((&registry.graph, descriptor.schema))
    }

    /// Check direct paths without reading payloads. Runtime preparations can
    /// still defer missing files until the corresponding scene is selected.
    pub fn check_media_references(&self) -> Result<()> {
        for (path, document) in self.documents() {
            for (role, key, location) in
                document.assets().filter(|(_, name, _)| !name.contains('#'))
            {
                let result = match role {
                    Role::Overlay => self.document::<crate::effect::OverlayArt>(key).map(drop),
                    Role::FieldScene => self
                        .document::<crate::field::document::Scene>(key)
                        .map(drop),
                    Role::FieldActors => self
                        .document::<crate::field::document::Actors>(key)
                        .map(drop),
                    _ => {
                        let kind = if role == Role::Script {
                            "script"
                        } else {
                            "media"
                        };
                        self.contains_key(key)
                            .then_some(())
                            .with_context(|| format!("missing {kind} {key}"))
                    }
                };
                property(location, result).map_err(|error| self.attribute(path, error))?;
            }
        }
        Ok(())
    }

    pub fn resource_entry(&self, family: &str, key: &str) -> Result<String> {
        let descriptor = self
            .index
            .registry
            .family_descriptor(family)
            .with_context(|| format!("unknown resource family {family}"))?;
        self.require_entry(descriptor, family, key)
    }

    fn require_entry(&self, descriptor: &Descriptor, family: &str, key: &str) -> Result<String> {
        if descriptor.pattern.family() == Some(Effect::FAMILY) && key.contains('#') {
            let reference = EffectRef::new(key)?;
            reference.member(self.catalogue()?)?;
            return Ok(reference.bank.entry_path());
        }
        let path = descriptor.pattern.path(key)?;
        self.index
            .document(&path)
            .is_some()
            .require_with(|| format!("missing {family} resource {key}"))?;
        Ok(path)
    }

    pub(super) fn checked_kind(
        &self,
        kind: &str,
        key: &str,
        expected: Option<&str>,
    ) -> Result<&str> {
        // A scenario flag is its own persistent key. There is no file to load.
        if kind == "flag" && expected.is_none_or(|family| family == "flag") {
            return Ok("flag");
        }
        let metadata = &self.index;
        let descriptor = metadata
            .registry
            .family_descriptor(kind)
            .with_context(|| format!("unknown resource family or type {kind}"))?;
        let family = descriptor.pattern.family().unwrap();
        expected
            .is_none_or(|actual| actual == family)
            .require_with(|| format!("resource does not match {kind}"))?;
        let path = self.require_entry(descriptor, family, key)?;
        if let Some(check) = metadata.registry.alias_check(kind) {
            metadata
                .row(descriptor, key)
                .and_then(|(_, row)| check(row))
                .map_err(|e| self.attribute(&path, e))?;
        }
        Ok(family)
    }

    pub(super) fn validate_links(&self, checks: Vec<LinkCheck>) -> Result<()> {
        // Publish every domain before checking resources. A check may
        // query a selector from a later family, including a forward alias.
        let mut native = crate::resources::NativeIndex::new();
        for domain in self.index.registry.native_domains.values() {
            (domain.bind)(self, &domain.path, &mut native)?;
        }
        self.index.native.set(native).expect("new library");
        for (descriptor, documents) in checks {
            if let Some(validate) = &descriptor.links {
                validate(self, &documents)?;
            }
        }
        Ok(())
    }

    /// Domain and family need not have the same name. For example, speech
    /// and effects have separate native numbers in one sound catalogue.
    pub fn native_binding<T: Resource>(&self, domain: &str, id: u32) -> Result<Option<&Key<T>>> {
        let registry = self.index.registry;
        let adapter = registry
            .native_domains
            .get(domain)
            .with_context(|| format!("unregistered native selector domain {domain}"))?;
        (registry.descriptors[adapter.family].rust_type == TypeId::of::<T>())
            .require_with(|| format!("expected {} selector, got {domain}", T::FAMILY))?;
        Ok(self
            .optional_document::<NativeBindings<T>>(&adapter.path)?
            .and_then(|b| b.find(id)))
    }

    fn native_numbers(
        &self,
        reference: &AssetReference,
    ) -> Result<impl Iterator<Item = (u32, bool)>> {
        let family = &reference.family;
        let descriptor = self
            .index
            .registry
            .family_descriptor(family)
            .filter(|d| d.pattern.family() == Some(family.as_str()))
            .with_context(|| format!("unknown resource family {family}"))?;
        let slot = if family == Effect::FAMILY && reference.key.contains('#') {
            self.require_entry(descriptor, family, &reference.key)?;
            None
        } else {
            Some(self.index.row(descriptor, &reference.key)?.0)
        };
        let entries = self.index.native.get().expect("published library");
        Ok(slot.into_iter().flat_map(move |slot| {
            let key = (descriptor.id, slot);
            entries
                .range((key, 0, false)..=(key, u32::MAX, true))
                .map(|&(_, id, original)| (id, original))
        }))
    }

    pub fn original_asset(&self, reference: &AssetReference) -> Result<u32> {
        let mut ids = self
            .native_numbers(reference)?
            .filter_map(|(id, original)| original.then_some(id));
        let first = ids.next();
        let count = usize::from(first.is_some()) + ids.count();
        first
            .filter(|_| count == 1)
            .with_context(|| format!("{} has {count} original numeric projections", reference.key))
    }

    pub fn native_asset_matches(&self, reference: &AssetReference, id: u32) -> Result<bool> {
        Ok(self.native_numbers(reference)?.any(|(n, _)| n == id))
    }
}

/// A path identifies one Library field and, for collections, one entry in that field.
type Fields = BTreeMap<String, Managed>;

// The VM copies only the path it edits. Equality of shared nodes is constant
// time even for families containing thousands of large, unrelated documents.
fn same(a: &Managed, b: &Managed) -> bool {
    match (a, b) {
        (Managed::Map(a), Managed::Map(b)) if Arc::ptr_eq(a, b) => true,
        (Managed::List(a), Managed::List(b)) if Arc::ptr_eq(a, b) => true,
        _ => a == b,
    }
}

/// Each schema field has one ordered table of the surviving entries and
/// tombstones. Whole documents, typed patches and translations all write it.
struct Composition {
    columns: Vec<Column>,
    edits: HashSet<String>,
    edit_all: bool,
}

impl Composition {
    fn row(&mut self, owner: &Descriptor, key: &str) -> &mut Row {
        self.columns[owner.id].row(key)
    }

    fn overlay(&mut self, pass: &Sources<'_>, root: Schema) -> Result<()> {
        let descriptors = &pass.index.registry.descriptors;
        let before: Arc<Fields> = descriptors
            .iter()
            .map(|owner| {
                (
                    owner.field.clone(),
                    self.columns[owner.id].view(&owner.pattern),
                )
            })
            .collect::<Fields>()
            .into();
        let result = pass.patch("overlay", root, &Managed::Map(before.clone()))?;
        let Managed::Map(result) = result else {
            anyhow::bail!("expected assets::Library")
        };
        result
            .keys()
            .all(|field| before.contains_key(field))
            .require("unknown Library field")?;
        let author = Arc::new(pass.layer().contribution("overlay.sym"));
        for owner in descriptors {
            let field = &owner.field;
            let old = &before[field];
            // A partial record clears omitted collections and optional documents.
            let empty = match owner.pattern {
                Pattern::Single(_) => Managed::Null,
                _ => Managed::Map(Arc::default()),
            };
            let new = result.get(field).unwrap_or(&empty);
            let mut edit = |key: &str, value: Option<&Managed>| {
                let path = owner.pattern.path(key)?;
                self.row(owner, key)
                    .edit(pass, owner, &path, value.cloned().map(Value::from), &author)
                    .with_context(|| path)
            };
            if let Pattern::Single(path) = &owner.pattern {
                if !same(old, new) {
                    edit(path, (!matches!(new, Managed::Null)).then_some(new))?;
                }
            } else {
                let (Managed::Map(old), Managed::Map(new)) = (old, new) else {
                    anyhow::bail!("expected collection {field}");
                };
                if !Arc::ptr_eq(old, new) {
                    for (key, _, value) in edited_members(old, new) {
                        edit(key, value)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn patch(
        &mut self,
        pass: &Sources<'_>,
        path: &str,
        patch: &str,
        packed: Option<Arc<Packed>>,
    ) -> Result<()> {
        let (owner, key) = pass.index.registry.owner(path)?;
        let row = self.row(owner, key);
        let current = row.live().context("patch requires an inherited document")?;
        let layer = pass.layer();
        let value = if let Some(module) = patch.strip_suffix(".sym") {
            Value::from(pass.patch(&module.replace('/', "::"), owner.schema, &current)?)
        } else {
            let changes = layer.read_document(patch, packed.map(Packed::source))?;
            patch_json(current, changes, patch)?
        };
        let author = Arc::new(layer.contribution(patch));
        row.edit(pass, owner, path, Some(value), &author)
    }

    fn apply(
        &mut self,
        pass: &Sources<'_>,
        paths: &[Arc<str>],
        mut batch: Documents,
        root: Schema,
    ) -> Result<()> {
        let registry = pass.index.registry;
        let layer = pass.layer();
        // Contributions are independent until patches run. Read in parallel
        // and commit in path order.
        let documents = paths
            .iter()
            .map(Arc::as_ref)
            .map(|path| (path, batch.rows.remove(path)));

        let inputs = source::read_paths(documents, |(path, row)| {
            let context = || layer.describe(path);
            let (owner, key) = registry.owner(path).with_context(context)?;
            let editing = self.edit_all || self.edits.contains(path);
            let admit =
                |value| Selected::new(&registry.graph, owner, value, editing).with_context(context);
            if let Some(packed) = &row
                && !editing
            {
                if let Some(selected) = packed.unedited.get() {
                    return Ok((path, owner, key, selected.clone()));
                }
                // A normal open consumes the input. Only a second language
                // selection can benefit from keeping a checked copy.
                if Arc::strong_count(packed) > 1 {
                    let selected = admit(packed.source.clone())?;
                    let _ = packed.unedited.set(selected.clone());
                    return Ok((path, owner, key, selected));
                }
            }
            let value = layer.read_document(path, row.map(Packed::source))?;
            Ok((path, owner, key, admit(value)?))
        })?;
        for (path, owner, key, selected) in inputs {
            self.row(owner, key).write(pass, path, Some(selected), None);
        }
        let mut apply =
            |composition: &mut Self, edits: &BTreeMap<String, Arc<str>>| -> Result<()> {
                for (path, patch) in edits {
                    composition
                        .patch(pass, path, patch, batch.rows.remove(patch))
                        .with_context(|| {
                            format!(
                                "{} in {} edits {path}",
                                layer.describe(patch),
                                layer.source.origin()
                            )
                        })?;
                }
                Ok(())
            };
        apply(self, &batch.patches)?;
        if batch.overlay {
            self.overlay(pass, root)
                .with_context(|| format!("{}: overlay.sym", layer.name))?;
        }
        // Translations follow all edits, even when the owner was added by this overlay.
        apply(self, &batch.translations)
    }
}

impl Sources<'_> {
    fn patch(&self, module: &str, root: Schema, value: &Managed) -> Result<Managed> {
        use symphonia_script::vm::{Host, Memory, RunEvent, Vm};
        let compiled = symphonia_script::compiler::Target::Assets(&self.index.registry.graph, root)
            .compile(module, self)
            .with_context(|| self.error().unwrap_or("compile asset patch").to_owned())?;
        let mut vm = Vm::with_normalized_argument(Arc::new(compiled.program), root, value)?;
        struct Pure;
        impl Host for Pure {}
        let result = vm.run(&mut Pure, &mut Memory::default(), 10_000_000)?;
        matches!(result.event, RunEvent::Halted).require("asset patch cannot suspend")?;
        Ok(vm.into_managed_value()?)
    }
}

// Validate selected supporting documents after every resource catalogue has been published.
pub(super) type LinkCheck = (&'static Descriptor, Vec<String>);

impl Index {
    pub(super) fn compose(
        &mut self,
        mut inventories: Vec<selection::Inventory>,
        root: Schema,
    ) -> Result<Vec<LinkCheck>> {
        let mut composition = Composition {
            columns: self
                .registry
                .descriptors
                .iter()
                .map(|_| Column::default())
                .collect(),
            edits: HashSet::new(),
            edit_all: false,
        };
        // Plan every use of a document as a script value. Unedited rows can
        // discard their normalized trees as soon as the worker admits them.
        for inventory in &inventories {
            composition.edit_all |= inventory.documents.overlay;
            composition
                .edits
                .extend(inventory.documents.patches.keys().cloned());
            composition
                .edits
                .extend(inventory.documents.translations.keys().cloned());
        }
        // Overlay directly onto the base package's checked directory index.
        let mut namespace = std::mem::take(&mut inventories[0].package);
        let mut reserved = Vec::new();
        for (ordinal, inventory) in inventories.into_iter().enumerate() {
            self.layers.push(inventory.layer);
            let paths =
                self.select_layer(ordinal, inventory.entries, &mut namespace, &mut reserved)?;
            let pass = Sources {
                index: self,
                ordinal,
                tables: MessageTables::default(),
                modules: OnceCell::new(),
            };
            composition.apply(&pass, &paths, inventory.documents, root)?;
            reserved.extend(paths);
        }
        // Physical documents and collection files reserve their names during all
        // overlay passes. Only surviving logical owners enter the file index.
        for path in reserved {
            namespace.remove(&path);
        }
        let checks = self.publish(composition.columns, &mut namespace)?;
        self.directories.extend(namespace.directories());
        Ok(checks)
    }

    /// Publish owners in schema order and members in key order. Link checks
    /// start only after every catalogue and supporting document is available.
    fn publish(
        &mut self,
        columns: Vec<Column>,
        namespace: &mut PackageInventory,
    ) -> Result<Vec<LinkCheck>> {
        let mut checks = Vec::new();
        let mut links = Vec::new();
        for (descriptor, column) in self.registry.descriptors.iter().zip(columns) {
            let mut family = Vec::new();
            let mut documents = Vec::new();
            for (key, mut row) in column.rows {
                let path = descriptor.pattern.path(&key)?;
                if !row.writers.is_empty() {
                    self.writers.insert(path.clone(), row.writers);
                }
                let Some(Selected {
                    typed,
                    value,
                    mut references,
                }) = row.selected
                else {
                    continue;
                };
                let bytes = match value {
                    Normalized::Fixed(bytes) => bytes,
                    Normalized::Editable(value) => serde_json::to_vec(&value)?.into(),
                };
                // A null single document is the script representation of absence.
                if matches!(descriptor.pattern, Pattern::Single(_)) && bytes.as_ref() == b"null" {
                    continue;
                }
                validate_path(&path)?;
                let public: Arc<str> = path.as_str().into();
                namespace.overlay(public.clone(), false)?;
                if matches!(descriptor.pattern, Pattern::Resource { .. }) {
                    if descriptor.pattern.family() == Some(Effect::FAMILY) {
                        // Particle children select a named program in their own bank.
                        for (family, program, _) in &mut references {
                            if *family == Effect::FAMILY {
                                *program = format!("{key}#{program}");
                            }
                        }
                    }
                    family.push((key, typed.clone()));
                } else if descriptor.links.is_some() {
                    documents.push(path.clone());
                }
                self.document(&path)
                    .is_none()
                    .require_with(|| format!("multiple typed owners for {path}"))?;
                (bytes.len() <= JSON_LIMIT).require("composed metadata exceeds size limit")?;
                if !references.is_empty() {
                    links.push((path.clone(), references));
                }
                row.file.document = Some(Box::new(Document {
                    bytes,
                    typed,
                    links: Vec::new(),
                }));
                self.files.insert(public, row.file);
            }
            if let Pattern::Resource { collect, .. } = descriptor.pattern {
                self.catalogues
                    .insert(descriptor.rust_type, collect(family)?);
            }
            checks.push((descriptor, documents));
        }
        self.resolve_links(links)?;
        Ok(checks)
    }
}

impl Index {
    /// Resolve directly against the published namespace. No placeholder
    /// entries or staging keys are needed to recognize forward references.
    fn resolve_links(&mut self, links: Vec<(String, Vec<ResourceReference>)>) -> Result<()> {
        for (path, pending) in links {
            let mut resolved = Vec::with_capacity(pending.len());
            for (family, name, property) in pending {
                let source = || self.describe(&path, &property);
                let target = if let Some(kind) = family.strip_prefix("media:") {
                    // Inline silent instrument samples omit their recording path.
                    if kind == "sample" && name.is_empty() {
                        continue;
                    }
                    Target::Media(
                        self.check_media(kind, &name).map_err(|error| {
                            anyhow::anyhow!(
                                "{path}{property}: {error:#}; reference source {}",
                                source()
                            )
                        })?,
                        name,
                    )
                } else {
                    let owner = self
                        .registry
                        .family_descriptor(family)
                        .with_context(|| format!("unknown resource family {family}"))?;
                    let canonical = owner.pattern.family().expect("registered family");
                    let program = (canonical == Effect::FAMILY)
                        .then(|| EffectRef::new(&name))
                        .transpose()?;
                    let key = program.as_ref().map_or(name.as_str(), |p| p.bank.as_str());
                    let Ok((slot, row)) = self.row(owner, key) else {
                        let target_path = owner.pattern.path(key)?;
                        anyhow::bail!(
                            "{path}{property}: missing {canonical} resource {key}; reference source {}; target source {}",
                            source(),
                            self.describe(&target_path, "$")
                        );
                    };
                    // A checked schema alias carries the playback role of this precise
                    // occurrence. Keep the canonical key in the dependency index.
                    if let Some(check) = self.registry.alias_check(family)
                        && let Err(error) = check(row)
                    {
                        let target = owner.pattern.path(key)?;
                        let field = error
                            .downcast_ref::<crate::resources::PropertyError>()
                            .map_or("$", |error| error.path.as_str());
                        let location = format!(
                            "{path}{property}, written by {}: {canonical} {key} {target}{field}, supplied by {}",
                            source(),
                            self.describe(&target, field)
                        );
                        return Err(error.context(location));
                    }
                    if let Some(reference) = program {
                        // All banks have been published. Check the exact program
                        // only after we know its owning bank exists.
                        let bank = row
                            .downcast_ref::<Effect>()
                            .expect("registered effect bank");
                        bank.member(&reference.bank, &reference.program).map_err(|error| {
                            let target = format!(r#"$["programs"][{:?}]"#, reference.program);
                            anyhow::anyhow!(
                                "{path}{property}: {error}; reference source {}; target source {}",
                                source(), self.describe(&reference.bank.entry_path(), &target)
                            )
                        })?;
                        Target::Program(slot, name)
                    } else {
                        Target::Resource(canonical, slot)
                    }
                };
                resolved.push((target, property));
            }
            self.files
                .get_mut(path.as_str())
                .unwrap()
                .document
                .as_mut()
                .unwrap()
                .links = resolved;
        }
        Ok(())
    }
}
