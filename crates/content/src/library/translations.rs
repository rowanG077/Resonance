//! A localization diff edits the current file for one resource and language.
use super::*;
use crate::preparation::JSON_LIMIT;
use serde_json::Value;
use symphonia_script::value::Value as Managed;

/// A full file stands on its own. A sparse translation is applied to the
/// value it was written over, so deleting a pointer exposes that value.
struct File {
    bytes: Arc<[u8]>,
    base: Option<Base>,
}

struct Base {
    value: Managed,
    original: Option<Managed>,
}

/// Other selectors can still use the original recording of a dubbed sound.
pub(super) struct Recording {
    pub owner: Managed,
    pub edit: Option<Arc<Contribution>>,
}

impl Recording {
    fn update(&mut self, value: Managed, source: impl FnOnce() -> Arc<Contribution>) {
        if self.owner != value {
            self.owner = value;
            self.edit = Some(source());
        }
    }
}

/// Apply a typed voice edit to the underlying recording. A change within
/// a clock has no effect on a wave, but switching source types replaces it.
fn edit_original(before: &Managed, after: &Managed, original: &Managed) -> Managed {
    if before == after {
        return original.clone();
    }
    let (Managed::Map(before), Managed::Map(after)) = (before, after) else {
        return after.clone();
    };
    let Managed::Map(fields) = original else {
        return original.clone();
    };
    let mut result = (**fields).clone();
    for (key, old, new) in metadata::edited_members(before, after) {
        match (old, new, fields.get(key)) {
            (Some(old), Some(new), Some(value)) => {
                result.insert(key.clone(), edit_original(old, new, value));
            }
            (_, Some(new), _) => {
                result.insert(key.clone(), new.clone());
            }
            (_, None, _) => {
                result.remove(key);
            }
        }
    }
    Managed::Map(Arc::new(result))
}

pub(super) struct Documents {
    // Retain source text only for files targeted by a diff. A computed
    // value (from a script or a voice binding) has no physical source file.
    files: BTreeMap<String, Option<File>>,
    recordings: BTreeMap<String, Recording>,
    // A mod changing an unrelated sound effect need not remap every voice.
    pub(super) speech_paths: HashSet<String>,
    pub(super) speech_changed: bool,
}

impl Documents {
    pub(super) fn new(layers: &[Layer]) -> Self {
        Self {
            files: layers
                .iter()
                .flat_map(|layer| layer.translations.documents())
                .filter(|(_, file)| file.ends_with(".patch"))
                .map(|(path, _)| (path.clone(), None))
                .collect(),
            recordings: BTreeMap::new(),
            speech_paths: HashSet::new(),
            speech_changed: false,
        }
    }

    pub(super) fn is_diff_target(&self, path: &str) -> bool {
        self.files.contains_key(path)
    }

    pub(super) fn replace(&mut self, path: &str, bytes: Option<Arc<[u8]>>) {
        self.speech_changed |= self.speech_paths.contains(path);
        self.recordings.remove(path);
        if let Some(file) = self.files.get_mut(path) {
            *file = bytes.map(|bytes| File { bytes, base: None });
        }
    }

    pub(super) fn recording(&self, path: &str) -> Option<&Recording> {
        self.recordings.get(path)
    }

    pub(super) fn dub(
        &mut self,
        path: String,
        current: &Managed,
        edit: impl FnOnce() -> Option<Arc<Contribution>>,
    ) {
        self.computed(&path);
        self.recordings.entry(path).or_insert_with(|| Recording {
            owner: current.clone(),
            edit: edit(),
        });
    }

    pub(super) fn undub(&mut self, path: &str) -> Option<Managed> {
        let recording = self.recordings.remove(path)?;
        self.computed(path);
        Some(recording.owner)
    }

    fn computed(&mut self, path: &str) {
        if let Some(file) = self.files.get_mut(path) {
            *file = None;
        }
    }

    pub(super) fn edit(
        &mut self,
        path: &str,
        before: &Managed,
        after: &Managed,
        source: &Arc<Contribution>,
    ) {
        if before == after {
            return;
        }
        self.speech_changed |= self.speech_paths.contains(path);
        self.computed(path);
        if let Some(recording) = self.recordings.get_mut(path) {
            let value = edit_original(before, after, &recording.owner);
            recording.update(value, || source.clone());
        }
    }

    pub(super) fn apply(
        &mut self,
        layer: &Layer,
        path: &str,
        physical: &str,
        live: &Managed,
        admit: impl FnOnce(Value) -> Result<Managed>,
    ) -> Result<Managed> {
        self.speech_changed |= self.speech_paths.contains(path);
        let mut current = self.files.get_mut(path);
        let recording = self.recordings.get_mut(path);
        let file = if let Some(target) = physical.strip_suffix(".patch") {
            let mut file = match current.as_deref_mut().and_then(Option::take) {
                Some(file) => file,
                None => {
                    // Match the exact representation printed by --check-mods.
                    let mut bytes = serde_json::to_vec(live)?;
                    bytes.push(b'\n');
                    File {
                        bytes: bytes.into(),
                        base: None,
                    }
                }
            };
            file.bytes = apply_text_patch(layer, target, &file.bytes, JSON_LIMIT)?;
            file
        } else {
            let bytes = layer
                .source
                .open(physical)?
                .context("missing translation")?
                .read(JSON_LIMIT)?;
            File {
                bytes,
                base: Some(Base {
                    value: live.clone(),
                    original: recording.as_ref().map(|r| r.owner.clone()),
                }),
            }
        };

        let source = || Arc::new(layer.contribution(physical));
        let admitted = if let Some(base) = &file.base {
            let changes: BTreeMap<String, Value> =
                decode(&file.bytes).with_context(|| format!("decode {physical}"))?;
            let mut value = Value::from(base.value.clone());
            let mut original = base.original.clone().map(Value::from);
            // JSON Pointer order applies a parent before its nested overrides.
            for (pointer, replacement) in changes {
                let slot = value
                    .pointer_mut(&pointer)
                    .with_context(|| format!("unknown property {pointer:?} in {physical}"))?;
                // For example, a silence clock has no counterpart in a wave.
                if let Some(other) = original.as_mut().and_then(|v| v.pointer_mut(&pointer)) {
                    other.clone_from(&replacement);
                }
                *slot = replacement;
            }
            let admitted = admit(value)?;
            if let (Some(recording), Some(original)) = (recording, original) {
                recording.update(original.into(), source);
            }
            admitted
        } else {
            let value = decode_value(&file.bytes).with_context(|| format!("decode {physical}"))?;
            let admitted = admit(value)?;
            if let Some(recording) = recording {
                recording.update(edit_original(live, &admitted, &recording.owner), source);
            }
            admitted
        };
        if let Some(current) = current {
            *current = Some(file);
        }
        Ok(admitted)
    }
}
