//! Resolve save captions against the same localized definitions used for loading.
use super::SceneCheckpoint;
use anyhow::Result;
use resonance_content::{
    menu_data::{SYNOPSIS_PATH, SynopsisData},
    session::SessionData,
};
use resonance_formats::save::Header;

/// Resolve the local offset at the instant of the save, including daylight saving.
pub(super) fn saved_at(header: &Header) -> Option<time::OffsetDateTime> {
    let seconds = i64::try_from(header.saved_unix_seconds)
        .ok()
        .filter(|s| *s > 0)?;
    let utc = time::OffsetDateTime::from_unix_timestamp(seconds).ok()?;
    let offset = time::UtcOffset::local_offset_at(utc).unwrap_or(time::UtcOffset::UTC);
    utc.checked_to_offset(offset)
}

pub(super) fn describe(
    checkpoint: &SceneCheckpoint,
    data: &SessionData,
) -> Result<(String, String)> {
    let mut location = match checkpoint {
        SceneCheckpoint::Field(field) if !field.starts_new_game_plus() => {
            let map = data.rules.as_ref().map(|rules| &rules.world_map);
            map.and_then(|map| map.locations.get(map.field_locations.get(&field.field)?))
                .and_then(|location| caption(&location.name))
                .map(str::to_owned)
                .unwrap_or_else(|| field_label(field.field.as_str()))
        }
        SceneCheckpoint::World(world) => {
            let index = world.state()?.world.index();
            match data
                .rules
                .as_ref()
                .and_then(|rules| rules.world_map_text().ok())
                .and_then(|text| caption(&text.names[index]))
            {
                Some(name) => name.to_owned(),
                None => checkpoint.location()?,
            }
        }
        SceneCheckpoint::Field(_) => checkpoint.location()?,
    };

    // The journal date follows script writes. The story tick tracks unlocks.
    // For simultaneous unlocks use the last entry in journal order.
    let synopsis = checkpoint
        .unlocked_synopsis()
        .max_by_key(|(id, record)| (record.tick, *id))
        .and_then(|(id, _)| {
            data.document::<SynopsisData>(SYNOPSIS_PATH)
                .ok()?
                .record(id)
                .ok()
        })
        .and_then(|entry| caption(&entry.title))
        .unwrap_or_default();
    // Keep a large custom caption from exhausting the menu script's text budget.
    location.truncate(location.floor_char_boundary(Header::MAX_TEXT_BYTES));
    let synopsis = &synopsis[..synopsis.floor_char_boundary(Header::MAX_TEXT_BYTES)];
    Ok((location, synopsis.to_owned()))
}

fn caption(text: &str) -> Option<&str> {
    let text = text.trim();
    (!text.is_empty() && !text.chars().any(char::is_control)).then_some(text)
}

// A field without a landmark can still have a descriptive resource name.
// The party's last visited landmark may be in a completely different area.
fn field_label(key: &str) -> String {
    let leaf = key.rsplit('/').next().unwrap_or(key);
    // Imported rooms append a four-digit index. Keep it on unnamed fields.
    let area = match leaf.rsplit_once('-') {
        Some((area, index))
            if area != "field" && index.len() == 4 && index.bytes().all(|b| b.is_ascii_digit()) =>
        {
            area
        }
        _ => leaf,
    };
    let mut name = String::new();
    for word in area.split(['-', '_']).filter(|word| !word.is_empty()) {
        if !name.is_empty() {
            name.push(' ');
        }
        let mut letters = word.chars();
        name.extend(letters.next().unwrap().to_uppercase());
        name.push_str(letters.as_str());
    }
    if name.is_empty() {
        leaf.to_owned()
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu_fixture::{files, library_with, write};
    use resonance_content::{
        menu_data::{SYNOPSIS_COUNT, SYNOPSIS_MONTHS, WORLD_MAP_PATH},
        overworld::{Mount, Position, TravelState, World},
    };
    use resonance_events::{EventRecord, SavedProgress, party::Party};
    use serde_json::json;
    use std::collections::BTreeMap;

    #[test]
    fn previews_use_the_active_map_and_latest_unlocked_journal_title() -> Result<()> {
        let (_root, library) = library_with(|root| {
            write(
                root,
                WORLD_MAP_PATH,
                &json!({
                    "names":{"sylvarant":"Monde A","tethe_alla":"Monde B"},
                    "field_locations":{"fields/test":"world/locations/port"}
                }),
            )?;
            write(
                root,
                "world/locations/port/location.jsonc",
                &json!({
                    "world":"sylvarant", "name":"Le Port", "position":[200.,400.], "radius":50.
                }),
            )?;
            let mappings = (0..SYNOPSIS_COUNT)
                .map(|id| (id, if id == 1 { "return" } else { "departure" }))
                .collect::<BTreeMap<_, _>>();
            let months = SYNOPSIS_MONTHS
                .map(|key| (key, key))
                .into_iter()
                .collect::<BTreeMap<_, _>>();
            write(
                root,
                SYNOPSIS_PATH,
                &json!({
                    "mappings":mappings, "months":months, "entries":{
                        "departure":{"heading":"Port", "title":"Départ"},
                        "return":{"heading":"Port", "title":"Retour"}
                    }
                }),
            )
        })?;
        let mut data = SessionData::load(files(&library)?.as_ref())?;
        let mut checkpoint = SceneCheckpoint::Field(resonance_game::field::FieldCheckpoint {
            field: data.initial.start_field.clone(),
            allow_incomplete_scripts: false,
            new_game_plus: false,
            position: [0.; 3],
            heading: 0.,
            camera: None,
            played_ticks: 0,
            progress: SavedProgress::new(Party::new(&data, Default::default())?),
        });
        assert_eq!(
            describe(&checkpoint, &data)?,
            ("Le Port".into(), String::new())
        );
        let record = |value, tick| EventRecord {
            value,
            tick,
            extra: 0,
            level: None,
            recorded_at: None,
        };
        checkpoint.progress_mut().tick = 100;
        checkpoint.progress_mut().event_records = [
            (1, record(3, 80)),
            (5, record(1, 50)),
            (6, record(0, 90)),
            (SYNOPSIS_COUNT as u8, record(1, 100)),
        ]
        .into();
        assert_eq!(describe(&checkpoint, &data)?.1, "Retour");
        data.namespace = None;
        assert!(describe(&checkpoint, &data)?.1.is_empty());
        if let SceneCheckpoint::Field(field) = &mut checkpoint {
            field.field =
                resonance_content::field::document::Key::new("fields/mod/quiet-bay-0013")?;
        }
        assert_eq!(describe(&checkpoint, &data)?.0, "Quiet Bay");
        if let SceneCheckpoint::Field(field) = &mut checkpoint {
            field.new_game_plus = true;
            field.progress.party.new_game_plus.cleared = true;
        }
        assert_eq!(describe(&checkpoint, &data)?.0, checkpoint.location()?);
        let mut progress = checkpoint.into_progress();
        progress.party.travel.overworld = Some(TravelState {
            world: World::TetheAlla,
            position: Position::from_map([3200., 3200., 0.])?,
            heading: 0.,
            camera_yaw: 0.,
            alternate_perspective: false,
            map_display: Default::default(),
            mount: Mount::Foot,
            altitude: 0.,
        });
        let world = SceneCheckpoint::World(resonance_game::overworld::Checkpoint {
            progress,
            played_ticks: 0,
        });
        assert_eq!(describe(&world, &data)?.0, "Monde B");
        Ok(())
    }
}
