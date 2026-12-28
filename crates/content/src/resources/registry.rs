//! One descriptor drives discovery, script types and final typed admission.
use super::*;
use serde_json::Value;
use std::any::{Any, TypeId as RustTypeId};
use symphonia_script::schema::{AssetSchema, Field, Graph, Shape, TypeId};

pub(crate) type Erased = Arc<dyn Any + Send + Sync>;
pub(crate) type Admitted = Box<dyn Any + Send + Sync>;
type NativeEntries = fn(&Erased) -> Box<dyn Iterator<Item = (u32, &str)> + '_>;

type Admit = Box<dyn Fn(&Value) -> Result<Admitted> + Send + Sync>;
type Collect = fn(Vec<(String, Admitted)>) -> Result<Erased>;
type Links = Box<dyn Fn(&Erased, &str, &crate::library::Library) -> Result<()> + Send + Sync>;
pub(crate) type Predicate = Box<dyn Fn(&Erased, &str) -> Result<()> + Send + Sync>;

/// Context-dependent selectors can match a key without defining its arithmetic identity.
pub(crate) enum Selectors<T> {
    Original,
    Forward,
    Checked(fn(&T) -> Result<()>),
}

pub(crate) struct NativeAdapter {
    pub path: String,
    pub target: fn(&Erased, u32) -> Option<&str>,
    pub entries: NativeEntries,
    pub projects_original: bool,
    pub check: Option<Predicate>,
}

pub(crate) enum Pattern {
    Resource {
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
    pub(crate) fn key<'a>(&self, path: &'a str) -> Option<&'a str> {
        let (directory, filename) = path.rsplit_once('/').unwrap_or(("", path));
        match self {
            Self::Resource { root, entry } => {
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
        ensure!(self.key(&path) == Some(key), "invalid metadata owner {key}");
        Ok(path)
    }
}

pub(crate) struct Descriptor {
    pub field: String,
    pub family: Option<&'static str>,
    pub aliases: BTreeMap<String, Option<Predicate>>,
    pub pattern: Pattern,
    // Different documents can export the same schema under distinct names.
    #[cfg(feature = "media-export")]
    pub script_type: String,
    pub schema: TypeId,
    pub collection: TypeId,
    pub rust_type: RustTypeId,
    pub admit: Admit,
    pub catalogue: Option<Collect>,
    pub links: Option<Links>,
    pub native: Vec<NativeAdapter>,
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
        Ok(Box::new(document))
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
        self.descriptor.links = Some(Box::new(move |value, path, library| {
            check(
                value.downcast_ref::<T>().expect("registered document type"),
                path,
                library,
            )
        }));
    }
}

#[derive(Default)]
pub struct Registry {
    pub(crate) graph: Graph,
    pub(crate) descriptors: Vec<Descriptor>,
    families: BTreeMap<String, usize>,
    // Domain -> (family descriptor, selector within that family).
    native_domains: BTreeMap<String, (usize, usize)>,
}

impl Registry {
    pub(crate) fn family_descriptor(&self, name: &str) -> Option<&Descriptor> {
        self.families.get(name).map(|&id| &self.descriptors[id])
    }

    pub(crate) fn native_selector(&self, domain: &str) -> Option<(&Descriptor, &NativeAdapter)> {
        let &(family, selector) = self.native_domains.get(domain)?;
        let descriptor = &self.descriptors[family];
        Some((descriptor, &descriptor.native[selector]))
    }

    fn add(&mut self, descriptor: Descriptor) -> Result<&mut Descriptor> {
        ensure!(
            !descriptor.field.is_empty()
                && descriptor.field.bytes().enumerate().all(|(i, byte)| {
                    byte == b'_' || byte.is_ascii_alphabetic() || i > 0 && byte.is_ascii_digit()
                }),
            "invalid Library field {}",
            descriptor.field
        );
        ensure!(
            self.descriptors
                .iter()
                .all(|previous| previous.field != descriptor.field)
                && descriptor
                    .family
                    .is_none_or(|family| !self.families.contains_key(family)),
            "duplicate metadata family or Library field {}",
            descriptor.field
        );
        if let Some(family) = descriptor.family {
            self.families.insert(family.into(), self.descriptors.len());
        }
        Ok(self.descriptors.push_mut(descriptor))
    }

