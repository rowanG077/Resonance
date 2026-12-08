//! Compose real entry documents in layer order using their one Rust descriptor.
use super::*;
use crate::action::{Effect, EffectRef};
use crate::media::links::Role;
use crate::resources::{Admitted, Descriptor, Pattern, property};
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
                    .map(|path| (path.as_str(), OnceCell::new()))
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

/// The typed value and the exact normalized value passed to a patch are
/// produced together. A replacement discards both, including stale links.
struct Selected {
    typed: Admitted,
    value: Managed,
    references: Vec<ResourceReference>,
}

impl Selected {
    fn new(graph: &Graph, descriptor: &Descriptor, input: Value) -> Result<Self> {
        let (value, references) = graph
            .normalize_with_references(descriptor.schema, input, 2)
            .map_err(anyhow::Error::msg)?;
        Ok(Self {
            typed: (descriptor.admit)(&value)?,
            value: Managed::from(value),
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
    // Source text exists only if a later language diff needs this row.
    original: Option<Box<translations::Original>>,
}

impl Row {
    fn value(&self) -> Option<&Managed> {
        Some(&self.selected.as_ref()?.value)
    }

    fn live(&self) -> Option<&Managed> {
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
            let previous = self.selected.as_ref().map(|value| &value.value);
            let current = selected.as_ref().map(|value| &value.value);
            changed(&mut self.writers, previous, current, "$", author);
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

    fn script_edit(
        &mut self,
        pass: &Sources<'_>,
        owner: &Descriptor,
        path: &str,
        value: Option<Managed>,
        source: &Arc<Contribution>,
    ) -> Result<()> {
        let selected = value
            .map(|v| Selected::new(&pass.index.registry.graph, owner, v.into()))
            .transpose()?;
        // Modifying the value invalidates the source text for subsequent line diffs.
        if self.original.is_some()
            && self.value() != Some(selected.as_ref().map_or(&Managed::Null, |v| &v.value))
        {
            self.original = None;
        }
        self.write(pass, path, selected, Some(source));
        Ok(())
    }
}

/// Keep only the real rows between layers. Materialize a VM collection on
/// demand for whole-library overlays and reuse every unchanged collection.
#[derive(Default)]
struct Column {
    rows: BTreeMap<String, Row>,
    projection: OnceCell<Managed>,
}

impl Column {
    fn row(&mut self, key: &str) -> &mut Row {
        self.projection.take();
        self.rows.entry(key.into()).or_default()
    }

    fn view(&self, pattern: &Pattern) -> Managed {
        self.projection
            .get_or_init(|| match pattern {
                Pattern::Single(path) => self
                    .rows
                    .get(path)
                    .and_then(Row::value)
                    .cloned()
                    .unwrap_or(Managed::Null),
                _ => Managed::Map(Arc::new(
                    self.rows
                        .iter()
                        .filter_map(|(key, row)| Some((key.clone(), row.value()?.clone())))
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

// A reference has one source property, including named programs whose bank
// is a resource and whose full selector is an editable media dependency.
#[derive(Debug)]
enum Target {
    Resource(&'static str),
    Media(Role),
}

#[derive(Debug)]
pub(super) struct Document {
    pub bytes: Arc<[u8]>,
    pub(super) typed: Option<Erased>,
    links: Vec<(Target, String, String)>,
}

impl Document {
    pub(super) fn resources(&self, family: &str) -> impl Iterator<Item = (&str, &str)> {
        self.links.iter().filter_map(move |(kind, name, property)| {
            let Target::Resource(owner) = kind else {
                return None;
            };
            (*owner == family).then(|| {
                let key = if family == Effect::FAMILY {
                    name.split_once('#').unwrap().0
                } else {
                    name.as_str()
                };
                (key, property.as_str())
            })
        })
    }

    fn assets(&self) -> impl Iterator<Item = (Role, &str, &str)> {
        self.links.iter().filter_map(|(target, name, property)| {
            let role = match target {
                Target::Media(role) => *role,
                Target::Resource(family) if *family == Effect::FAMILY => Role::Program,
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

    fn row(&self, owner: &Descriptor, key: &str) -> Result<&dyn std::any::Any> {
        let Pattern::Resource { lookup, family, .. } = owner.pattern else {
            anyhow::bail!("{} is not a resource family", owner.field)
        };
        lookup(&self.catalogues[&owner.rust_type], key)
            .with_context(|| format!("missing {family} resource {key}"))
    }

    // Share standalone documents directly. A resource lives inline in the
    // catalogue, so only copy the one selected row for mutable preparation.
    pub(super) fn selected_row<T: Clone + Send + Sync + 'static>(
        &self,
        path: &str,
        bytes: &Arc<[u8]>,
    ) -> Option<Arc<T>> {
        if let Some(value) = &self.selected(path, bytes)?.typed {
            return value.clone().downcast().ok();
        }
        let (owner, key) = self.registry.owner(path).ok()?;
        Some(Arc::new(
            self.row(owner, key).ok()?.downcast_ref::<T>()?.clone(),
        ))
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
        self.document(path)?.typed.as_ref()
    }

    fn check_media(&self, kind: &str, name: &str) -> Result<Role> {
        if !name.contains('#') {
            crate::media::validate_reference(name)?;
            return crate::media::links::check(kind, name, None);
        }
        ensure!(
            !kind.starts_with("file:"),
            "expected a direct file path, found media member {name}"
        );
        let (layer, entry) = self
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
            .filter_map(|(path, file)| Some((path.as_str(), file.document.as_deref()?)))
    }

    /// Collect roles and referrers together from the final, patched fields.
    #[cfg(any(test, feature = "media-export"))]
    pub(super) fn asset_usage(&self, name: &str) -> (BTreeSet<Role>, Vec<String>) {
        let resource = self
            .index
            .registry
            .owner(name)
            .ok()
            .and_then(|(descriptor, key)| Some((descriptor.pattern.family()?, key)));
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

    // Catalogue members and standalone documents have the same schema check,
    // but only standalone documents keep their typed value on the file itself.
    fn check_document<T: 'static>(&self, path: &str) -> Result<()> {
        let (descriptor, _) = self.index.registry.owner(path)?;
        requirements!("missing or incorrectly typed metadata {path}" =>
            descriptor.rust_type == TypeId::of::<T>(), self.index.document(path).is_some()
        );
        Ok(())
    }

    /// Check direct paths without reading payloads. Runtime preparations can
    /// still defer missing files until the corresponding scene is selected.
    pub fn check_media_references(&self) -> Result<()> {
        for (path, document) in self.documents() {
            for (role, key, location) in
                document.assets().filter(|(_, name, _)| !name.contains('#'))
            {
                let result = match role {
                    Role::Overlay => self.check_document::<crate::effect::OverlayArt>(key),
                    Role::FieldScene => self.check_document::<crate::field::document::Scene>(key),
                    Role::FieldActors => self.check_document::<crate::field::document::Actors>(key),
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
        ensure!(
            self.index.document(&path).is_some(),
            "missing {family} resource {key}"
        );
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
        requirements!("resource does not match {kind}" =>
            expected.is_none_or(|actual| actual == family)
        );
        let path = self.require_entry(descriptor, family, key)?;
        if let Some(check) = metadata.registry.alias_check(kind) {
            metadata
                .row(descriptor, key)
                .and_then(check)
                .map_err(|e| self.attribute(&path, e))?;
        }
        Ok(family)
    }

    pub(super) fn selected_family(&self, reference: &AssetReference) -> Result<&Descriptor> {
        let family = &reference.family;
        let descriptor = self
            .index
            .registry
            .family_descriptor(family)
            .filter(|descriptor| descriptor.pattern.family() == Some(family.as_str()))
            .with_context(|| format!("unknown resource family {family}"))?;
        self.require_entry(descriptor, family, &reference.key)?;
        Ok(descriptor)
    }
    /// Only binding tables that were actually selected participate in
    /// link validation, forward lookup and inverse numeric projections.
    fn native_tables<'a>(
        &'a self,
        descriptor: &'a Descriptor,
    ) -> impl Iterator<Item = (&'a crate::resources::NativeAdapter, &'a Erased)> {
        descriptor
            .native
            .iter()
            .filter_map(|adapter| Some((adapter, self.index.typed(&adapter.path)?)))
    }

    pub(super) fn validate_links(&self, checks: Vec<LinkCheck>) -> Result<()> {
        for (descriptor, documents) in checks {
            for (native, bindings) in self.native_tables(descriptor) {
                if let Some(check) = &native.check {
                    for (id, key) in (native.entries)(bindings) {
                        let target = descriptor.pattern.path(key)?;
                        let result = self
                            .index
                            .row(descriptor, key)
                            .and_then(check)
                            .map_err(|error| self.attribute(&target, error));
                        property(format!("$[\"{id}\"]"), result)
                            .map_err(|error| self.attribute(&native.path, error))?;
                    }
                }
            }
            if let Some(validate) = &descriptor.links {
                validate(self, &documents)?;
            }
        }
        Ok(())
    }

    pub fn native_asset_if_bound(&self, domain: &str, id: u32) -> Result<Option<AssetReference>> {
        let (descriptor, adapter) = self
            .index
            .registry
            .native_selector(domain)
            .with_context(|| format!("unregistered native selector domain {domain}"))?;
        let key = self
            .index
            .typed(&adapter.path)
            .and_then(|bindings| (adapter.target)(bindings, id));
        Ok(key.map(|key| AssetReference {
            family: descriptor.pattern.family().unwrap().into(),
            key: key.into(),
        }))
    }

    pub fn original_asset(&self, reference: &AssetReference) -> Result<u32> {
        let descriptor = self.selected_family(reference)?;
        let ids: BTreeSet<_> = self
            .native_tables(descriptor)
            .filter(|(adapter, _)| adapter.projects_original)
            .flat_map(|(adapter, bindings)| (adapter.entries)(bindings))
            .filter_map(|(id, key)| (key == reference.key).then_some(id))
            .collect();
        ensure!(
            ids.len() == 1,
            "{} has {} original numeric projections",
            reference.key,
            ids.len()
        );
        Ok(*ids.first().unwrap())
    }

    pub fn native_asset_matches(&self, reference: &AssetReference, id: u32) -> Result<bool> {
        let descriptor = self.selected_family(reference)?;
        Ok(self.native_tables(descriptor).any(|(adapter, bindings)| {
            (adapter.target)(bindings, id) == Some(reference.key.as_str())
        }))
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
    diffs: BTreeSet<String>,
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
        requirements!("unknown Library field" =>
            result.keys().all(|field| before.contains_key(field))
        );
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
                    .script_edit(pass, owner, &path, value.cloned(), &author)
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

    fn apply(
        &mut self,
        pass: &Sources<'_>,
        paths: &[String],
        mut rows: HashMap<String, Value>,
        root: Schema,
    ) -> Result<()> {
        let registry = pass.index.registry;
        let layer = pass.layer();
        // Contributions are independent until patches run. Read in parallel
        // and commit in path order, retaining the text only for line diffs.
        let documents = paths
            .iter()
            .map(String::as_str)
            .filter(|&path| path.ends_with(".jsonc") && path != DESCRIPTOR)
            .map(|path| (path, rows.remove(path)));
        let diffs = &self.diffs;
        let inputs = source::read_paths(documents, |(path, row)| {
            let context = || layer.describe(path);
            let (owner, key) = registry.owner(path).with_context(context)?;
            let (value, bytes) = layer.read_document(path, row, diffs.contains(path))?;
            let selected = Selected::new(&registry.graph, owner, value).with_context(context)?;
            Ok((path, owner, key, bytes, selected))
        })?;
        for (path, owner, key, bytes, selected) in inputs {
            let row = self.row(owner, key);
            row.original = bytes.map(translations::Original::new);
            row.write(pass, path, Some(selected), None);
        }
        for patch in paths.iter().filter(|path| path.ends_with(".patch.sym")) {
            let path = format!("{}.jsonc", patch.strip_suffix(".patch.sym").unwrap());
            let (owner, key) = registry.owner(&path)?;
            let row = self.row(owner, key);
            let current = row
                .live()
                .with_context(|| format!("patch requires an inherited document: {path}"))?;
            let module = patch.strip_suffix(".sym").unwrap().replace('/', "::");
            let author = Arc::new(layer.contribution(patch));
            pass.patch(&module, owner.schema, current)
                .and_then(|v| row.script_edit(pass, owner, &path, Some(v), &author))
                .with_context(|| format!("{}: {patch}", layer.name))?;
        }
        if paths.iter().any(|path| path == "overlay.sym") {
            self.overlay(pass, root)
                .with_context(|| format!("{}: overlay.sym", layer.name))?;
        }
        // Translations follow all edits, even when the owner was added by this overlay.
        for (path, translation) in &layer.translations {
            let (owner, key) = registry.owner(path)?;
            let keep = self.diffs.contains(path);
            let row = self.row(owner, key);
            let current = row
                .live()
                .with_context(|| format!("translation requires an owner: {translation}"))?
                .clone();
            let selected = translations::apply(
                layer,
                translation,
                rows.remove(translation),
                &current,
                keep,
                &mut row.original,
            )
            .and_then(|value| {
                Selected::new(&registry.graph, owner, value)
                    .with_context(|| format!("{}: {translation}", layer.name))
            })
            .with_context(|| layer.describe(translation))?;
            let author = Arc::new(layer.contribution(translation));
            row.write(pass, path, Some(selected), Some(&author));
        }
        Ok(())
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
        requirements!("asset patch cannot suspend" => matches!(result.event, RunEvent::Halted));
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
            diffs: inventories
                .iter()
                .flat_map(|inventory| &inventory.layer.translations)
                .filter(|(_, file)| file.ends_with(".patch"))
                .map(|(path, _)| path.clone())
                .collect(),
        };
        // Overlay directly onto the base package's checked directory index.
        let mut namespace = std::mem::take(&mut inventories[0].package);
        for (ordinal, inventory) in inventories.into_iter().enumerate() {
            self.layers.push(inventory.layer);
            let paths = self.select_layer(ordinal, inventory.entries, &mut namespace)?;
            let pass = Sources {
                index: self,
                ordinal,
                tables: MessageTables::default(),
                modules: OnceCell::new(),
            };
            composition.apply(&pass, &paths, inventory.rows, root)?;
        }
        self.files.retain(|path, _| {
            let metadata = path != DESCRIPTOR && path.ends_with(".jsonc");
            if metadata {
                namespace.remove(path);
            }
            !metadata
        });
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
                // A null single document is the script representation of absence.
                if matches!(descriptor.pattern, Pattern::Single(_))
                    && matches!(value, Managed::Null)
                {
                    continue;
                }
                validate_path(&path)?;
                namespace.overlay(&path, false)?;
                let typed = if matches!(descriptor.pattern, Pattern::Resource { .. }) {
                    if descriptor.pattern.family() == Some(Effect::FAMILY) {
                        // Particle children select a named program in their own bank.
                        for (family, program, _) in &mut references {
                            if family == Effect::FAMILY {
                                *program = format!("{key}#{program}");
                            }
                        }
                    }
                    family.push((key, typed));
                    None
                } else {
                    if descriptor.links.is_some() {
                        documents.push(path.clone());
                    }
                    Some(Arc::from(typed))
                };
                ensure!(
                    self.document(&path).is_none(),
                    "multiple typed owners for {path}"
                );
                let bytes = serde_json::to_vec(&value)?;
                requirements!("composed metadata exceeds size limit" => bytes.len() <= JSON_LIMIT);
                if !references.is_empty() {
                    links.push((path.clone(), references));
                }
                row.file.document = Some(Box::new(Document {
                    bytes: bytes.into(),
                    typed,
                    links: Vec::new(),
                }));
                self.files.insert(path, row.file);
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
        let mut programs = Vec::new();
        for (path, pending) in links {
            let mut resolved = Vec::with_capacity(pending.len());
            for (family, name, property) in pending {
                let source = || self.describe(&path, &property);
                let target = if let Some(kind) = family.strip_prefix("media:") {
                    // Inline silent instrument samples omit their recording path.
                    if kind == "sample" && name.is_empty() {
                        continue;
                    }
                    Target::Media(self.check_media(kind, &name).map_err(|error| {
                        anyhow::anyhow!(
                            "{path}{property}: {error:#}; reference source {}",
                            source()
                        )
                    })?)
                } else {
                    let owner = self
                        .registry
                        .family_descriptor(&family)
                        .with_context(|| format!("unknown resource family {family}"))?;
                    let canonical = owner.pattern.family().expect("registered family");
                    let key = if canonical == Effect::FAMILY {
                        let reference =
                            EffectRef::new(&name).map_err(|error| anyhow::anyhow!("{error}"))?;
                        programs
                            .push_mut((path.clone(), property.clone(), reference))
                            .2
                            .bank
                            .as_str()
                    } else {
                        &name
                    };
                    let Ok(row) = self.row(owner, key) else {
                        let target_path = owner.pattern.path(key)?;
                        anyhow::bail!(
                            "{path}{property}: missing {canonical} resource {key}; reference source {}; target source {}",
                            source(),
                            self.describe(&target_path, "$")
                        );
                    };
                    // A checked schema alias carries the playback role of this precise
                    // occurrence. Keep the canonical key in the dependency index.
                    if let Some(check) = self.registry.alias_check(&family)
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
                    Target::Resource(canonical)
                };
                resolved.push((target, name, property));
            }
            self.files
                .get_mut(&path)
                .unwrap()
                .document
                .as_mut()
                .unwrap()
                .links = resolved;
        }
        // Preserve the distinction between an absent bank and a missing program.
        for (path, property, reference) in programs {
            reference.member(self.catalogue()?).map_err(|error| {
                let target = format!(r#"$["programs"][{:?}]"#, reference.program);
                anyhow::anyhow!(
                    "{path}{property}: {error}; reference source {}; target source {}",
                    self.describe(&path, &property),
                    self.describe(&reference.bank.entry_path(), &target),
                )
            })?;
        }
        Ok(())
    }
}
