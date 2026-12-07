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
    fn supply(&mut self, audio: bool) -> Kind {
        if audio {
            self.audio = true;
            Kind::Audio
        } else {
            self.text = true;
            Kind::Text
        }
    }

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

/// Keep a layer and its discovered entries inseparable until composition
/// commits that layer. Temporary package and row data can then be released.
#[derive(Clone)]
pub(super) struct Inventory {
    pub layer: Layer,
    pub package: PackageInventory,
    pub entries: Vec<(String, Kind)>,
    pub rows: HashMap<String, serde_json::Value>,
}

impl Inventory {
    /// Metadata translations merge by property. Media replace the file.
    pub(super) fn localize(&mut self, text: &str, audio: &str) -> Result<()> {
        for (physical, kind) in &self.entries {
            let language = match kind {
                Kind::Text => text,
                Kind::Audio => audio,
                _ => continue,
            };
            let (id, path) = media::split_language(physical);
            if id != Some(language) {
                continue;
            }
            let target = path.strip_suffix(".patch").unwrap_or(path);
            let files = if target.ends_with(".jsonc") {
                &mut self.layer.translations
            } else {
                &mut self.layer.media
            };
            ensure!(
                files.insert(target.into(), physical.clone()).is_none(),
                "both a replacement and a patch for {target}"
            );
        }
        Ok(())
    }
}

impl Choices {
    fn register(&mut self, id: &str, layer: &Layer) -> Result<&mut Choice> {
        ensure!(localization::valid_id(id), "invalid language ID {id:?}");
        let choice = self.0.entry(id.to_owned()).or_default();
        choice.contributed |= layer.manifest.is_some();
        Ok(choice)
    }

    pub(super) fn scan(&mut self, layer: Layer) -> Result<Inventory> {
        let mut inventory = Inventory {
            layer,
            package: Default::default(),
            entries: Vec::new(),
            rows: HashMap::new(),
        };
        let mut collections = Vec::new();
        let mut readme = false;
        let source = inventory.layer.source.clone();
        source
            .visit_entries(|path, directory| {
                if path == DESCRIPTOR && inventory.layer.name == "base" && !directory {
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
                            self.declare(
                                &mut inventory,
                                key,
                                collection::Member::Media(media::Binding::file(path)),
                            )?;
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
                    self.classify(&inventory.layer, path)?
                };
                inventory.entries.push((path.to_owned(), kind));
                Ok(())
            })
            .with_context(|| format!("index {} ({})", inventory.layer.name, source.origin()))?;
        let layer = &inventory.layer;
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
        for (collection, members) in collections.into_iter().zip(batches) {
            inventory.entries.reserve(members.len());
            inventory.layer.collections.reserve(members.len());
            for (path, member) in members {
                let context = || format!("{}: {collection} member {path}", inventory.layer.name);
                inventory
                    .package
                    .member(&path, &collection)
                    .with_context(context)?;
                inventory
                    .layer
                    .collections
                    .insert(path.clone(), collection.clone());
                self.declare(&mut inventory, path, member)?;
            }
        }
        Ok(inventory)
    }

    // Packed members and loose media enter exactly the same inventory.
    fn declare(
        &mut self,
        inventory: &mut Inventory,
        path: String,
        member: collection::Member,
    ) -> Result<()> {
        let layer = &mut inventory.layer;
        let kind = match member {
            collection::Member::Document(value) => {
                let kind = self
                    .classify(layer, &path)
                    .with_context(|| layer.describe(&path))?;
                inventory.rows.insert(path.clone(), value);
                kind
            }
            collection::Member::Media(entry) => {
                let kind = match media::split_language(&path).0 {
                    Some(id) => self
                        .register(id, layer)?
                        .supply(entry.extension() == "flac"),
                    None => Kind::Resource,
                };
                layer.members.insert(path.clone(), entry);
                kind
            }
        };
        inventory.entries.push((path, kind));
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
            requirements!("invalid language label in {path}" =>
                !label.trim().is_empty(), !label.chars().any(char::is_control)
            );
            language.label = label;
            language.audio |= audio;
            return Ok(Kind::Language);
        }
        requirements!("invalid localization target {logical}" =>
            logical != DESCRIPTOR, !logical.ends_with(".sym"),
            !logical.starts_with("localization/")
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
        requirements!("invalid localization patch {path}" =>
            logical == target || target.ends_with(".jsonc") && target != DESCRIPTOR
        );
        Ok(language.supply(audio_resource(target)))
    }

    /// A removed mod may leave either saved preference unavailable. Resolve
    /// the two independently, including any English overrides, in one pass.
    pub(super) fn select(&mut self, (text, audio): (&str, &str)) -> (String, String) {
        let english = Language::English.name();
        let base = self.0.entry(english.into()).or_default();
        base.text = true;
        base.audio = true;
        let choose = |id: &str, test: fn(&Choice) -> bool| {
            if self.0.get(id).is_some_and(test) {
                id.to_owned()
            } else {
                english.into()
            }
        };
        (
            choose(text, Choice::has_text),
            choose(audio, |choice| choice.audio),
        )
    }

    /// Keep the common check short. A release check can cover every pair
    /// that the two independent language selectors offer to a player.
    #[cfg(feature = "media-export")]
    pub(super) fn checks(&mut self, all: bool) -> Vec<(String, String)> {
        let english = Language::English.name();
        let mut pairs = vec![self.select(ENGLISH)];
        for (text, choice) in &self.0 {
            if all && choice.has_text() {
                for (audio, dub) in &self.0 {
                    if dub.audio && (text != english || audio != english) {
                        pairs.push((text.clone(), audio.clone()));
                    }
                }
            } else if !all && choice.contributed && text != english {
                let choose = |available| {
                    if available {
                        text.clone()
                    } else {
                        english.into()
                    }
                };
                pairs.push((choose(choice.has_text()), choose(choice.audio)));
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
