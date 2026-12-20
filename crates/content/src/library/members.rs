//! Collection entries and loose files publish into the same per-layer namespace.
//! Storage is always opened from the declaring layer, even when another layer
//! uses the same filename for its own bank.
use super::*;
use crate::Required;
use crate::media::{self, Binding};

impl Layer {
    pub(super) fn member(&self, name: &str) -> Option<&Binding> {
        self.members.get(self.physical(name))?.media.as_ref()
    }

    pub(super) fn check_member_kind(&self, name: &str, previous: Option<&Layer>) -> Result<()> {
        let local = self
            .members
            .get(name)
            .and_then(|member| member.media.as_ref());
        let previous = previous.and_then(|layer| layer.member(name));
        let current = self.member(name).context("missing media member")?;
        for entry in previous.into_iter().chain(local) {
            (entry.extension() == current.extension()).require_with(|| {
                format!(
                    "{} changes the type of {name} from {} to {}",
                    self.name,
                    entry.extension(),
                    current.extension()
                )
            })?;
        }
        Ok(())
    }
}

impl Index {
    pub(super) fn member(&self, name: &str) -> Option<(usize, &Arc<str>, &Binding)> {
        let (key, file) = self.files.get_key_value(name)?;
        let ordinal = file.layer?;
        Some((ordinal, key, self.layers[ordinal].member(name)?))
    }
}

impl Library {
    pub fn media(&self, name: &str) -> Option<&Binding> {
        self.index.member(name).map(|(_, _, entry)| entry)
    }

    /// Map repeated whole textures to the first public name for that layer's
    /// file. A language switch can replace one live image independently, so
    /// exclude names with a translation even when it isn't currently selected.
    pub fn texture_aliases<'a>(
        &self,
        names: impl IntoIterator<Item = &'a str>,
    ) -> HashMap<&'a str, &'a str> {
        let localized: HashSet<_> = self
            .index
            .layers
            .iter()
            .flat_map(|layer| layer.members.iter())
            .filter_map(|(name, member)| {
                let binding = member.media.as_ref()?;
                let (language, name) = media::split_language(name);
                (language.is_some() && binding.extension() == "ktx2").then_some(name)
            })
            .collect();
        let mut pages = HashMap::new();
        let mut aliases = HashMap::new();
        for name in names {
            if let Some(binding) = self.media(name)
                && binding.extension() == "ktx2"
                && matches!(binding.selector, media::Selector::Whole)
                && !localized.contains(name)
            {
                let first = *pages.entry(&binding.source).or_insert(name);
                if first != name {
                    aliases.insert(name, first);
                }
            }
        }
        aliases
    }

    /// Keep the base layer's physical declarations for a focused import.
    /// This includes inactive languages and does not retain compiled scripts,
    /// gameplay catalogues or the selected language's overrides.
    pub fn base_members(&self) -> BaseMembers {
        BaseMembers(self.index.layers[0].members.clone())
    }
}

pub struct BaseMembers(Arc<HashMap<Arc<str>, Member>>);

impl BaseMembers {
    /// A loose document has no collection. A loose media file has its own
    /// physical path as the supplier of its public bank member.
    pub fn supplier(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(|entry| entry.via.as_ref())
    }

    pub fn media(&self, name: &str) -> Option<&Binding> {
        self.0.get(name)?.media.as_ref()
    }

    pub fn bindings(&self) -> impl Iterator<Item = (&str, &Binding)> {
        self.0
            .iter()
            .filter_map(|(name, entry)| Some((name.as_ref(), entry.media.as_ref()?)))
    }
}

impl Snapshot<'_> {
    /// Keep public names and selectors separate from the key used to cache
    /// shared bytes. Two layers can own different files at the same path.
    pub fn resolve(&mut self, name: &str) -> Result<media::Binding> {
        self.check()?;
        if !name.contains('#') {
            return Ok(media::Binding::file(name));
        }
        if let Some(binding) = self.captured.binding(name) {
            return Ok(binding.clone());
        }
        let (_, name, binding) = self
            .library
            .index
            .member(name)
            .with_context(|| format!("unknown media {name}"))?;
        let binding = binding.clone();
        self.bind(name.clone(), &binding)?;
        Ok(binding)
    }
    fn bind(&mut self, name: Arc<str>, binding: &Binding) -> Result<()> {
        if let Some(shared) = &self.source {
            let mut parent = shared.lock().unwrap();
            parent.check()?;
            if parent.captured.binding(&name).is_none() {
                parent.bind(name.clone(), binding)?;
            }
        }
        self.record_overrides(&name);
        Arc::make_mut(&mut self.captured.local.bindings).insert(name, binding.clone());
        Ok(())
    }

    /// Public names select storage. Callers can never supply an ordinal.
    pub(super) fn storage_key(&mut self, name: &str) -> Result<StorageKey> {
        if !name.contains('#') {
            validate_path(name)?;
            return Ok(name.into());
        }
        let binding = self.resolve(name)?;
        binding
            .silence()
            .is_none()
            .require_with(|| format!("silent recording {name} has no file"))?;
        Ok(binding.source)
    }
}
