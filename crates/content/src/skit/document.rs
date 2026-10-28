//! Independently owned conversations and their selected, captured media.
use super::*;
use crate::{
    library::Snapshot,
    preparation::JSON_LIMIT,
    prepared::Files,
    resources::{Catalogue, NativeBindings, Resource},
};
use anyhow::Context;
use std::sync::Arc;

pub const BINDINGS: &str = "bindings/skits.jsonc";
pub type Key = crate::resources::Key<Definition>;
pub mod portraits;
#[cfg(test)]
mod tests;

#[derive(symphonia_script::AssetSchema, Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    pub script: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub messages: Option<String>,
    #[serde(default = "allow_skip", skip_serializing_if = "is_allowed")]
    pub allow_skip: bool,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub order: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replay_order: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notification: Option<Availability>,
    #[serde(default, skip_serializing_if = "Media::is_empty")]
    pub media: Media,
}

#[derive(symphonia_script::AssetSchema, Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Availability {
    pub trigger: SkitTrigger,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub story: Option<[i32; 2]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub party: Vec<crate::characters::Key>,
    #[serde(default, skip_serializing_if = "Location::is_anywhere")]
    pub location: Location,
    #[serde(default, skip_serializing_if = "Condition::is_unconditional")]
    pub condition: Condition,
}

#[derive(symphonia_script::AssetSchema, Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Location {
    #[default]
    Anywhere,
    #[serde(rename = "field")]
    Map(crate::field::document::Key),
    Fields(Vec<crate::field::document::Key>),
    #[serde(rename = "any_field")]
    Field,
    Overworld,
    Sylvarant,
    TetheAlla,
}
impl Location {
    fn is_anywhere(&self) -> bool {
        matches!(self, Self::Anywhere)
    }
}

#[derive(symphonia_script::AssetSchema, Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Condition {
    #[default]
    None,
    Never,
    Fields(Vec<crate::field::document::Key>),
    All(Vec<Self>),
    Any(Vec<Self>),
    Not(Box<Self>),
    Flag(u16),
    Viewed(Key),
    Member(crate::characters::Key),
    Item(crate::items::Key),
    Title {
        character: crate::characters::Key,
        title: crate::titles::Key,
    },
    Terrain(crate::overworld::Terrain),
    Range {
        value: Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<i64>,
    },
}

#[derive(symphonia_script::AssetSchema, Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Value {
    StoryProgress,
    WorldSide,
    #[serde(rename = "global_word")]
    Global(u8),
    Gald,
    AffinityRank {
        character: crate::characters::Key,
        among: Vec<crate::characters::Key>,
    },
    Level(crate::characters::Key),
    BattleParticipation(crate::characters::Key),
    Battles,
    HeadgearCategory(crate::characters::Key),
    RingMode,
    ExplorationSeconds,
    PlayedSeconds,
    WorldArea,
}

impl Condition {
    fn is_unconditional(&self) -> bool {
        matches!(self, Self::None)
    }
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::All(values) | Self::Any(values) => {
                ensure!(!values.is_empty(), "empty skit condition group");
                for value in values {
                    value.validate()?;
                }
            }
            Self::Not(value) => value.validate()?,
            Self::Fields(fields) => ensure!(
                !fields.is_empty() && fields.iter().collect::<BTreeSet<_>>().len() == fields.len(),
                "invalid skit field set"
            ),
            Self::Range { value, min, max } => {
                ensure!(min.is_some() || max.is_some(), "unbounded skit condition");
                ensure!(
                    min.zip(*max).is_none_or(|(a, b)| a <= b),
                    "inverted skit range"
                );
                if let Value::AffinityRank { character, among } = value {
                    ensure!(
                        !among.is_empty()
                            && among.contains(character)
                            && among.iter().collect::<BTreeSet<_>>().len() == among.len(),
                        "invalid affinity rank cohort"
                    );
                }
            }
            _ => {}
        }
        Ok(())
    }
}

