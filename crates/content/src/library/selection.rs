//! Discover installed languages and resolve each layer's physical overrides.
use super::*;
use crate::{localization::audio_resource, media};
use resonance_formats::{PackageEntry, README};

#[derive(Default, Clone)]
pub(super) struct Choices(BTreeMap<String, Choice>);

#[derive(Default, Clone)]
struct Choice {
    label: String,
    contributed: bool,
    text: bool,
    audio: bool,
}

impl Choice {
    fn has_text(&self) -> bool {
        self.text || !self.audio
    }
}

/// Classify each path once, before a saved preference can fall back to English.
#[derive(Clone, Copy)]
pub(super) enum Kind {
    Directory,
    Collection,
    Resource,
    ScriptPatch,
    Language,
    Text,
    Audio,
}

#[derive(Default, Clone)]
pub(super) struct Inventory {
    pub package: PackageInventory,
    pub entries: Vec<(String, Kind)>,
    pub rows: HashMap<String, serde_json::Value>,
}

impl Choices {
    fn register(&mut self, id: &str, layer: &Layer) -> Result<&mut Choice> {
        ensure!(localization::valid_id(id), "invalid language ID {id:?}");
        let choice = self.0.entry(id.to_owned()).or_default();
        choice.contributed |= layer.manifest.is_some();
        Ok(choice)
    }

    pub(super) fn scan(&mut self, layer: &mut Layer) -> Result<Inventory> {
        let mut inventory = Inventory::default();
        let mut collections = Vec::new();
        let mut readme = false;
        let source = layer.source.clone();
        source
            .visit_entries(|path, directory| {
                if path == DESCRIPTOR && layer.name == "base" && !directory {
                    inventory.package.overlay(path, false)?;
                    inventory.entries.push((path.to_owned(), Kind::Resource));
                    return Ok(());
                }
                match inventory.package.insert(path, directory)? {
                    PackageEntry::Ignored => {
                        readme |= path == README;
                        return Ok(());
                    }
                    PackageEntry::Storage(member) => {
                        if let Some(key) = member {
                            self.media(layer, &mut inventory, key, media::Binding::file(path))?;
                        }
                        return Ok(());
                    }
                    PackageEntry::Content => {}
                }
                let kind = if directory {
                    Kind::Directory
                } else if path.ends_with(COLLECTION_SUFFIX) {
                    collections.push(Arc::<str>::from(path));
                    Kind::Collection
                } else {
                    self.classify(layer, path)?
                };
                inventory.entries.push((path.to_owned(), kind));
                Ok(())
            })
            .with_context(|| format!("index {} ({})", layer.name, layer.source.origin()))?;
        ensure!(
            layer.manifest.is_none() || readme,
            "{}: missing README.md at the mod root ({})",
            layer.name,
            source.origin()
        );
        if collections.is_empty() {
            return Ok(inventory);
        }
        collections.sort_unstable();
        let batches = source::read_paths(collections.iter().map(Arc::as_ref), |path| {
            collection::read(layer, path, &inventory.package)
                .with_context(|| format!("{} ({}): {path}", layer.name, layer.source.origin()))
        })?;
        let count = batches.iter().map(|batch| batch.len()).sum();
        let documents = batches
            .iter()
            .flatten()
            .filter(|(_, v)| matches!(v, collection::Member::Document(_)))
            .count();
        inventory.rows.reserve(documents);
        layer.members.reserve(count - documents);
        inventory.entries.reserve(count);
        layer.collections.reserve(count);
        for (collection, members) in collections.into_iter().zip(batches) {
            for (path, value) in members {
                inventory
                    .package
                    .member(&path, &collection)
                    .with_context(|| format!("{}: {collection} member {path}", layer.name))?;
                layer.collections.insert(path.clone(), collection.clone());
                match value {
                    collection::Member::Media(entry) => {
                        self.media(layer, &mut inventory, path, entry)?
                    }
                    collection::Member::Document(value) => {
                        let kind = self.classify(layer, &path).with_context(|| {
                            format!("{}: {collection} member {path}", layer.name)
                        })?;
                        inventory.rows.insert(path.clone(), value);
                        inventory.entries.push((path, kind));
                    }
                }
            }
        }
        Ok(inventory)
    }

    fn media(
        &mut self,
        layer: &mut Layer,
        inventory: &mut Inventory,
        key: String,
        entry: media::Binding,
    ) -> Result<()> {
        let kind = if let (Some(id), _) = media::split_language(&key) {
            let language = self.register(id, layer)?;
            if entry.extension() == "flac" {
                language.audio = true;
                Kind::Audio
            } else {
                language.text = true;
                Kind::Text
            }
        } else {
            Kind::Resource
        };
        layer.members.insert(key.clone(), entry);
        inventory.entries.push((key, kind));
        Ok(())
    }

