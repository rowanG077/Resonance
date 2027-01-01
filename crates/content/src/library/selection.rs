//! Discover installed languages and resolve each layer's physical overrides.
use super::*;
use crate::{Required, localization::audio_resource, media};
use resonance_formats::{PackageEntry, README, document_patch_target};

#[derive(Default, Clone)]
pub(super) struct Choices(BTreeMap<String, Choice>);

impl Library {
    /// Admit every installed combination before publishing a library or layer.
    /// Keep the base suppliers for converters and retirement of unused storage.
    pub fn check_paths(root: &Path, mods: &[PathBuf]) -> Result<BaseMembers> {
        let mut members = None;
        Inputs::paths(root, mods)?.check_selections(true, |library| {
            members.get_or_insert_with(|| library.base_members());
            Ok(())
        })?;
        members.context("missing default language selection")
    }
}

impl Inputs {
    /// Scan once. Each selection shares the inventory's media bindings and
    /// decoded collection rows, and can be dropped before selecting the next.
    pub(super) fn check_selections(
        mut self,
        all_languages: bool,
        mut checked: impl FnMut(&Library) -> Result<()>,
    ) -> Result<()> {
        let pairs = self.choices.checks(all_languages);
        let selections = std::iter::repeat_n(self, pairs.len());
        for ((text, audio), selection) in pairs.iter().zip(selections) {
            let library = selection
                .select(Some((text, audio)))
                .with_context(|| format!("check text {text} and audio {audio}"))?;
            library
                .check_media_references()
                .with_context(|| format!("check media for text {text} and audio {audio}"))?;
            checked(&library).with_context(|| format!("check text {text} and audio {audio}"))?;
        }
        Ok(())
    }
}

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
    JsonPatch,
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
    pub entries: Vec<(Arc<str>, Kind)>,
    pub documents: metadata::Documents,
}

impl Inventory {
    fn record(&mut self, path: Arc<str>, mut kind: Kind) {
        if matches!(kind, Kind::Resource) {
            if let Some(target) = document_patch_target(&path) {
                self.documents.patches.insert(target, path.clone());
                // The compiler needs to resolve .sym modules as files. JSONC
                // patches are inputs to composition only.
                if path.ends_with(".jsonc") {
                    kind = Kind::JsonPatch;
                }
            }
            self.documents.overlay |= path.as_ref() == "overlay.sym";
        }
        self.entries.push((path, kind));
    }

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
            let target = localized_target(path);
            let files = if target.ends_with(".jsonc") {
                &mut self.documents.translations
            } else {
                &mut self.layer.media
            };
            files
                .insert(target, physical.clone())
                .is_none()
                .require_with(|| format!("conflicting localization input {physical}"))?;
        }
        Ok(())
    }
}

pub(super) fn localized_target(path: &str) -> String {
    document_patch_target(path).unwrap_or_else(|| path.to_owned())
}

impl Choices {
    fn register(&mut self, id: &str, layer: &Layer) -> Result<&mut Choice> {
        localization::valid_id(id).require_with(|| format!("invalid language ID {id:?}"))?;
        let choice = self.0.entry(id.to_owned()).or_default();
        choice.contributed |= layer.manifest.is_some();
        Ok(choice)
    }

    pub(super) fn scan(&mut self, ordinal: Option<usize>, layer: Layer) -> Result<Inventory> {
        let mut inventory = Inventory {
            layer,
            package: Default::default(),
            entries: Vec::new(),
            documents: Default::default(),
        };
        let mut collections = Vec::new();
        let mut readme = false;
        let source = inventory.layer.source.clone();
        source
            .visit_entries(|path, directory| {
                let file: Arc<str> = path.into();
                if path == DESCRIPTOR && inventory.layer.name == "base" && !directory {
                    inventory.package.overlay(file.clone(), false)?;
                    inventory.entries.push((file, Kind::Resource));
                    return Ok(());
                }
                match inventory.package.insert(file.clone(), directory)? {
                    PackageEntry::Ignored => {
                        readme |= path == README;
                        return Ok(());
                    }
                    PackageEntry::Storage(member) => {
                        if let Some(key) = member {
                            let binding = media::Binding::file(file);
                            self.declare(
                                &mut inventory,
                                ordinal,
                                binding.source.path.clone(),
                                key,
                                collection::Member::Media(binding),
                            )?;
                        }
                        return Ok(());
                    }
                    PackageEntry::Content => {}
                }
                let kind = if directory {
                    Kind::Directory
                } else if path.ends_with(COLLECTION_SUFFIX) {
                    collections.push(file.clone());
                    Kind::Collection
                } else {
                    self.classify(&inventory.layer, path)?
                };
                inventory.record(file, kind);
                Ok(())
            })
            .with_context(|| format!("index {} ({})", inventory.layer.name, source.origin()))?;
        let layer = &inventory.layer;
        (layer.manifest.is_none() || readme).require_with(|| {
            format!(
                "{}: missing README.md at the mod root ({})",
                layer.name,
                source.origin()
            )
        })?;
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
            Arc::make_mut(&mut inventory.layer.members).reserve(members.len());
            for (path, member) in members {
                let path: Arc<str> = path.into();
                let context = || format!("{}: {collection} member {path}", inventory.layer.name);
                inventory
                    .package
                    .member(path.clone(), collection.clone())
                    .with_context(context)?;
                self.declare(&mut inventory, ordinal, collection.clone(), path, member)?;
            }
        }
        Ok(inventory)
    }

    // Packed members and loose media enter exactly the same inventory.
    fn declare(
        &mut self,
        inventory: &mut Inventory,
        ordinal: Option<usize>,
        via: Arc<str>,
        path: Arc<str>,
        member: collection::Member,
    ) -> Result<()> {
        let layer = &mut inventory.layer;
        let (kind, media) = match member {
            collection::Member::Document(value) => {
                let kind = self
                    .classify(layer, &path)
                    .with_context(|| format!("{}: {via} member {path}", layer.name))?;
                inventory.documents.insert(path.clone(), value);
                (kind, None)
            }
            collection::Member::Media(mut entry) => {
                let kind = match media::split_language(&path).0 {
                    Some(id) => self
                        .register(id, layer)?
                        .supply(entry.extension() == "flac"),
                    None => Kind::Resource,
                };
                entry.source.layer = ordinal.filter(|_| !entry.source.is_empty());
                (kind, Some(entry))
            }
        };
        Arc::make_mut(&mut layer.members).insert(path.clone(), Member { via, media });
        inventory.record(path, kind);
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
            (!label.trim().is_empty() && !label.chars().any(char::is_control))
                .require_with(|| format!("invalid language label in {path}"))?;
            language.label = label;
            language.audio |= audio;
            return Ok(Kind::Language);
        }
        (logical != DESCRIPTOR
            && !logical.ends_with(".sym")
            && !logical.starts_with("localization/"))
        .require_with(|| format!("invalid localization target {logical}"))?;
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
        (logical == target).require_with(|| format!("invalid localization patch {path}"))?;
        let document = document_patch_target(target);
        Ok(language.supply(audio_resource(document.as_deref().unwrap_or(target))))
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
    fn checks(&mut self, all: bool) -> Vec<(String, String)> {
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
