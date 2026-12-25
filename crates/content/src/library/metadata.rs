//! Compose real entry documents in layer order using their one Rust descriptor.
use super::*;
use crate::resources::{Admitted, Catalogue, Descriptor, Erased, Pattern, Registry, Resource};
use crate::sound;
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
    // A no-op patch leaves the last actual writer in place. A plain file
    // needs no extra attribution: its physical layer stays with the owner.
    fn last_edit(&self, layers: &[Layer]) -> Option<Arc<Contribution>> {
        self.layers.iter().rev().find_map(|&ordinal| {
            self.properties
                .values()
                .find(|edit| edit.layer == layers[ordinal].name)
                .cloned()
        })
    }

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

pub(super) fn edited_members<'a>(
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
pub(super) struct Document {
    pub bytes: Arc<[u8]>,
    pub(super) typed: Option<Erased>,
    pub references: BTreeMap<&'static str, BTreeMap<String, Vec<String>>>,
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
}
impl Index {
    pub(super) fn typed(&self, path: &str) -> Option<&Erased> {
        self.document(path)?.typed.as_ref()
    }
}
impl Library {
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
            if old.is_none() || new.is_none() {
                translations.replace(&path, None);
            }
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
            if let Some(old) = old {
                translations.edit(&path, old, &admitted, source);
            }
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
    inventories: Vec<Vec<(String, selection::Kind)>>,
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
    let mut spellings = HashMap::new();
    let mut modules = Modules::new();
    let mut writers = BTreeMap::<String, Writes>::new();
    let mut localized = Localized {
        documents: translations::Documents::new(layers),
        aliases: BTreeMap::new(),
    };
    for (ordinal, (layer, entries)) in layers.iter().zip(inventories).enumerate() {
        let paths = index.select_layer(ordinal, layers, entries, &mut spellings)?;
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
        let translations = &mut localized.documents;
        // Full documents within a layer are independent. Publish them in
        // path order before applying any patches or looking up links.
        let documents = paths
            .iter()
            .map(String::as_str)
            .filter(|&path| path.ends_with(".jsonc") && path != DESCRIPTOR)
            .map(|path| (path, writers.remove(path).unwrap_or_default()));
        let inputs = source::read_paths(documents, |(path, mut writes)| {
            let (descriptor, key) = owner(&registry.descriptors, path)?;
            let bytes = layer
                .open(path)?
                .with_context(|| format!("missing selected input {path}"))?
                .read(crate::preparation::JSON_LIMIT)?;
            let value = decode_value(&bytes)
                .with_context(|| format!("{} ({}): {path}", layer.name, layer.source.origin()))?;
            let bytes = translations.is_diff_target(path).then_some(bytes);
            let value = if layer.translations.document(path).is_some() {
                // Validate the final typed value after merging this layer's translation.
                checked
                    .normalize(descriptor.schema, value)
                    .map(Managed::from)
                    .map_err(anyhow::Error::msg)
            } else {
                writes.admit(checked, descriptor, ordinal, Some(value), None)
            }
            .with_context(|| format!("{}: {path}", layer.name))?;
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
            mut writes,
        } in inputs
        {
            let slot = slot(&mut state, descriptor, key)?;
            translations.replace(path, bytes);
            if let Some(translation) = layer.translations.document(path) {
                *slot = translations.apply(layer, path, translation, &value, |merged| {
                    writes
                        .admit(checked, descriptor, ordinal, Some(merged), None)
                        .with_context(|| format!("{}: {path}", layer.name))
                })?;
                changed(
                    &mut writes.properties,
                    Some(&value),
                    Some(slot),
                    "$",
                    &Arc::new(layer.contribution(translation)),
                );
            } else {
                *slot = value;
            }
            writers.insert(path.to_owned(), writes);
        }
        for patch in paths.iter().filter(|path| path.ends_with(".patch.sym")) {
            let path = format!("{}.jsonc", patch.strip_suffix(".patch.sym").unwrap());
            ensure!(
                paths.binary_search(&path).is_err(),
                "{} supplies both {path} and {patch}",
                layer.name
            );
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
            translations.edit(&path, slot, &admitted, &source);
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
                translations,
                ordinal,
                &Arc::new(layer.contribution("overlay.sym")),
            )
            .with_context(|| format!("{}: overlay.sym", layer.name))?;
        }
        // A mod may translate individual properties of an inherited resource
        // without copying its gameplay values or its other translations.
        for (path, translation) in layer.translations.documents() {
            if paths.binary_search(path).is_ok() {
                continue;
            }
            let (descriptor, key) = owner(&registry.descriptors, path)?;
            let slot = slot(&mut state, descriptor, key)?;
            ensure!(
                !matches!(slot, Managed::Null),
                "translation requires an owner: {translation}"
            );
            *slot = translations.apply(layer, path, translation, slot, |value| {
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
            })?;
        }
        localized.select_speech(index, layers, ordinal, &mut state, &mut writers)?;
    }
    index.files.retain(|path, _| {
        if path != DESCRIPTOR && path.ends_with(".jsonc") {
            spellings.remove(&path.to_lowercase());
            return false;
        }
        true
    });
    index.metadata.writers = writers;
    // All layer edits are already in state, including forward references.
    // Finish admitting owners before reporting the first broken link.
    let mut links = Ok(());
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
            index.declare_path(&mut spellings, &path, false)?;
            let writes = index
                .metadata
                .writers
                .get_mut(&path)
                .context("missing metadata contribution")?;
            let resource_keys = std::mem::take(&mut writes.references);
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
            if links.is_ok() {
                links = resource_keys.into_iter().try_for_each(|(family, key, property)| {
                    let (target, canonical) = registry.family_descriptor(&family)
                        .and_then(|target| Some((target, target.family?)))
                        .ok_or_else(|| format!("unknown resource family {family}"))?;
                    if !matches!(&state[&target.field], Managed::Map(map) if map.contains_key(&key)) {
                        let target_path = target.pattern.path(&key).map_err(|error| error.to_string())?;
                        let describe = |document, property| index.metadata
                            .provenance(document, property, layers)
                            .map_or_else(|| "no entry".to_string(), |source| source.to_string());
                        return Err(format!(
                            "{path}{property}: missing {family} resource {key}; reference source {}; target source {}",
                            describe(&path, &property), describe(&target_path, "$")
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
    links.map_err(anyhow::Error::msg)?;
    // Unpatched documents use the same physical source attribution as media.
    index
        .metadata
        .writers
        .retain(|_, writes| !writes.properties.is_empty());
    Ok(checks)
}

/// Native selectors and authored scenes both use the same stable sound keys.
/// Keep the displaced values until a later layer removes or redirects a dub.
struct Localized {
    documents: translations::Documents,
    aliases: BTreeMap<sound::Key, (u32, sound::Key)>,
}

impl Localized {
    fn select_speech(
        &mut self,
        index: &Index,
        layers: &[Layer],
        ordinal: usize,
        state: &mut Fields,
        writers: &mut BTreeMap<String, Writes>,
    ) -> Result<()> {
        use crate::{field_audio::document::SPEECH, resources::NativeBindings};
        const ENGLISH: &str = "audio/speech/english/bindings.jsonc";
        if localization::is_english(&index.audio_language) {
            return Ok(());
        }
        let layer = &layers[ordinal];
        let path = format!("audio/speech/{}/bindings.jsonc", index.audio_language);
        let edited = |path: &str| writers.get(path).and_then(|w| w.layers.last()) == Some(&ordinal);
        let document = |path: &str| writers.get(path)?.admitted.as_deref();
        let catalogue =
            |path: &str| document(path)?.downcast_ref::<NativeBindings<sound::Definition>>();
        let selected = catalogue(&path);
        if !std::mem::take(&mut self.documents.speech_changed)
            && !edited(&path)
            && !edited(ENGLISH)
            && !edited(SPEECH)
        {
            return Ok(());
        }

        let registry = index.metadata.registry;
        let family = registry
            .family_descriptor(sound::Definition::FAMILY)
            .context("missing sound family")?;
        let Some(Managed::Map(sounds)) = state.get_mut(&family.field) else {
            anyhow::bail!("expected a sound collection");
        };
        // Only a pair with both owners can be active. A forward reference
        // becomes a new pair when the missing owner arrives. A full replacement
        // of an existing target keeps the pair unchanged and wins as usual.
        self.documents.speech_paths.clear();
        let previous = std::mem::take(&mut self.aliases);
        if let Some(selected) = selected {
            // Existing English keys stay stable across selector redirects.
            // Mods can add new selectors directly to the shared bindings.
            let owners = [catalogue(ENGLISH), catalogue(SPEECH)];
            for (selector, replacement) in selected.iter() {
                let Some(key) = owners.iter().flatten().find_map(|base| base.find(selector)) else {
                    continue;
                };
                // Watch both ends, including missing owners supplied by later mods.
                self.documents.speech_paths.insert(key.entry_path());
                self.documents.speech_paths.insert(replacement.entry_path());
                if sounds.contains_key(key.as_str()) && sounds.contains_key(replacement.as_str()) {
                    ensure!(
                        self.aliases
                            .insert(key.clone(), (selector, replacement.clone()))
                            .is_none_or(|(_, old)| old == *replacement),
                        "inconsistent recordings for {key} in {path}"
                    );
                }
            }
            self.aliases
                .retain(|key, (_, replacement)| key != replacement);
        }
        let graph = registry.graph.checked().map_err(anyhow::Error::msg)?;
        let contribution = |document: &str, property: Option<&str>| {
            let writes = writers.get(document)?;
            let edit = match property {
                Some(key) => writes
                    .properties
                    .get(key)
                    .or_else(|| writes.properties.get("$"))
                    .filter(|source| source.layer == layer.name),
                None => writes
                    .properties
                    .values()
                    .find(|source| source.layer == layer.name),
            };
            edit.cloned().or_else(|| {
                (writes.physical == Some(ordinal)).then(|| Arc::new(layer.contribution(document)))
            })
        };
        // A redirect to an inherited recording (or removal of a dub) comes
        // from the binding edit. Either side of the pairing can change.
        let binding = |selector: u32| {
            let property = format!("$[\"{selector}\"]");
            [path.as_str(), ENGLISH, SPEECH]
                .into_iter()
                .find_map(|document| contribution(document, Some(&property)))
        };
        let mut updates = Vec::new();
        for (key, (selector, replacement)) in &self.aliases {
            let source = replacement.entry_path();
            // A translation can edit the underlying recording without
            // changing the visible value of a dubbed key.
            let original = self.documents.recording(&source);
            let recording = match original {
                Some(recording) => recording
                    .edit
                    .as_ref()
                    .filter(|edit| edit.layer == layer.name)
                    .cloned(),
                None => contribution(&source, None),
            };
            if recording.is_none() && previous.get(key).is_some_and(|(_, old)| old == replacement) {
                continue;
            }
            // Swaps and chains always read the underlying recording.
            let value = match original {
                Some(original) => original.owner.clone(),
                None => sounds[replacement.as_str()].clone(),
            };
            // When the target arrives last, both the binding and the dub are
            // inherited. Attribute the recording to its underlying supplier.
            let contribution = recording
                .or_else(|| binding(*selector))
                .or_else(|| {
                    let writes = writers.get(&source)?;
                    let edit = match original {
                        Some(original) => original.edit.clone(),
                        None => writes.last_edit(layers),
                    };
                    edit.or_else(|| Some(Arc::new(layers[writes.physical?].contribution(&source))))
                })
                .with_context(|| format!("missing recording source for {source}"))?;
            updates.push((key, value, contribution, true));
        }
        for (key, (selector, replacement)) in &previous {
            if self.aliases.contains_key(key) {
                continue;
            }
            if let Some(original) = self.documents.undub(&key.entry_path()) {
                let source = binding(*selector)
                    .or_else(|| contribution(&replacement.entry_path(), None))
                    .with_context(|| format!("missing voice binding source for {selector}"))?;
                updates.push((key, original, source, false));
            }
        }
        for (key, value, contribution, dubbed) in updates {
            let target = key.entry_path();
            let slot = Arc::make_mut(sounds)
                .get_mut(key.as_str())
                .with_context(|| format!("missing sound {key}"))?;
            let writes = writers
                .get_mut(&target)
                .with_context(|| format!("missing speech owner {target}"))?;
            if dubbed && ordinal + 1 < layers.len() {
                self.documents
                    .dub(target, slot, || writes.last_edit(layers));
            }
            *slot = writes.admit(
                graph,
                family,
                ordinal,
                Some(value.into()),
                Some((Some(slot), &contribution)),
            )?;
        }
        Ok(())
    }
}
