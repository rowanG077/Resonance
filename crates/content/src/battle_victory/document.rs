//! Victory clips belong to a selected character/costume, independently of the
//! bytes of its model. Group selection keeps its original gameplay identities.
use super::*;

pub type NamedEvent = Event<crate::sound::Key, crate::sound::Key>;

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

#[symphonia_script::asset(strict)]
pub struct Selection {
    pub file: String,
    pub costume: String,
}

#[symphonia_script::asset(strict, Default)]
pub struct Definition<C = BTreeMap<String, Performance>, T = Timeline> {
    pub costumes: BTreeMap<String, C>,
    pub timelines: BTreeMap<String, T>,
}

#[symphonia_script::asset(strict, PartialEq)]
pub struct Performance {
    #[asset_schema(as = "crate::media::links::Motion")]
    pub motion: String,
    pub timeline: String,
}

#[symphonia_script::asset(omit_none, strict, Default, PartialEq)]
pub struct Timeline {
    pub events: Option<Vec<(u16, NamedEvent)>>,
    pub unsupported_reason: Option<String>,
}

impl Selection {
    // Only decode the selected costume. Even a malformed performance for
    // another outfit must leave these entries usable.
    fn read(
        &self,
        snapshot: &mut Snapshot,
    ) -> Result<(
        BTreeMap<u8, Performance>,
        BTreeMap<String, serde_json::Value>,
    )> {
        let path = &self.file;
        let mut definition = snapshot
            .json::<Definition<serde_json::Value, serde_json::Value>>(path, JSON_LIMIT)
            .with_context(|| format!("selected victory {path}"))?;
        let owner = || format!("{path} costume {}", self.costume);
        let value = definition
            .costumes
            .remove(&self.costume)
            .with_context(|| format!("missing victory costume {}", self.costume))
            .with_context(owner)?;
        let rows: BTreeMap<String, serde_json::Value> =
            serde_json::from_value(value).with_context(owner)?;
        let mut selected = BTreeMap::new();
        for (key, value) in rows {
            snapshot.check()?;
            let selector = SELECTORS
                .iter()
                .position(|&name| name == key)
                .with_context(|| format!("unknown victory selector {key} in {path}"))?
                as u8;
            let performance = serde_json::from_value(value)
                .with_context(|| format!("{} performance {key}", owner()))?;
            selected.insert(selector, performance);
        }
        Ok((selected, definition.timelines))
    }

    /// Speculation can decode the model's curves without choosing a wearer,
    /// importing a dialogue timeline or admitting a victory for play.
    pub fn motions(&self, snapshot: &mut Snapshot) -> Result<Vec<String>> {
        let (performances, _) = self.read(snapshot)?;
        performances
            .into_values()
            .map(|performance| {
                crate::animation::capture(snapshot, &performance.motion)?;
                Ok(performance.motion)
            })
            .collect()
    }
}

pub fn capture<'a>(
    snapshot: &mut Snapshot,
    selections: impl IntoIterator<Item = (crate::characters::Key, crate::costumes::Key, &'a Selection)>,
) -> Result<Performances> {
    let groups = snapshot.preload(GROUPS, |input| {
        input.json::<Vec<serde_json::Value>>(GROUPS, JSON_LIMIT)
    })?;
    let mut result: Performances = Performances::default();
    if let Some(groups) = groups {
        for (index, row) in groups.into_iter().enumerate() {
            snapshot.check()?;
            if let Some(group) = snapshot.diagnostics.attempt(
                &format!("{GROUPS} row {index}"),
                serde_json::from_value::<Group>(row)
                    .map_err(anyhow::Error::from)
                    .and_then(|group| {
                        group.validate()?;
                        Ok(group)
                    }),
            )? {
                result.groups.push(group);
            }
        }
    }
    let mut selected = std::collections::BTreeSet::new();
    for (character, costume, selection) in selections {
        let path = &selection.file;
        snapshot.check()?;
        selected
            .insert((character.clone(), costume.clone()))
            .require("invalid or duplicate victory owner")?;
        let owner = format!("{path} costume {}", selection.costume);
        let (performances, timelines) = selection.read(snapshot)?;
        for (selector, performance) in performances {
            snapshot.check()?;
            let key = selector_name(selector)?;
            let captured = (|| -> Result<Ordinary> {
                let timeline: Timeline = serde_json::from_value(
                    timelines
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
    snapshot.check()?;
    Ok(result)
}
