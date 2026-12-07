//! Typed directory identities shared by content, gameplay and persistence.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize, de};
use std::{collections::BTreeMap, fmt, marker::PhantomData, sync::Arc};

mod registry;
pub(crate) use registry::{Admitted, Descriptor, Erased, NativeAdapter, Pattern, Selectors};
pub use registry::{DocumentRegistration, Registry};
mod builtin;
pub(crate) use builtin::registry;

#[derive(Debug)]
pub(crate) struct PropertyError {
    pub path: String,
    error: anyhow::Error,
}
impl fmt::Display for PropertyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.error)
    }
}
impl std::error::Error for PropertyError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.error.as_ref())
    }
}
/// Attribute a semantic check to its real wire property, without another schema.
pub fn property<T>(path: impl Into<String>, result: Result<T>) -> Result<T> {
    result.map_err(|error| {
        anyhow::Error::new(PropertyError {
            path: path.into(),
            error,
        })
    })
}

/// The actual editable Rust document, rather than a registration wrapper.
pub trait Resource: Serialize + de::DeserializeOwned + Send + Sync + 'static {
    const FAMILY: &'static str;
    const ROOT: &'static str;
    const ENTRY: &'static str;

    fn validate(&self) -> Result<()> {
        Ok(())
    }

    /// Cross-resource semantics run against the complete, final namespace.
    fn validate_links(&self, _owner: &Key<Self>, _library: &crate::library::Library) -> Result<()> {
        Ok(())
    }
}

/// Present each resource once, breaking equal display orders by full path.
pub(crate) fn ordered_keys<T: Resource>(order: &BTreeMap<Key<T>, i32>) -> Vec<Key<T>> {
    let mut keys: Vec<_> = order.iter().collect();
    keys.sort_unstable_by_key(|&(key, order)| (*order, key));
    keys.into_iter().map(|(key, _)| key.clone()).collect()
}

/// A persistent library-relative owner directory. The type identifies its family.
#[derive(Serialize)]
#[serde(transparent)]
pub struct Key<T: Resource> {
    path: Arc<str>,
    family: PhantomData<fn() -> T>,
}

fn contains_directory(root: &str, directory: &str) -> bool {
    directory == root
        || directory
            .strip_prefix(root)
            .is_some_and(|suffix| suffix.starts_with('/'))
}

impl<T: Resource> Key<T> {
    pub fn new(path: impl Into<String>) -> Result<Self> {
        let path = path.into();
        crate::library::validate_path(&path)?;
        ensure!(
            contains_directory(T::ROOT, &path),
            "{} key must be under {}: {path}",
            T::FAMILY,
            T::ROOT
        );
        Ok(Self {
            path: path.into(),
            family: PhantomData,
        })
    }

    pub fn as_str(&self) -> &str {
        &self.path
    }

    pub fn entry_path(&self) -> String {
        format!("{}/{}", self.path, T::ENTRY)
    }
}

impl<T: Resource> Clone for Key<T> {
    fn clone(&self) -> Self {
        Self {
            path: self.path.clone(),
            family: PhantomData,
        }
    }
}
impl<T: Resource> fmt::Display for Key<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.path, f)
    }
}
impl<T: Resource> fmt::Debug for Key<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple(T::FAMILY).field(&self.path).finish()
    }
}
impl<T: Resource> PartialEq for Key<T> {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path
    }
}
impl<T: Resource> Eq for Key<T> {}
impl<T: Resource> PartialOrd for Key<T> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl<T: Resource> Ord for Key<T> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.path.cmp(&other.path)
    }
}
impl<T: Resource> std::hash::Hash for Key<T> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::hash::Hash::hash(&self.path, state);
    }
}
impl<'de, T: Resource> Deserialize<'de> for Key<T> {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(String::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}
impl<T: Resource> symphonia_script::schema::AssetSchema for Key<T> {
    fn register(graph: &mut symphonia_script::schema::Graph) -> symphonia_script::schema::TypeId {
        graph.declare::<Self>(|_| symphonia_script::schema::Shape::Reference {
            family: T::FAMILY.into(),
        })
    }
}

/// One immutable family, in the exact order used by transient gameplay vectors.
/// Cloning a catalogue shares its definitions; it does not create a new namespace.
pub struct Catalogue<T: Resource> {
    entries: Arc<Vec<(Key<T>, T)>>,
    // The local handle of a selected entry maps directly into the original catalogue.
    selected: Option<Arc<[usize]>>,
}

impl<T: Resource> Clone for Catalogue<T> {
    fn clone(&self) -> Self {
        Self {
            entries: self.entries.clone(),
            selected: self.selected.clone(),
        }
    }
}
impl<T: Resource> Default for Catalogue<T> {
    fn default() -> Self {
        Self::ordered(Vec::new())
    }
}
impl<T: Resource + fmt::Debug> fmt::Debug for Catalogue<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl<T: Resource> Catalogue<T> {
    pub fn new(entries: impl IntoIterator<Item = (Key<T>, T)>) -> Result<Self> {
        let mut sorted = BTreeMap::new();
        for (key, value) in entries {
            value.validate().with_context(|| key.entry_path())?;
            ensure!(
                !sorted.contains_key(&key),
                "duplicate {} resource {key}",
                T::FAMILY
            );
            sorted.insert(key, value);
        }
        Ok(Self::ordered(sorted.into_iter().collect()))
    }

    fn ordered(entries: Vec<(Key<T>, T)>) -> Self {
        debug_assert!(entries.is_sorted_by(|left, right| left.0 < right.0));
        Self {
            entries: Arc::new(entries),
            selected: None,
        }
    }

