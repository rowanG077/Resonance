//! Selected costumes and equipment share one CPU/GPU preparation queue.
use super::*;
use resonance_events::party::Party;
use resonance_game::battle::encounter::{Common, CommonBody, CommonEquipment};
use std::collections::{BTreeMap, BTreeSet};
use symphonia_constants::EquipmentClass;
use symphonia_constants::EquipmentSlot;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Costume(
        resonance_content::characters::Key,
        resonance_content::costumes::Key,
    ),
    Equipment(resonance_content::items::Key),
}

#[derive(Resource, Default)]
struct Selected {
    pending: Option<Pending>,
    retained: BTreeMap<Key, graphics::Batch>,
    failed: BTreeMap<Key, String>,
}
enum Pending {
    Cpu {
        key: Key,
        task: Task<Prepared>,
    },
    Gpu {
        key: Key,
        prepared: Prepared,
        batch: graphics::Batch,
    },
}

enum Prepared {
    Costume(Arc<CommonBody>),
    Equipment(Arc<CommonEquipment>),
}

impl Key {
    fn prepare(&self, common: &Common, cancelled: &impl Fn() -> bool) -> Result<Prepared> {
        match self {
            Self::Costume(character, costume) => common
                .prepare_costume(character, costume, cancelled)
                .map(Prepared::Costume),
            Self::Equipment(item) => common
                .prepare_equipment(item, cancelled)
                .map(Prepared::Equipment),
        }
    }

    fn retire(&self, common: &Common) {
        match self {
            Self::Costume(character, _) => common.retire_costume(character),
            Self::Equipment(item) => common.retire_equipment(item),
        }
    }
}

impl Prepared {
    fn batch(&self, world: &World) -> graphics::Batch {
        match self {
            Self::Costume(body) => graphics::Batch::new(
                world,
                body.source.parts.iter().chain(&body.source.wings),
                Vec::new(),
                body.files.clone(),
            ),
            Self::Equipment(equipment) => graphics::Batch::new(
                world,
                equipment.parts(),
                Vec::new(),
                equipment.files.clone(),
            ),
        }
    }

    fn install(self, common: &Common) {
        match self {
            Self::Costume(body) => common.install_costume(body),
            Self::Equipment(equipment) => common.install_equipment(equipment),
        }
    }
}

fn selected<'a>(
    party: &Party,
    data: &resonance_content::session::SessionData,
    characters: impl Iterator<Item = &'a resonance_content::characters::Key>,
) -> Result<BTreeSet<Key>> {
    let mut selected = BTreeSet::new();
    for key in characters {
        let member = party
            .member(key)
            .with_context(|| format!("selected party member {key} is missing"))?;
        let defaults = data
            .characters
            .get(key)
            .with_context(|| format!("character {key} is unavailable"))?;
        if defaults.costume != member.costume
            && data.catalogue()?.get(&member.costume)?.battle.is_some()
        {
            selected.insert(Key::Costume(key.clone(), member.costume.clone()));
        }
        for item in [
            member.equipment[EquipmentSlot::Weapon.index()].as_ref(),
            member.equipment[EquipmentSlot::Arm.index()].as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            let definition = data
                .items
                .get(item)
                .with_context(|| format!("equipped item {item} is unavailable"))?;
            if matches!(
                definition.equipment_kind,
                Some(EquipmentClass::Weapon | EquipmentClass::Arm)
            ) {
                selected.insert(Key::Equipment(item.clone()));
            }
        }
    }
    Ok(selected)
}
fn required(party: &Party, session: &crate::new_game::Session) -> Result<BTreeSet<Key>> {
    let members = session
        .events()
        .world
        .battle_request
        .as_ref()
        .and_then(|request| request.selected_members())
        .unwrap_or(&party.formation);
    selected(party, session.data(), members.iter())
}

impl Selected {
    fn ready(&self, required: &BTreeSet<Key>) -> Result<bool> {
        // Inspect every required failure before returning a pending result.
        // A speculative failure must become an error when its resource is selected.
        for key in required {
            if let Some(error) = self.failed.get(key) {
                anyhow::bail!("selected battle asset {key:?}: {error}");
            }
        }
        Ok(required.iter().all(|key| self.retained.contains_key(key)))
    }
}

