//! Independently owned conversations and their selected, captured media.
use super::*;
use crate::{prepared::Files, resources::NativeBindings};

pub const BINDINGS: &str = "bindings/skits.jsonc";
pub type Key = crate::resources::Key<Definition>;
pub mod portraits;
#[cfg(test)]
mod tests;

#[symphonia_script::asset(sparse(title, order), omit_none, strict)]
pub struct Definition {
    pub title: String,
    #[asset_schema(as = "crate::media::links::ScriptFile")]
    pub script: String,
    #[initial(true)]
    pub allow_skip: bool,
    pub order: i32,
    pub replay_order: Option<i32>,
    pub notification: Option<Availability>,
    #[initial(1.0)]
    pub speed: f64,
}

#[symphonia_script::asset(strict)]
pub struct Availability {
    pub trigger: SkitTrigger,
    #[serde(default, skip_serializing_if = "Condition::is_unconditional")]
    pub condition: Condition,
}

#[symphonia_script::asset(snake_case, strict, omit_none, Default)]
pub enum Condition {
    #[default]
    None,
    Never,
    Overworld,
    Sylvarant,
    TetheAlla,
    AnyField,
    Party(Vec<crate::characters::Key>),
    Fields(Vec<crate::field::document::Key>),
    All(Vec<Self>),
    Any(Vec<Self>),
    Not(Box<Self>),
    Flag(u16),
    Viewed(Key),
    Member(crate::characters::Key),
    MildPoison(crate::characters::Key),
    CookingFull,
    CookingSuccess,
    Chef(crate::characters::Key),
    Item(crate::items::Key),
    Title {
        character: crate::characters::Key,
        title: crate::titles::Key,
    },
    Terrain(crate::overworld::Terrain),
    Range {
        value: Value,
        min: Option<i64>,
        max: Option<i64>,
    },
}

