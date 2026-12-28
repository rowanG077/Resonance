//! Compose real entry documents in layer order using their one Rust descriptor.
use super::*;
use crate::action::{Effect, EffectRef};
use crate::media::links::Role;
use crate::resources::{Admitted, Catalogue, Descriptor, Erased, Pattern, Registry, Resource};
use serde_json::{Map, Value};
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

#[derive(Default)]
struct Writes {
    admitted: Option<Admitted>,
    references: Vec<ResourceReference>,
    physical: Option<usize>,
    layers: Vec<usize>,
    properties: BTreeMap<String, Arc<Contribution>>,
}

impl Writes {
    /// Normalize just the entry that changed. Link targets can be supplied by
    /// a later layer, so keep the reference paths until composition finishes.
    fn admit(
        &mut self,
        graph: &Graph,
        descriptor: &Descriptor,
        layer: usize,
        input: Option<Value>,
        edit: Option<(Option<&Managed>, &Arc<Contribution>)>,
    ) -> Result<Managed> {
        let value = if let Some(input) = input {
            let (value, references) = graph
                .normalize_with_references(descriptor.schema, input, 2)
                .map_err(anyhow::Error::msg)?;
            self.references = references;
            self.admitted = Some((descriptor.admit)(&value)?);
            Some(Managed::from(value))
        } else {
            self.admitted = None;
            self.references.clear();
            None
        };
        if let Some((before, source)) = edit {
            changed(&mut self.properties, before, value.as_ref(), "$", source);
        } else {
            self.properties.clear();
            self.physical = Some(layer);
        }
        if self.layers.last() != Some(&layer) {
            self.layers.push(layer);
        }
        Ok(value.unwrap_or(Managed::Null))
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
    writers: &mut BTreeMap<String, Arc<Contribution>>,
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
    writers: BTreeMap<String, Writes>,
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
            .flat_map(|writes| writes.properties.iter())
            .map(|(key, writer)| (key.as_str(), writer.as_ref()))
    }

    pub fn provenance(
        &self,
        document: &str,
        property: &str,
        layers: &[Layer],
    ) -> Option<Contribution> {
        let writes = self.writers.get(document)?;
        if let Some((_, source)) = writes
            .properties
            .iter()
            .filter(|(path, _)| property.starts_with(path.as_str()))
            .max_by_key(|(path, _)| path.len())
        {
            return Some(source.as_ref().clone());
        }
        let layer = &layers[writes.physical?];
        property
            .starts_with('$')
            .then(|| layer.contribution(document))
    }

    pub fn catalogue<T: Resource>(&self) -> Result<&Catalogue<T>> {
        self.catalogues
            .get(&TypeId::of::<T>())
            .and_then(|value| value.downcast_ref())
            .with_context(|| format!("unregistered resource family {}", T::FAMILY))
    }

