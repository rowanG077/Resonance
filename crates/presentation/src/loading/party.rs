//! Selected costumes and equipment share one CPU/GPU preparation queue.
use super::*;
#[cfg(test)]
use resonance_content::{characters, costumes};
use resonance_events::party::Party;
use resonance_game::battle::encounter::{Common, PartyAsset as Key, PreparedAsset};
use std::collections::{BTreeMap, BTreeSet};

type ResidentAsset = (Arc<PreparedAsset>, graphics::Batch);

#[derive(Resource, Default)]
struct Selected {
    pending: Option<(Key, Pending)>,
    finished: BTreeMap<Key, Result<ResidentAsset, String>>,
}
enum Pending {
    Cpu(Task<PreparedAsset>),
    Gpu(PreparedAsset, graphics::Batch),
}

fn required(party: &Party, session: &crate::new_game::Session) -> Result<BTreeSet<Key>> {
    let members = session
        .events
        .world
        .battle_request
        .as_ref()
        .and_then(|request| request.selected_members())
        .unwrap_or(&party.formation);
    Key::for_battle(session.data(), party, members)
}

impl Selected {
    // All three stages share one failure policy. A speculative error becomes
    // fatal only when its key is selected by the next battle.
    fn advance(&mut self, key: Key, next: Result<Pending>) {
        match next {
            Ok(pending) => self.pending = Some((key, pending)),
            Err(error) => {
                warn!(?key, "Party asset preparation failed: {error:#}");
                self.finished.insert(key, Err(format!("{error:#}")));
            }
        }
    }

    fn ready(&self, required: &BTreeSet<Key>) -> Result<bool> {
        // Inspect every required failure before returning a pending result.
        // A speculative failure must become an error when its resource is selected.
        let mut ready = true;
        for key in required {
            match self.finished.get(key) {
                Some(Ok(_)) => (),
                Some(Err(error)) => anyhow::bail!("selected battle asset {key:?}: {error}"),
                None => ready = false,
            }
        }
        Ok(ready)
    }
}

fn battle_assets(world: &World) -> Option<Arc<Common>> {
    world.resource::<Resident>().common.get()?.battle.clone()
}

/// Poll the same jobs used by background preparation. Never block the render
/// loop: GPU batches need subsequent application/render updates to complete.
pub(crate) fn battle_ready(world: &World) -> Result<bool> {
    let Some(state) = world.get_resource::<Selected>() else {
        return Ok(true);
    };
    // A skipped optional startup capture falls through to ordinary encounter preparation.
    if battle_assets(world).is_none() {
        return Ok(true);
    }
    let Some(session) = world.get_resource::<crate::new_game::Session>() else {
        return Ok(true);
    };
    let Some(party) = session.events.world.party.as_ref() else {
        return Ok(true);
    };
    state.ready(&required(party, session)?)
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Selected>()
        .add_systems(Update, update.after(crate::new_game::transition));
}

pub(crate) fn reset(world: &mut World) {
    world.insert_resource(Selected::default());
}

pub(crate) fn update(world: &mut World) {
    // Keep the set of live model paths stable while the new language is staged.
    if !startup::ready(world) || world.contains_resource::<crate::language::Pending>() {
        return;
    }
    let Some(common) = battle_assets(world) else {
        return;
    };
    let result = world.resource_scope(|world, mut state: Mut<Selected>| -> Result<()> {
        let session = world.get_resource::<crate::new_game::Session>();
        let party = world
            .get_resource::<crate::battle::Owner>()
            .and_then(crate::battle::Owner::prompt_party)
            .or_else(|| session.and_then(|session| session.events.world.party.as_ref()));
        let (mut wanted, mut required) = match (session, party) {
            (Some(session), Some(party)) => (
                Key::equipped(session.data(), party)?,
                if session.events.battle_pending() {
                    required(party, session)?
                } else {
                    BTreeSet::new()
                },
            ),
            _ => (BTreeSet::new(), BTreeSet::new()),
        };
        // A script can wait through the entire fight. Only unfinished formation
        // assets take priority over reserve work, including work already in flight.
        state.finished.retain(|key, _| {
            required.remove(key);
            wanted.remove(key)
        });
        let queue = if required.is_empty() {
            wanted
        } else {
            required
        };
        if let Some((key, pending)) = state.pending.take() {
            let needed = queue.contains(&key);
            let next = match pending {
                Pending::Cpu(task) => {
                    // Cancel through the task's own token, then await retirement. Rapid
                    // menu changes cannot accumulate workers or publish a superseded body.
                    if !needed {
                        task.cancelled.store(true, Ordering::Relaxed);
                    }
                    match task.result() {
                        None => Ok(Pending::Cpu(task)),
                        Some(_) if task.cancelled.load(Ordering::Relaxed) => return Ok(()),
                        Some(result) => result.map(|prepared| {
                            let batch = graphics::Batch::new(
                                world,
                                prepared.parts(),
                                Vec::new(),
                                prepared.files.clone(),
                            );
                            Pending::Gpu(prepared, batch)
                        }),
                    }
                }
                Pending::Gpu(prepared, mut batch) if needed => match batch.update(world) {
                    Ok(false) => Ok(Pending::Gpu(prepared, batch)),
                    Ok(true) => {
                        info!(?key, "Selected battle asset ready on CPU and GPU");
                        state.finished.insert(key, Ok((prepared.publish(), batch)));
                        return Ok(());
                    }
                    Err(error) => Err(error),
                },
                _ => return Ok(()),
            };
            state.advance(key, next);
        } else if let Some(key) = queue.into_iter().next() {
            let requested = key.clone();
            let task = Task::spawn(format!("party asset {key:?}"), move |stop| {
                requested.prepare(&common, &stop)
            });
            state.advance(key, task.map(Pending::Cpu));
        }
        Ok(())
    });
    if let Err(error) = result {
        crate::diagnostics::fatal(world, "selected party assets", error);
    }
}

#[cfg(test)]
pub(crate) fn retains_costume(
    world: &World,
    character: &characters::Key,
    costume: &costumes::Key,
) -> bool {
    let Some(common) = battle_assets(world) else {
        return false;
    };
    let model = costume
        .battle_model(common.files.library().unwrap(), character)
        .unwrap();
    world
        .resource::<Selected>()
        .finished
        .get(&Key::Model(model.clone()))
        .is_some_and(Result::is_ok)
}

#[cfg(test)]
mod tests;
