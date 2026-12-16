//! Compose real entry documents in layer order using their one Rust descriptor.
use super::*;
use crate::resources::{Admitted, Catalogue, Descriptor, Erased, Pattern, Registry, Resource};
use serde_json::{Map, Value};
use std::any::TypeId;
use std::sync::OnceLock;
use symphonia_script::{
    schema::{Graph, ResourceReference},
    value::Value as Managed,
};

struct Input<'a> {
    layer: &'a Layer,
    path: &'a str,
    edits: Vec<&'a Layer>,
    source: OnceLock<std::result::Result<String, String>>,
}
#[derive(Default)]
struct Sources<'a>(BTreeMap<String, Input<'a>>);
impl symphonia_script_compiler::SourceResolver for Sources<'_> {
    fn source(&self, module: &str) -> Option<&str> {
        let input = self.0.get(module)?;
        input
            .source
            .get_or_init(|| {
                (|| -> Result<String> {
                    let file = input
                        .layer
                        .open(input.path)?
                        .with_context(|| format!("selected script disappeared: {}", input.path))?;
                    let mut bytes = file.read(crate::preparation::JSON_LIMIT)?;
                    for edit in &input.edits {
                        bytes = super::apply_script_patch(
                            edit,
                            input.path,
                            &bytes,
                            crate::preparation::JSON_LIMIT,
                        )?;
                    }
                    String::from_utf8(bytes.as_ref().to_vec()).with_context(|| {
                        format!("{}: script is not UTF-8: {}", input.layer.name, input.path)
                    })
                })()
                .map_err(|error| format!("{error:#}"))
            })
            .as_deref()
            .ok()
    }
}

impl Sources<'_> {
    fn error(&self) -> Option<&str> {
        self.0
            .values()
            .filter_map(|input| input.source.get()?.as_ref().err())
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

fn entry<'schema, 'state>(
    descriptors: &'schema [Descriptor],
    state: &'state mut Fields,
    path: &str,
) -> Result<(&'schema Descriptor, &'state mut Managed)> {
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
    Ok((descriptor, slot))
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
    graph: &Graph,
    descriptors: &[Descriptor],
    state: &mut Fields,
    result: Managed,
    writers: &mut BTreeMap<String, Writes>,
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
    for descriptor in descriptors {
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
            writers
                .entry(path.clone())
                .or_default()
                .admit(
                    graph,
                    descriptor,
                    ordinal,
                    new.cloned().map(Value::from),
                    Some((old, source)),
                )
                .with_context(|| path)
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

pub(super) fn compose(
    index: &mut Index,
    layers: &[Layer],
    paths: &[Vec<String>],
    mut spellings: BTreeMap<String, String>,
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
    let mut sources = Sources::default();
    let mut writers = BTreeMap::<String, Writes>::new();
    for (ordinal, (layer, paths)) in layers.iter().zip(paths).enumerate() {
        let read = |path: &str| -> Result<Arc<[u8]>> {
            layer
                .open(path)?
                .with_context(|| format!("missing selected input {path}"))?
                .read(crate::preparation::JSON_LIMIT)
        };
        for path in paths.iter().filter(|path| path.ends_with(".sym")) {
            sources.0.insert(
                path.strip_suffix(".sym").unwrap().replace('/', "::"),
                Input {
                    layer,
                    path,
                    edits: Vec::new(),
                    source: OnceLock::new(),
                },
            );
        }
        for patch in paths
            .iter()
            .filter_map(|path| path.strip_suffix(".sym.patch"))
        {
            let input = sources
                .0
                .get_mut(&patch.replace('/', "::"))
                .context("missing inherited module")?;
            input.edits.push(layer);
            input.source.take();
        }
        for path in paths
            .iter()
            .filter(|path| path.ends_with(".jsonc") && path.as_str() != DESCRIPTOR)
        {
            let (descriptor, slot) = entry(&registry.descriptors, &mut state, path)?;
            let value = decode_value(&read(path)?)
                .with_context(|| format!("{} ({}): {path}", layer.name, layer.source.origin()))?;
            *slot = writers
                .entry(path.clone())
                .or_default()
                .admit(checked, descriptor, ordinal, Some(value), None)
                .with_context(|| format!("{}: {path}", layer.name))?;
        }
        for patch in paths.iter().filter(|path| path.ends_with(".patch.sym")) {
            let path = format!("{}.jsonc", patch.strip_suffix(".patch.sym").unwrap());
            ensure!(
                paths.binary_search(&path).is_err(),
                "{} supplies both {path} and {patch}",
                layer.name
            );
            let (descriptor, slot) = entry(&registry.descriptors, &mut state, &path)?;
            ensure!(
                !matches!(slot, Managed::Null),
                "patch requires an inherited document: {path}"
            );
            let module = patch.strip_suffix(".sym").unwrap().replace('/', "::");
            let value = run_patch(&module, &sources, &registry.graph, descriptor.schema, slot)
                .with_context(|| format!("{}: {patch}", layer.name))?;
            *slot = writers
                .entry(path)
                .or_default()
                .admit(
                    checked,
                    descriptor,
                    ordinal,
                    Some(value.into()),
                    Some((Some(slot), &Arc::new(layer.contribution(patch)))),
                )
                .with_context(|| format!("{}: {patch}", layer.name))?;
        }
        if paths.iter().any(|path| path == "overlay.sym") {
            let previous = Managed::Map(Arc::new(state.clone()));
            let result = run_patch("overlay", &sources, checked, root, &previous)
                .with_context(|| format!("{}: overlay.sym", layer.name))?;
            drop(previous);
            overlay(
                checked,
                &registry.descriptors,
                &mut state,
                result,
                &mut writers,
                ordinal,
                &Arc::new(layer.contribution("overlay.sym")),
            )
            .with_context(|| format!("{}: overlay.sym", layer.name))?;
        }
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
