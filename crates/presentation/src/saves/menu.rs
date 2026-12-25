//! File work runs off the presentation thread; the menu owns input until it ends.
use super::*;
use resonance_game::menu::{Command, Menu, Page, SLOTS_PER_BANK, Slot};

/// Save and Load share this cursor for the lifetime of the running game.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Selection {
    bank: usize,
    slot: usize,
    first_slot: usize,
}

enum Completion {
    Slots(Vec<Slot>),
    Saved(usize, Slot),
}
#[derive(Resource)]
struct Pending(loading::Task<Completion>);
#[derive(Resource)]
struct Loading(loading::Pending);

pub(super) fn loading(world: &World) -> bool {
    world.contains_resource::<Loading>()
        || world.contains_resource::<crate::overworld::warm::Candidate>()
}

pub(super) fn preparing(world: &World) -> bool {
    // World preparation needs ECS updates to submit draws and finish the load.
    world
        .get_resource::<Pending>()
        .is_some_and(|task| task.0.is_running())
        || world
            .get_resource::<Loading>()
            .is_some_and(|task| task.0.is_running())
}

pub(super) fn update(world: &mut World) {
    if let Some(pending) = world.get_resource::<Pending>() {
        let result = match pending.0.poll() {
            Ok(None) => return,
            Ok(Some(result)) => result,
            Err(error) => Err(error),
        };
        world.remove_resource::<Pending>();
        match result {
            Ok(Completion::Slots(slots)) => {
                if let Some(mut menu) = current(world) {
                    menu.slots = slots;
                    menu.finish(None);
                }
            }
            Ok(Completion::Saved(index, slot)) => {
                let notice =
                    world.resource::<loading::Resident>().menu_labels()["slot_success"].clone();
                if let Some(mut menu) = current(world) {
                    menu.slots[index] = slot;
                    menu.finish(Some(notice));
                }
            }
            Err(error) => failed(world, error),
        }
    }
    if let Some(pending) = world.get_resource::<Loading>() {
        let result = match pending.0.poll() {
            Ok(None) => return,
            Ok(Some(result)) => result,
            Err(error) => Err(error),
        };
        world.remove_resource::<Loading>();
        match result {
            Ok(candidate) => {
                install_loaded(world, candidate);
            }
            Err(error) => failed(world, error),
        }
    }
    let ready = loading::startup::ready(world);
    let Some(mut menu) = current(world).filter(|menu| matches!(menu.page, Page::Slots(_))) else {
        return;
    };
    // Slot previews can run immediately. Leave a confirmed load on the menu
    // until startup has finished installing the cache the worker will lock.
    let command = match menu.command() {
        Some(Command::Load(_)) if !ready => return,
        Some(_) => menu.take_command(),
        None => None,
    };
    if command != Some(Command::ReadSlots) {
        let selection = Selection {
            bank: menu.bank,
            slot: menu.slot,
            first_slot: menu.first_slot,
        };
        world
            .resource_mut::<Persistence>()
            .map_unchanged(|persistence| &mut persistence.selection)
            .set_if_neq(selection);
    }
    if let Some(command) = command
        && let Err(error) = start(world, command)
    {
        failed(world, error);
    }
}

fn current(world: &mut World) -> Option<Mut<'_, Menu>> {
    if world.contains_resource::<title::TitleMenu>() {
        return world
            .get_resource_mut::<title::TitleMenu>()
            .map(|menu| menu.map_unchanged(|m| &mut m.0));
    }
    world
        .get_resource_mut::<new_game::Session>()?
        .filter_map_unchanged(|session| session.menu_mut())
}
pub(super) fn failed(world: &mut World, error: anyhow::Error) {
    warn!("Save menu operation failed: {error:#}");
    let message = world.resource::<loading::Resident>().menu_labels()["slot_failure"].clone();
    if let Some(mut menu) = current(world) {
        let notice = (!menu.slots.is_empty()).then_some(message);
        menu.finish(notice);
    }
}
fn start(world: &mut World, command: Command) -> Result<()> {
    let persistence = world.resource::<Persistence>();
    let store = persistence.store.clone();
    match command {
        Command::ReadSlots => {
            let selection = persistence.selection;
            let mut menu = current(world).context("save menu is closed")?;
            menu.bank = selection.bank;
            menu.slot = selection.slot;
            menu.first_slot = selection.first_slot;
            // Until the directory was read successfully no slot is known to be empty.
            menu.slots.clear();
            let resident = world.resource::<loading::Resident>().clone();
            let assets = world.resource::<super::super::RunOptions>().assets.clone();
            world.insert_resource(Pending(loading::Task::spawn(
                "save slot listing",
                move |_| read_slots(&store, &resident, &assets).map(Completion::Slots),
            )?));
        }
        Command::Save(index) => {
            let session = world.resource::<new_game::Session>();
            let menu = session.menu().context("save menu is closed")?;
            ensure!(menu.at_save_point, "saving is unavailable here");
            let slot_state = menu.slots.get(index).context("save slots unavailable")?;
            let vacant = matches!(slot_state, Slot::Empty);
            let checkpoint = menu
                .checkpoint
                .clone()
                .context("save menu has no checkpoint")?;
            let mut location = checkpoint.location()?;
            location.truncate(location.floor_char_boundary(Header::MAX_TEXT_BYTES));
            let played_ticks = checkpoint.played_ticks();
            let header = Header {
                version: resonance_persistence::VERSION,
                label: format!("Save {}", index + 1),
                location: location.clone(),
                played_ticks,
                saved_unix_seconds: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
            };
            let bytes = resonance_persistence::encode(&header, &checkpoint)?;
            let slot = slot_id(index)?;
            let party = checkpoint.into_progress().party;
            let vitals = party_vitals(&party)?;
            world.insert_resource(Pending(loading::Task::spawn(
                format!("write save slot {index}"),
                move |_| {
                    if vacant {
                        store.write_new(&slot, &bytes)?;
                    } else {
                        store.write(&slot, &bytes)?;
                    }
                    Ok(Completion::Saved(
                        index,
                        Slot::Saved {
                            location,
                            played_ticks,
                            party: Box::new(party),
                            vitals,
                        },
                    ))
                },
            )?));
        }
        Command::Load(index) => {
            let slot = slot_id(index)?;
            // Decode again at load time: another process may have replaced the
            // selected file since its summary was read.
            let bytes = store.read(&slot)?;
            let pending = loading::Pending::start(
                world.resource::<super::super::RunOptions>().assets.clone(),
                Some(bytes),
                None,
                world.resource::<loading::Resident>(),
            )?;
            world.insert_resource(Loading(pending));
        }
    }
    Ok(())
}