    pub fn register<T: Resource + AssetSchema>(
        &mut self,
        field: &str,
        script_type: &str,
    ) -> Result<()> {
        crate::library::validate_path(T::ROOT)?;
        ensure!(
            T::ENTRY.ends_with(".jsonc") && !T::ENTRY.contains('/'),
            "invalid resource entry"
        );
        let schema = self.graph.register::<T>();
        self.graph
            .export(script_type, schema)
            .map_err(anyhow::Error::msg)?;
        let collection = self.graph.register::<BTreeMap<Key<T>, T>>();
        self.add(Descriptor {
            field: field.into(),
            family: Some(T::FAMILY),
            aliases: BTreeMap::new(),
            pattern: Pattern::Resource {
                root: T::ROOT,
                entry: T::ENTRY,
            },
            #[cfg(feature = "media-export")]
            script_type: script_type.into(),
            schema,
            collection,
            rust_type: RustTypeId::of::<T>(),
            admit: admission(T::validate),
            catalogue: Some(|entries| {
                let mut rows = entries
                    .into_iter()
                    .map(|(key, value)| {
                        let entry = value.downcast::<T>().expect("registered resource type");
                        Ok((Key::<T>::new(key)?, *entry))
                    })
                    .collect::<Result<Vec<_>>>()?;
                rows.sort_unstable_by(|a, b| a.0.cmp(&b.0));
                Ok(Arc::new(Catalogue(Arc::new(rows))))
            }),
            links: Some(Box::new(|value, _, library| {
                let catalogue = value.downcast_ref::<Catalogue<T>>().unwrap();
                for (key, entry) in catalogue.iter() {
                    entry
                        .validate_links(key, library)
                        .map_err(|error| library.attribute(&key.entry_path(), error))?;
                }
                Ok(())
            })),
            native: Vec::new(),
        })?;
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
        ensure!(
            !self.families.contains_key(authored_type),
            "duplicate resource alias {authored_type}"
        );
        let &id = self
            .families
            .get(T::FAMILY)
            .context("resource aliases require a registered family")?;
        self.descriptors[id]
            .aliases
            .insert(authored_type.into(), check);
        self.families.insert(authored_type.into(), id);
        Ok(())
    }

    fn predicate<T: Resource>(validate: fn(&T) -> Result<()>) -> Predicate {
        Box::new(move |value, key| {
            validate(
                value
                    .downcast_ref::<Catalogue<T>>()
                    .unwrap()
                    .get(&Key::new(key)?)?,
            )
        })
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
        ensure!(
            !roots.is_empty()
                && entry.is_none_or(|entry| entry.ends_with(".jsonc") && !entry.contains('/')),
            "invalid document pattern"
        );
        self.supporting(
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
        ensure!(path.ends_with(".jsonc"), "metadata entry must use .jsonc");
        self.supporting(field, Pattern::Single(path.into()), script_type)
    }

    fn supporting<T>(
        &mut self,
        field: &str,
        pattern: Pattern,
        script_type: &str,
    ) -> Result<DocumentRegistration<'_, T>>
    where
        T: de::DeserializeOwned + AssetSchema + Send + Sync + 'static,
    {
        let schema = self.graph.register::<T>();
        self.graph
            .export(script_type, schema)
            .map_err(anyhow::Error::msg)?;
        let collection = if matches!(pattern, Pattern::Single(_)) {
            self.graph.register::<Option<T>>()
        } else {
            self.graph.register::<BTreeMap<String, T>>()
        };
        let descriptor = self.add(Descriptor {
            field: field.into(),
            family: None,
            aliases: BTreeMap::new(),
            pattern,
            #[cfg(feature = "media-export")]
            script_type: script_type.into(),
            schema,
            collection,
            rust_type: RustTypeId::of::<T>(),
            admit: Box::new(|value| Ok(Box::new(T::deserialize(value)?))),
            catalogue: None,
            links: None,
            native: Vec::new(),
        })?;
        Ok(DocumentRegistration {
            descriptor,
            marker: PhantomData,
        })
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
        ensure!(
            !self.native_domains.contains_key(domain),
            "duplicate native selector domain {domain}"
        );
        let &family = self
            .families
            .get(T::FAMILY)
            .filter(|&&id| self.descriptors[id].family == Some(T::FAMILY))
            .context("native adapters require a registered resource family")?;
        self.document::<NativeBindings<T>>(
            &format!("{field}_bindings"),
            path,
            &format!("assets::{name}Bindings"),
        )?;
        let adapters = &mut self.descriptors[family].native;
        self.native_domains
            .insert(domain.into(), (family, adapters.len()));
        adapters.push(NativeAdapter {
            path: path.into(),
            target: |value, id| {
                value
                    .downcast_ref::<NativeBindings<T>>()
                    .unwrap()
                    .find(id)
                    .map(Key::as_str)
            },
            entries: |value| {
                let bindings = value.downcast_ref::<NativeBindings<T>>().unwrap();
                Box::new(bindings.iter().map(|(id, key)| (id, key.as_str())))
            },
            projects_original: !matches!(selectors, Selectors::Forward),
            check: match selectors {
                Selectors::Checked(check) => Some(Self::predicate::<T>(check)),
                _ => None,
            },
        });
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
        Ok(root)
    }
}