/// Poll the same jobs used by background preparation. Never block the render
/// loop: GPU batches need subsequent application/render updates to complete.
pub(crate) fn battle_ready(world: &World) -> Result<bool> {
    let Some(state) = world.get_resource::<Selected>() else {
        return Ok(true);
    };
    if world
        .resource::<Resident>()
        .common
        .get()
        .is_none_or(|common| common.battle.is_none())
    {
        // Standalone callers and failed optional startup capture still use normal encounter preparation.
        return Ok(true);
    }
    let Some(session) = world.get_resource::<crate::new_game::Session>() else {
        return Ok(true);
    };
    let Some(party) = session.events().world.party.as_ref() else {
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
    if !startup::ready(world) {
        return;
    }
    let Some(common) = world
        .resource::<Resident>()
        .common
        .get()
        .and_then(|common| common.battle.clone())
    else {
        return;
    };
    let result = world.resource_scope(|world, mut state: Mut<Selected>| -> Result<()> {
        let session = world.get_resource::<crate::new_game::Session>();
        let party = world
            .get_resource::<crate::battle::Owner>()
            .and_then(crate::battle::Owner::prompt_party)
            .or_else(|| session.and_then(|session| session.events().world.party.as_ref()));
        let (wanted, required) = match (session, party) {
            (Some(session), Some(party)) => (
                selected(
                    party,
                    session.data(),
                    party.members.iter().map(|member| &member.character),
                )?,
                if session.events().battle_pending() {
                    required(party, session)?
                } else {
                    BTreeSet::new()
                },
            ),
            _ => (BTreeSet::new(), BTreeSet::new()),
        };
        state.retained.retain(|key, _| {
            let keep = wanted.contains(key);
            if !keep {
                key.retire(&common);
            }
            keep
        });
        state.failed.retain(|key, _| wanted.contains(key));
        // Cancel through the task's own token, then await retirement. Rapid
        // menu changes cannot accumulate workers or publish a superseded body.
        if let Some(pending) = state.pending.take() {
            match pending {
                Pending::Cpu { key, task } => {
                    if !wanted.contains(&key) || !required.is_empty() && !required.contains(&key) {
                        task.cancelled.store(true, Ordering::Relaxed);
                    }
                    match task.poll() {
                        Ok(None) => state.pending = Some(Pending::Cpu { key, task }),
                        result => {
                            if task.cancelled.load(Ordering::Relaxed) {
                                return Ok(());
                            }
                            match result
                                .and_then(|result| result.context("party asset task stopped"))
                                .and_then(|result| result)
                            {
                                Ok(prepared) => {
                                    let batch = prepared.batch(world);
                                    state.pending = Some(Pending::Gpu {
                                        key,
                                        prepared,
                                        batch,
                                    });
                                }
                                Err(error) => fail(&mut state, key, error),
                            }
                        }
                    }
                }
                Pending::Gpu {
                    key,
                    prepared,
                    mut batch,
                } => {
                    if !wanted.contains(&key) || !required.is_empty() && !required.contains(&key) {
                        return Ok(());
                    }
                    match batch.update(world) {
                        Ok(false) => {
                            state.pending = Some(Pending::Gpu {
                                key,
                                prepared,
                                batch,
                            })
                        }
                        Ok(true) => {
                            prepared.install(&common);
                            info!(?key, "Selected battle asset ready on CPU and GPU");
                            state.retained.insert(key, batch);
                        }
                        Err(error) => fail(&mut state, key, error),
                    }
                }
            }
            return Ok(());
        }
        // A pending battle gets its formation's work ahead of reserve members.
        for key in required.iter().chain(&wanted) {
            if state.retained.contains_key(key) || state.failed.contains_key(key) {
                continue;
            }
            let common = common.clone();
            let requested = key.clone();
            match Task::spawn(format!("party asset {key:?}"), move |stop| {
                requested.prepare(&common, &|| stop.load(Ordering::Relaxed))
            }) {
                Ok(task) => {
                    state.pending = Some(Pending::Cpu {
                        key: key.clone(),
                        task,
                    })
                }
                Err(error) => fail(&mut state, key.clone(), error),
            }
            break;
        }
        Ok(())
    });
    if let Err(error) = result {
        crate::diagnostics::fatal(world, "selected party assets", error);
    }
}
fn fail(state: &mut Selected, key: Key, error: anyhow::Error) {
    warn!(?key, "Party asset preparation failed: {error:#}");
    state.failed.insert(key, format!("{error:#}"));
}

#[cfg(test)]
pub(crate) fn retains_costume(
    world: &World,
    character: &resonance_content::characters::Key,
    costume: &resonance_content::costumes::Key,
) -> bool {
    world
        .resource::<Selected>()
        .retained
        .contains_key(&Key::Costume(character.clone(), costume.clone()))
}

#[cfg(test)]
mod tests;
