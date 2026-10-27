//! Only a directory scan or a confirmed operation holds menu input. Preview reads are independent.
mod metadata;
use super::*;
use base64::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, futures::check_ready};
use resonance_game::menu::{Command, Menu, Page, Slot, SlotDirectory};
use std::{collections::BTreeMap, ops::Range, sync::Arc};

enum Completion {
    Slots(SlotDirectory, Option<Previews>),
    Saved(usize, Slot),
}
#[derive(Resource)]
struct Previews {
    store: Store,
    data: Arc<resonance_content::session::SessionData>,
    damaged: String,
    window: Range<usize>,
    reads: BTreeMap<usize, Task<Slot>>,
}

#[derive(Resource)]
struct Pending {
    job: loading::Task<Completion>,
    readback: Option<Entity>,
}
#[derive(Resource)]
struct Loading(loading::Pending);

pub(super) fn loading(world: &World) -> bool {
    world.contains_resource::<Loading>()
        || world.contains_resource::<crate::overworld::warm::Candidate>()
}

pub(super) fn preparing(world: &World) -> bool {
    // A thumbnail readback needs further render submissions, even in replay.
    world
        .get_resource::<Pending>()
        .is_some_and(|task| task.readback.is_none() && task.job.is_running())
        || world.get_resource::<Previews>().is_some_and(|p| {
            !p.reads.is_empty() && p.reads.values().all(|task| !task.is_finished())
        })
        || world
            .get_resource::<Loading>()
            .is_some_and(|task| task.0.is_running())
}

