//! Discover installed languages and resolve each layer's physical overrides.
use super::*;
use crate::localization::audio_resource;

#[derive(Default)]
pub(super) struct Choices(BTreeMap<String, Choice>);

#[derive(Default)]
struct Choice {
    label: String,
    text: bool,
    audio: bool,
}

impl Choice {
    fn has_text(&self) -> bool {
        self.text || !self.audio
    }
}

/// Classify each path once, before a saved preference can fall back to English.
pub(super) enum Kind {
    Directory,
    Resource,
    ScriptPatch,
    Language,
    Text,
    Audio,
}

impl Choices {
    fn register(&mut self, id: &str) -> Result<&mut Choice> {
        ensure!(localization::valid_id(id), "invalid language ID {id:?}");
        Ok(self.0.entry(id.to_owned()).or_default())
    }

    pub(super) fn scan(&mut self, layer: &Layer) -> Result<Vec<(String, Kind)>> {
        let mut entries = Vec::new();
        layer
            .source
            .visit_entries(|path, directory| {
                validate_path(path)?;
                if path.split('/').any(|name| name.starts_with('.')) {
                    return Ok(());
                }
                let kind = if directory {
                    Kind::Directory
                } else {
                    ensure!(!path.ends_with(".json"), "metadata must use .jsonc: {path}");
                    self.classify(layer, path)?
                };
                entries.push((path.to_owned(), kind));
                Ok(())
            })
            .with_context(|| format!("index {} ({})", layer.name, layer.source.origin()))?;
        Ok(entries)
    }

    fn classify(&mut self, layer: &Layer, path: &str) -> Result<Kind> {
        if let Some(id) = path
            .strip_prefix("audio/speech/")
            .and_then(|path| path.strip_suffix("/bindings.jsonc"))
            .filter(|id| !id.contains('/'))
        {
            self.register(id)?.audio = true;
        }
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
        let language = self.register(id)?;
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
    pub(super) fn select(&mut self, text: &str, audio: &str) -> Result<(String, String)> {
        let english = Language::English.name();
        let base = self.register(english)?;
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
        Ok((text.to_owned(), audio.to_owned()))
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
        let Some(logical) = physical
            .strip_prefix("localization/")
            .and_then(|path| path.strip_prefix(language))
            .and_then(|path| path.strip_prefix('/'))
        else {
            return Ok(());
        };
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

    pub(super) fn document(&self, path: &str) -> Option<&str> {
        self.files.get(path).map(String::as_str)
    }
}
