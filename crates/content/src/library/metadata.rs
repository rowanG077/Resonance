//! Compose real entry documents in layer order using their one Rust descriptor.
use super::*;
use crate::action::{Effect, EffectRef};
use crate::media::links::Role;
use crate::resources::{Admitted, Catalogue, Descriptor, Erased, Pattern, Registry, Resource};
use serde_json::Value;
use std::any::TypeId;
use std::cell::OnceCell;
use symphonia_script::{
    schema::{Graph, ResourceReference},
    value::Value as Managed,
};

type Modules = BTreeMap<String, OnceCell<std::result::Result<String, String>>>;

/// The compiler borrows module text for the duration of a layer. A later
/// layer can change the text by editing just the message table.
struct Sources<'a> {
    index: &'a Index,
    layers: &'a [Layer],
    tables: MessageTables,
    modules: &'a Modules,
}

impl symphonia_script_compiler::SourceResolver for Sources<'_> {
    fn source(&self, module: &str) -> Option<&str> {
        let path = format!("{}.sym", module.replace("::", "/"));
        self.modules
            .get(path.as_str())?
            .get_or_init(|| self.read(&path).map_err(|error| format!("{error:#}")))
            .as_deref()
            .ok()
    }
}

impl<'a> Sources<'a> {
    fn read(&self, path: &str) -> Result<String> {
        let limit = crate::preparation::JSON_LIMIT;
        let (file, _) = self
            .index
            .open_selected(self.layers, &self.tables, path, limit)?;
        String::from_utf8(file.read(limit)?.to_vec())
            .with_context(|| format!("script is not UTF-8: {path}"))
    }