impl Resource for Definition {
    const FAMILY: &'static str = "skit";
    const ROOT: &'static str = "skits";
    const ENTRY: &'static str = "skit.jsonc";
    fn validate(&self) -> Result<()> {
        crate::validate_asset_path(&self.script)?;
        ensure!(
            self.script.ends_with(".sym"),
            "skit script must be readable SymphoniaScript"
        );
        if let Some(path) = &self.messages {
            crate::validate_asset_path(path)?;
        }
        ensure!(
            self.title.chars().count() <= 80 && !self.title.chars().any(char::is_control),
            "invalid skit title"
        );
        if let Some(availability) = &self.notification {
            ensure!(!self.title.is_empty(), "skit notification needs a title");
            ensure!(
                availability.story.is_none_or(|[a, b]| a <= b),
                "inverted skit story range"
            );
            ensure!(
                availability.party.iter().collect::<BTreeSet<_>>().len()
                    == availability.party.len(),
                "duplicate skit party member"
            );
            if let Location::Fields(fields) = &availability.location {
                ensure!(
                    !fields.is_empty()
                        && fields.iter().collect::<BTreeSet<_>>().len() == fields.len(),
                    "invalid skit location fields"
                );
            }
            availability.condition.validate()?;
        }
        ensure!(
            self.media.speed.is_finite() && self.media.speed > 0.0,
            "invalid skit media speed"
        );
        Ok(())
    }
}

#[derive(symphonia_script::AssetSchema, Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Media {
    #[serde(default = "normal_speed", skip_serializing_if = "is_normal_speed")]
    pub speed: f64,
}

fn normal_speed() -> f64 {
    1.0
}

fn is_normal_speed(speed: &f64) -> bool {
    *speed == 1.0
}

impl Default for Media {
    fn default() -> Self {
        Self {
            speed: normal_speed(),
        }
    }
}

impl Media {
    fn is_empty(&self) -> bool {
        is_normal_speed(&self.speed)
    }

    pub fn playback_rate(&self, source_rate: u32) -> Result<u32> {
        let rate = (f64::from(source_rate) * self.speed).floor();
        ensure!(
            rate.is_finite() && (8000.0..=96000.0).contains(&rate),
            "skit media speed produces an invalid playback rate"
        );
        Ok(rate as u32)
    }
}

fn resolve_voices(
    voices: &BTreeSet<crate::sound::Key>,
    sounds: &Catalogue<crate::sound::Definition>,
    read: &mut impl FnMut(&str, usize) -> Result<Option<Arc<[u8]>>>,
) -> Result<BTreeMap<crate::sound::Key, SkitMedia>> {
    voices
        .iter()
        .map(|key| {
            let definition = sounds.get(key)?;
            definition
                .require(crate::sound::Role::RecordedVoice)
                .with_context(|| format!("skit voice {key}"))?;
            let crate::sound::Definition::Voice {
                source,
                sample_rate,
            } = definition
            else {
                unreachable!()
            };
            source.validate()?;
            let media = match source.clone() {
                crate::field_audio::speech::Source::Silence { silence } => SkitMedia {
                    voice: None,
                    frames: silence.frames,
                    sample_rate: Media::default()
                        .playback_rate(sample_rate.unwrap_or(silence.sample_rate))?,
                },
                crate::field_audio::speech::Source::Wave(path) => {
                    let mut voice = crate::field_audio::Voice::from_wave(
                        &path,
                        None,
                        &required(read, &path, 129 << 20)?,
                    )
                    .with_context(|| format!("skit voice {key}: {path}"))?;
                    voice.sample_rate = Media::default()
                        .playback_rate(sample_rate.unwrap_or(voice.source_sample_rate))?;
                    SkitMedia {
                        frames: voice.frames,
                        sample_rate: voice.sample_rate,
                        voice: Some(voice),
                    }
                }
            };
            Ok((key.clone(), media))
        })
        .collect()
}

fn required(
    read: &mut impl FnMut(&str, usize) -> Result<Option<Arc<[u8]>>>,
    path: &str,
    limit: usize,
) -> Result<Arc<[u8]>> {
    read(path, limit)?.with_context(|| format!("missing selected skit resource {path}"))
}