    fn describe(&self, document: &str, property: &str, layers: &[Layer]) -> String {
        self.provenance(document, property, layers)
            .map_or_else(|| "no entry".to_string(), |source| source.to_string())
    }
}
impl Index {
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
            .filter_map(|(path, file)| Some((path.as_str(), file.resolved.as_deref()?)))
    }

    /// Collect roles and referrers together from the final, patched fields.
    #[cfg(any(test, feature = "media-export"))]
    pub(super) fn asset_usage(&self, name: &str) -> (BTreeSet<Role>, Vec<String>) {
        let resource = owner(&self.index.metadata.registry.descriptors, name)
            .ok()
            .and_then(|(descriptor, key)| Some((descriptor.family?, key)));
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
        let (descriptor, _) = owner(&self.index.metadata.registry.descriptors, path)?;
        Ok(&descriptor.script_type)
    }

    #[cfg(feature = "media-export")]
    pub(crate) fn document_schema(
        &self,
        path: &str,
    ) -> Result<(&Graph, symphonia_script::schema::TypeId)> {
        let registry = self.index.metadata.registry;
        let (descriptor, _) = owner(&registry.descriptors, path)?;
        Ok((&registry.graph, descriptor.schema))
    }

    // Catalogue members and standalone documents have the same schema check,
    // but only standalone documents keep their typed value on the file itself.
    fn check_document<T: 'static>(&self, path: &str) -> Result<()> {
        let (descriptor, _) = owner(&self.index.metadata.registry.descriptors, path)?;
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
        if descriptor.family == Some(Effect::FAMILY) && key.contains('#') {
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
        let family = descriptor.family.unwrap();
        ensure!(
            expected.is_none_or(|actual| actual == family),
            "resource does not match {kind}"
        );
        let path = self.require_entry(descriptor, family, key)?;
        if let Some(Some(check)) = descriptor.aliases.get(kind) {
            check(&metadata.catalogues[&descriptor.rust_type], key)
                .map_err(|e| self.attribute(&path, e))?;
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
            .filter(|descriptor| descriptor.family == Some(family.as_str()))
            .with_context(|| format!("unknown resource family {family}"))?;
        self.require_entry(descriptor, family, &reference.key)?;
        Ok(descriptor)
    }
    pub(super) fn validate_links(&self, checks: Vec<LinkCheck>) -> Result<()> {
        let metadata = &self.index.metadata;
        for (descriptor, documents) in checks {
            for native in &descriptor.native {
                if let Some(check) = &native.check
                    && let Some(bindings) = self.index.typed(&native.path)
                {
                    for (id, key) in (native.entries)(bindings) {
                        let target = descriptor.pattern.path(key)?;
                        let result = check(&metadata.catalogues[&descriptor.rust_type], key)
                            .map_err(|error| self.attribute(&target, error));
                        crate::resources::property(format!("$[\"{id}\"]"), result)
                            .map_err(|error| self.attribute(&native.path, error))?;
                    }
                }
            }
            if let Some(validate) = &descriptor.links {
                if descriptor.family.is_some() {
                    validate(&metadata.catalogues[&descriptor.rust_type], "", self)?;
                } else {
                    for path in documents {
                        let value = self
                            .index
                            .typed(&path)
                            .expect("admitted supporting document");
                        validate(value, &path, self)
                            .map_err(|error| self.attribute(&path, error))?;
                    }
                }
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
            family: descriptor.family.unwrap().into(),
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

fn owner<'schema, 'path>(
    descriptors: &'schema [Descriptor],
    path: &'path str,
) -> Result<(&'schema Descriptor, &'path str)> {
    let mut matches = descriptors
        .iter()
        .filter_map(|descriptor| descriptor.pattern.key(path).map(|key| (descriptor, key)));
    let (descriptor, key) = matches
        .next()
        .with_context(|| format!("unregistered metadata entry {path}"))?;
    ensure!(
        matches.next().is_none(),
        "ambiguous metadata ownership {path}"
    );
    Ok((descriptor, key))
}

fn slot<'a>(state: &'a mut Fields, descriptor: &Descriptor, key: &str) -> Result<&'a mut Managed> {
    let field = state
        .get_mut(&descriptor.field)
        .expect("registered Library field");
    let slot = match (&descriptor.pattern, field) {
        (Pattern::Single(_), field) => field,
        (_, Managed::Map(members)) => Arc::make_mut(members)
            .entry(key.to_owned())
            .or_insert(Managed::Null),
        _ => anyhow::bail!("expected a Library collection"),
    };
    Ok(slot)
}

// The VM copies only the path it edits. Equality of shared nodes is constant
// time even for families containing thousands of large, unrelated documents.
fn same(a: &Managed, b: &Managed) -> bool {
    match (a, b) {
        (Managed::Map(a), Managed::Map(b)) if Arc::ptr_eq(a, b) => true,
        (Managed::List(a), Managed::List(b)) if Arc::ptr_eq(a, b) => true,
        _ => a == b,
    }
}

fn overlay(
    registry: &Registry,
    state: &mut Fields,
    result: Managed,
    writers: &mut BTreeMap<String, Writes>,
    translations: &mut translations::Documents,
    ordinal: usize,
    source: &Arc<Contribution>,
) -> Result<()> {
    let Managed::Map(result) = result else {
        anyhow::bail!("expected assets::Library")
    };
    ensure!(
        result.keys().all(|field| state.contains_key(field)),
        "unknown Library field"
    );
    for descriptor in &registry.descriptors {
        let field = &descriptor.field;
        let before = state.get_mut(field).expect("registered Library field");
        // Library fields have defaults. A newly constructed, partial record
        // clears omitted collections and optional supporting documents.
        let empty = match descriptor.pattern {
            Pattern::Single(_) => Managed::Null,
            _ => Managed::Map(Arc::default()),
        };
        let after = result.get(field).unwrap_or(&empty);
        let mut edit = |path: String, old: Option<&Managed>, new: Option<&Managed>| {
            let admitted = writers
                .entry(path.clone())
                .or_default()
                .admit(
                    &registry.graph,
                    descriptor,
                    ordinal,
                    new.cloned().map(Value::from),
                    Some((old, source)),
                )
                .with_context(|| path.clone())?;
            translations.edit(&path, old, &admitted);
            Ok::<_, anyhow::Error>(admitted)
        };
        if let Pattern::Single(path) = &descriptor.pattern {
            if !same(before, after) {
                let present = |v: &Managed| !matches!(v, Managed::Null);
                *before = edit(
                    path.clone(),
                    present(before).then_some(&*before),
                    present(after).then_some(after),
                )?;
            }
            continue;
        }
        let (Managed::Map(old), Managed::Map(new)) = (before, after) else {
            anyhow::bail!("expected collection {field}");
        };
        if Arc::ptr_eq(old, new) {
            continue;
        }
        let edits = edited_members(old, new)
            .map(|(key, before, after)| {
                let value = edit(descriptor.pattern.path(key)?, before, after)?;
                Ok((key.clone(), after.map(|_| value)))
            })
            .collect::<Result<Vec<_>>>()?;
        let old = Arc::make_mut(old);
        for (key, value) in edits {
            if let Some(value) = value {
                old.insert(key, value);
            } else {
                old.remove(&key);
            }
        }
    }
    Ok(())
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
    let mut vm = symphonia_script_vm::Vm::with_normalized_argument(program, root, value)?;
    struct Pure;
    impl symphonia_script_vm::Host for Pure {}
    let result = vm.run(
        &mut Pure,
        &mut symphonia_script_vm::Memory::default(),
        10_000_000,
    )?;
    ensure!(
        matches!(result.event, symphonia_script_vm::RunEvent::Halted),
        "asset patch cannot suspend"
    );
    Ok(vm.into_managed_value()?)
}

// Validate selected supporting documents after every resource catalogue has been published.
pub(super) type LinkCheck = (&'static Descriptor, Vec<String>);

struct Input<'a> {
    path: &'a str,
    descriptor: &'static Descriptor,
    key: &'a str,
    bytes: Option<Arc<[u8]>>,
    value: Managed,
    writes: Writes,
}

pub(super) fn compose(
    index: &mut Index,
    layers: &[Layer],
    mut inventories: Vec<selection::Inventory>,
    root: symphonia_script::schema::TypeId,
) -> Result<Vec<LinkCheck>> {
    let registry = index.metadata.registry;
    let checked = registry.graph.checked().map_err(anyhow::Error::msg)?;
    let Managed::Map(fields) = Managed::from(
        checked
            .normalize(root, Value::Object(Map::new()))
            .map_err(anyhow::Error::msg)?,
    ) else {
        anyhow::bail!("invalid Library schema")
    };
    let mut state = Arc::unwrap_or_clone(fields);
    // The base already indexed all its names and their parent directories.
    // Overlay mods directly onto that index instead of rebuilding it per row.
    let mut namespace = std::mem::take(&mut inventories[0].package);
    let mut modules = Modules::new();
    let mut writers = BTreeMap::<String, Writes>::new();
    let mut translations = translations::Documents::new(layers);
    for (ordinal, (layer, inventory)) in layers.iter().zip(inventories).enumerate() {
        let selection::Inventory {
            entries, mut rows, ..
        } = inventory;
        let paths = index.select_layer(ordinal, layers, entries, &mut namespace)?;
        // Only scripts can be imported. Keep their names across layers but
        // discard compiled inputs because later mods can patch their text.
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
        // Full documents within a layer are independent. Publish them in
        // path order before applying any patches or looking up links.
        let documents = paths
            .iter()
            .map(String::as_str)
            .filter(|&path| path.ends_with(".jsonc") && path != DESCRIPTOR)
            .map(|path| {
                (
                    path,
                    writers.remove(path).unwrap_or_default(),
                    rows.remove(path),
                )
            });
        let inputs = source::read_paths(documents, |(path, mut writes, row)| {
            let context = || layer.describe(path);
            let (descriptor, key) = owner(&registry.descriptors, path).with_context(context)?;
            let (value, bytes) =
                layer.read_document(path, row, translations.is_diff_target(path))?;
            let value = writes
                .admit(checked, descriptor, ordinal, Some(value), None)
                .with_context(context)?;
            Ok(Input {
                path,
                descriptor,
                key,
                bytes,
                value,
                writes,
            })
        })?;
        for Input {
            path,
            descriptor,
            key,
            bytes,
            value,
            writes,
        } in inputs
        {
            translations.replace(path, bytes);
            *slot(&mut state, descriptor, key)? = value;
            writers.insert(path.to_owned(), writes);
        }
        for patch in paths.iter().filter(|path| path.ends_with(".patch.sym")) {
            let path = format!("{}.jsonc", patch.strip_suffix(".patch.sym").unwrap());
            let (descriptor, key) = owner(&registry.descriptors, &path)?;
            let slot = slot(&mut state, descriptor, key)?;
            ensure!(
                !matches!(slot, Managed::Null),
                "patch requires an inherited document: {path}"
            );
            let module = patch.strip_suffix(".sym").unwrap().replace('/', "::");
            let value = run_patch(&module, &sources, &registry.graph, descriptor.schema, slot)
                .with_context(|| format!("{}: {patch}", layer.name))?;
            let source = Arc::new(layer.contribution(patch));
            let admitted = writers
                .entry(path.clone())
                .or_default()
                .admit(
                    checked,
                    descriptor,
                    ordinal,
                    Some(value.into()),
                    Some((Some(slot), &source)),
                )
                .with_context(|| format!("{}: {patch}", layer.name))?;
            translations.edit(&path, Some(slot), &admitted);
            *slot = admitted;
        }
        if paths.iter().any(|path| path == "overlay.sym") {
            let previous = Managed::Map(Arc::new(state.clone()));
            let result = run_patch("overlay", &sources, checked, root, &previous)
                .with_context(|| format!("{}: overlay.sym", layer.name))?;
            drop(previous);
            overlay(
                registry,
                &mut state,
                result,
                &mut writers,
                &mut translations,
                ordinal,
                &Arc::new(layer.contribution("overlay.sym")),
            )
            .with_context(|| format!("{}: overlay.sym", layer.name))?;
        }
        // A layer's scripts see the same inputs whether the owner was
        // inherited, supplied here, or added by the overlay itself.
        for (path, translation) in layer.translations.documents() {
            let (descriptor, key) = owner(&registry.descriptors, path)?;
            let slot = slot(&mut state, descriptor, key)?;
            ensure!(
                !matches!(slot, Managed::Null),
                "translation requires an owner: {translation}"
            );
            *slot = translations
                .apply(layer, path, translation, rows.remove(translation), slot)
                .and_then(|value| {
                    writers
                        .entry(path.clone())
                        .or_default()
                        .admit(
                            checked,
                            descriptor,
                            ordinal,
                            Some(value),
                            Some((Some(slot), &Arc::new(layer.contribution(translation)))),
                        )
                        .with_context(|| format!("{}: {translation}", layer.name))
                })
                .with_context(|| layer.describe(translation))?;
        }
    }
    index.files.retain(|path, _| {
        if path != DESCRIPTOR && path.ends_with(".jsonc") {
            namespace.remove(path);
            return false;
        }
        true
    });
    index.metadata.writers = writers;
    // All layer edits are already in state, including forward references.
    // Finish admitting owners before reporting the first broken link.
    let mut links = Ok(());
    let mut effect_links = Vec::new();
    let mut checks = Vec::new();
    for descriptor in &registry.descriptors {
        let mut family = Vec::new();
        let mut documents = Vec::new();
        let field = state.get_mut(&descriptor.field).unwrap();
        let members = match (&descriptor.pattern, field) {
            (Pattern::Single(_), Managed::Null) => Vec::new(),
            (Pattern::Single(path), value) => {
                vec![(path.clone(), std::mem::replace(value, Managed::Null))]
            }
            (_, Managed::Map(map)) => Arc::make_mut(map)
                .iter_mut()
                .map(|(key, value)| (key.clone(), std::mem::replace(value, Managed::Null)))
                .collect(),
            _ => anyhow::bail!("expected a Library collection"),
        };
        for (key, value) in members {
            let bytes = serde_json::to_vec(&value)?;
            let path = descriptor.pattern.path(&key)?;
            validate_path(&path)?;
            namespace.overlay(&path, false)?;
            let writes = index
                .metadata
                .writers
                .get_mut(&path)
                .context("missing metadata contribution")?;
            let mut resource_keys = std::mem::take(&mut writes.references);
            if descriptor.family == Some(Effect::FAMILY) {
                // A particle's child names a program in its own bank. Index it
                // like a program selected from an action or a projectile.
                for (family, program, _) in &mut resource_keys {
                    if family == Effect::FAMILY {
                        *program = format!("{key}#{program}");
                    }
                }
            }
            let document = writes
                .admitted
                .take()
                .context("missing admitted document")?;
            let typed = if descriptor.catalogue.is_some() {
                family.push((key, document));
                None
            } else {
                if descriptor.links.is_some() {
                    documents.push(path.clone());
                }
                Some(Arc::from(document))
            };
            let physical = writes.physical;
            let overrides: Vec<_> = writes
                .layers
                .windows(2)
                .map(|pair| Override {
                    path: path.clone(),
                    previous: layers[pair[0]].name.clone(),
                    replacement: layers[pair[1]].name.clone(),
                })
                .collect();
            ensure!(
                index.document(&path).is_none(),
                "multiple typed owners for {path}"
            );
            ensure!(
                bytes.len() <= crate::preparation::JSON_LIMIT,
                "composed metadata exceeds size limit"
            );
            let mut references = BTreeMap::<_, BTreeMap<String, Vec<String>>>::new();
            let mut assets = Vec::new();
            if links.is_ok() {
                links = resource_keys.into_iter().try_for_each(|(family, key, property)| {
                    if let Some(kind) = family.strip_prefix("media:") {
                        // Inline silent instrument samples omit their recording path.
                        if kind == "sample" && key.is_empty() {
                            return Ok(());
                        }
                        let role = index.check_media(layers, kind, &key).map_err(|error| format!(
                            "{path}{property}: {error:#}; reference source {}",
                            index.metadata.describe(&path, &property, layers),
                        ))?;
                        assets.push(AssetLink {
                            property: (!key.contains('#')).then_some(property),
                            name: key,
                            role,
                        });
                        return Ok(());
                    }
                    let (target, canonical) = registry.family_descriptor(&family)
                        .and_then(|target| Some((target, target.family?)))
                        .ok_or_else(|| format!("unknown resource family {family}"))?;
                    let key = if canonical == Effect::FAMILY {
                        let reference = EffectRef::new(&key).map_err(|e| e.to_string())?;
                        let owner = reference.bank.as_str().to_owned();
                        effect_links.push((path.clone(), property.clone(), reference));
                        assets.push(AssetLink { name: key, role: Role::Program, property: None });
                        owner
                    } else {
                        key
                    };
                    if !matches!(&state[&target.field], Managed::Map(map) if map.contains_key(&key)) {
                        let target_path = target.pattern.path(&key).map_err(|error| error.to_string())?;
                        return Err(format!(
                            "{path}{property}: missing {family} resource {key}; reference source {}; target source {}",
                            index.metadata.describe(&path, &property, layers),
                            index.metadata.describe(&target_path, "$", layers)
                        ));
                    }
                    references.entry(canonical).or_default()
                        .entry(key).or_default().push(property);
                    Ok(())
                });
            }
            let selected = index.files.entry(path).or_default();
            selected.resolved = Some(Box::new(Document {
                bytes: Arc::from(bytes),
                typed,
                references,
                assets,
            }));
            selected.layer = physical;
            selected.overrides = (!overrides.is_empty()).then(|| Arc::new(overrides));
        }
        if let Some(collect) = descriptor.catalogue {
            index
                .metadata
                .catalogues
                .insert(descriptor.rust_type, collect(family)?);
        }
        checks.push((descriptor, documents));
    }
    index.directories.extend(namespace.directories());
    links.map_err(anyhow::Error::msg)?;
    // Forward links can only select programs after all banks have been admitted.
    for (path, property, reference) in effect_links {
        reference
            .member(index.metadata.catalogue()?)
            .map_err(|error| {
                let target = format!(r#"$["programs"][{:?}]"#, reference.program);
                anyhow::anyhow!(
                    "{path}{property}: {error}; reference source {}; target source {}",
                    index.metadata.describe(&path, &property, layers),
                    index
                        .metadata
                        .describe(&reference.bank.entry_path(), &target, layers),
                )
            })?;
    }
    // Unpatched documents use the same physical source attribution as media.
    index
        .metadata
        .writers
        .retain(|_, writes| !writes.properties.is_empty());
    Ok(checks)
}