pub(super) fn has_save_data(store: &Store) -> Result<bool> {
    let existing = store.list()?;
    for index in 0..SLOTS_PER_BANK * 2 {
        if existing.binary_search(&slot_id(index)?).is_ok() {
            return Ok(true);
        }
    }
    Ok(false)
}

fn slot_id(index: usize) -> Result<SlotId> {
    SlotId::new(resonance_game::menu::save_slot_name(index)?)
}
fn party_vitals(
    party: &resonance_events::party::Party,
) -> Result<std::collections::BTreeMap<resonance_content::characters::Key, [u16; 2]>> {
    party
        .formation
        .iter()
        .map(|key| {
            Ok((
                key.clone(),
                party
                    .member(key)
                    .context("saved formation member is missing")?
                    .maximum_vitals(),
            ))
        })
        .collect()
}

fn preview(
    header: Header,
    checkpoint: &SceneCheckpoint,
    data: &resonance_content::session::SessionData,
) -> Result<Slot> {
    let state = checkpoint.validate(data)?;
    let party = state.party.context("saved party is missing")?;
    ensure!(
        header.location.chars().all(|c| !c.is_control()),
        "invalid slot location label"
    );
    Ok(Slot::Saved {
        location: header.location,
        played_ticks: header.played_ticks,
        vitals: party_vitals(&party)?,
        party: Box::new(party),
    })
}

fn read_slots(
    store: &Store,
    resident: &loading::Resident,
    assets: &std::path::Path,
) -> Result<Vec<Slot>> {
    let existing = store.list()?;
    let slots = (0..SLOTS_PER_BANK * 2)
        .map(slot_id)
        .collect::<Result<Vec<_>>>()?;
    if slots.iter().all(|id| existing.binary_search(id).is_err()) {
        return Ok(vec![Slot::Empty; slots.len()]);
    }
    let data = resident.save_data(assets)?;
    slots
        .into_iter()
        .map(|id| {
            if existing.binary_search(&id).is_err() {
                return Ok(Slot::Empty);
            }
            let result = store.read(&id).and_then(|bytes| {
                let save = resonance_persistence::decode::<SceneCheckpoint>(&bytes)?;
                preview(save.header, &save.state, &data)
            });
            Ok(match result {
                Ok(slot) => slot,
                Err(error) => {
                    warn!("Cannot read save slot {}: {error:#}", id.as_str());
                    Slot::Invalid(resident.menu_labels()["slot_damaged"].clone())
                }
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_detects_only_player_slots() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let store = Store::new(directory.path());
        assert!(!has_save_data(&store)?);
        std::fs::create_dir(directory.path().join("saves"))?;
        std::fs::write(store.path(&SlotId::new("other")?), b"broken")?;
        assert!(!has_save_data(&store)?);
        for index in [0, SLOTS_PER_BANK * 2 - 1] {
            let path = store.path(&slot_id(index)?);
            std::fs::write(&path, b"broken")?;
            assert!(has_save_data(&store)?);
            std::fs::remove_file(path)?;
            assert!(!has_save_data(&store)?);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "archive.rs"]
mod archive;

#[cfg(test)]
#[path = "keyed_worker.rs"]
mod keyed_worker;