fn metadata(
    definitions: Catalogue<Definition>,
    bindings: Arc<NativeBindings<Definition>>,
    voices: Arc<NativeBindings<crate::sound::Definition>>,
    portrait_catalogue: Catalogue<portraits::Document>,
    portrait_bindings: portraits::Bindings,
) -> Result<SkitCatalog> {
    let mut preview = Vec::new();
    for (key, definition) in definitions.iter() {
        if let Some(order) = definition.replay_order {
            preview.push((order, key.clone()));
        }
    }
    preview.sort();
    for (_, key) in bindings.iter() {
        definitions.get(key)?;
    }
    // The library has admitted each definition. Preview entries come from those same keys.
    Ok(SkitCatalog {
        definitions,
        bindings: (*bindings).clone(),
        portrait_catalogue,
        native_portraits: portrait_bindings,
        preview_order: preview.into_iter().map(|(_, key)| key).collect(),
        voice_bindings: (*voices).clone(),
        ..Default::default()
    })
}

fn captured_document<T: Default + Send + Sync + 'static>(
    snapshot: &mut Snapshot,
    path: &str,
) -> Result<Arc<T>> {
    if snapshot.read_optional(path, JSON_LIMIT)?.is_some() {
        snapshot.library().document_arc(path)
    } else {
        Ok(Arc::default())
    }
}
fn resident_document<T: Default + Send + Sync + 'static>(
    files: &Files,
    path: &str,
) -> Result<Arc<T>> {
    if files.contains_key(path) {
        files.document_arc(path)
    } else {
        Ok(Arc::default())
    }
}

/// Cheap admitted metadata; no conversation program, waveform or image is read.
pub fn read(files: &Files) -> Result<SkitCatalog> {
    metadata(
        files.catalogue::<Definition>()?.clone(),
        resident_document(files, BINDINGS)?,
        resident_document(files, "bindings/voices.jsonc")?,
        files.catalogue::<portraits::Document>()?.clone(),
        portraits::Bindings::read(files)?,
    )
}
pub fn capture(snapshot: &mut Snapshot, cancelled: &impl Fn() -> bool) -> Result<SkitCatalog> {
    capture_metadata(snapshot, cancelled)
}
pub fn capture_metadata(
    snapshot: &mut Snapshot,
    cancelled: &impl Fn() -> bool,
) -> Result<SkitCatalog> {
    let definitions = snapshot.capture_catalogue::<Definition>(cancelled)?;
    let portraits = snapshot.capture_catalogue::<portraits::Document>(cancelled)?;
    metadata(
        definitions,
        captured_document(snapshot, BINDINGS)?,
        captured_document(snapshot, "bindings/voices.jsonc")?,
        portraits,
        portraits::Bindings::capture(snapshot)?,
    )
}

/// Discover dependencies from the one program compiled by the scene worker.
pub fn capture_selected(
    snapshot: &mut Snapshot,
    key: &Key,
    program: &symphonia_script::Program,
    cancelled: &impl Fn() -> bool,
) -> Result<SkitCatalog> {
    use symphonia_script::{NativeCall, scenario::calls};
    let mut catalog = capture_metadata(snapshot, cancelled)?;
    let definition = snapshot.capture_resource(key)?;
    snapshot.read(&definition.script, 64 << 20)?;
    if let Some(path) = &definition.messages {
        snapshot.read(path, 64 << 20)?;
    }
    let mut resources = Vec::new();
    if let Some(module) = program.authored() {
        for asset in &module.assets {
            resources.push(
                snapshot
                    .library()
                    .asset_reference(&asset.kind, &asset.path)?,
            );
        }
    } else {
        let scenario = crate::scenario::capture_prepared(snapshot, &definition.script, cancelled)?;
        let analysis = &scenario.analysis;
        let voices = calls::analyzed_arguments(program, analysis, NativeCall::PlayVoice)?;
        let [loads, creates] = calls::skit_calls(
            analysis,
            &analysis.messages()?,
            [NativeCall::LoadPortrait, NativeCall::CreatePortrait],
        )?;
        for (call, observed, argument) in [
            (NativeCall::PlayVoice, voices, 0),
            (NativeCall::LoadPortrait, loads, 0),
            (NativeCall::CreatePortrait, creates, 1),
        ] {
            let finite = if call != NativeCall::CreatePortrait
                && observed.values().any(|args| args[argument].is_none())
            {
                calls::finite_arguments(program, analysis, call)
            } else {
                BTreeMap::new()
            };
            for (pc, args) in observed {
                if call == NativeCall::PlayVoice {
                    add_native_media(
                        &catalog.voice_bindings,
                        args[argument],
                        finite.get(&pc),
                        Some(-1),
                        &mut resources,
                    )?;
                } else {
                    add_native_media(
                        &catalog.native_portraits.portraits,
                        args[argument],
                        finite.get(&pc),
                        None,
                        &mut resources,
                    )?;
                }
            }
        }
    }
    catalog.selected = Some(key.clone());
    capture_assets(snapshot, &mut catalog, &resources, cancelled)?;
    Ok(catalog)
}

