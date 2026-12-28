//! Collection entries and loose files publish into the same per-layer namespace.
//! Storage is always opened from the declaring layer, even when another layer
//! uses the same filename for its own bank.
use super::*;
use crate::media::{self, Binding};

impl Layer {
    pub(super) fn member(&self, name: &str) -> Option<&Binding> {
        self.members.get(self.translations.physical_path(name))
    }
}

impl Index {
    pub(super) fn member(&self, name: &str) -> Option<(usize, &Binding)> {
        let ordinal = self.files.get(name)?.layer?;
        Some((ordinal, self.layers[ordinal].member(name)?))
    }

    pub(super) fn check_member_kind(
        &self,
        name: &str,
        layer: &Layer,
        layers: &[Layer],
    ) -> Result<()> {
        let local = layer.members.get(name);
        let previous = self
            .files
            .get(name)
            .and_then(|f| f.layer)
            .and_then(|ordinal| layers[ordinal].member(name));
        let current = layer.member(name).context("missing media member")?;
        for entry in previous.into_iter().chain(local) {
            ensure!(
                entry.extension() == current.extension(),
                "{} changes the type of {name} from {} to {}",
                layer.name,
                entry.extension(),
                current.extension()
            );
        }
        Ok(())
    }
}

impl Library {
    pub fn media(&self, name: &str) -> Option<&Binding> {
        self.index.member(name).map(|(_, entry)| entry)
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
            .flat_map(|layer| &layer.members)
            .filter_map(|(name, binding)| {
                let (language, name) = media::split_language(name);
                (language.is_some() && binding.extension() == "ktx2").then_some(name)
            })
            .collect();
        let mut pages = HashMap::new();
        let mut aliases = HashMap::new();
        for name in names {
            if let Some((layer, binding)) = self.index.member(name)
                && binding.extension() == "ktx2"
                && matches!(binding.selector, media::Selector::Whole)
                && !localized.contains(name)
            {
                let first = *pages.entry((layer, &binding.source)).or_insert(name);
                if first != name {
                    aliases.insert(name, first);
                }
            }
        }
        aliases
    }

    /// One source per packed base member, including inactive languages and
    /// overridden members. A focused import must preserve all of these files.
    pub fn base_packed_sources(&self) -> impl Iterator<Item = &str> {
        self.index.layers[0]
            .members
            .values()
            .map(|entry| entry.source.as_str())
            .filter(|path| path.starts_with("_packed/"))
    }

    pub fn media_names(&self) -> impl Iterator<Item = &str> {
        self.index
            .files
            .keys()
            .filter(|name| name.contains('#'))
            .map(String::as_str)
    }
}

impl Snapshot {
    /// Keep public names and selectors separate from the key used to cache
    /// shared bytes. Two layers can own different files at the same path.
    pub fn resolve(&mut self, name: &str) -> Result<media::Binding> {
        if !name.contains('#') {
            return Ok(media::Binding::file(name));
        }
        if let Some(binding) = self.captured.binding(name) {
            return Ok(binding.clone());
        }
        let binding = if let Some(shared) = &self.source {
            // The mapping is immutable. No file I/O while holding this lock.
            shared.lock().unwrap().resolve(name)?
        } else {
            let (layer, entry) = self
                .library
                .index
                .member(name)
                .with_context(|| format!("unknown media {name}"))?;
            let mut selected = entry.clone();
            if !selected.source.is_empty() {
                selected.source.layer = Some(layer);
            }
            selected
        };
        Arc::make_mut(&mut self.captured.bindings).insert(name.into(), binding.clone());
        self.record_overrides(name);
        Ok(binding)
    }

    /// Public names select storage. Callers can never supply an ordinal.
    pub(super) fn storage_key(&mut self, name: &str) -> Result<StorageKey> {
        if !name.contains('#') {
            validate_path(name)?;
            return Ok(name.into());
        }
        let binding = self.resolve(name)?;
        ensure!(
            binding.silence().is_none(),
            "silent recording {name} has no file"
        );
        Ok(binding.source)
    }
}