    fn error(&self) -> Option<&str> {
        self.modules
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

type Writers = BTreeMap<String, Arc<Contribution>>;

/// A deletion keeps its authorship for diagnostics and a later replacement.
#[derive(Default)]
struct Row {
    selected: Option<Selected>,
    file: IndexedFile,
    last: Option<usize>,
    writers: Writers,
}

impl Row {
    fn value(&self) -> Option<&Managed> {
        Some(&self.selected.as_ref()?.value)
    }

    fn write(
        &mut self,
        path: &str,
        layers: &[Layer],
        ordinal: usize,
        selected: Option<Selected>,
        edit: Option<&Arc<Contribution>>,
    ) {
        let before = std::mem::replace(&mut self.selected, selected);
        if let Some(edit) = edit {
            changed(
                &mut self.writers,
                before.as_ref().map(|previous| &previous.value),
                self.selected.as_ref().map(|current| &current.value),
                "$",
                edit,
            );
        } else {
            self.writers.clear();
            self.file.layer = Some(ordinal);
        }
        if let Some(previous) = self.last.replace(ordinal)
            && previous != ordinal
        {
            self.file
                .record_override(path, &layers[previous], &layers[ordinal]);
        }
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

#[derive(Debug)]
struct AssetLink {
    name: String,
    role: Role,
    // Direct files still need their diagnostic location for deferred checks.
    property: Option<String>,
}

#[derive(Debug)]
pub(super) struct Document {
    pub bytes: Arc<[u8]>,
    pub(super) typed: Option<Erased>,
    pub references: BTreeMap<&'static str, BTreeMap<String, Vec<String>>>,
    assets: Vec<AssetLink>,
}

pub(super) struct Metadata {
    registry: &'static Registry,
    catalogues: BTreeMap<TypeId, Erased>,
    writers: BTreeMap<String, Writers>,
}

impl fmt::Debug for Metadata {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Metadata")
            .field("families", &self.catalogues.len())
            .finish()
    }
}

impl Metadata {
    pub(super) fn new(registry: &'static Registry) -> Self {
        Self {
            registry,
            catalogues: BTreeMap::new(),
            writers: BTreeMap::new(),
        }
    }

    pub fn property_sources(&self, path: &str) -> impl Iterator<Item = (&str, &Contribution)> {
        self.writers
            .get(path)
            .into_iter()
            .flatten()
            .map(|(key, writer)| (key.as_str(), writer.as_ref()))
    }

    pub fn catalogue<T: Resource>(&self) -> Result<&Catalogue<T>> {
        self.catalogues
            .get(&TypeId::of::<T>())
            .and_then(|value| value.downcast_ref())
            .with_context(|| format!("unregistered resource family {}", T::FAMILY))
    }
}

impl Index {
    pub(super) fn provenance(
        &self,
        path: &str,
        property: &str,
        layers: &[Layer],
    ) -> Option<Contribution> {
        if let Some((_, source)) = self
            .metadata
            .property_sources(path)
            .filter(|(prefix, _)| property.starts_with(prefix))
            .max_by_key(|(prefix, _)| prefix.len())
        {
            return Some(source.clone());
        }
        let selected = self.files.get(path)?;
        if let Some(edits) = selected.edits() {
            let (layer, target) = edits.patches.last()?;
            return Some(layers[*layer].contribution(&format!("{target}.patch")));
        }
        let layer = &layers[selected.layer?];
        (selected.resolved.is_none() || property.starts_with('$')).then(|| layer.contribution(path))
    }

    fn describe(&self, document: &str, property: &str, layers: &[Layer]) -> String {
        self.provenance(document, property, layers)
            .map_or_else(|| "no entry".to_string(), |source| source.to_string())
    }

    pub(super) fn typed(&self, path: &str) -> Option<&Erased> {
        self.document(path)?.typed.as_ref()
    }

    fn check_media(&self, layers: &[Layer], kind: &str, name: &str) -> Result<Role> {
        if !name.contains('#') {
            crate::media::validate_reference(name)?;
            return crate::media::links::check(kind, name, None);
        }
        ensure!(
            !kind.starts_with("file:"),
            "expected a direct file path, found media member {name}"
        );
        let (layer, entry) = self
            .files
            .get(name)
            .and_then(|file| file.layer)
            .map(|ordinal| &layers[ordinal])
            .and_then(|layer| Some((layer, layer.member(name)?)))
            .with_context(|| format!("missing {kind} media {name}"))?;
        crate::media::links::check(kind, name, Some(entry))
            .with_context(|| format!("{name} supplied by {}", layer.contribution(name)))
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
            .filter_map(|(path, file)| Some((path.as_str(), file.document()?)))
    }

    /// Collect roles and referrers together from the final, patched fields.
    #[cfg(any(test, feature = "media-export"))]
    pub(super) fn asset_usage(&self, name: &str) -> (BTreeSet<Role>, Vec<String>) {
        let resource = self
            .index
            .metadata
            .registry
            .owner(name)
            .ok()
            .and_then(|(descriptor, key)| Some((descriptor.pattern.family()?, key)));
        let mut roles = BTreeSet::new();
        let mut consumers = Vec::new();
        for (source, document) in self.documents() {
            let mut used = resource.is_some_and(|(family, key)| {
                document
                    .references
                    .get(family)
                    .is_some_and(|refs| refs.contains_key(key))
            });
            for link in &document.assets {
                if link.name == name {
                    roles.insert(link.role);
                    used = true;
                }
            }
            if used {
                consumers.push(source.to_owned());
            }
        }
        (roles, consumers)
    }

    #[cfg(feature = "media-export")]
    pub(super) fn document_script_type(&self, path: &str) -> Result<&str> {
        let (descriptor, _) = self.index.metadata.registry.owner(path)?;
        Ok(&descriptor.script_type)
    }

    #[cfg(feature = "media-export")]
    pub(crate) fn document_schema(
        &self,
        path: &str,
    ) -> Result<(&Graph, symphonia_script::schema::TypeId)> {
        let registry = self.index.metadata.registry;
        let (descriptor, _) = registry.owner(path)?;
        Ok((&registry.graph, descriptor.schema))
    }

    // Catalogue members and standalone documents have the same schema check,
    // but only standalone documents keep their typed value on the file itself.
    fn check_document<T: 'static>(&self, path: &str) -> Result<()> {
        let (descriptor, _) = self.index.metadata.registry.owner(path)?;
        ensure!(
            descriptor.rust_type == TypeId::of::<T>() && self.index.document(path).is_some(),
            "missing or incorrectly typed metadata {path}"
        );
        Ok(())
    }

    /// Check direct paths without reading payloads. Runtime preparations can
    /// still defer missing files until the corresponding scene is selected.
    pub fn check_media_references(&self) -> Result<()> {
        for (path, document) in self.documents() {
            for link in &document.assets {
                let Some(property) = &link.property else {
                    continue;
                };
                let key = &link.name;
                let result = match link.role {
                    Role::SoundRecipe => {
                        self.check_document::<resonance_audio::effect::Definition>(key)
                    }
                    Role::Overlay => self.check_document::<crate::effect::OverlayArt>(key),
                    Role::FieldScene => self.check_document::<crate::field::document::Scene>(key),
                    Role::FieldActors => self.check_document::<crate::field::document::Actors>(key),
                    Role::Script => self
                        .contains_key(key)
                        .then_some(())
                        .with_context(|| format!("missing script {key}")),
                    _ => self
                        .contains_key(key)
                        .then_some(())
                        .with_context(|| format!("missing media {key}")),
                };
                crate::resources::property(property, result)
                    .map_err(|error| self.attribute(path, error))?;
            }
        }
        Ok(())
    }

    pub fn resource_entry(&self, family: &str, key: &str) -> Result<String> {
        let descriptor = self
            .index
            .metadata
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
        let metadata = &self.index.metadata;
        let descriptor = metadata
            .registry
            .family_descriptor(kind)
            .with_context(|| format!("unknown resource family or type {kind}"))?;
        let family = descriptor.pattern.family().unwrap();
        ensure!(
            expected.is_none_or(|actual| actual == family),
            "resource does not match {kind}"
        );
        let path = self.require_entry(descriptor, family, key)?;
        if let Some(check) = metadata.registry.alias_check(kind) {
            check(self, key).map_err(|e| self.attribute(&path, e))?;
        }
        Ok(family)
    }

    pub(super) fn selected_family(
        &self,
        reference: &symphonia_script::authored::AssetReference,
    ) -> Result<&Descriptor> {
        let family = &reference.family;
        let descriptor = self
            .index
            .metadata
            .registry
            .family_descriptor(family)
            .filter(|descriptor| descriptor.pattern.family() == Some(family.as_str()))
            .with_context(|| format!("unknown resource family {family}"))?;
        self.require_entry(descriptor, family, &reference.key)?;
        Ok(descriptor)
    }
    pub(super) fn validate_links(&self, checks: Vec<LinkCheck>) -> Result<()> {
        for (descriptor, documents) in checks {
            for native in &descriptor.native {
                if let Some(check) = &native.check
                    && let Some(bindings) = self.index.typed(&native.path)
                {
                    for (id, key) in (native.entries)(bindings) {
                        let target = descriptor.pattern.path(key)?;
                        let result =
                            check(self, key).map_err(|error| self.attribute(&target, error));
                        crate::resources::property(format!("$[\"{id}\"]"), result)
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

    pub fn native_asset_if_bound(
        &self,
        domain: &str,
        id: u32,
    ) -> Result<Option<symphonia_script::authored::AssetReference>> {
        let (descriptor, adapter) = self
            .index
            .metadata
            .registry
            .native_selector(domain)
            .with_context(|| format!("unregistered native selector domain {domain}"))?;
        let key = self
            .index
            .typed(&adapter.path)
            .and_then(|bindings| (adapter.target)(bindings, id));
        Ok(key.map(|key| symphonia_script::authored::AssetReference {
            family: descriptor.pattern.family().unwrap().into(),
            key: key.into(),
        }))
    }

    pub fn original_asset(
        &self,
        reference: &symphonia_script::authored::AssetReference,
    ) -> Result<u32> {
        let descriptor = self.selected_family(reference)?;
        let mut ids = BTreeSet::new();
        for adapter in &descriptor.native {
            if adapter.projects_original
                && let Some(bindings) = self.index.typed(&adapter.path)
            {
                ids.extend(
                    (adapter.entries)(bindings)
                        .filter_map(|(id, key)| (key == reference.key).then_some(id)),
                );
            }
        }
        ensure!(
            ids.len() == 1,
            "{} has {} original numeric projections",
            reference.key,
            ids.len()
        );
        Ok(*ids.first().unwrap())
    }

    pub fn native_asset_matches(
        &self,
        reference: &symphonia_script::authored::AssetReference,
        id: u32,
    ) -> Result<bool> {
        let descriptor = self.selected_family(reference)?;
        for adapter in &descriptor.native {
            if let Some(bindings) = self.index.typed(&adapter.path)
                && (adapter.target)(bindings, id) == Some(reference.key.as_str())
            {
                return Ok(true);
            }
        }
        Ok(false)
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

/// Whole documents, patches and translations all write the same field rows.
/// Script projections never become a second source of truth.
struct Composition<'a> {
    registry: &'static Registry,
    layers: &'a [Layer],
    fields: BTreeMap<&'static str, Column>,
    translations: translations::Documents,
}

impl Composition<'_> {
    fn row(&mut self, descriptor: &Descriptor, key: &str) -> &mut Row {
        self.fields
            .get_mut(descriptor.field.as_str())
            .unwrap()
            .row(key)
    }

    fn script_edit(
        &mut self,
        ordinal: usize,
        source: &Arc<Contribution>,
        descriptor: &Descriptor,
        key: &str,
        path: &str,
        value: Option<Managed>,
    ) -> Result<()> {
        let selected = value
            .map(|value| Selected::new(&self.registry.graph, descriptor, value.into()))
            .transpose()?;
        let row = self
            .fields
            .get_mut(descriptor.field.as_str())
            .unwrap()
            .row(key);
        let after = selected.as_ref().map_or(&Managed::Null, |v| &v.value);
        self.translations.edit(path, row.value(), after);
        row.write(path, self.layers, ordinal, selected, Some(source));
        Ok(())
    }

    fn overlay(
        &mut self,
        ordinal: usize,
        sources: &Sources<'_>,
        root: symphonia_script::schema::TypeId,
    ) -> Result<()> {
        let descriptors = &self.registry.descriptors;
        let before: Fields = descriptors
            .iter()
            .map(|descriptor| {
                let field = &descriptor.field;
                (
                    field.clone(),
                    self.fields[field.as_str()].view(&descriptor.pattern),
                )
            })
            .collect();
        let before = Arc::new(before);
        let result = run_patch(
            "overlay",
            sources,
            &self.registry.graph,
            root,
            &Managed::Map(before.clone()),
        )?;
        let Managed::Map(result) = result else {
            anyhow::bail!("expected assets::Library")
        };
        ensure!(
            result.keys().all(|field| before.contains_key(field)),
            "unknown Library field"
        );
        let source = Arc::new(self.layers[ordinal].contribution("overlay.sym"));
        for descriptor in descriptors {
            let field = &descriptor.field;
            let old = &before[field];
            // A partial record clears omitted collections and optional documents.
            let empty = match descriptor.pattern {
                Pattern::Single(_) => Managed::Null,
                _ => Managed::Map(Arc::default()),
            };
            let new = result.get(field).unwrap_or(&empty);
            let mut edit = |key: &str, value: Option<&Managed>| {
                let path = descriptor.pattern.path(key)?;
                self.script_edit(ordinal, &source, descriptor, key, &path, value.cloned())
                    .with_context(|| path)
            };
            if let Pattern::Single(path) = &descriptor.pattern {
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

    fn layer(
        &mut self,
        ordinal: usize,
        paths: &[String],
        mut rows: HashMap<String, Value>,
        sources: &Sources<'_>,
        root: symphonia_script::schema::TypeId,
    ) -> Result<()> {
        let registry = self.registry;
        let layers = self.layers;
        let layer = &layers[ordinal];
        // Contributions are independent until patches run. Read in parallel
        // and commit in path order, retaining the text only for line diffs.
        let documents = paths
            .iter()
            .map(String::as_str)
            .filter(|&path| path.ends_with(".jsonc") && path != DESCRIPTOR)
            .map(|path| (path, rows.remove(path)));
        let translations = &self.translations;
        let inputs = source::read_paths(documents, |(path, row)| {
            let context = || layer.describe(path);
            let (descriptor, key) = registry.owner(path).with_context(context)?;
            let (value, bytes) =
                layer.read_document(path, row, translations.is_diff_target(path))?;
            let selected =
                Selected::new(&registry.graph, descriptor, value).with_context(context)?;
            Ok((path, descriptor, key, bytes, selected))
        })?;
        for (path, descriptor, key, bytes, selected) in inputs {
            self.translations.replace(path, bytes);
            self.row(descriptor, key)
                .write(path, layers, ordinal, Some(selected), None);
        }
        for patch in paths.iter().filter(|path| path.ends_with(".patch.sym")) {
            let path = format!("{}.jsonc", patch.strip_suffix(".patch.sym").unwrap());
            let (descriptor, key) = registry.owner(&path)?;
            let current = self
                .row(descriptor, key)
                .value()
                .filter(|value| !matches!(value, Managed::Null))
                .with_context(|| format!("patch requires an inherited document: {path}"))?;
            let module = patch.strip_suffix(".sym").unwrap().replace('/', "::");
            let value = run_patch(
                &module,
                sources,
                &registry.graph,
                descriptor.schema,
                current,
            )
            .with_context(|| format!("{}: {patch}", layer.name))?;
            self.script_edit(
                ordinal,
                &Arc::new(layer.contribution(patch)),
                descriptor,
                key,
                &path,
                Some(value),
            )
            .with_context(|| format!("{}: {patch}", layer.name))?;
        }
        if paths.iter().any(|path| path == "overlay.sym") {
            self.overlay(ordinal, sources, root)
                .with_context(|| format!("{}: overlay.sym", layer.name))?;
        }
        // Translations follow all edits, even when the owner was added by this overlay.
        for (path, translation) in layer.translations.documents() {
            let (descriptor, key) = registry.owner(path)?;
            let row = self
                .fields
                .get_mut(descriptor.field.as_str())
                .unwrap()
                .row(key);
            let current = row
                .value()
                .filter(|value| !matches!(value, Managed::Null))
                .with_context(|| format!("translation requires an owner: {translation}"))?;
            let selected = self
                .translations
                .apply(layer, path, translation, rows.remove(translation), current)
                .and_then(|value| {
                    Selected::new(&registry.graph, descriptor, value)
                        .with_context(|| format!("{}: {translation}", layer.name))
                })
                .with_context(|| layer.describe(translation))?;
            row.write(
                path,
                layers,
                ordinal,
                Some(selected),
                Some(&Arc::new(layer.contribution(translation))),
            );
        }
        Ok(())
    }
}

fn run_patch(
    module: &str,
    sources: &Sources<'_>,
    graph: &symphonia_script::schema::Graph,
    root: symphonia_script::schema::TypeId,
    value: &Managed,
) -> Result<Managed> {
    let compiled = symphonia_script_compiler::compile_assets(module, sources, graph, root)
        .with_context(|| sources.error().unwrap_or("compile asset patch").to_owned())?;
    let program = Arc::new(compiled.program);
    let mut vm = symphonia_script::vm::Vm::with_normalized_argument(program, root, value)?;
    struct Pure;
    impl symphonia_script::vm::Host for Pure {}
    let result = vm.run(
        &mut Pure,
        &mut symphonia_script::vm::Memory::default(),
        10_000_000,
    )?;
    ensure!(
        matches!(result.event, symphonia_script::vm::RunEvent::Halted),
        "asset patch cannot suspend"
    );
    Ok(vm.into_managed_value()?)
}

// Validate selected supporting documents after every resource catalogue has been published.
pub(super) type LinkCheck = (&'static Descriptor, Vec<String>);

pub(super) fn compose(
    index: &mut Index,
    layers: &[Layer],
    mut inventories: Vec<selection::Inventory>,
    root: symphonia_script::schema::TypeId,
) -> Result<Vec<LinkCheck>> {
    let registry = index.metadata.registry;
    let mut composition = Composition {
        registry,
        layers,
        fields: registry
            .descriptors
            .iter()
            .map(|descriptor| (descriptor.field.as_str(), Column::default()))
            .collect(),
        translations: translations::Documents::new(layers),
    };
    // Overlay directly onto the base package's checked directory index.
    let mut namespace = std::mem::take(&mut inventories[0].package);
    let mut modules = Modules::new();
    for (ordinal, inventory) in inventories.into_iter().enumerate() {
        let paths = index.select_layer(ordinal, layers, inventory.entries, &mut namespace)?;
        // Keep module names but reopen the input. A message edit can change the source.
        for cell in modules.values_mut() {
            cell.take();
        }
        for path in paths.iter().filter(|path| path.ends_with(".sym")) {
            modules.entry(path.clone()).or_default();
        }
        let sources = Sources {
            index,
            layers,
            tables: MessageTables::default(),
            modules: &modules,
        };
        composition.layer(ordinal, &paths, inventory.rows, &sources, root)?;
    }
    index.files.retain(|path, _| {
        if path != DESCRIPTOR && path.ends_with(".jsonc") {
            namespace.remove(path);
            return false;
        }
        true
    });
    let checks = composition.publish(index, &mut namespace)?;
    index.directories.extend(namespace.directories());
    Ok(checks)
}

impl Composition<'_> {
    /// Publish owners in schema order and members in key order. Link checks
    /// start only after every catalogue and supporting document is available.
    fn publish(
        mut self,
        index: &mut Index,
        namespace: &mut PackageInventory,
    ) -> Result<Vec<LinkCheck>> {
        let mut checks = Vec::new();
        let mut links = Vec::new();
        for descriptor in &self.registry.descriptors {
            let mut family = Vec::new();
            let mut documents = Vec::new();
            let rows = self.fields.remove(descriptor.field.as_str()).unwrap().rows;
            for (key, mut row) in rows {
                let path = descriptor.pattern.path(&key)?;
                if !row.writers.is_empty() {
                    index.metadata.writers.insert(path.clone(), row.writers);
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
                    index.document(&path).is_none(),
                    "multiple typed owners for {path}"
                );
                let bytes = serde_json::to_vec(&value)?;
                ensure!(
                    bytes.len() <= crate::preparation::JSON_LIMIT,
                    "composed metadata exceeds size limit"
                );
                if !references.is_empty() {
                    links.push((path.clone(), references));
                }
                row.file.resolved = Some(Box::new(Resolved::Document(Document {
                    bytes: Arc::from(bytes),
                    typed,
                    references: BTreeMap::new(),
                    assets: Vec::new(),
                })));
                index.files.insert(path, row.file);
            }
            if let Pattern::Resource { collect, .. } = descriptor.pattern {
                index
                    .metadata
                    .catalogues
                    .insert(descriptor.rust_type, collect(family)?);
            }
            checks.push((descriptor, documents));
        }
        index.resolve_links(self.layers, links)?;
        Ok(checks)
    }
}

impl Index {
    /// Resolve directly against the published namespace. No placeholder
    /// entries or staging keys are needed to recognize forward references.
    fn resolve_links(
        &mut self,
        layers: &[Layer],
        links: Vec<(String, Vec<ResourceReference>)>,
    ) -> Result<()> {
        let mut programs = Vec::new();
        for (path, pending) in links {
            let mut references = BTreeMap::<_, BTreeMap<String, Vec<String>>>::new();
            let mut assets = Vec::new();
            for (family, key, property) in pending {
                let source = || self.describe(&path, &property, layers);
                if let Some(kind) = family.strip_prefix("media:") {
                    // Inline silent instrument samples omit their recording path.
                    if kind == "sample" && key.is_empty() {
                        continue;
                    }
                    let role = self.check_media(layers, kind, &key).map_err(|error| {
                        anyhow::anyhow!(
                            "{path}{property}: {error:#}; reference source {}",
                            source()
                        )
                    })?;
                    assets.push(AssetLink {
                        property: (!key.contains('#')).then_some(property),
                        name: key,
                        role,
                    });
                    continue;
                }
                let target = self
                    .metadata
                    .registry
                    .family_descriptor(&family)
                    .with_context(|| format!("unknown resource family {family}"))?;
                let Pattern::Resource {
                    family: canonical,
                    contains,
                    ..
                } = target.pattern
                else {
                    unreachable!("only resources are registered as families")
                };
                let key = if canonical == Effect::FAMILY {
                    let reference =
                        EffectRef::new(&key).map_err(|error| anyhow::anyhow!("{error}"))?;
                    let owner = reference.bank.as_str().to_owned();
                    programs.push((path.clone(), property.clone(), reference));
                    assets.push(AssetLink {
                        name: key,
                        role: Role::Program,
                        property: None,
                    });
                    owner
                } else {
                    key
                };
                if !contains(&self.metadata.catalogues[&target.rust_type], &key) {
                    let target_path = target.pattern.path(&key)?;
                    anyhow::bail!(
                        "{path}{property}: missing {family} resource {key}; reference source {}; target source {}",
                        source(),
                        self.describe(&target_path, "$", layers)
                    );
                }
                references
                    .entry(canonical)
                    .or_default()
                    .entry(key)
                    .or_default()
                    .push(property);
            }
            let file = self.files.get_mut(&path).unwrap();
            let Some(Resolved::Document(document)) = file.resolved.as_deref_mut() else {
                unreachable!("only published documents have pending links")
            };
            document.references = references;
            document.assets = assets;
        }
        // Preserve the distinction between an absent bank and a missing program.
        for (path, property, reference) in programs {
            reference
                .member(self.metadata.catalogue()?)
                .map_err(|error| {
                    let target = format!(r#"$["programs"][{:?}]"#, reference.program);
                    anyhow::anyhow!(
                        "{path}{property}: {error}; reference source {}; target source {}",
                        self.describe(&path, &property, layers),
                        self.describe(&reference.bank.entry_path(), &target, layers),
                    )
                })?;
        }
        Ok(())
    }
}
