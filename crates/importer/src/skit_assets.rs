//! Skit resource keys and portrait bindings.
use anyhow::{Context, Result};
use resonance_content::{resources::NativeBindings, skit::document};
use std::collections::{BTreeMap, BTreeSet};
use symphonia_script::{NativeCall, scenario};

pub(crate) fn skit_name(id: u16) -> Option<&'static str> {
    symphonia_constants::SkitId::try_from(id)
        .ok()?
        .resource_name()
}

pub fn bindings(
    ids: impl IntoIterator<Item = u16>,
) -> Result<NativeBindings<document::Definition>> {
    let mut mappings = BTreeMap::new();
    for id in ids {
        let title = skit_name(id).with_context(|| format!("missing human title for skit {id}"))?;
        resonance_content::library::validate_path(title)?;
        mappings.insert(u32::from(id), document::Key::new(format!("skits/{title}"))?);
    }
    // Distinct native programs retain distinct owners when curated names repeat.
    let mut counts = BTreeMap::new();
    for key in mappings.values() {
        *counts.entry(key.clone()).or_insert(0) += 1;
    }
    for (&id, key) in &mut mappings {
        if counts[&*key] > 1 {
            *key = document::Key::new(format!("{key}-{id}"))?;
        }
    }
    NativeBindings::new(mappings)
}

#[derive(Default)]
pub struct PortraitRequests {
    pub timelines: BTreeSet<u16>,
    pub first_creation: Option<u16>,
}

pub fn collect_portrait_requests(
    requests: &mut BTreeMap<u32, PortraitRequests>,
    analysis: &scenario::Analysis,
    messages: &[symphonia_script::message::Message],
) -> Result<()> {
    let [creates, properties] = scenario::calls::skit_calls(
        analysis,
        messages,
        [NativeCall::CreatePortrait, NativeCall::SetActorProperty],
    )?;
    let unknown_actor = creates.values().any(|args| args[0].is_none());
    let mut actors = BTreeMap::<i32, BTreeSet<Option<u32>>>::new();
    for args in creates.values() {
        let resource = args[1].map(|v| v as u32).filter(|v| v >> 16 == 13);
        if let Some(actor) = args[0] {
            actors.entry(actor).or_default().insert(resource);
        }
        if let Some(resource) = resource
            && let Some(timeline) = args[12].map(|v| v as u32).filter(|v| v >> 16 == 13)
        {
            let request = requests.entry(resource).or_default();
            request.timelines.insert(timeline as u16);
            request.first_creation.get_or_insert(timeline as u16);
        }
    }
    for args in properties.values() {
        if unknown_actor || args[1] != Some(63) {
            continue;
        }
        if let (Some(owners), Some(timeline)) = (
            args[0].and_then(|id| actors.get(&id)),
            args[2].map(|v| v as u32).filter(|v| v >> 16 == 13),
        ) && owners.len() == 1
            && let Some(&Some(owner)) = owners.first()
        {
            requests
                .entry(owner)
                .or_default()
                .timelines
                .insert(timeline as u16);
        }
    }
    Ok(())
}
