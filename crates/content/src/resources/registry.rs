//! One descriptor drives discovery, script types and final typed admission.
use super::*;
use crate::prelude::*;
use serde_json::Value;
use std::any::{Any, TypeId as RustTypeId};
use symphonia_script::schema::{AssetSchema, Field, Graph, Shape, TypeId};

pub(crate) type Erased = Arc<dyn Any + Send + Sync>;

type Admit = Box<dyn Fn(&Value) -> Result<Erased> + Send + Sync>;
type Collect = fn(Vec<(String, Erased)>) -> Result<Erased>;
type Links = Box<dyn Fn(&Library, &[String]) -> Result<()> + Send + Sync>;
pub(crate) type Predicate = Box<dyn Fn(&dyn Any) -> Result<()> + Send + Sync>;

/// Context-dependent selectors can match a key without defining its arithmetic identity.
pub(crate) enum Selectors<T> {
    Original,
    Forward,
    Checked(fn(&T) -> Result<()>),
}

/// Native identities are local to a fully admitted library.
pub(crate) type NativeIndex = std::collections::BTreeSet<((usize, usize), u32, bool)>;
pub(crate) struct NativeDomain {
    pub path: String,
    pub family: usize,
    pub bind: Box<dyn Fn(&Library, &str, &mut NativeIndex) -> Result<()> + Send + Sync>,
}

pub(crate) enum Pattern {
    Resource {
        family: &'static str,
        collect: Collect,
        lookup: for<'a> fn(&'a Erased, &str) -> Option<(usize, &'a dyn Any)>,
        root: &'static str,
        entry: &'static str,
    },
    Documents {
        roots: Vec<String>,
        entry: Option<String>,
    },
    Single(String),
}

impl Pattern {
    pub(crate) fn family(&self) -> Option<&'static str> {
        match self {
            Self::Resource { family, .. } => Some(family),
            _ => None,
        }
    }

    fn filename(&self) -> Option<&str> {
        match self {
            Self::Single(path) => path.rsplit('/').next(),
            Self::Resource { entry, .. } => Some(entry),
            Self::Documents { entry, .. } => entry.as_deref(),
        }
    }

    pub(crate) fn key<'a>(&self, path: &'a str) -> Option<&'a str> {
        let (directory, filename) = path.rsplit_once('/').unwrap_or(("", path));
        match self {
            Self::Resource { root, entry, .. } => {
                (filename == *entry && contains_directory(root, directory)).then_some(directory)
            }
            Self::Documents { roots, entry } => (entry
                .as_deref()
                .map_or_else(|| filename.ends_with(".jsonc"), |entry| filename == entry)
                && roots.iter().any(|root| contains_directory(root, directory)))
            .then_some(path),
            Self::Single(only) => (only == path).then_some(path),
        }
    }

    pub(crate) fn path(&self, key: &str) -> Result<String> {
        crate::library::validate_path(key)?;
        let path = match self {
            Self::Resource { entry, .. } => format!("{key}/{entry}"),
            _ => key.to_owned(),
        };
        (self.key(&path) == Some(key)).require_with(|| format!("invalid metadata owner {key}"))?;
        Ok(path)
    }
}

pub(crate) struct Descriptor {
    pub id: usize,
    pub field: String,
    pub pattern: Pattern,
    // Different documents can export the same schema under distinct names.
    #[cfg(feature = "media-export")]
    pub script_type: String,
    pub schema: TypeId,
    pub collection: TypeId,
    pub rust_type: RustTypeId,
    pub admit: Admit,
    pub links: Option<Links>,
}

/// Checks are attached to the exact supporting document that supplied their Rust type.
pub struct DocumentRegistration<'a, T> {
    descriptor: &'a mut Descriptor,
    marker: PhantomData<fn() -> T>,
}

fn admission<T: de::DeserializeOwned + Send + Sync + 'static>(
    validate: fn(&T) -> Result<()>,
) -> Admit {
    Box::new(move |value| {
        let document = T::deserialize(value)?;
        validate(&document)?;
        Ok(Arc::new(document))
    })
}

impl<T: de::DeserializeOwned + Send + Sync + 'static> DocumentRegistration<'_, T> {
    /// Validate each physical or patched contribution as it is admitted.
    pub fn validate(self, check: fn(&T) -> Result<()>) -> Self {
        self.descriptor.admit = admission(check);
        self
    }

    /// Resolve links against the complete set of admitted documents and catalogues.
    pub fn validate_links(self, check: fn(&T, &str, &crate::library::Library) -> Result<()>) {
        self.descriptor.links = Some(Box::new(move |library, paths| {
            for path in paths {
                check(library.document::<T>(path)?, path, library)
                    .map_err(|error| library.attribute(path, error))?;
            }
            Ok(())
        }));
    }
}