    /// Matching keys alone do not guarantee that the admitted definitions agree.
    pub fn same_selection(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.entries, &other.entries) && self.selected == other.selected
    }

    /// Keep a compact, ordered view. Selecting a subset of a subset resolves
    /// into the same admitted storage and cannot resurrect an excluded key.
    pub fn select(&self, keys: impl IntoIterator<Item = Key<T>>) -> Result<Self> {
        let mut selected = keys
            .into_iter()
            .map(|key| self.resolve(&key).map(|id| self.index(id)))
            .collect::<Result<Vec<_>>>()?;
        selected.sort_unstable();
        selected.dedup();
        Ok(Self {
            entries: self.entries.clone(),
            selected: Some(selected.into()),
        })
    }

    fn index(&self, id: usize) -> usize {
        self.selected.as_ref().map_or(id, |indices| indices[id])
    }

    fn search(&self, key: &str) -> std::result::Result<usize, usize> {
        match &self.selected {
            None => self
                .entries
                .binary_search_by(|(candidate, _)| candidate.as_str().cmp(key)),
            Some(indices) => indices.binary_search_by(|&id| self.entries[id].0.as_str().cmp(key)),
        }
    }
    pub fn resolve(&self, key: &Key<T>) -> Result<usize> {
        self.search(key.as_str())
            .map_err(|_| anyhow::anyhow!("missing {} resource {key}", T::FAMILY))
    }

    /// Resolve a named entry once when both the runtime handle and its definition are needed.
    pub fn lookup(&self, key: &Key<T>) -> Result<(usize, &T)> {
        let handle = self.resolve(key)?;
        Ok((handle, &self.entries[self.index(handle)].1))
    }

    pub fn get(&self, key: &Key<T>) -> Result<&T> {
        Ok(self.lookup(key)?.1)
    }

    pub fn key(&self, index: usize) -> Result<&Key<T>> {
        Ok(&self.entry(index)?.0)
    }

    pub fn entry(&self, index: usize) -> Result<&(Key<T>, T)> {
        ensure!(
            index < self.len(),
            "{} handle {index} is outside its catalogue",
            T::FAMILY
        );
        Ok(&self.entries[self.index(index)])
    }

    #[cfg(feature = "test-support")]
    pub fn get_mut(&mut self, key: &Key<T>) -> Result<&mut T>
    where
        T: Clone,
    {
        let index = self.index(self.resolve(key)?);
        Ok(&mut Arc::make_mut(&mut self.entries)[index].1)
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = (&Key<T>, &T)> {
        (0..self.len()).map(|id| {
            let (key, value) = &self.entries[self.index(id)];
            (key, value)
        })
    }

    pub fn values(&self) -> impl ExactSizeIterator<Item = &T> {
        self.iter().map(|(_, value)| value)
    }

    pub fn len(&self) -> usize {
        self.selected
            .as_ref()
            .map_or(self.entries.len(), |ids| ids.len())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Original selectors are an adapter to keys, never resource registration.
/// Owner-local selectors use this same type inside an owner-keyed map.
#[derive(Serialize)]
#[serde(transparent)]
pub struct NativeBindings<T: Resource>(Arc<BTreeMap<u32, Key<T>>>);

impl<T: Resource> Clone for NativeBindings<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl<T: Resource> Default for NativeBindings<T> {
    fn default() -> Self {
        Self(Arc::default())
    }
}
impl<T: Resource> fmt::Debug for NativeBindings<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.0.iter()).finish()
    }
}
impl<T: Resource> NativeBindings<T> {
    pub fn new(entries: impl IntoIterator<Item = (u32, Key<T>)>) -> Result<Self> {
        let mut bindings = Self::default();
        for (id, key) in entries {
            bindings.bind(id, key)?;
        }
        Ok(bindings)
    }

    /// Override a single selector in a test copy of a native bank.
    #[cfg(feature = "test-support")]
    pub fn replace_for_test(&mut self, id: u32, key: Key<T>) {
        Arc::make_mut(&mut self.0).insert(id, key);
    }

    /// Register one native selector without replacing an earlier declaration.
    pub fn bind(&mut self, id: u32, key: Key<T>) -> Result<()> {
        let std::collections::btree_map::Entry::Vacant(slot) = Arc::make_mut(&mut self.0).entry(id)
        else {
            anyhow::bail!("duplicate native selector {id}");
        };
        slot.insert(key);
        Ok(())
    }

    pub fn target(&self, id: u32) -> Result<&Key<T>> {
        self.find(id)
            .with_context(|| format!("unbound original {} selector {id}", T::FAMILY))
    }

    pub fn find(&self, id: u32) -> Option<&Key<T>> {
        self.0.get(&id)
    }

    pub fn original(&self, key: &Key<T>) -> Result<u32> {
        let mut matches = self.0.iter().filter(|(_, target)| *target == key);
        let (&id, _) = matches
            .next()
            .with_context(|| format!("{key} has no original selector"))?;
        ensure!(
            matches.next().is_none(),
            "{key} has multiple original selectors"
        );
        Ok(id)
    }

    pub fn iter(&self) -> impl Iterator<Item = (u32, &Key<T>)> {
        self.0.iter().map(|(&id, key)| (id, key))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}
impl<'de, T: Resource> Deserialize<'de> for NativeBindings<T> {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        symphonia_script::schema::id_table(deserializer).map(|entries| Self(Arc::new(entries)))
    }
}
impl<T: Resource> symphonia_script::schema::AssetSchema for NativeBindings<T> {
    fn register(graph: &mut symphonia_script::schema::Graph) -> symphonia_script::schema::TypeId {
        graph.register::<BTreeMap<u32, Key<T>>>()
    }
}
