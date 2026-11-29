//! Ordinary Escape operands, resolved against the same roster before activation.
use super::{model::ModelSource, voice};
use anyhow::{Context, Result, ensure};
use resonance_battle::{ActorId, EscapeActorDefinition, EscapeDefinition, Sound};
use resonance_content::menu_data::MenuData;
use resonance_events::party::Party;

/// Admitted equipment grants the escape bonus regardless of owner availability.
pub(super) fn magic_mist(
    party: &Party,
    menus: &MenuData,
    characters: impl IntoIterator<Item = resonance_content::characters::Key>,
) -> Result<bool> {
    let mut active = false;
    for character in characters {
        let member = party
            .member(&character)
            .context("missing Escape party member")?;
        for key in member.equipment.iter().flatten() {
            let item = menus.items.get(key).context("missing Escape equipment")?;
            active |= item.properties.quick_escape;
        }
    }
    Ok(active)
}

pub fn prepare(
    voices: &voice::Resolver<'_>,
    roster: impl Iterator<Item = (ActorId, ModelSource)> + Clone,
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
            Ok(EscapeActorDefinition {
                actor,
                request: voices.select(source.clone(), |v| v.escape_request.clone(), &mut sound)?,
                success: voices.select(source.clone(), |v| v.escape_success.clone(), &mut sound)?,
                cancel: voices.select(source.clone(), |v| v.escape_cancel.clone(), &mut sound)?,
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