    fn classify(&mut self, layer: &Layer, path: &str) -> Result<Kind> {
        let Some(relative) = path.strip_prefix("localization/") else {
            return Ok(if path.ends_with(".sym.patch") {
                Kind::ScriptPatch
            } else {
                Kind::Resource
            });
        };
        let (id, logical) = relative
            .split_once('/')
            .context("expected localization/<language>/<path>")?;
        let language = self.register(id, layer)?;
        if logical == "language.jsonc" {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Definition {
                label: String,
                #[serde(default)]
                audio: bool,
            }
            let input = layer
                .source
                .open(path)?
                .context("missing language definition")?;
            let Definition { label, audio } =
                decode(&input.read(4096)?).with_context(|| path.to_owned())?;
            ensure!(
                !label.trim().is_empty() && !label.chars().any(char::is_control),
                "invalid language label in {path}"
            );
            language.label = label;
            language.audio |= audio;
            return Ok(Kind::Language);
        }
        ensure!(
            logical != DESCRIPTOR
                && !logical.ends_with(".sym")
                && !logical.starts_with("localization/"),
            "invalid localization target {logical}"
        );
        let target = logical.strip_suffix(".patch").unwrap_or(logical);
        if target.ends_with(".messages") {
            // Tables remain addressable even when another text language is active.
            language.text = true;
            return Ok(if logical == target {
                Kind::Resource
            } else {
                Kind::ScriptPatch
            });
        }
        ensure!(
            logical == target || target.ends_with(".jsonc") && target != DESCRIPTOR,
            "invalid localization patch {path}"
        );
        if audio_resource(target) {
            language.audio = true;
            Ok(Kind::Audio)
        } else {
            language.text = true;
            Ok(Kind::Text)
        }
    }

    /// A removed mod may leave either saved preference unavailable. Resolve
    /// the two independently, including any English overrides, in one pass.
    pub(super) fn select(&mut self, text: &str, audio: &str) -> (String, String) {
        let english = Language::English.name();
        let base = self.0.entry(english.into()).or_default();
        base.text = true;
        base.audio = true;
        let text = if self.0.get(text).is_some_and(Choice::has_text) {
            text
        } else {
            english
        };
        let audio = if self.0.get(audio).is_some_and(|choice| choice.audio) {
            audio
        } else {
            english
        };
        (text.to_owned(), audio.to_owned())
    }

    /// Keep the common check short. A release check can cover every pair
    /// that the two independent language selectors offer to a player.
    #[cfg(feature = "media-export")]
    pub(super) fn checks(&mut self, all: bool) -> Vec<(String, String)> {
        let english = Language::English.name();
        let mut pairs = vec![self.select(english, english)];
        for (text, choice) in &self.0 {
            if all && choice.has_text() {
                for (audio, dub) in &self.0 {
                    if dub.audio && (text != english || audio != english) {
                        pairs.push((text.clone(), audio.clone()));
                    }
                }
            } else if !all && choice.contributed && text != english {
                pairs.push((
                    if choice.has_text() {
                        text.clone()
                    } else {
                        english.into()
                    },
                    if choice.audio {
                        text.clone()
                    } else {
                        english.into()
                    },
                ));
            }
        }
        pairs
    }

    pub(super) fn finish(
        self,
        options: Option<&crate::options::Document>,
    ) -> Result<(Vec<TextLanguage>, Vec<TextLanguage>)> {
        let mut text = Vec::new();
        let mut audio = Vec::new();
        for (id, choice) in self.0 {
            let has_text = choice.has_text();
            let builtin = choice.label.is_empty();
            let label = if builtin {
                match id.as_str() {
                    "japanese" => "Japanese",
                    _ => Language::ALL
                        .into_iter()
                        .find(|l| l.name() == id)
                        .with_context(|| format!("missing localization/{id}/language.jsonc"))?
                        .label(),
                }
                .to_owned()
            } else {
                choice.label
            };
            let mut language = TextLanguage { id, label };
            if has_text {
                text.push(language.clone());
            }
            if choice.audio {
                // Keep text autonyms and explicit mod labels independent of the UI language.
                if builtin
                    && let Some(label) =
                        options.and_then(|o| o.labels.get(&format!("audio_{}", language.id)))
                {
                    language.label.clone_from(label);
                }
                audio.push(language);
            }
        }
        text.sort_by_key(|item| {
            Language::ALL
                .into_iter()
                .position(|l| l.name() == item.id)
                .unwrap_or(usize::MAX)
        });
        audio.sort_by_key(|item| match item.id.as_str() {
            "english" => 0,
            "japanese" => 1,
            _ => 2,
        });
        Ok((text, audio))
    }
}

#[derive(Default, Debug, Clone)]
pub(super) struct Selection {
    files: BTreeMap<String, String>,
}

impl Selection {
    pub(super) fn insert(&mut self, language: &str, physical: &str) -> Result<()> {
        let (id, logical) = media::split_language(physical);
        if id != Some(language) {
            return Ok(());
        }
        let target = logical.strip_suffix(".patch").unwrap_or(logical);
        ensure!(
            self.files
                .insert(target.to_owned(), physical.to_owned())
                .is_none(),
            "both a replacement and a patch for {target}"
        );
        Ok(())
    }

    pub(super) fn media(&self) -> impl Iterator<Item = &str> {
        self.files
            .keys()
            .map(String::as_str)
            .filter(|p| !p.ends_with(".jsonc"))
    }

    pub(super) fn documents(&self) -> impl Iterator<Item = (&String, &String)> {
        self.files
            .iter()
            .filter(|(path, _)| path.ends_with(".jsonc"))
    }

    /// Metadata translations are merged property by property. Media replace the file.
    pub(super) fn physical_path<'a>(&'a self, path: &'a str) -> &'a str {
        if path.ends_with(".jsonc") {
            path
        } else {
            self.files.get(path).map_or(path, String::as_str)
        }
    }

    #[cfg(feature = "media-export")]
    pub(super) fn document(&self, path: &str) -> Option<&str> {
        self.files.get(path).map(String::as_str)
    }
}