pub(super) fn update(world: &mut World) {
    if let Some(pending) = world.get_resource::<Pending>() {
        let result = match pending.job.poll() {
            Ok(None) => return,
            Ok(Some(result)) => result,
            Err(error) => Err(error),
        };
        if let Some(entity) = pending.readback {
            world.despawn(entity);
        }
        world.remove_resource::<Pending>();
        match result {
            Ok(Completion::Slots(slots, previews)) => {
                if let Some(mut menu) = recipient(world) {
                    menu.slots = Some(slots.into());
                    menu.finish(None);
                    if let Some(previews) = previews {
                        world.insert_resource(previews);
                    }
                }
            }
            Ok(Completion::Saved(index, slot)) => {
                let notice =
                    world.resource::<loading::Resident>().menu_labels()["slot_success"].clone();
                if let Some(mut menu) = recipient(world)
                    && let Some(slots) = &mut menu.slots
                {
                    Arc::make_mut(slots).insert(index, slot);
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
    let Some(mut menu) = current(world) else {
        world.remove_resource::<Previews>();
        return;
    };
    if matches!(menu.command(), Some(Command::Load(_))) && !ready {
        return;
    }
    if let Some(command) = menu.take_command() {
        if let Err(error) = start(world, command) {
            failed(world, error);
        }
    } else {
        world.try_resource_scope(|world, mut previews: Mut<Previews>| {
            if let Some(mut menu) = current(world) {
                previews.update(&mut menu);
            }
        });
    }
}

fn current(world: &mut World) -> Option<Mut<'_, Menu>> {
    let menu = if world.contains_resource::<title::TitleMenu>() {
        world
            .get_resource_mut::<title::TitleMenu>()?
            .map_unchanged(|m| &mut m.0)
    } else {
        world
            .get_resource_mut::<new_game::Session>()?
            .filter_map_unchanged(|session| session.menu_mut())?
    };
    (!menu.closed && menu.has_file_browser()).then_some(menu)
}

fn recipient(world: &mut World) -> Option<Mut<'_, Menu>> {
    // A broken painter can close the browser mid-job. Only one command runs at
    // a time, so a replacement browser still has its initial ReadSlots queued.
    current(world).filter(|menu| matches!(menu.page(), Page::Slots(_)) && menu.command().is_none())
}
pub(super) fn failed(world: &mut World, error: anyhow::Error) {
    warn!("Save menu operation failed: {error:#}");
    let message = world.resource::<loading::Resident>().menu_labels()["slot_failure"].clone();
    if let Some(mut menu) = recipient(world) {
        let notice = menu.slots.is_some().then_some(message);
        menu.finish(notice);
    }
}
fn start(world: &mut World, command: Command) -> Result<()> {
    let store = world.resource::<Persistence>().store.clone();
    match command {
        Command::ReadSlots => {
            world.remove_resource::<Previews>();
            let resident = world.resource::<loading::Resident>().clone();
            let assets = world.resource::<super::super::RunOptions>().assets.clone();
            let active = world
                .get_resource::<new_game::Session>()
                .map(|s| s.data().clone());
            let job = loading::Task::spawn("save slot listing", move |_| {
                let slots = read_slots(&store)?;
                let data = if !slots.is_empty() {
                    Some(resident.save_data(&assets)?)
                } else {
                    active
                };
                let previews = data.map(|data| Previews {
                    store,
                    data,
                    damaged: resident.menu_labels()["slot_damaged"].clone(),
                    window: 0..0,
                    reads: BTreeMap::new(),
                });
                Ok(Completion::Slots(slots, previews))
            })?;
            world.insert_resource(Pending {
                job,
                readback: None,
            });
        }
        Command::Save(index) => {
            let session = world.resource::<new_game::Session>();
            let menu = session.menu().context("save menu is closed")?;
            ensure!(menu.at_save_point, "saving is unavailable here");
            let slot_state = menu
                .slots
                .as_ref()
                .context("save slots unavailable")?
                .get(index);
            ensure!(
                !matches!(slot_state, Slot::Loading(_)),
                "save preview pending"
            );
            let vacant = matches!(slot_state, Slot::Empty);
            let checkpoint = menu
                .checkpoint
                .clone()
                .context("save menu has no checkpoint")?;
            let (location, synopsis) = metadata::describe(&checkpoint, session.data())?;
            let played_ticks = checkpoint.played_ticks();
            let header = Header {
                version: resonance_formats::save::VERSION,
                label: format!("Save {}", index + 1),
                location: location.clone(),
                played_ticks,
                saved_unix_seconds: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
            };
            let slot = slot_id(index)?;
            let (readback, capture) = thumbnail::request(world).unzip();
            let job = loading::Task::spawn(format!("write save slot {index}"), move |_| {
                let mut screenshot = capture.and_then(|capture| match capture.png() {
                    Ok(png) => Some(png),
                    Err(error) => {
                        warn!("Omitting save preview: {error:#}");
                        None
                    }
                });
                let bytes = resonance_formats::save::encode_with_screenshot(
                    &header,
                    &checkpoint,
                    screenshot.as_ref().map(|png| BASE64_STANDARD.encode(png)),
                )
                .or_else(|error| {
                    screenshot.take().context(error)?;
                    // A large checkpoint can use the entire save budget.
                    resonance_formats::save::encode(&header, &checkpoint)
                })?;
                let party = checkpoint.into_progress().party;
                if vacant {
                    store.write_new(&slot, &bytes)?;
                } else {
                    store.write(&slot, &bytes)?;
                }
                Ok(Completion::Saved(
                    index,
                    Slot::Saved {
                        location,
                        saved_at: metadata::saved_at(&header),
                        synopsis,
                        screenshot: screenshot.map(Into::into),
                        played_ticks,
                        party: party.into(),
                    },
                ))
            })
            .inspect_err(|_| {
                if let Some(entity) = readback {
                    world.despawn(entity);
                }
            })?;
            world.insert_resource(Pending { job, readback });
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
    Ok(player_slots(store)?.next().is_some())
}

fn slot_id(index: usize) -> Result<SlotId> {
    ensure!(index < i32::MAX as usize, "save slot is out of range");
    SlotId::new(format!("{:03}", index + 1))
}

fn player_slots(store: &Store) -> Result<impl Iterator<Item = (usize, SlotId)>> {
    Ok(store.list()?.into_iter().filter_map(|id| {
        let name = id.as_str();
        let index = name.parse::<usize>().ok()?.checked_sub(1)?;
        // Only accept the exact spelling used by reads and writes.
        (slot_id(index).ok()? == id).then_some((index, id))
    }))
}

fn preview(
    save: &resonance_formats::save::Save<SceneCheckpoint>,
    data: &resonance_content::session::SessionData,
) -> Result<Slot> {
    let checkpoint = &save.state;
    let state = checkpoint.validate(data)?;
    let party = state.party.context("saved party is missing")?;
    let (location, synopsis) = metadata::describe(checkpoint, data)?;
    Ok(Slot::Saved {
        location,
        saved_at: metadata::saved_at(&save.header),
        synopsis,
        screenshot: save.screenshot.as_deref().and_then(thumbnail::preview),
        played_ticks: checkpoint.played_ticks(),
        party: party.into(),
    })
}

fn read_slots(store: &Store) -> Result<SlotDirectory> {
    let mut slots = SlotDirectory::default();
    for (row, id) in player_slots(store)? {
        // The global newest-file hint is provisional until the save is read.
        let modified = store
            .path(&id)
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .and_then(|d| i64::try_from(d.as_secs()).ok());
        slots.insert(row, Slot::Loading(modified));
    }
    Ok(slots)
}

fn preview_window(page: &Range<usize>) -> Range<usize> {
    page.start.saturating_sub(page.len())..(page.end + page.len()).min(i32::MAX as usize)
}

impl Previews {
    fn update(&mut self, menu: &mut Menu) {
        let Some(frame) = menu.script_frame() else {
            return;
        };
        let page = frame.slot_page.clone();
        let window = preview_window(&page);
        let Some(slots) = &mut menu.slots else {
            return;
        };
        // A confirmation dialog can temporarily hide the list. Keep the
        // prepared file available until the browser requests another page.
        if !page.is_empty() && window != self.window {
            // Dropping a Bevy task cancels interest without joining a disk read.
            self.reads.retain(|row, _| window.contains(row));
            for row in self.window.clone().filter(|row| !window.contains(row)) {
                if let Slot::Saved { saved_at, .. } = slots.get(row) {
                    let time = saved_at.map(|t| t.unix_timestamp());
                    Arc::make_mut(slots).insert(row, Slot::Loading(time));
                }
            }
            self.window = window;
        }
        self.reads.retain(|&row, task| {
            let Some(slot) = check_ready(task) else {
                return true;
            };
            if matches!(slots.get(row), Slot::Loading(_)) {
                Arc::make_mut(slots).insert(row, slot);
            }
            false
        });
        // Start speculative work only after the visible rows are usable.
        let rows = if page.is_empty()
            || page
                .clone()
                .any(|row| matches!(slots.get(row), Slot::Loading(_)))
        {
            page
        } else {
            self.window.clone()
        };
        for row in rows {
            if !matches!(slots.get(row), Slot::Loading(_)) || self.reads.contains_key(&row) {
                continue;
            }
            let store = self.store.clone();
            let data = self.data.clone();
            let damaged = self.damaged.clone();
            let pool = AsyncComputeTaskPool::get_or_init(bevy::tasks::TaskPool::new);
            self.reads.insert(
                row,
                pool.spawn(async move {
                    let id = slot_id(row).expect("bounded preview row");
                    store
                        .read(&id)
                        .and_then(|bytes| {
                            let save = resonance_formats::save::decode::<SceneCheckpoint>(&bytes)?;
                            preview(&save, &data)
                        })
                        .unwrap_or_else(|error| {
                            warn!("Cannot read save slot {}: {error:#}", id.as_str());
                            Slot::Invalid(damaged)
                        })
                }),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_window_follows_the_layout_without_rounding_to_page_boundaries() {
        assert_eq!(preview_window(&(0..6)), 0..12);
        assert_eq!(preview_window(&(17..23)), 11..29);
        assert_eq!(preview_window(&(993..999)), 987..1005);
        let end = i32::MAX as usize;
        assert_eq!(preview_window(&(end - 30..end)), end - 60..end);
    }

    #[test]
    fn title_detects_only_player_slots() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let store = Store::new(directory.path());
        assert!(!has_save_data(&store)?);
        std::fs::create_dir(directory.path().join("saves"))?;
        assert_eq!(slot_id(0)?.as_str(), "001");
        assert_eq!(slot_id(998)?.as_str(), "999");
        assert_eq!(slot_id(999)?.as_str(), "1000");
        assert!(slot_id(i32::MAX as usize).is_err());
        for id in ["other", "000", "1", "0001", "01000", "2147483648"] {
            std::fs::write(store.path(&SlotId::new(id)?), b"broken")?;
        }
        assert!(!has_save_data(&store)?);
        for index in [0, 999, 1_000_000_000, i32::MAX as usize - 1] {
            let path = store.path(&slot_id(index)?);
            std::fs::write(&path, b"broken")?;
            assert!(has_save_data(&store)?);
            let slots = read_slots(&store)?;
            assert!(matches!(slots.get(index), Slot::Loading(_)));
            assert!(matches!(slots.get(1), Slot::Empty));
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
