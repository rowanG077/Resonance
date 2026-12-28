//! Victory clips belong to a selected character/costume, independently of the
//! bytes of its model. Group selection keeps its original gameplay identities.
use super::*;
use crate::{diagnostics::Diagnostics, library::Snapshot, preparation::JSON_LIMIT};
use anyhow::Context;
use std::collections::BTreeMap;

pub type NamedEvent = Event<crate::sound::Key, crate::sound::Key>;

mod groups;
pub use groups::{NamedGroup, NamedSelection, RandomBits};
pub const SELECTORS: [&str; 5] = [
    "healthy-party",
    "injured-leader",
    "ordinary",
    "rare",
    "flawless",
];
pub fn selector_name(id: u8) -> Result<&'static str> {
    SELECTORS
        .get(usize::from(id))
        .copied()
        .context("unknown victory selector")
}
pub const GROUPS: &str = "battle/victory/groups.jsonc";

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub file: String,
    pub costume: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Definition<C = BTreeMap<String, Performance>, T = Timeline> {
    pub costumes: BTreeMap<String, C>,
    pub timelines: BTreeMap<String, T>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Performance {
    #[asset_schema(as = "crate::media::links::Motion")]
    pub motion: String,
    pub timeline: String,
}

#[derive(
    Debug, Clone, Default, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Timeline {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub events: Option<Vec<(u16, NamedEvent)>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsupported_reason: Option<String>,
}

pub fn capture<'a>(
    snapshot: &mut Snapshot,
    selections: impl IntoIterator<Item = (crate::characters::Key, crate::costumes::Key, &'a Selection)>,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<Performances> {
    ensure!(!cancelled(), "victory preparation cancelled");
    let groups = snapshot.json::<Vec<serde_json::Value>>(GROUPS, JSON_LIMIT);
    let mut result: Performances = Performances::default();
    if let Some(groups) = diagnostics.attempt(GROUPS, groups)? {
        for (index, row) in groups.into_iter().enumerate() {
            ensure!(!cancelled(), "victory preparation cancelled");
            if let Some(group) = diagnostics.attempt(
                &format!("{GROUPS} row {index}"),
                serde_json::from_value::<NamedGroup>(row)
                    .map_err(anyhow::Error::from)
                    .and_then(NamedGroup::prepare),
            )? {
                result.groups.push(group);
            }
        }
    }
    let mut selected = std::collections::BTreeSet::new();
    for (character, costume, selection) in selections {
        let path = &selection.file;
        ensure!(!cancelled(), "victory preparation cancelled");
        ensure!(
            selected.insert((character.clone(), costume.clone())),
            "invalid or duplicate victory owner"
        );
        // Decode only the selected costume and each selected timeline. A broken
        // unused costume must not suppress another costume's celebrations.
        let mut definition = snapshot
            .json::<Definition<serde_json::Value, serde_json::Value>>(path, JSON_LIMIT)
            .with_context(|| format!("selected victory {path}"))?;
        let performances = (|| -> Result<BTreeMap<String, serde_json::Value>> {
            let value = definition
                .costumes
                .remove(&selection.costume)
                .with_context(|| format!("missing victory costume {}", selection.costume))?;
            Ok(serde_json::from_value(value)?)
        })();
        let owner = format!("{path} costume {}", selection.costume);
        let performances = performances.with_context(|| owner.clone())?;
        let mut performances: Vec<_> = performances.into_iter().collect();
        performances.sort_by_key(|(key, _)| {
            SELECTORS
                .iter()
                .position(|name| name == key)
                .unwrap_or(usize::MAX)
        });
        for (key, value) in performances {
            ensure!(!cancelled(), "victory preparation cancelled");
            let captured = (|| -> Result<Ordinary> {
                let selector = SELECTORS
                    .iter()
                    .position(|&name| name == key)
                    .with_context(|| format!("unknown victory selector {key} in {path}"))?
                    as u8;
                let performance: Performance = serde_json::from_value(value)?;
                let timeline: Timeline = serde_json::from_value(
                    definition
                        .timelines
                        .get(&performance.timeline)
                        .with_context(|| {
                            format!("missing victory timeline {}", performance.timeline)
                        })?
                        .clone(),
                )?;
                crate::animation::validate_reference(&performance.motion)?;
                crate::animation::capture(snapshot, &performance.motion)?;
                Ok(Ordinary {
                    character: character.clone(),
                    costume: Some(costume.clone()),
                    selector,
                    motion: performance.motion,
                    timeline: timeline
                        .events
                        .map(|events| {
                            let sounds =
                                snapshot.library().catalogue::<crate::sound::Definition>()?;
                            events
                                .into_iter()
                                .map(|(tick, event)| {
                                    let bound = event.try_map(
                                        |key| {
                                            sounds.bind_sound(&key, crate::sound::Role::ActionVoice)
                                        },
                                        |key| sounds.bind_sound(&key, crate::sound::Role::Effect),
                                    )?;
                                    Ok((tick, bound))
                                })
                                .collect::<Result<Vec<_>>>()
                        })
                        .transpose()?,
                    unsupported_reason: timeline.unsupported_reason,
                })
            })();
            result
                .ordinary
                .push(captured.with_context(|| format!("{owner} performance {key}"))?);
        }
    }
    ensure!(!cancelled(), "victory preparation cancelled");
    Ok(result)
}