#[derive(Default)]
pub struct Registry {
    pub(crate) graph: Graph,
    pub(crate) descriptors: Vec<Descriptor>,
    // Check only exact filename candidates and directory wildcards. Distinct
    // patterns may overlap, so ambiguity is still diagnosed on the real path.
    filenames: BTreeMap<String, Vec<usize>>,
    wildcards: Vec<usize>,
    // Each alias can impose its own semantic check on the canonical family.
    families: BTreeMap<String, (usize, Option<Predicate>)>,
    pub(crate) native_domains: BTreeMap<String, NativeDomain>,
}

impl Registry {
    pub(crate) fn owner<'a>(&self, path: &'a str) -> Result<(&Descriptor, &'a str)> {
        let filename = path.rsplit('/').next().unwrap();
        let mut matches = self
            .filenames
            .get(filename)
            .into_iter()
            .flatten()
            .chain(&self.wildcards)
            .filter_map(|&id| {
                let owner = &self.descriptors[id];
                Some((owner, owner.pattern.key(path)?))
            });
        let owner = matches
            .next()
            .with_context(|| format!("unregistered metadata entry {path}"))?;
        matches
            .next()
            .is_none()
            .require_with(|| format!("ambiguous metadata ownership {path}"))?;
        Ok(owner)
    }

    pub(crate) fn family_descriptor(&self, name: &str) -> Option<&Descriptor> {
        Some(&self.descriptors[self.families.get(name)?.0])
    }

    pub(crate) fn alias_check(&self, name: &str) -> Option<&Predicate> {
        self.families.get(name)?.1.as_ref()
    }

    fn install<T, Collection>(
        &mut self,
        field: &str,
        pattern: Pattern,
        script_type: &str,
    ) -> Result<DocumentRegistration<'_, T>>
    where
        T: de::DeserializeOwned + AssetSchema + Send + Sync + 'static,
        Collection: AssetSchema,
    {
        let schema = self.graph.register::<T>();
        self.graph
            .export(script_type, schema)
            .map_err(anyhow::Error::msg)?;
        let collection = self.graph.register::<Collection>();
        crate::script_identifier(field)
            .require_with(|| format!("invalid Library field {field}"))?;
        (self
            .descriptors
            .iter()
            .all(|previous| previous.field != field)
            && pattern
                .family()
                .is_none_or(|family| !self.families.contains_key(family)))
        .require_with(|| format!("duplicate metadata family or Library field {field}"))?;
        let id = self.descriptors.len();
        if let Some(family) = pattern.family() {
            self.families.insert(family.into(), (id, None));
        }
        if let Some(filename) = pattern.filename() {
            self.filenames.entry(filename.into()).or_default().push(id);
        } else {
            self.wildcards.push(id);
        }
        let descriptor = self.descriptors.push_mut(Descriptor {
            id,
            field: field.into(),
            pattern,
            #[cfg(feature = "media-export")]
            script_type: script_type.into(),
            schema,
            collection,
            rust_type: RustTypeId::of::<T>(),
            admit: admission::<T>(|_| Ok(())),
            links: None,
        });
        Ok(DocumentRegistration {
            descriptor,
            marker: PhantomData,
        })
    }

    pub fn register<T: Resource + AssetSchema>(
        &mut self,
        field: &str,
        script_type: &str,
    ) -> Result<()> {
        crate::library::validate_path(T::ROOT)?;
        (T::ENTRY.ends_with(".jsonc") && !T::ENTRY.contains('/'))
            .require("invalid resource entry")?;
        let pattern = Pattern::Resource {
            family: T::FAMILY,
            root: T::ROOT,
            entry: T::ENTRY,
            lookup: |catalogue, name| {
                let rows = catalogue.downcast_ref::<Catalogue<T>>()?;
                let index = rows.search(name).ok()?;
                Some((index, &*rows.entries[index].1))
            },
            // The VM's collection is a BTreeMap. Keep its key order so
            // runtime handles and script iteration agree without re-sorting.
            collect: |entries| {
                let rows = entries
                    .into_iter()
                    .map(|(key, value)| {
                        let entry = value.downcast::<T>().expect("registered resource type");
                        Ok((Key::<T>::new(key)?, entry))
                    })
                    .collect::<Result<Vec<_>>>()?;
                Ok(Arc::new(Catalogue::ordered(rows)))
            },
        };
        let resource = self
            .install::<T, BTreeMap<Key<T>, T>>(field, pattern, script_type)?
            .validate(T::validate);
        resource.descriptor.links = Some(Box::new(|library, _| {
            for (key, entry) in library.catalogue::<T>()?.iter() {
                entry
                    .validate_links(key, library)
                    .map_err(|error| library.attribute(&key.entry_path(), error))?;
            }
            Ok(())
        }));
        Ok(())
    }

    pub fn alias<T: Resource>(&mut self, authored_type: &str) -> Result<()> {
        self.insert_alias::<T>(authored_type, None)
    }

    fn insert_alias<T: Resource>(
        &mut self,
        authored_type: &str,
        check: Option<Predicate>,
    ) -> Result<()> {
        (!self.families.contains_key(authored_type))
            .require_with(|| format!("duplicate resource alias {authored_type}"))?;
        let &(id, _) = self
            .families
            .get(T::FAMILY)
            .context("resource aliases require a registered family")?;
        self.families.insert(authored_type.into(), (id, check));
        Ok(())
    }

    fn predicate<T: Resource>(validate: fn(&T) -> Result<()>) -> Predicate {
        Box::new(move |row| validate(row.downcast_ref::<T>().expect("registered resource type")))
    }

    pub fn alias_checked<T: Resource>(
        &mut self,
        authored_type: &str,
        validate: fn(&T) -> Result<()>,
    ) -> Result<()> {
        self.insert_alias::<T>(authored_type, Some(Self::predicate::<T>(validate)))
    }

    /// `None` accepts JSONC files throughout the declared document directories.
    pub fn documents<T>(
        &mut self,
        field: &str,
        roots: &[&str],
        entry: Option<&str>,
        script_type: &str,
    ) -> Result<DocumentRegistration<'_, T>>
    where
        T: de::DeserializeOwned + AssetSchema + Send + Sync + 'static,
    {
        for root in roots {
            crate::library::validate_path(root)?;
        }
        (!roots.is_empty()
            && entry.is_none_or(|entry| entry.ends_with(".jsonc") && !entry.contains('/')))
        .require("invalid document pattern")?;
        self.install::<T, BTreeMap<String, T>>(
            field,
            Pattern::Documents {
                roots: roots.iter().map(|root| (*root).into()).collect(),
                entry: entry.map(str::to_owned),
            },
            script_type,
        )
    }

    pub fn document<T>(
        &mut self,
        field: &str,
        path: &str,
        script_type: &str,
    ) -> Result<DocumentRegistration<'_, T>>
    where
        T: de::DeserializeOwned + AssetSchema + Send + Sync + 'static,
    {
        crate::library::validate_path(path)?;
        path.ends_with(".jsonc")
            .require("metadata entry must use .jsonc")?;
        self.install::<T, Option<T>>(field, Pattern::Single(path.into()), script_type)
    }

    /// Register the typed binding document and its selector domain together.
    pub(crate) fn bindings<T: Resource>(
        &mut self,
        domain: &str,
        field: &str,
        name: &str,
        path: &str,
        selectors: Selectors<T>,
    ) -> Result<()> {
        (!self.native_domains.contains_key(domain))
            .require_with(|| format!("duplicate native selector domain {domain}"))?;
        let &(family, _) = self
            .families
            .get(T::FAMILY)
            .filter(|&&(id, _)| self.descriptors[id].pattern.family() == Some(T::FAMILY))
            .context("native adapters require a registered resource family")?;
        self.document::<NativeBindings<T>>(
            &format!("{field}_bindings"),
            path,
            &format!("assets::{name}Bindings"),
        )?;
        let bind = move |library: &Library, path: &str, index: &mut NativeIndex| {
            let Some(table) = library.optional_document::<NativeBindings<T>>(path)? else {
                return Ok(());
            };
            let catalogue = library.catalogue::<T>()?;
            let original = !matches!(selectors, Selectors::Forward);
            for (id, key) in table.iter() {
                let (slot, row) = catalogue.lookup(key)?;
                if let Selectors::Checked(check) = selectors {
                    let result = check(row).map_err(|e| library.attribute(&key.entry_path(), e));
                    property(format!("$[\"{id}\"]"), result)
                        .map_err(|e| library.attribute(path, e))?;
                }
                index.insert(((family, slot), id, original));
            }
            Ok(())
        };
        self.native_domains.insert(
            domain.into(),
            NativeDomain {
                family,
                path: path.into(),
                bind: Box::new(bind),
            },
        );
        Ok(())
    }

    pub(crate) fn root(&mut self) -> Result<TypeId> {
        let root = self.graph.reserve("assets::Library");
        self.graph.define(
            root,
            Shape::Record(
                self.descriptors
                    .iter()
                    .map(|descriptor| Field {
                        name: descriptor.field.clone(),
                        ty: descriptor.collection,
                        optional: false,
                        flatten: false,
                        default: Some(if matches!(descriptor.pattern, Pattern::Single(_)) {
                            Value::Null
                        } else {
                            Value::Object(Default::default())
                        }),
                    })
                    .collect(),
            ),
        );
        self.graph
            .export("assets::Library", root)
            .map_err(anyhow::Error::msg)?;
        // Check the script defaults once when this immutable schema is built.
        let empty = self
            .graph
            .normalize(root, Value::Object(Default::default()))
            .map_err(anyhow::Error::msg)?;
        empty.is_object().require("invalid Library schema")?;
        Ok(root)
    }
}
