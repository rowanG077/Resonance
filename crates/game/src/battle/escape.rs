//! Ordinary Escape operands, resolved against the same roster before activation.
use super::{model::ModelSource, voice};
use anyhow::{Context, Result, ensure};
use resonance_battle::{ActorId, EscapeActorDefinition, EscapeDefinition, Sound};
use resonance_content::menu_data::MenuData;
use resonance_events::party::Party;

/// Admitted equipment grants the escape bonus regardless of owner availability.
pub(super) fn magic_mist<'a>(
    party: &Party,
    menus: &MenuData,
    characters: impl IntoIterator<Item = &'a resonance_content::characters::Key>,
) -> Result<bool> {
    let mut active = false;
    for character in characters {
        let member = party
            .member(character)
            .context("missing Escape party member")?;
        for key in member.equipment.iter().flatten() {
            let item = menus.items.get(key).context("missing Escape equipment")?;
            active |= item.properties.quick_escape;
        }
    }
    Ok(active)
}

pub fn prepare<'a>(
    voices: &voice::Resolver<'_>,
    roster: impl Iterator<Item = (ActorId, &'a ModelSource)> + Clone,
    party: &Party,
    menus: &MenuData,
    allowed: bool,
    level_difference: i8,
    mut sound: impl FnMut(voice::Sound) -> Result<Option<Sound>>,
) -> Result<EscapeDefinition> {
    ensure!(
        (-8..=8).contains(&level_difference),
        "invalid Escape level difference"
    );
    let magic_mist = magic_mist(
        party,
        menus,
        roster.clone().filter_map(|(_, source)| match source {
            ModelSource::Party(character) => Some(character),
            _ => None,
        }),
    )?;
    let actors = roster
        .filter(|(_, source)| matches!(source, ModelSource::Party(_)))
        .map(|(actor, source)| {
            let lines = voices.available_voices(source)?;
            let mut bind = |key| voices.line(key, &mut sound);
            Ok(EscapeActorDefinition {
                actor,
                request: bind(lines.and_then(|v| v.escape_request.as_ref()))?,
                success: bind(lines.and_then(|v| v.escape_success.as_ref()))?,
                cancel: bind(lines.and_then(|v| v.escape_cancel.as_ref()))?,
            })
        })
        .collect::<Result<_>>()?;
    Ok(EscapeDefinition {
        allowed,
        level_difference,
        magic_mist,
        actors,
    })
}