fn add_native_media<T: Resource>(
    bindings: &NativeBindings<T>,
    constant: Option<i32>,
    finite: Option<&BTreeSet<i32>>,
    skipped: Option<i32>,
    resources: &mut Vec<symphonia_script::authored::AssetReference>,
) -> Result<()> {
    let mut add = |key: &crate::resources::Key<T>| {
        resources.push(symphonia_script::authored::AssetReference {
            family: T::FAMILY.into(),
            key: key.as_str().into(),
        })
    };
    let mut select = |id: i32| -> Result<()> {
        if skipped != Some(id) {
            add(bindings.target(id as u32)?);
        }
        Ok(())
    };
    match (constant, finite) {
        (Some(id), _) => select(id)?,
        (None, Some(ids)) => {
            for &id in ids {
                select(id)?;
            }
        }
        (None, None) => {
            // An unknown selector can reach every resource in its declared bank.
            for (_, key) in bindings.iter() {
                add(key);
            }
        }
    }
    Ok(())
}

/// Include actual declared or retained runtime values before freezing the scope.
/// This also preserves installed resources retained in state after a declaration
/// was removed; keys are not replaced with catalogue indices.
pub fn capture_assets<'a>(
    snapshot: &mut Snapshot,
    catalog: &mut SkitCatalog,
    resources: impl IntoIterator<Item = &'a symphonia_script::authored::AssetReference>,
    cancelled: &impl Fn() -> bool,
) -> Result<()> {
    let mut voices = BTreeSet::new();
    let mut portraits = BTreeSet::new();
    for reference in resources {
        ensure!(!cancelled(), "skit preparation cancelled");
        snapshot.library().validate_asset(reference)?;
        if reference.family == crate::sound::Definition::FAMILY {
            let key = crate::sound::Key::new(reference.key.clone())?;
            if matches!(
                snapshot.capture_resource(&key)?,
                crate::sound::Definition::Voice { .. }
            ) && !catalog.voices.contains_key(&key)
            {
                voices.insert(key);
            }
        } else if reference.family == portraits::Document::FAMILY {
            let key = portraits::Key::new(reference.key.clone())?;
            let handle = catalog.portrait_handle(&key)?;
            if !catalog.portraits.contains_key(&handle) {
                snapshot.capture_resource(&key)?;
                portraits.insert(key);
            }
        }
    }
    let sounds = snapshot.catalogue::<crate::sound::Definition>()?.clone();
    catalog
        .voices
        .extend(resolve_voices(&voices, &sounds, &mut |path, limit| {
            ensure!(!cancelled(), "skit preparation cancelled");
            snapshot.read_optional(path, limit)
        })?);
    let selected = catalog
        .selected
        .as_ref()
        .context("skit scope has no owner")?;
    let timing = &catalog.definitions.get(selected)?.media;
    for voice in catalog.voices.values() {
        timing.playback_rate(voice.sample_rate)?;
    }
    catalog
        .portraits
        .extend(catalog.native_portraits.prepare_selected(
            &catalog.portrait_catalogue,
            &portraits,
            &mut |path, limit| {
                ensure!(!cancelled(), "skit preparation cancelled");
                snapshot.read_optional(path, limit)
            },
        )?);
    catalog.validate()
}