#[symphonia_script::asset(snake_case, strict)]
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
                (!values.is_empty()).require("empty skit condition group")?;
                for value in values {
                    value.validate()?;
                }
            }
            Self::Not(value) => value.validate()?,
            Self::Party(party) => (party.iter().collect::<BTreeSet<_>>().len() == party.len())
                .require("duplicate skit party member")?,
            Self::Fields(fields) => (!fields.is_empty()
                && fields.iter().collect::<BTreeSet<_>>().len() == fields.len())
            .require("invalid skit field set")?,
            Self::Range { value, min, max } => {
                (min.is_some() || max.is_some()).require("unbounded skit condition")?;
                min.zip(*max)
                    .is_none_or(|(a, b)| a <= b)
                    .require("inverted skit range")?;
                if let Value::AffinityRank { character, among } = value {
                    (!among.is_empty()
                        && among.contains(character)
                        && among.iter().collect::<BTreeSet<_>>().len() == among.len())
                    .require("invalid affinity rank cohort")?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

impl Resource for Definition {
    resource_paths!("skit", "skits");
    fn validate(&self) -> Result<()> {
        crate::validate_asset_path(&self.script)?;
        self.script
            .ends_with(".sym")
            .require("skit script must be readable SymphoniaScript")?;
        (self.title.chars().count() <= 80 && !self.title.chars().any(char::is_control))
            .require("invalid skit title")?;
        if let Some(availability) = &self.notification {
            (!self.title.is_empty()).require("skit notification needs a title")?;
            availability.condition.validate()?;
        }
        (self.speed.is_finite() && self.speed > 0.0).require("invalid skit media speed")
    }
}

impl Definition {
    pub fn playback_rate(&self, source_rate: u32) -> Result<u32> {
        playback_rate(source_rate, self.speed)
    }
}

fn playback_rate(source_rate: u32, speed: f64) -> Result<u32> {
    let rate = (f64::from(source_rate) * speed).floor() as u32;
    crate::field_audio::VOICE_RATES
        .contains(&rate)
        .require_with(|| {
            format!(
                "skit media speed produces a playback rate of {rate} Hz, expected 8000–96000 Hz"
            )
        })?;
    Ok(rate)
}

fn resolve_voices(
    voices: &BTreeSet<crate::sound::Key>,
    sounds: &Catalogue<crate::sound::Definition>,
    speed: f64,
    mut reader: impl crate::media::Reader,
) -> Result<BTreeMap<crate::sound::Key, SkitMedia>> {
    voices
        .iter()
        .map(|key| {
            let definition = sounds.get(key)?;
            crate::sound::Role::RecordedVoice
                .require(definition)
                .with_context(|| format!("skit voice {key}"))?;
            let (source, sample_rate) = definition.voice().unwrap();
            source.validate()?;
            use crate::field_audio::speech::Source;
            let (source, recording) = match source.resolve(&mut reader)? {
                Source::Silence { silence } => (silence, None),
                Source::Wave(path) => {
                    let bytes = reader.read(&path)?;
                    let clock = crate::flac::Reader::from_bytes(&bytes)
                        .and_then(|input| {
                            let format = input.format();
                            crate::field_audio::Voice::from_format(&path, None, format)?;
                            Ok(format)
                        })
                        .with_context(|| format!("skit voice {key}: {path}"))?;
                    (clock, Some(path))
                }
            };
            let rate = playback_rate(sample_rate.unwrap_or(source.sample_rate), 1.)?;
            let media = SkitMedia {
                source,
                recording,
                playback_rate: playback_rate(rate, speed)?,
            };
            Ok((key.clone(), media))
        })
        .collect()
}

/// Bind exactly the admitted metadata in a scene, without fetching a
/// conversation, voice or image. Only the capture path reads new files.
enum Metadata<'a, 'job> {
    Resident(&'a Files),
    Capture(&'a mut Snapshot<'job>),
}
impl Metadata<'_, '_> {
    fn optional<T: Default + Send + Sync + 'static>(&mut self, path: &str) -> Result<Arc<T>> {
        match self {
            Self::Resident(files) if files.contains_key(path) => files.document_arc(path),
            Self::Capture(snapshot) => {
                if snapshot.read_optional(path, JSON_LIMIT)?.is_some() {
                    return snapshot.library().document_arc(path);
                }
                Ok(Arc::default())
            }
            _ => Ok(Arc::default()),
        }
    }

    fn load(mut self) -> Result<SkitCatalog> {
        let (definitions, portrait_catalogue) = match &mut self {
            Self::Capture(snapshot) => (
                snapshot.capture_catalogue::<Definition>()?,
                snapshot.capture_catalogue::<portraits::Document>()?,
            ),
            Self::Resident(files) => (files.catalogue()?.clone(), files.catalogue()?.clone()),
        };
        let bindings = self.optional::<NativeBindings<Definition>>(BINDINGS)?;
        let voices = self.optional::<NativeBindings<crate::sound::Definition>>(
            crate::field_audio::document::SPEECH,
        )?;
        let native_portraits = portraits::Bindings::load(&mut self)?;
        for (_, key) in bindings.iter() {
            definitions.get(key)?;
        }
        for (_, key) in native_portraits.portraits.iter() {
            portrait_catalogue.get(key)?;
        }
        let mut preview = definitions
            .iter()
            .filter_map(|(key, def)| Some((def.replay_order?, key.clone())))
            .collect::<Vec<_>>();
        preview.sort();
        Ok(SkitCatalog {
            definitions,
            bindings: (*bindings).clone(),
            portrait_catalogue,
            native_portraits,
            preview_order: preview.into_iter().map(|(_, key)| key).collect(),
            voice_bindings: (*voices).clone(),
            ..Default::default()
        })
    }
}

pub fn read(files: &Files) -> Result<SkitCatalog> {
    Metadata::Resident(files).load()
}

pub fn capture(snapshot: &mut Snapshot) -> Result<SkitCatalog> {
    Metadata::Capture(snapshot).load()
}

pub fn capture_selected(snapshot: &mut Snapshot, key: &Key) -> Result<SkitCatalog> {
    let mut catalog = capture(snapshot)?;
    catalog.definitions.get(key)?;
    catalog.selected = Some(key.clone());
    Ok(catalog)
}

/// Use the same native instructions for dependency discovery and playback.
pub fn capture_scenario(
    snapshot: &mut Snapshot,
    key: &Key,
) -> Result<(SkitCatalog, Arc<symphonia_script::Program>)> {
    let mut catalog = capture_selected(snapshot, key)?;
    let definition = catalog.definitions.get(key)?;
    let scenario = crate::scenario::capture_prepared(snapshot, &definition.script)?;
    let resources = scenario_media(snapshot.library(), &catalog, &scenario)?;
    capture_assets(snapshot, &mut catalog, &resources)?;
    Ok((catalog, Arc::new(scenario.program)))
}

/// Resolve both named resources and the numeric selectors used by native skits.
/// This is also the install-time contract. Only playback needs media bytes.
pub fn scenario_media(
    library: &crate::library::Library,
    catalog: &SkitCatalog,
    scenario: &crate::scenario::Prepared,
) -> Result<Vec<symphonia_script::authored::AssetReference>> {
    use symphonia_script::{NativeCall, scenario::calls};
    let program = &scenario.program;
    let analysis = &scenario.analysis;
    let mut resources = program
        .assets()
        .iter()
        .filter(|asset| matches!(asset.kind.as_str(), "sound" | "portrait"))
        .map(|asset| library.asset_reference(&asset.kind, &asset.path))
        .collect::<Result<Vec<_>>>()?;
    let [voices, loads, creates] = calls::skit_selectors(
        analysis,
        program.messages(),
        [
            (NativeCall::PlayVoice, Some(0)),
            (NativeCall::LoadPortrait, Some(0)),
            (NativeCall::CreatePortrait, Some(1)),
        ],
    )?;
    add_native_media(
        &catalog.voice_bindings,
        voices
            .values()
            .map(|args| args[0])
            .filter(|id| *id != Some(-1)),
        &mut resources,
    )?;
    add_native_media(
        &catalog.native_portraits.portraits,
        loads
            .values()
            .map(|args| args[0])
            .chain(creates.values().map(|args| args[1])),
        &mut resources,
    )?;
    Ok(resources)
}

fn add_native_media<T: Resource>(
    bindings: &NativeBindings<T>,
    selectors: impl Iterator<Item = Option<i32>>,
    resources: &mut Vec<symphonia_script::authored::AssetReference>,
) -> Result<()> {
    let mut add = |key: &crate::resources::Key<T>| resources.push(key.reference());
    let mut whole_bank = false;
    for selector in selectors {
        if let Some(id) = selector {
            let key = bindings.target(id as u32)?;
            if !whole_bank {
                add(key);
            }
        } else if !whole_bank {
            // Skits have no controlled field actor. An unknown selector can
            // reach any resource in its bank, even after a party query.
            for (_, key) in bindings.iter() {
                add(key);
            }
            whole_bank = true;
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
) -> Result<()> {
    let library = snapshot.library().clone();
    let mut voices = BTreeSet::new();
    for reference in resources {
        snapshot.check()?;
        if reference.family == crate::sound::Definition::FAMILY {
            let key = library.resource_key::<crate::sound::Definition>(reference)?;
            if matches!(
                snapshot.resource(key)?,
                crate::sound::Definition::Voice { .. }
            ) && !catalog.voices.contains_key(key)
            {
                voices.insert(key.clone());
            }
        } else if reference.family == portraits::Document::FAMILY {
            let key = library.resource_key(reference)?;
            let handle = catalog.portrait_handle(key)?;
            if let std::collections::btree_map::Entry::Vacant(slot) =
                catalog.portrait_scales.entry(handle)
            {
                // The shared metadata already includes this document.
                let pose = catalog.portrait_catalogue.get(key)?;
                slot.insert(pose.prepare(snapshot)?);
            }
        } else {
            library.validate_asset(reference)?;
        }
    }
    let selected = catalog
        .selected
        .as_ref()
        .context("skit scope has no owner")?;
    let speed = catalog.definitions.get(selected)?.speed;
    let sounds = snapshot.catalogue::<crate::sound::Definition>()?.clone();
    catalog
        .voices
        .extend(resolve_voices(&voices, &sounds, speed, snapshot)?);
    catalog.validate()
}
