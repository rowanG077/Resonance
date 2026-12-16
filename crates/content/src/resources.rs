//! Typed directory identities shared by content, gameplay and persistence.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize, de};
use std::{collections::BTreeMap, fmt, marker::PhantomData, sync::Arc};

mod registry;
pub(crate) use registry::{Admitted, Descriptor, Erased, Pattern, Selectors};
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
impl<T: Resource> Serialize for Key<T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.path.serialize(serializer)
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
pub struct Catalogue<T: Resource>(Arc<Vec<(Key<T>, T)>>);

impl<T: Resource> Clone for Catalogue<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl<T: Resource> Default for Catalogue<T> {
    fn default() -> Self {
        Self(Arc::default())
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
        Ok(Self(Arc::new(sorted.into_iter().collect())))
    }

    /// An explicit subset of this namespace, retaining the admitted definitions.
    pub fn select(&self, keys: impl IntoIterator<Item = Key<T>>) -> Result<Self>
    where
        T: Clone,
    {
        let mut entries = BTreeMap::new();
        for key in keys {
            let value = self.get(&key)?.clone();
            entries.insert(key, value);
        }
        Ok(Self(Arc::new(entries.into_iter().collect())))
    }

    pub fn resolve(&self, key: &Key<T>) -> Result<usize> {
        self.0
            .binary_search_by(|(candidate, _)| candidate.cmp(key))
            .map_err(|_| anyhow::anyhow!("missing {} resource {key}", T::FAMILY))
    }

    pub fn get(&self, key: &Key<T>) -> Result<&T> {
        Ok(&self.0[self.resolve(key)?].1)
    }

    pub fn key(&self, index: usize) -> Result<&Key<T>> {
        Ok(&self.entry(index)?.0)
    }

    pub fn entry(&self, index: usize) -> Result<&(Key<T>, T)> {
        self.0
            .get(index)
            .with_context(|| format!("{} handle {index} is outside its catalogue", T::FAMILY))
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = (&Key<T>, &T)> {
        self.0.iter().map(|(key, value)| (key, value))
    }

    pub fn values(&self) -> impl ExactSizeIterator<Item = &T> {
        self.0.iter().map(|(_, value)| value)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Original selectors are an adapter to keys, never resource registration.
/// Owner-local selectors use this same type inside an owner-keyed map.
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
        let mut bindings = BTreeMap::new();
        for (id, key) in entries {
            ensure!(
                bindings.insert(id, key).is_none(),
                "duplicate native selector {id}"
            );
        }
        Ok(Self(Arc::new(bindings)))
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
impl<T: Resource> Serialize for NativeBindings<T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.as_ref().serialize(serializer)
    }
}
impl<'de, T: Resource> Deserialize<'de> for NativeBindings<T> {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let entries = crate::library::MappingValues::<Key<T>>::deserialize(deserializer)?;
        Ok(Self(Arc::new(entries.0)))
    }
}
impl<T: Resource> symphonia_script::schema::AssetSchema for NativeBindings<T> {
    fn register(graph: &mut symphonia_script::schema::Graph) -> symphonia_script::schema::TypeId {
        graph.register::<BTreeMap<u32, Key<T>>>()
    }
}
